# Can one Cardano transaction verify a Halo2 proof that a sealed vote opens?

**The measured verifier already exceeds all three transaction limits at `k = 16`.**
It checks a BLS12-381 foreign-field example. One valid proof took 17.98 billion steps,
18.08 million memory units and 68,959 bytes in a signed transaction. Mainnet allows
10 billion steps, 16.5 million memory units and 16,384 bytes. The proof itself is only
5,376 bytes. The compiled minting policy alone is 62,785 bytes, so an ordinary
transaction also cannot publish it as a reference script. Referencing a script would
still charge the transaction for executing it. At the same `k`, a native-field
multiplication proof fit in a 7,804-byte transaction using 5.34 billion steps. Circuit
layout changes the answer even with the row count held fixed.

The example proves knowledge of two scalars whose product times a public generator is
a given G1 point. The vote requires a G2 multiplication, a target-group power and the
hashes binding the ciphertext to the vote. The examples below price the relevant field
arithmetic and wider layouts. An exact budget for the complete vote needs its circuit,
verification key, public inputs and valid proof. [Statement of the vote](ways-to-guarantee-a-vote-opens.md)

## A proof in a transaction

The pinned generator accepts the Midnight implementation of Halo2 with KZG commitments
over BLS12-381, the Halo2 multi-opening protocol and the generator's unkeyed
`CardanoFriendlyBlake2b` transcript. Both emitters extract the circuit from its verification
key and KZG parameters. One emits Aiken, the other Haskell for Plinth. This experiment
runs the Aiken emitter. The upstream example performs key generation, creates a proof
and verifies it in Rust. The patch also calls the Aiken emitter and saves the redeemer.
The setup is a seeded test setup. [Generator and emitters at the measured revision](https://github.com/input-output-hk/plutus-halo2-verifier-gen/tree/b95783e64082185f8cbffcf070df2358bab4275b)

The extracted circuit had 65,536 domain rows, 15 advice columns, 25 fixed columns,
two lookup arguments, maximum gate degree five, four public scalars and one identity
commitment. Its serialized verification key was 2,074 bytes. The generated minting policy
takes the proof and public inputs from the redeemer, checks the name of the minted token
and verifies the proof. The transaction contains a funding input, collateral, a token
output, a signature and the inline verifier. A local phase-two evaluation ran with the
preprod Plutus V3 cost model and a raised counting budget so the verifier could finish.
No transaction was submitted.

| Cost for one valid proof | First proof | Second proof | Mainnet limit | Preprod limit |
|---|---:|---:|---:|---:|
| Aiken verifier unit test, steps | 17,892,703,926 | 17,886,290,355 | | |
| Aiken verifier unit test, memory | 18,022,427 | 17,998,892 | | |
| Signed mint, execution steps | 17,979,835,813 | 17,973,614,590 | 10,000,000,000 | 10,000,000,000 |
| Signed mint, memory units | 18,078,292 | 18,054,757 | 16,500,000 | 17,500,000 |
| Signed mint, ledger bytes | 68,959 | 68,959 | 16,384 | 16,384 |
| Calculated mint fee, lovelace | 5,529,041 | 5,527,235 | | |

Both proofs use the same policy hash, `9c6da90ac568c24347f5185611c1874ced4d5d54935b2dd604a37d74`.
Each of the four generated tests ran and passed, including rejection with changed inputs.
Replaying each saved proof on either CPU allocation gave identical transaction figures
for that proof. The fees illustrate the price formula for an over-limit transaction.

### A circuit that fits at the same row count

The upstream native multiplication example uses two advice columns and no lookup
arguments. We gave its key generator the same domain of 65,536 rows. Its 1,120-byte
proof and 6,102-byte minting policy fit together. On the eight-CPU run the signed mint
used 5,344,929,920 steps, 5,548,071 memory units and 7,804 bytes (1,204,251 lovelace).
On the 56-CPU run it used 5,343,967,631 steps, 5,544,153 memory units and the same
size (1,203,955 lovelace). All four generated Aiken tests passed for each proof.
This control checks the measuring procedure on a layout that fits both networks.

## What changes with circuit size

The estimator reports proof and key bytes and counts verifier operations. Its
`--degree` is the maximum degree of the gate polynomials. **It has no input for
`k`**, the logarithm of the number of domain rows. At a fixed layout the same estimate
applies at every integer `k` from 16 to 24. More rows can accommodate more uses of a
gate. Additional columns, lookup arguments or rotations can add commitments and
evaluations to the proof. [Estimator implementation](https://github.com/input-output-hk/plutus-halo2-verifier-gen/tree/b95783e64082185f8cbffcf070df2358bab4275b/src/plutus_gen/stats/estimate)

| Layout, at each of k = 16…24 | Proof bytes | Key bytes | Terms in opening sums | Steps for opening terms and final pairing alone |
|---|---:|---:|---:|---:|
| Native arithmetic, one range column | 2,464 | 1,162 | 37 | 5,664,570,391 |
| Measured G1 example | 5,376 | 2,074 | 73 | 10,356,935,059 |
| BLS12-381 and SHA-256, two range columns | 6,704 | 2,746 | 95 | 13,224,491,245 |
| Same, eight range columns | 8,528 | 2,746 | 113 | 15,570,673,579 |
| Same, 16 range columns | 10,960 | 2,746 | 137 | 18,698,916,691 |
| Same, 32 range columns | 15,824 | 2,746 | 185 | 24,955,402,915 |
| 16 range columns plus 32 advice and eight fixed columns | 16,384 | 4,666 | 220 | 29,517,424,120 |

The native and combined profiles assume eight public scalars, no committed input and
no recursion. Eight is an illustrative encoding of the ciphertext components in 31-byte
limbs. The BLS chip uses seven 56-bit limbs for foreign-field elements. Its G1 gates
stand in for a layout that uses emulated arithmetic. The profiles are sensitivity
estimates. Each `--nr-pow2` column contributes a range lookup argument. The separate
`--nb-lookups` option groups its extra expressions into one argument at this revision.
The estimator assumes rotations from its chip profiles and the minimal defaults for
extra columns. It does not report total script bytes, execution steps or memory.

To price part of the work, sum the estimator's `MSM sizes` to obtain the number of
terms in the opening sums. The emitted Aiken fold decompresses a G1 point, scales it
and adds it for each term. At the two observed epochs those operations cost 52,948,122,
at least 76,433,006, and 962,335 steps respectively. Two Miller loops cost 254,006,273
steps each and the final check costs 333,849,714. Thus the modeled subtotal is
`130,343,463 × terms + 841,862,260`. At **71 terms** this subtotal alone exceeds
10 billion. A smaller subtotal leaves the rest of the verifier to price. For the G1
example the key extraction confirmed the estimated opening group sizes of 49, 3, 5, 5
and 11. The other layouts use estimated counts. [Aiken opening sum](https://github.com/input-output-hk/plutus-halo2-verifier-gen/blob/b95783e64082185f8cbffcf070df2358bab4275b/aiken-verifier/aiken_halo2/lib/halo2_kzg.ak) · [Ledger order of cost parameters](https://github.com/IntersectMBO/plutus/blob/eb881523adceddff5a68b2b1975467aa449b1b7b/plutus-ledger-api/src/PlutusLedgerApi/V3/ParamName.hs)

There is a smaller row-dependent cost. The emitted verifier computes
`x^(2^k - 1) × x` from a transcript challenge. Nine isolated Aiken tests used the
same field element and checked each answer against Python modular exponentiation.
These are whole unit-test budgets for that expression. Proof-specific constants,
transcript contents, inversions and the rest of the validator also affect a full run.

| k | Domain rows | Expression steps | Expression memory |
|---:|---:|---:|---:|
| 16 | 65,536 | 42,816,217 | 136,158 |
| 17 | 131,072 | 45,398,798 | 144,292 |
| 18 | 262,144 | 47,981,379 | 152,426 |
| 19 | 524,288 | 50,563,960 | 160,560 |
| 20 | 1,048,576 | 53,146,541 | 168,694 |
| 21 | 2,097,152 | 55,729,122 | 176,828 |
| 22 | 4,194,304 | 58,311,703 | 184,962 |
| 23 | 8,388,608 | 60,894,284 | 193,096 |
| 24 | 16,777,216 | 63,476,865 | 201,230 |

## Network parameters and reproduction

On 2026-12-07 Koios reported mainnet epoch 672 and preprod epoch 330, both at
protocol 11.0. The complete 350-entry Plutus V3 cost vectors matched. Each
snapshot records the epoch block hash. Recheck the epoch at the tip for a new
measurement and select the recorded epoch to reproduce this one.
[Mainnet epoch parameters](https://api.koios.rest/api/v1/epoch_params?epoch_no=eq.672) · [Preprod epoch parameters](https://preprod.koios.rest/api/v1/epoch_params?epoch_no=eq.330)

```bash
for pair in api:672 preprod:330; do
  host=${pair%:*}
  epoch=${pair#*:}
  curl -fsS "https://$host.koios.rest/api/v1/tip?select=epoch_no,block_time"
  curl -fsS "https://$host.koios.rest/api/v1/epoch_params?epoch_no=eq.$epoch" |
    jq '.[0] | {epoch_no,block_hash,protocol_major,protocol_minor,
                max_tx_ex_steps,max_tx_ex_mem,max_tx_size,price_mem,price_step}'
done
```

From a clean checkout, on x86-64 Linux, enter the pinned Nix shell. Git, tar and
taskset are also needed. The measurement host used the same shell from its existing
checkout at the stated revision. Select CPU masks available to the process.

```bash
nix develop github:lambdasistemi/cardano-verifiable-encryption/5669e42b1baf9a110aa84f3e54bff580bf997c79

exp=experiments/halo2-verification
work=target/verification
export CARGO_HOME="$PWD/target/cargo-home"
bash "$exp/prepare.sh"
taskset -c 3-7,9-11 python3 "$exp/measure.py" "$work/eight"
taskset -c 3-7,9-31,35-39,41-63 python3 "$exp/measure.py" "$work/all"

# The same verification key accepts the two retained proofs.
for proof in eight all; do
  "$work/evaluation/target/release/examples/measure_mint" \
    "$work/all" "$exp/preprod-330.json" "$exp/fixtures/$proof.hex"
done

# Native multiplication at the identical domain size.
taskset -c 3-7,9-11 python3 "$exp/measure.py" --multiplication "$work/mul-eight"
taskset -c 3-7,9-31,35-39,41-63 python3 "$exp/measure.py" --multiplication "$work/mul-all"
for proof in mul-eight mul-all; do
  "$work/evaluation/target/release/examples/measure_mint" \
    "$work/mul-all" "$exp/preprod-330.json" "$exp/fixtures/$proof.hex"
done
```

Each output directory must be new. It receives the estimator commands and results
in `sweep.out`, the extracted key counts in `generate.out`, Aiken test results
in `check.out` and `domain.out`, and the evaluated signed transaction figures in
`mint.out`. The measuring script prints elapsed time and peak resident memory for
each command using Linux `wait4`. Preparation uses locked Cargo dependencies.
[Measurement sources and retained proofs](../../experiments/halo2-verification)

The machine was `epyc`, an AMD EPYC 7502P with 32 physical cores, 64 hardware threads,
251 GiB total memory and about 90 GiB available at the initial check
(`hostname; lscpu; free -h; taskset -pc $$`). Its worker allocation contained 56 logical
CPUs. The requested mask `0-7` exposed only five CPUs on this host. The first run used
eight available logical CPUs on distinct physical cores. The build used Rust/Cargo
1.92.0, Midnight proofs 0.8.0, circuits 7.0.0, curves 0.3.0 and zk-stdlib 2.3.0.
The Aiken compiler and its phase-two evaluator were 1.1.21, with Aiken stdlib 3.0.0
and fuzz 2.2.0.

| Local command | Eight CPUs, s / peak KiB | 56 CPUs, s / peak KiB |
|---|---:|---:|
| Estimate layouts | 0.084 / 13,628 | 0.070 / 13,628 |
| Generate test setup, keys, proof and verifier | 19.757 / 942,548 | 11.932 / 1,121,784 |
| Run four Aiken verifier tests | 15.536 / 166,960 | 14.389 / 188,492 |
| Compile minting policy and profiler | 8.626 / 147,044 | 8.058 / 165,720 |
| Build and evaluate signed mint | 0.322 / 13,628 | 0.284 / 13,628 |
| Run nine row-domain tests | 2.528 / 98,548 | 2.340 / 120,204 |

For the native multiplication control the same sequence of generate / check / build /
evaluate took 5.530 / 1.400 / 1.069 / 0.062 seconds on eight CPUs, peaking at
176,508 / 74,288 / 66,928 / 15,184 KiB respectively. On 56 CPUs it took
2.427 / 1.239 / 0.943 / 0.061 seconds and peaked at
176,576 / 89,116 / 86,476 / 14,672 KiB.

## Decision for the ballot maintainer

The measured Aiken verifier closes the direct, single-transaction route for this
foreign-field layout from the smallest domain tested. The combined curve and hash
layouts also exceed the step limit on their modeled opening work alone. There is no
universal cutoff in rows. Reopening this route needs a concrete compatible verifier
and vote proof that fit the step and memory limits, plus a transaction small enough
to carry or publish the verifier. Adoption of a different proof or ballot rule
belongs with the ballot maintainer.
