# Can several Cardano transactions verify one vote-opening proof?

**Yes in local ledger evaluation.** Two independently generated proofs for the same
sealed vote each passed through nine signed verification transactions. A tenth signed
transaction consumed the final attestation and recorded acceptance in a small ballot
fixture. The fees for those ten transactions were **10.626773 and 10.641246 ADA**.
Both chains used the same ten reference scripts. The experiment establishes a
working split for this circuit. The minimum number of transactions remains open.

| Largest use in any one transaction across both proofs | Measured | Mainnet limit | Preprod limit |
|---|---:|---:|---:|
| Verification or acceptance, execution steps | 8,357,191,012 | 10,000,000,000 | 10,000,000,000 |
| Verification or acceptance, memory units | 5,163,767 | 16,500,000 | 17,500,000 |
| Verification or acceptance, signed ledger bytes | 9,974 | 16,384 | 16,384 |
| Publication of any reference script, signed ledger bytes | 12,928 | 16,384 | 16,384 |

The evaluator ran with the preprod epoch 330 transaction budget. Mainnet epoch 672
had the same Plutus V3 cost vector, fee prices and transaction-size limit. The
table compares the measured memory separately to each network's limit. The original
one-transaction verifier took about 23 billion steps and occupied 79,927 signed
transaction bytes. [One-transaction measurement and protocol snapshots](halo2-on-chain-verification-cost.md)

## What each mint checks

A voter starts with a key-controlled seed output and a 7,376-byte proof. The first
mint spends that output. Each subsequent mint spends the **actual output of the
preceding signed transaction**. Its policy fixes the preceding policy ID and computes
the expected token name from the ballot, round, seed, recovery key, proof, public inputs
and intermediate state. It executes its own slice of the verifier and checks the name
and quantity of the successor token against the result. The public inputs and the proof
travel in the redeemer each time. The private vote and randomness stay with the prover.

```mermaid
flowchart LR
  seed["Voter's seed output"] --> gates["Mints 1–5 · transcript and circuit equations"]
  gates --> openings["Mints 6–8 · remaining equations and opening sums"]
  openings --> pairing["Mint 9 · last opening sum and final pairing"]
  pairing --> ballot["Mint 10 · ballot fixture consumes the completed attestation"]
```

The previous token goes into an output that requires the seed owner's signature
and a slot at or after the ballot deadline to spend. Every mint requires an upper
validity bound at or before that same boundary. This retires the receipt during
voting and lets its owner recover the deposit after close. The run builds the archive
address using the ledger library's native-script encoder. It measures the deposits
and leaves their later withdrawal unmeasured.

The early stages use the pinned verifier's 88 field equations and its transcript
read order. The opening stages split its five sets of 69, 10, 8, 11 and 5 terms.
They carry compressed G1 sums and scalar evaluation sums between transactions.
The ninth mint interpolates the evaluations and runs the final pairing equation.
The policies depend on the verification key and the ballot configuration. The same
policies accepted both proofs. The reference-script publication costs can be shared
across voters in that ballot.

## Cost to the voter

Each row gives the larger step and memory figure from the two proofs. The signed
transaction size was identical for both. Fees are in lovelace. Subtract the last row
to price verification alone, **10.052563 and 10.067036 ADA**. The underlying records
also give each transaction ID, script size, publication fee and deposit.
[Proof 1 records](../../experiments/halo2-verification/staged/results/eight.jsonl) ·
[Proof 2 records](../../experiments/halo2-verification/staged/results/all.jsonl)

| Mint | Work | Steps | Memory | Bytes | Proof 1 fee | Proof 2 fee |
|---:|---|---:|---:|---:|---:|---:|
| 1 | Transcript and equations 1–28 | 1,592,639,552 | 4,207,931 | 8,608 | 1,081,840 | 1,081,838 |
| 2 | Equations 29–31 | 563,139,132 | 1,488,805 | 9,146 | 860,637 | 860,634 |
| 3 | Equations 32–34 | 607,094,082 | 1,572,097 | 9,178 | 878,780 | 878,779 |
| 4 | Equations 35–37 | 566,136,827 | 1,497,283 | 9,212 | 864,666 | 864,664 |
| 5 | Equations 38–53 | 1,802,105,890 | 5,163,767 | 9,244 | 1,162,957 | 1,172,594 |
| 6 | Equations 54–88 and first 32 opening terms | 7,145,647,025 | 2,984,348 | 9,314 | 1,365,094 | 1,372,341 |
| 7 | Remaining 37 terms of the first set | 8,357,191,012 | 1,974,706 | 9,430 | 1,371,006 | 1,369,167 |
| 8 | Opening sets 2–4 | 6,168,021,107 | 1,458,198 | 9,595 | 1,175,759 | 1,175,759 |
| 9 | Last set and pairing | 4,722,071,200 | 4,851,296 | 9,974 | 1,291,824 | 1,291,260 |
| 10 | Ballot acceptance fixture | 78,802,041 | 202,023 | 8,715 | 574,210 | 574,210 |

