// Run as an example of the pinned verifiable-encryption-onchain-evaluation crate.
use pallas_crypto::hash::Hasher;
use serde_json::{json, Value};
use std::{env, fs, path::Path};
use verifiable_encryption_onchain_evaluation::{
    evaluate::evaluate_within,
    parameters,
    script::{from_blueprint, unhex},
    signed::{ledger_size, output, test_address, Plan, Utxo},
    transaction::Built,
};
use verifiable_encryption_onchain_vectors::data::Data;

fn measure(directory: &Path, snapshot: &Path, witness: &Path) -> Result<(), String> {
    let read = |file: &Path| fs::read_to_string(file).map_err(|e| e.to_string());
    let protocol: Value = serde_json::from_str(&read(snapshot)?).map_err(|e| e.to_string())?;
    // The local transaction uses preprod addresses and has no validity bounds.
    let parameters = parameters::read(
        &json!({
            "parameters": protocol, "epoch": protocol["epoch_no"], "network": "preprod",
            "slot_configuration": {"zero_time_milliseconds": 1655769600000u64,
                                   "zero_slot": 86400, "slot_length_milliseconds": 1000}
        })
        .to_string(),
    )?;
    let blueprint = read(&directory.join("aiken-verifier/aiken_halo2/plutus.json"))?;
    let (script, hash) = from_blueprint(&blueprint, "verifier.halo2.mint")?;
    let words = read(witness)?
        .lines()
        .map(unhex)
        .collect::<Result<Vec<_>, _>>()?;
    let name = Hasher::<256>::hash(&words.concat());
    let proof_size = words.first().ok_or("missing proof")?.len();
    let redeemer = Data::List(words.into_iter().map(Data::Bytes).collect());
    let policy = script.hash();
    let scripts = [script];
    let address = test_address();
    let input = |id, lovelace| Utxo {
        transaction: [id; 32],
        index: 0,
        output: output(&address, lovelace, &None, None),
    };
    let funding = input(1, 100_000_000);
    let collateral = input(2, 20_000_000);
    let outputs = |fee| {
        vec![output(
            &address,
            100_000_000 - fee,
            &Some((policy, name.as_ref(), 1)),
            None,
        )]
    };

    let mut units = (0, 0);
    for _ in 0..8 {
        let signed = Plan {
            fees: &parameters.fees,
            outputs: &outputs,
            spent: std::slice::from_ref(&funding),
            mint: Some((policy, name.as_ref(), 1)),
            collateral: Some(&collateral),
            reference_inputs: &[],
            redeemer: Some((1, 0, &redeemer, units)),
            cost_model: &parameters.cost_model,
            scripts: &scripts,
            reference_script_bytes: 0,
        }
        .build()?;
        let size = ledger_size(&signed.bytes);
        let built = Built {
            transaction: signed.bytes,
            resolved: [&funding, &collateral]
                .iter()
                .map(|u| (u.reference(), u.output.clone()))
                .collect(),
        };
        // Finish evaluation even when the proof exceeds the chain's transaction limit.
        let outcome = evaluate_within(
            &built,
            &parameters,
            &parameters.cost_model,
            0,
            (1 << 60, 1 << 60),
            true,
        )?;
        if !outcome.accepted() {
            return Err(format!("valid mint failed: {outcome:?}"));
        }
        let measured = (outcome.memory(), outcome.steps());
        if measured == units {
            println!(
                "{}",
                json!({
                    "script_hash": hash, "script_bytes": scripts[0].0.len(),
                    "proof_bytes": proof_size, "signed_ledger_bytes": size,
                    "memory": measured.0, "steps": measured.1, "fee_lovelace": signed.fee
                })
            );
            return Ok(());
        }
        units = measured;
    }
    Err("execution units did not settle".into())
}

fn main() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [directory, snapshot, witness] = args.as_slice() else {
        return Err("usage: measure_mint RUN_DIRECTORY PREPROD_SNAPSHOT REDEEMER_HEX".into());
    };
    measure(Path::new(directory), Path::new(snapshot), Path::new(witness))
}
