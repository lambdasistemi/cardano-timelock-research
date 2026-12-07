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

// Publish under the operator test key. A second wallet can then use those exact outputs.
static VOTER_KEY_LABEL: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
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
fn proof_datum(words: &[Vec<u8>]) -> Data {
    Data::List(words.iter().cloned().map(Data::Bytes).collect())
}
#[derive(Clone)]
struct ProofCache {
    utxo: Utxo,
    deposit: u64,
}
fn cache_output(p: &Parameters, words: &[Vec<u8>]) -> Result<(u64, Vec<u8>), String> {
    let encoded = data::encode(&proof_datum(words));
    least_lovelace(&p.fees, |amount| {
        let mut output = cbor::Writer::new();
        output
            .map(3)
            .unsigned(0)
            .bytes(&test_address())
            .unsigned(1)
            .unsigned(amount)
            .unsigned(2)
            .array(2)
            .unsigned(1)
            .tag(24)
            .bytes(&encoded);
        output.into_bytes()
    })
}
/// A different, well-formed proof-data output that can coexist with the genuine vote chain.
fn other_cache(p: &Parameters, words: &[Vec<u8>]) -> Result<ProofCache, String> {
    let (deposit, out) = cache_output(p, words)?;
    let publication = Plan {
        ttl: DEADLINE,
        fees: &p.fees,
        outputs: &|fee| {
            vec![
                out.clone(),
                output(&test_address(), COINS - deposit - fee, &None, None),
            ]
        },
        spent: &[input(120, COINS)],
        mint: None,
        collateral: None,
        reference_inputs: &[],
        redeemer: None,
        cost_model: &p.cost_model,
        scripts: &[],
        reference_script_bytes: 0,
    }
    .build()?;
    Ok(ProofCache {
        utxo: Utxo {
            transaction: publication.id,
            index: 0,
            output: out,
        },
        deposit,
    })
}
#[derive(Clone)]
struct Receipt {
    cache: Option<ProofCache>,
    output: Utxo,
    balance: u64,
    token: Option<(PolicyId, Vec<u8>)>,
}
struct Context<'a> {
    collateral: &'a Utxo,
    either_source: bool,
    cache_proof: bool,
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
        let first = previous.token.is_none();
        let last = stage.label.contains("Record vote");
        let publish_cache = if self.cache_proof && first {
            Some(cache_output(p, self.words)?)
        } else {
            None
        };
        let locked = publish_cache.as_ref().map_or(0, |(amount, _)| *amount);
        let mut spent = vec![previous.output.clone()];
        let mut references = vec![stage.reference.clone()];
        let mut released = 0;
        if let Some(cache) = &previous.cache {
            if last {
                spent.push(cache.utxo.clone());
                released = cache.deposit;
            } else {
                references.push(cache.utxo.clone());
            }
        }
        spent.sort_by_key(|u| (u.transaction, u.index));
        references.sort_by_key(|u| (u.transaction, u.index));
        let available = previous.balance + released - locked - deposit;
        let outputs = |fee: u64| {
            let mut list = vec![output(&address, available - fee, &token, None)];
            if let Some((_, out)) = &publish_cache {
                list.push(out.clone());
            }
            list.extend(retired.clone());
            list
        };
        let collateral = self.collateral;
        let mut fields = Vec::new();
        if self.either_source {
            let source = if self.cache_proof {
                let index = if first {
                    1
                } else {
                    let candidates = if last { &spent } else { &references };
                    previous
                        .cache
                        .as_ref()
                        .and_then(|cache| {
                            candidates.iter().position(|u| {
                                (u.transaction, u.index)
                                    == (cache.utxo.transaction, cache.utxo.index)
                            })
                        })
                        .unwrap_or(0)
                };
                Data::Constructor(1, vec![Data::Integer(index as i64)])
            } else {
                Data::Constructor(0, vec![proof_datum(self.words)])
            };
            fields.push(source);
        } else if !self.cache_proof {
            fields.push(proof_datum(self.words));
        }
        fields.extend([Data::Bytes(self.seed.to_vec()), Data::Bytes(old.to_vec())]);
        let redeemer = Data::List(fields);
        let mut units = (0, 0);
        for _ in 0..8 {
            let signed = Plan {
                ttl,
                fees: &p.fees,
                outputs: &outputs,
                spent: &spent,
                mint: Some((policy, &new_name, 1)),
                collateral: Some(collateral),
                reference_inputs: &references,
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
                resolved: spent
                    .iter()
                    .chain([collateral])
                    .chain(references.iter())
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
                let balance = available - signed.fee;
                let out = outputs(signed.fee).remove(0);
                if balance < fees::minimum_deposit(&p.fees, &out) {
                    return Err("insufficient output deposit".into());
                }
                let cache = if let Some((deposit, out)) = &publish_cache {
                    Some(ProofCache {
                        utxo: Utxo {
                            transaction: signed.id,
                            index: 1,
                            output: out.clone(),
                        },
                        deposit: *deposit,
                    })
                } else if last {
                    None
                } else {
                    previous.cache.clone()
                };
                let next = Receipt {
                    cache,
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
fn run(
    dir: &Path,
    snapshot: &Path,
    fixture: &Path,
    second_voter: bool,
    record_publications: bool,
    either_source: bool,
    cache_proof: bool,
) -> Result<(), String> {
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
    if second_voter {
        VOTER_KEY_LABEL
            .set("second vote-opening measurement signing key: public fixture")
            .map_err(|_| "test wallet already selected")?;
    }
    let seed_id = if second_voter { 4 } else { 1 };
    let collateral = input(if second_voter { 5 } else { 2 }, COLLATERAL);
    let address = test_address();
    let seed = [vec![seed_id; 32], address[1..].to_vec()].concat();
    let archive = archive_address(&address[1..]);
    let initial = || Receipt {
        cache: None,
        output: input(seed_id, COINS),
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
            collateral: &collateral,
            either_source,
            cache_proof,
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
                let mut substituted = previous.clone();
                if cache_proof {
                    substituted.cache = Some(other_cache(&p, &other)?);
                    let mut missing = previous.clone();
                    missing.cache = None;
                    context.mint(stage, &missing, &states[i], &states[i + 1], DEADLINE, true)?;
                    let mut duplicate = previous.clone();
                    duplicate.cache = Some(other_cache(&p, &words)?);
                    context.mint(
                        stage,
                        &duplicate,
                        &states[i],
                        &states[i + 1],
                        DEADLINE,
                        false,
                    )?;
                    let mut other_proof = words.clone();
                    other_proof[0][47] ^= 1;
                    duplicate.cache = Some(other_cache(&p, &other_proof)?);
                    Context {
                        words: &other_proof,
                        ..context
                    }
                    .mint(
                        stage,
                        &duplicate,
                        &states[i],
                        &states[i + 1],
                        DEADLINE,
                        true,
                    )?;
                    println!(
                        "{}",
                        json!({"accepted":"identical words at another reference","refused":["missing proof reference","changed proof bytes at another reference"]})
                    );
                }
                Context {
                    words: &other,
                    ..context
                }
                .mint(
                    stage,
                    &substituted,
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
                let mut record = json!({"stage":i,"label":stage.label,"steps":m.signed.units.1,"memory":m.signed.units.0,
                    "bytes":ledger_size(&m.signed.bytes),"fee":m.signed.fee,"archive_deposit":m.deposit,
                    "script_bytes":stage.script.0.len(),"publish_bytes":stage.publish_bytes,"publish_fee":stage.publish_fee,
                    "reference_deposit":stage.deposit,"id":hex(&m.signed.id)});
                if record_publications {
                    record["reference_tx_id"] = json!(hex(&stage.reference.transaction));
                    record["payment_key_hash"] = json!(hex(&address[1..]));
                    record["seed_id"] = json!(hex(&seed[..32]));
                }
                if either_source {
                    record["policy_id"] = json!(hex(&stage.script.hash()));
                }
                if cache_proof {
                    record["cache_locked"] = json!(m
                        .next
                        .cache
                        .as_ref()
                        .filter(|_| i == 0)
                        .map_or(0, |c| c.deposit));
                    record["cache_released"] = json!(previous
                        .cache
                        .as_ref()
                        .filter(|_| i + 1 == stages.len())
                        .map_or(0, |c| c.deposit));
                }
                println!("{record}");
            }
            previous = m.next;
        }
    }
    Ok(())
}
fn main() -> Result<(), String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [dir, snapshot, fixture, options @ ..] = args.as_slice() else {
        return Err("usage: staged RUN SNAPSHOT FIXTURE [--cache-proof] [--either-source]".into());
    };
    if options.iter().any(|o| {
        o != "--cache-proof"
            && o != "--either-source"
            && o != "--second-voter"
            && o != "--publication-ids"
    }) {
        return Err("unrecognized proof source option".into());
    }
    run(
        Path::new(dir),
        Path::new(snapshot),
        Path::new(fixture),
        options.iter().any(|o| o == "--second-voter"),
        options.iter().any(|o| o == "--publication-ids"),
        options.iter().any(|o| o == "--either-source"),
        options.iter().any(|o| o == "--cache-proof"),
    )
}
