//! Measures one of the two statements.
//!
//! ```text
//! measure <power|vote> <shape|keys|prove|reject> <window width> <range-check columns> [directory]
//! ```
//!
//! `shape` prints the circuit's parameters without proving anything. `keys`
//! writes the commitment parameters, the verification key and the proving key
//! to the directory. `prove` reads them back, proves, verifies, and checks that
//! the proof is rejected for a different public input. `reject`, for the vote
//! only, tries to prove a vote whose `sigma` drand's sampling rejects in its
//! first round, and checks that no accepted proof comes out. Keys and proof are
//! made in separate runs so that the peak memory of `prove` is the voter's.

use std::{
    fs::{self, File},
    io::{BufReader, BufWriter},
    path::{Path, PathBuf},
    time::Instant,
};

use blake2b_simd::State as Blake2b;
use ff::Field;
use halo2_voter_proof::{
    statement::{Layout, SealedVoteOpens, TargetGroupPower, VoteSecrets},
    time_lock::{derive_scalar, first_round_candidate, round_element, seal, seal_with_scalar},
    tower::target_group_bytes,
};
use midnight_curves::{bls12_381::Fp12, Bls12, Fq};
use midnight_proofs::{poly::kzg::params::ParamsKZG, utils::SerdeFormat};
use midnight_zk_stdlib::{cost_model, MidnightPK, MidnightVK, Relation};
use num_bigint::BigUint;
use rand::SeedableRng;
use rand_chacha::ChaCha20Rng;

/// The round the measured ballot is sealed to. Any round gives the same
/// circuit shape; this one is published, so sealed votes can be opened.
const ROUND: u64 = 1000;

fn peak_memory_megabytes() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|line| line.starts_with("VmHWM:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() / 1024
}

fn file_megabytes(path: &Path) -> f64 {
    fs::metadata(path).unwrap().len() as f64 / (1024.0 * 1024.0)
}

fn shape<R: Relation>(relation: &R) -> u32 {
    let model = cost_model(relation, None);
    println!("size parameter k: {}", model.k);
    println!("rows used: {} of {}", model.rows, 1u64 << model.k);
    println!("lookup table rows: {}", model.table_rows);
    println!("advice columns: {}", model.advice_columns);
    println!("fixed columns: {}", model.fixed_columns);
    println!("lookup arguments: {}", model.lookups);
    println!("columns under the permutation argument: {}", model.permutations);
    println!("highest constraint degree: {}", model.max_deg);
    println!("distinct column queries: {}", model.column_queries);
    println!("distinct opening point sets: {}", model.point_sets);
    println!("proof size predicted by the cost model: {} bytes", model.size);
    model.k
}

fn keys<R: Relation>(relation: &R, directory: &Path) {
    let k = shape(relation);
    fs::create_dir_all(directory).unwrap();

    // Parameters made here with a known secret: good for measuring, not for
    // use. A ballot would take them from a public ceremony.
    let start = Instant::now();
    let params = ParamsKZG::<Bls12>::unsafe_setup(k, ChaCha20Rng::seed_from_u64(0));
    println!("commitment parameters: {:.1} s", start.elapsed().as_secs_f64());

    let start = Instant::now();
    let vk = midnight_zk_stdlib::setup_vk(&params, relation);
    println!("verification key: {:.1} s", start.elapsed().as_secs_f64());

    let start = Instant::now();
    let pk = midnight_zk_stdlib::setup_pk(relation, &vk);
    println!("proving key: {:.1} s", start.elapsed().as_secs_f64());

    let write = |name: &str, write: &dyn Fn(&mut BufWriter<File>)| {
        let path = directory.join(name);
        write(&mut BufWriter::new(File::create(&path).unwrap()));
        println!("{name}: {:.2} MB", file_megabytes(&path));
    };
    write("parameters", &|w| params.write_custom(w, SerdeFormat::RawBytes).unwrap());
    write("verification-key", &|w| vk.write(w, SerdeFormat::RawBytes).unwrap());
    write("verification-key-compressed", &|w| vk.write(w, SerdeFormat::Processed).unwrap());
    write("proving-key", &|w| pk.write(w, SerdeFormat::RawBytes).unwrap());
    println!("peak memory of key generation: {} MB", peak_memory_megabytes());
}

fn prove<R: Relation>(
    relation: &R,
    instance: &R::Instance,
    other_instance: &R::Instance,
    witness: R::Witness,
    directory: &Path,
) where
    R::Error: std::fmt::Debug,
{
    let read = |name: &str| BufReader::new(File::open(directory.join(name)).unwrap());
    let start = Instant::now();
    let params =
        ParamsKZG::<Bls12>::read_custom(&mut read("parameters"), SerdeFormat::RawBytesUnchecked)
            .unwrap();
    let vk = MidnightVK::read(&mut read("verification-key"), SerdeFormat::RawBytesUnchecked)
        .unwrap();
    let pk =
        MidnightPK::<R>::read(&mut read("proving-key"), SerdeFormat::RawBytesUnchecked).unwrap();
    println!("reading the keys: {:.1} s", start.elapsed().as_secs_f64());
    println!("threads: {}", rayon::current_num_threads());

    let start = Instant::now();
    let proof = midnight_zk_stdlib::prove::<R, Blake2b>(
        &params,
        &pk,
        relation,
        instance,
        witness,
        ChaCha20Rng::seed_from_u64(1),
    )
    .expect("the proof is made");
    println!("proving: {:.1} s", start.elapsed().as_secs_f64());
    println!("proof: {} bytes", proof.len());
    println!("peak memory up to the proof: {} MB", peak_memory_megabytes());

    let verifier_params = params.verifier_params();
    let start = Instant::now();
    midnight_zk_stdlib::verify::<R, Blake2b>(&verifier_params, &vk, instance, None, &proof)
        .expect("the proof verifies for its public input");
    println!("verifying: {:.3} s", start.elapsed().as_secs_f64());

    let rejected =
        midnight_zk_stdlib::verify::<R, Blake2b>(&verifier_params, &vk, other_instance, None, &proof)
            .is_err();
    assert!(rejected, "the proof must not verify for another public input");
    println!("the same proof with another public input: rejected");
}

