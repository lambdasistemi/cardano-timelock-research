//! Generate a proof of the selected statement with the transcript Cardano verifies.
use std::{env, fs, fs::File, io::BufReader, path::Path};

use group::{Curve, Group, GroupEncoding};
use halo2_voter_proof::{
    statement::{Layout, SealedVoteOpens, TargetGroupPower, VoteSecrets},
    time_lock::{derive_scalar, round_element, seal},
    tower::target_group_bytes,
};
use midnight_curves::{bls12_381::Fp12, Bls12, G1Projective};
use midnight_proofs::{poly::kzg::params::ParamsKZG, utils::SerdeFormat};
use midnight_zk_stdlib::{MidnightPK, MidnightVK, Relation};
use plutus_halo2_verifier_gen::plutus_gen::{
    cost_evaluation, generate_aiken_verifier, CardanoFriendlyBlake2b, CircuitConfig, SupportedChips,
};
use rand::SeedableRng;
use rand_chacha::ChaCha20Rng;

fn emit<R: Relation>(
    relation: &R,
    instance: &R::Instance,
    witness: R::Witness,
    keys: &Path,
    chips: &[SupportedChips],
) -> anyhow::Result<()>
where
    R::Error: std::fmt::Debug,
{
    let read = |name| File::open(keys.join(name)).map(BufReader::new);
    let params =
        ParamsKZG::<Bls12>::read_custom(&mut read("parameters")?, SerdeFormat::RawBytesUnchecked)?;
    let vk = MidnightVK::read(
        &mut read("verification-key-compressed")?,
        SerdeFormat::Processed,
    )?;
    let pk = MidnightPK::<R>::read(&mut read("proving-key")?, SerdeFormat::RawBytesUnchecked)?;
    let public =
        R::format_instance(instance).map_err(|e| anyhow::anyhow!("public inputs: {e:?}"))?;
    let commitment = G1Projective::identity();
    cost_evaluation(
        &params,
        vk.vk(),
        None,
        &public,
        Some(commitment),
        chips,
        CircuitConfig {
            nr_pow2range_cols: Some(relation.used_chips().nr_pow2range_cols.into()),
            ..Default::default()
        },
    )?;
    let proof = midnight_zk_stdlib::prove::<R, CardanoFriendlyBlake2b>(
        &params,
        &pk,
        relation,
        instance,
        witness,
        ChaCha20Rng::seed_from_u64(1),
    )
    .map_err(|e| anyhow::anyhow!("create proof: {e:?}"))?;
    drop(pk);
    midnight_zk_stdlib::verify::<R, CardanoFriendlyBlake2b>(
        &params.verifier_params(),
        &vk,
        instance,
        None,
        &proof,
    )
    .map_err(|e| anyhow::anyhow!("verify proof: {e:?}"))?;
    let mut words = vec![
        hex::encode(&proof),
        hex::encode(commitment.to_affine().to_bytes()),
    ];
    words.extend(public.iter().map(|x| hex::encode(x.to_bytes_be())));
    fs::write("redeemer.hex", words.join("\n"))?;
    let mut invalid = proof.clone();
    invalid[proof.len() - 48..]
        .copy_from_slice(G1Projective::generator().to_affine().to_bytes().as_ref());
    generate_aiken_verifier(
        &params,
        vk.vk(),
        None,
        &public,
        Some(commitment),
        Some((proof, invalid)),
    )
}

fn main() -> anyhow::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [statement, width, columns, directory, message @ ..] = args.as_slice() else {
        anyhow::bail!("usage: cardano power|vote WINDOW_BITS RANGE_COLUMNS KEY_DIRECTORY [32_BYTE_MESSAGE_HEX]");
    };
    let vote = match message {
        [] => *b"choice, amount and salt: 32 byte",
        [word] => hex::decode(word)?
            .try_into()
            .map_err(|_| anyhow::anyhow!("expected a 32-byte message"))?,
        _ => anyhow::bail!("expected at most one message"),
    };
    let layout = Layout {
        window_width: width.parse()?,
        range_check_columns: columns.parse()?,
    };
    let keys = Path::new(directory);
    let sigma = (0..=u8::MAX)
        .map(|seed| [seed; 32])
        .find(|sigma| derive_scalar(sigma, &vote).is_some())
        .unwrap();
    let base = round_element(1000);
    match statement.as_str() {
        "vote" => {
            let sealed = seal(&base, &sigma, &vote).unwrap();
            emit(
                &SealedVoteOpens::new(1000, layout),
                &sealed,
                VoteSecrets { sigma, vote },
                keys,
                &[SupportedChips::WeierstrassBls12381, SupportedChips::Sha256],
            )
        }
        "power" => {
            let scalar = derive_scalar(&sigma, &vote).unwrap();
            let powered: Fp12 = (base * scalar).into();
            let bytes = target_group_bytes(&powered.c0(), &powered.c1());
            emit(
                &TargetGroupPower::new(1000, layout),
                &bytes,
                scalar,
                keys,
                &[SupportedChips::WeierstrassBls12381],
            )
        }
        _ => anyhow::bail!("expected power or vote"),
    }
}