Each voter also places **10.356930 ADA** in the nine retired receipt outputs until
the deadline. The final output carries the vote marker and the voter's change.
Publishing all ten reference scripts once costs **5.419254 ADA** in fees and
holds **376.655210 ADA** in reference outputs while they are available. Each mint fee
above already includes the charge for using its reference script. Abandoning a chain
before the last transaction spends fees without recording a vote.

## What was rejected

Both runs submitted the following cases to the same local transaction evaluator.
The driver requires a script rejection for each case. An exhausted budget or a
malformed transaction fails the experiment.

- Supplying a changed intermediate result while spending the genuine preceding receipt.
- Requesting a successor token named for a false result while supplying the genuine input state.
- Skipping a stage, or carrying a receipt into a transaction with different public inputs.
- Recording the vote with an upper validity bound one slot beyond the deadline.
- Replacing the proof's final opening point with a different, valid compressed point
  from that proof. Eight transactions accepted the altered proof prefix and minted
  real receipts for it. The ninth rejected at the final pairing, leaving no completed
  attestation for the ballot to consume.

A small Lean model proves that a completed receipt has the result of running the
same partial stage functions in order on one statement. It assumes predecessor-policy
provenance and binding of receipt names to their statement and state. Lean 4.24.0
reported no axiom dependencies. The theorem covers composition under these assumptions.
Equivalence of the generated arithmetic to Halo2 for every possible proof remains
unproved. [Lean model](../../experiments/halo2-verification/staged/Receipts.lean)

## Reproduction

The staged experiment is at commit `0fe1ac947f8f10de459cba8b1deac7907ef54299`.
It uses verifier generator `b95783e64082185f8cbffcf070df2358bab4275b`, Aiken
1.1.21, stdlib 3.0.0, Rust 1.92.0 and the evaluation crate and Nix shell at
`5669e42b1baf9a110aa84f3e54bff580bf997c79`. The two retained proof fixtures
come from the measured round-1000 circuit and seeded test setup. The splitter checks
the digest of the generated verifier body and verification-key source before use.

From the repository root, enter the pinned dev shell. Select CPU masks available
on the local machine. The run directories must be new.

```bash
nix develop github:lambdasistemi/cardano-verifiable-encryption/5669e42b1baf9a110aa84f3e54bff580bf997c79
exp=experiments/halo2-verification
s=$exp/staged
w=target/verification
export CARGO_HOME="$PWD/target/cargo-home"
bash "$exp/prepare.sh"
python3 "$s/prepare.py" "$w/evaluation"
cargo build --manifest-path "$w/evaluation/Cargo.toml" --locked --release --jobs 8 \
  -p verifiable-encryption-onchain-evaluation --example staged
taskset -c 3-7,9-11 python3 "$s/run.py" "$w/staged-eight" eight
taskset -c 3-7,9-31,35-39,41-63 python3 "$s/run.py" "$w/staged-all" all
for proof in eight all; do
  cmp "$w/staged-$proof/transactions.out" "$s/results/$proof.jsonl"
done

# With Lean 4.24.0 on PATH
lean "$s/Receipts.lean"
```

The host was an AMD EPYC 7502P with 32 physical cores, 64 hardware threads and
251 GiB RAM. One run used eight distinct physical cores and the other used all 56
allocated logical CPUs. An export of the experiment commit reproduced both records
byte for byte using the prepared dependencies. These elapsed-time and peak-memory figures cover proof
loading, witness calculation, compilation and the signed-transaction controls.

| Command stage | Eight CPUs, seconds / peak KiB | 56 CPUs, seconds / peak KiB |
|---|---:|---:|
| Emit original verifier | 10.692 / 81,584 | 3.333 / 81,588 |
| Split the verifier | 0.125 / 21,512 | 0.127 / 21,504 |
| Compute hand-off witnesses | 9.080 / 263,468 | 8.861 / 309,204 |
| Compile minting policies | 4.061 / 202,084 | 3.417 / 240,500 |
| Build and evaluate transactions and controls | 0.684 / 15,184 | 0.687 / 14,636 |

## Decision for the ballot maintainer

Staged verification reopens the on-chain route for this prototype. The design decision
is whether nine dependent proof transactions and a ballot acceptance transaction,
about 10.64 ADA in fees per completed vote, and temporarily locked deposits are
acceptable. Every stage must finish before the deadline. The experiment used synthetic
funding and a historical round and deadline. It ran local phase-two evaluation and
checked sizes, fees, deposits and collateral. It did not submit to a node or measure
confirmation time. The fixture accepts the measured ciphertext relation. Voter
eligibility, choice and amount rules, tallying, and production setup remain with the
ballot design.

A follow-up reduced a completed vote to seven transactions by caching proof data
and sharing verifier arithmetic. A second signing wallet used the same published
scripts for a different ciphertext. [Costs, deposits and reproduction](halo2-sharing-and-caching.md)