/// Tries to prove a statement that is false and checks that nothing accepted
/// comes out.
fn reject<R: Relation>(
    relation: &R,
    instance: &R::Instance,
    witness: R::Witness,
    directory: &Path,
) {
    let read = |name: &str| BufReader::new(File::open(directory.join(name)).unwrap());
    let params =
        ParamsKZG::<Bls12>::read_custom(&mut read("parameters"), SerdeFormat::RawBytesUnchecked)
            .unwrap();
    let vk = MidnightVK::read(&mut read("verification-key"), SerdeFormat::RawBytesUnchecked)
        .unwrap();
    let pk =
        MidnightPK::<R>::read(&mut read("proving-key"), SerdeFormat::RawBytesUnchecked).unwrap();
    let proof = midnight_zk_stdlib::prove::<R, Blake2b>(
        &params,
        &pk,
        relation,
        instance,
        witness,
        ChaCha20Rng::seed_from_u64(1),
    );
    match proof {
        Err(_) => println!("a vote whose sigma is rejected by the sampling: no proof is made"),
        Ok(proof) => {
            let accepted = midnight_zk_stdlib::verify::<R, Blake2b>(
                &params.verifier_params(),
                &vk,
                instance,
                None,
                &proof,
            )
            .is_ok();
            assert!(!accepted, "a false statement must not be proven");
            println!("a vote whose sigma is rejected by the sampling: the proof is rejected");
        }
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.len() < 5 {
        eprintln!(
            "usage: measure <power|vote> <shape|keys|prove|reject> <window width> <range-check columns> [directory]"
        );
        std::process::exit(2);
    }
    let (statement, phase) = (arguments[1].as_str(), arguments[2].as_str());
    let layout = Layout {
        window_width: arguments[3].parse().unwrap(),
        range_check_columns: arguments[4].parse().unwrap(),
    };
    let directory = arguments.get(5).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(format!(
            "target/measure/{statement}-window-{}-columns-{}",
            layout.window_width, layout.range_check_columns
        ))
    });
    println!("statement: {statement}, {layout:?}");

    let vote = *b"choice, amount and salt: 32 byte";
    let sigma = (0u8..)
        .map(|seed| [seed; 32])
        .find(|sigma| derive_scalar(sigma, &vote).is_some())
        .unwrap();
    let element = round_element(ROUND);

    match statement {
        "power" => {
            let relation = TargetGroupPower::new(ROUND, layout);
            let bytes_of_power = |scalar: Fq| {
                let power: Fp12 = (element * scalar).into();
                target_group_bytes(&power.c0(), &power.c1())
            };
            let scalar = derive_scalar(&sigma, &vote).unwrap();
            match phase {
                "shape" => {
                    shape(&relation);
                }
                "keys" => keys(&relation, &directory),
                "prove" => prove(
                    &relation,
                    &bytes_of_power(scalar),
                    &bytes_of_power(scalar + Fq::ONE),
                    scalar,
                    &directory,
                ),
                _ => panic!("unknown phase {phase}"),
            }
        }
        "vote" => {
            let relation = SealedVoteOpens::new(ROUND, layout);
            match phase {
                "shape" => {
                    shape(&relation);
                }
                "keys" => keys(&relation, &directory),
                "prove" => {
                    let sealed = seal(&element, &sigma, &vote).unwrap();
                    let mut other = sealed.clone();
                    other.v[0] ^= 1;
                    println!(
                        "sealed vote: U {} V {} W {}",
                        hex::encode(group::GroupEncoding::to_bytes(&sealed.u)),
                        hex::encode(&sealed.v),
                        hex::encode(&sealed.w)
                    );
                    prove(&relation, &sealed, &other, VoteSecrets { sigma, vote }, &directory)
                }
                "reject" => {
                    // Everything the circuit computes from this sigma is
                    // consistent with the sealed vote below, except that the
                    // integer drand tests is not below the group order.
                    let sigma = (0u8..)
                        .map(|seed| [seed; 32])
                        .find(|sigma| derive_scalar(sigma, &vote).is_none())
                        .unwrap();
                    let candidate = BigUint::from_bytes_be(&first_round_candidate(&sigma, &vote));
                    let order = BigUint::from_bytes_be(&(-Fq::ONE).to_bytes_be()) + 1u8;
                    assert!(candidate >= order);
                    let mut reduced = [0u8; 32];
                    let bytes = (candidate - order).to_bytes_be();
                    reduced[32 - bytes.len()..].copy_from_slice(&bytes);
                    let scalar = Fq::from_bytes_be(&reduced).unwrap();
                    let sealed = seal_with_scalar(&element, &scalar, &sigma, &vote);
                    reject(&relation, &sealed, VoteSecrets { sigma, vote }, &directory)
                }
                _ => panic!("unknown phase {phase}"),
            }
        }
        _ => panic!("unknown statement {statement}"),
    }
}
