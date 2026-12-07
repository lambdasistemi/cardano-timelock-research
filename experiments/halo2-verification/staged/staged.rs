// Complete local transactions. Every dependency is resolved from the actual signed parent.
use pallas_crypto::hash::Hasher;
use pallas_primitives::{alonzo::NativeScript, Fragment};
use serde_json::{json, Value};
use std::{env, fs, path::Path};
use verifiable_encryption_onchain_evaluation::{
    cbor, data,
    evaluate::{evaluate, Outcome},
    fees,
    parameters::{self, Parameters},
    script::{applied, from_blueprint, hex, unhex},
    transaction::{self, Built, PolicyId, Script},
};
use verifiable_encryption_onchain_vectors::data::Data;
#[allow(dead_code)]
#[path = "staged_support/signed.rs"]
mod signed;
use signed::{least_lovelace, ledger_size, output, test_address, Plan, Signed, Utxo};

const DEADLINE: u64 = 37_120_000;
const COINS: u64 = 500_000_000;
const COLLATERAL: u64 = 20_000_000;
fn input(id: u8, amount: u64) -> Utxo {
    Utxo {
        transaction: [id; 32],
        index: 0,
        output: output(&test_address(), amount, &None, None),
    }
}
fn hash(bytes: &[u8]) -> Vec<u8> {
    Hasher::<256>::hash(bytes).to_vec()
}
fn name(words: &[Vec<u8>], seed: &[u8], state: &[u8]) -> Vec<u8> {
    let domain = hash(&[b"vote-opening/quicknet/1000/ballot-1".as_slice(), seed].concat());
    let scope = words
        .iter()
        .fold(domain, |h, w| hash(&[h, hash(w)].concat()));
    hash(&[scope, state.to_vec()].concat())
}
fn archive_address(owner: &[u8]) -> Vec<u8> {
    let condition = NativeScript::ScriptAll(vec![
        NativeScript::InvalidBefore(DEADLINE),
        NativeScript::ScriptPubkey(
            <[u8; 28]>::try_from(owner)
                .expect("28-byte verification key hash")
                .into(),
        ),
    ]);
    let bytes = condition.encode_fragment().expect("native script encoding");
    let script_hash = Hasher::<224>::hash_tagged(&bytes, 0);
    [vec![0x70], script_hash.to_vec()].concat()
}
struct Stage {
    label: String,
    script: Script,
    reference: Utxo,
    deposit: u64,
    publish_bytes: usize,
    publish_fee: u64,
}
fn deploy(p: &Parameters, id: u8, script: Script, label: String) -> Result<Stage, String> {
    let address = test_address();
    let (deposit, reference_output) = least_lovelace(&p.fees, |amount| {
        output(&address, amount, &None, Some(&script))
    })?;
    let funding = input(id, COINS);
    let publication = Plan {
        ttl: DEADLINE,
        fees: &p.fees,
        outputs: &|fee| {
            vec![
                reference_output.clone(),
                output(&address, COINS - deposit - fee, &None, None),
            ]
        },
        spent: &[funding],
        mint: None,
        collateral: None,
        reference_inputs: &[],
        redeemer: None,
        cost_model: &p.cost_model,
        scripts: &[],
        reference_script_bytes: 0,
    }
    .build()?;
    let publish_bytes = ledger_size(&publication.bytes);
    if publish_bytes > p.maximum_transaction_size {
        return Err(format!("{label}: publication {publish_bytes} bytes"));
    }
    Ok(Stage {
        label,
        script,
        reference: Utxo {
            transaction: publication.id,
            index: 0,
            output: reference_output,
        },
        deposit,
        publish_bytes,
        publish_fee: publication.fee,
    })
}
struct Receipt {
    output: Utxo,
    balance: u64,
    token: Option<(PolicyId, Vec<u8>)>,
}
struct Context<'a> {
    p: &'a Parameters,
    words: &'a [Vec<u8>],
    seed: &'a [u8],
    archive: &'a [u8],
}
struct Measured {
    signed: Signed,
    next: Receipt,
    deposit: u64,
}
impl Context<'_> {
    fn mint(
        &self,
        stage: &Stage,
        previous: &Receipt,
        old: &[u8],
        next: &[u8],
        ttl: u64,
        refuse: bool,
    ) -> Result<Option<Measured>, String> {
        let p = self.p;
        let address = test_address();
        let policy = stage.script.hash();
        let new_name = name(self.words, self.seed, next);
        let token = Some((policy, new_name.as_slice(), 1));
        let mut retired = Vec::new();
        let mut deposit = 0;
        if let Some((previous_policy, previous_name)) = &previous.token {
            let (amount, out) = least_lovelace(&p.fees, |lovelace| {
                output(
                    self.archive,
                    lovelace,
                    &Some((*previous_policy, previous_name.as_slice(), 1)),
                    None,
                )
            })?;
            deposit = amount;
            retired.push(out);
        }
        let outputs = |fee: u64| {
            let mut list = vec![output(
                &address,
                previous.balance - deposit - fee,
                &token,
                None,
            )];
            list.extend(retired.clone());
            list
        };
        let collateral = input(2, COLLATERAL);
        let redeemer = Data::List(vec![
            Data::List(self.words.iter().cloned().map(Data::Bytes).collect()),
            Data::Bytes(self.seed.to_vec()),
            Data::Bytes(old.to_vec()),
        ]);
        let mut units = (0, 0);
        for _ in 0..8 {
            let signed = Plan {
                ttl,
                fees: &p.fees,
                outputs: &outputs,
                spent: std::slice::from_ref(&previous.output),
                mint: Some((policy, &new_name, 1)),
                collateral: Some(&collateral),
                reference_inputs: std::slice::from_ref(&stage.reference),
                redeemer: Some((1, 0, &redeemer, units)),
                cost_model: &p.cost_model,
                scripts: &[],
                reference_script_bytes: stage.script.0.len(),
            }
            .build()?;
            if ledger_size(&signed.bytes) > p.maximum_transaction_size {
                return Err(format!("{} oversized mint", stage.label));
            }
            let built = Built {
                transaction: signed.bytes.clone(),
                resolved: [&previous.output, &collateral, &stage.reference]
                    .iter()
                    .map(|r| (r.reference(), r.output.clone()))
                    .collect(),
            };
            let outcome = evaluate(&built, p, &p.cost_model, 0)?;
            if !outcome.accepted() {
                if refuse
                    && matches!(&outcome, Outcome::Refused {message, ..} if message == "the validator crashed / exited prematurely")
                {
                    return Ok(None);
                }
                return Err(format!("{} refused: {outcome:?}", stage.label));
            }
            if refuse {
                return Err(format!("{} accepted invalid transition", stage.label));
            }
            let measured = (outcome.memory(), outcome.steps());
            if measured == units {
                if signed.fee * p.collateral_percent > 100 * COLLATERAL {
                    return Err("collateral too small".into());
                }
                let balance = previous.balance - deposit - signed.fee;
                let out = outputs(signed.fee).remove(0);
                if balance < fees::minimum_deposit(&p.fees, &out) {
                    return Err("insufficient output deposit".into());
                }
                let next = Receipt {
                    output: Utxo {
                        transaction: signed.id,
                        index: 0,
                        output: out,
                    },
                    balance,
                    token: Some((policy, new_name)),
                };
                return Ok(Some(Measured {
                    signed,
                    next,
                    deposit,
                }));
            }
            units = measured;
        }
        Err("execution units did not settle".into())
    }
}
fn run(dir: &Path, snapshot: &Path, fixture: &Path) -> Result<(), String> {
    let read = |p: &Path| fs::read_to_string(p).map_err(|e| e.to_string());
    let bp = read(&dir.join("plutus.json"))?;
    let checks: Value =
        serde_json::from_str(&read(&dir.join("check.json"))?).map_err(|e| e.to_string())?;
    let test = &checks["modules"][0]["tests"][0];
    if test["status"] != "pass" {
        return Err(format!("witness calculation failed: {}", test["status"]));
    }
    let traces = test["traces"].as_array().ok_or("missing states")?;
    let protocol: Value = serde_json::from_str(&read(snapshot)?).map_err(|e| e.to_string())?;
    let p = parameters::read(&json!({"parameters":protocol,"epoch":protocol["epoch_no"],"network":"preprod",
        "slot_configuration":{"zero_time_milliseconds":1655769600000u64,"zero_slot":86400,"slot_length_milliseconds":1000}}).to_string())?;
    let mut stages = Vec::new();
    let mut states = vec![Vec::new()];
    let mut previous_hash = [0; 28];
    for (i, line) in read(&dir.join("stages.txt"))?.lines().enumerate() {
        let (module, label) = line.split_once(' ').ok_or("missing label")?;
        let (script, _) = from_blueprint(&bp, &format!("mint_{module}.attest.mint"))?;
        let script = applied(&script, vec![Data::Bytes(previous_hash.to_vec())])?;
        previous_hash = script.hash();
        stages.push(deploy(
            &p,
            (10 + i).try_into().unwrap(),
            script,
            label.into(),
        )?);
        let trace = traces
            .get(i)
            .and_then(|v| v.as_str())
            .ok_or("missing trace")?;
        let state = trace
            .strip_prefix(&format!("{module}: h'"))
            .and_then(|v| v.strip_suffix('\''))
            .ok_or_else(|| format!("unknown trace {}", &trace[..trace.len().min(30)]))?;
        states.push(unhex(state)?);
    }
    let original = read(fixture)?
        .lines()
        .map(unhex)
        .collect::<Result<Vec<_>, _>>()?;
    let address = test_address();
    let seed = [vec![1; 32], address[1..].to_vec()].concat();
    let archive = archive_address(&address[1..]);
    let initial = || Receipt {
        output: input(1, COINS),
        balance: COINS,
        token: None,
    };
    for wrong_pairing in [false, true] {
        let mut words = original.clone();
        if wrong_pairing {
            let proof = &mut words[0];
            let j = proof.len() - 48;
            let replacement = proof[..48].to_vec();
            assert_ne!(replacement, proof[j..]);
            proof[j..].copy_from_slice(&replacement);
        }
        let context = Context {
            p: &p,
            words: &words,
            seed: &seed,
            archive: &archive,
        };
        let mut previous = initial();
        for (i, stage) in stages.iter().enumerate() {
            if !wrong_pairing && i == 1 {
                let mut changed = states[i].clone();
                changed[0] ^= 1;
                context.mint(stage, &previous, &changed, &states[i + 1], DEADLINE, true)?;
                context.mint(
                    &stages[i + 1],
                    &previous,
                    &states[i + 1],
                    &states[i + 2],
                    DEADLINE,
                    true,
                )?;
                let mut false_result = states[i + 1].clone();
                false_result[0] ^= 1;
                context.mint(stage, &previous, &states[i], &false_result, DEADLINE, true)?;
                let mut other = words.clone();
                other[2][31] ^= 1;
                Context {
                    words: &other,
                    ..context
                }
                .mint(
                    stage,
                    &previous,
                    &states[i],
                    &states[i + 1],
                    DEADLINE,
                    true,
                )?;
                println!(
                    "{}",
                    json!({"refused":["changed intermediate","skipped stage","false successor name","other public inputs"]})
                );
            }
            if !wrong_pairing && i + 1 == stages.len() {
                context.mint(
                    stage,
                    &previous,
                    &states[i],
                    &states[i + 1],
                    DEADLINE + 1,
                    true,
                )?;
                println!("{}", json!({"refused":"late ballot acceptance"}));
            }
            let reject = wrong_pairing && stage.label.contains("Final pairing");
            let measured = context.mint(
                stage,
                &previous,
                &states[i],
                &states[i + 1],
                DEADLINE,
                reject,
            )?;
            if reject {
                println!(
                    "{}",
                    json!({"refused":"different valid point in final proof opening","prior_stages_accepted":i})
                );
                break;
            }
            let m = measured.unwrap();
            if !wrong_pairing {
                println!(
                    "{}",
                    json!({"stage":i,"label":stage.label,"steps":m.signed.units.1,"memory":m.signed.units.0,
                    "bytes":ledger_size(&m.signed.bytes),"fee":m.signed.fee,"archive_deposit":m.deposit,
                    "script_bytes":stage.script.0.len(),"publish_bytes":stage.publish_bytes,"publish_fee":stage.publish_fee,
                    "reference_deposit":stage.deposit,"id":hex(&m.signed.id)})
                );
            }
            previous = m.next;
        }
    }
    Ok(())
}
fn main() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [dir, snapshot, fixture] = args.as_slice() else {
        return Err("usage: staged RUN SNAPSHOT FIXTURE".into());
    };
    run(Path::new(dir), Path::new(snapshot), Path::new(fixture))
}
