//! Rebuild an Aiken verifier from the circuit's serialized verification key and a genuine proof.
use std::{env, fs, io::BufReader, path::Path};

use anyhow::{Context, Result, anyhow, ensure};
use group::{Curve, Group, GroupEncoding};
use midnight_curves::{Bls12, Fq, G1Projective};
use midnight_proofs::{
    plonk::prepare,
    poly::{
        commitment::Guard,
        kzg::{KZGCommitmentScheme, params::ParamsKZG},
    },
    transcript::{CircuitTranscript, Transcript},
    utils::SerdeFormat,
};
use midnight_zk_stdlib::MidnightVK;
use plutus_halo2_verifier_gen::plutus_gen::{
    CardanoFriendlyBlake2b, CircuitConfig, SupportedChips, cost_evaluation, generate_aiken_verifier,
};
use rand::SeedableRng;
use rand_chacha::ChaCha20Rng;

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [statement, key_file, redeemer_file] = args.as_slice() else {
        anyhow::bail!("usage: emit_retained power|vote VERIFICATION_KEY REDEEMER_HEX");
    };
    let mut chips = vec![SupportedChips::WeierstrassBls12381];
    match statement.as_str() {
        "power" => {}
        "vote" => chips.push(SupportedChips::Sha256),
        _ => anyhow::bail!("expected power or vote"),
    }
    let vk = MidnightVK::read(
        &mut BufReader::new(fs::File::open(key_file)?),
        SerdeFormat::Processed,
    )?;
    // Reproduce the proving experiment's public, measurement-only KZG parameters.
    let params = ParamsKZG::<Bls12>::unsafe_setup(vk.k().into(), ChaCha20Rng::seed_from_u64(0));
    let words = fs::read_to_string(redeemer_file)?;
    let mut fields = words.lines();
    let proof = hex::decode(fields.next().context("missing proof")?)?;
    let identity = G1Projective::identity();
    ensure!(
        fields.next() == Some(&hex::encode(identity.to_affine().to_bytes())),
        "expected the empty committed instance"
    );
    let public = fields
        .map(|word| -> Result<_> {
            let bytes = hex::decode(word)?
                .try_into()
                .map_err(|_| anyhow!("expected a 32-byte scalar"))?;
            Option::from(Fq::from_bytes_be(&bytes)).context("invalid public scalar")
        })
        .collect::<Result<Vec<_>>>()?;
    let mut transcript = CircuitTranscript::<CardanoFriendlyBlake2b>::init_from_bytes(&proof);
    let guard = prepare::<_, KZGCommitmentScheme<Bls12>, _>(
        vk.vk(),
        &[&[identity]],
        &[&[&public]],
        &mut transcript,
    )?;
    guard
        .verify(&params.verifier_params())
        .map_err(|e| anyhow!("verification failed: {e:?}"))?;

    cost_evaluation(
        &params,
        vk.vk(),
        None,
        &public,
        Some(identity),
        &chips,
        CircuitConfig {
            nr_pow2range_cols: Some(4),
            ..Default::default()
        },
    )?;
    let mut invalid = proof.clone();
    let start = proof
        .len()
        .checked_sub(48)
        .context("missing opening point")?;
    invalid[start..].copy_from_slice(G1Projective::generator().to_affine().to_bytes().as_ref());
    generate_aiken_verifier(
        &params,
        vk.vk(),
        None,
        &public,
        Some(identity),
        Some((proof, invalid)),
    )?;
    fs::copy(redeemer_file, Path::new("redeemer.hex"))?;
    Ok(())
}
