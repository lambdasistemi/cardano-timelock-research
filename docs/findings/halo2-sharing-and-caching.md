# What can voters save by sharing or caching verification work?

**Caching the proof and sharing arithmetic reduced the fee per completed vote from 10.626773–10.641246 ADA across ten transactions to 5.829712–5.846017 ADA across seven.** The reduction was 45.1% on both retained proofs. Six transactions verify the proof and the seventh records the vote in a ballot fixture.

The cheapest measured layout has a dedicated cached-proof policy family. A single policy family that lets each voter choose how to carry the proof cost 5.860507–5.874551 ADA with the cache or 7.963302–7.978034 ADA with direct delivery. All ten variants fit the recorded execution and transaction-size limits for both proofs.

## Where the savings come from

**Publish each proof once per vote.** The first mint places the 7,376-byte proof,
the committed instance and the 12 public scalars in one inline datum. Intermediate
mints read that output as a reference input. The ballot acceptance fixture spends it
and returns its ADA to the voter as change. Publication is part of the first mint
and recovery is part of the last. Both fees enter the totals below. The reference
scripts still come from separate outputs that all voters in the ballot can use.
[Reference inputs](https://cips.cardano.org/cip/CIP-0031) ·
[Inline datums](https://cips.cardano.org/cip/CIP-0032)

Each policy derives the receipt name from the actual words it reads, the ballot,
seed, owner and intermediate state. A separate signed output carrying the same
words passed in place of the original reference. Removing the reference, changing
the proof bytes, or changing the public inputs caused rejection. The fixture selects
the first inline datum among the relevant outputs or inputs. The common policy family in the final two rows carries an explicit output index, so other inline datums can coexist.

**Remove operations that the verification key already settles.** Nine of the
58 fixed and permutation commitments are the group identity. Their point
contribution is zero for every proof. The generator marks just these key entries
and omits the point decompression, multiplication and addition for them. It keeps
all nine scalar evaluations and advances the transcript-challenge power in its
original position. The four ten-transaction variants produced identical intermediate
state bytes for each fixture.

**Share arithmetic between gate equations.** The generator expands each of the
40 circuit gate equations into a polynomial over the BLS12-381 scalar field,
factors out common variables and shares identical subexpressions within each group
of equations. At generation time it expands the result again and compares every
monomial and coefficient with the original. Smaller published policies let the
first five verification transactions fit into three. The voter still proves the
same circuit. The nine-to-seven change here counts verification mints alone.

**Precompute interpolation weights once per ballot.** Every voter uses the same
verification key and the same five sets of rotated opening points. For a transcript
challenge `x`, each point is `x × rᵢ`, where the rotation `rᵢ` is fixed. For nonzero
`x`, interpolation at `x₃` uses coordinates `x₃ / x` and the fixed rotations.
The compiler embeds each weight `1 / ∏ⱼ≠ᵢ (rᵢ − rⱼ)` in the shared policy. The
voter's transaction still checks its own evaluations and pairing. It computes the
remaining inverses together for the interpolation step. At `x = 0` it uses the original coincident-point
procedure. Direct checks compare the two routines on distinct and coincident
points and exercise rejection at a pole.

The last layout moves four opening terms into an earlier mint and checks more
opening sets together. Six mints now reach the final pairing. The seventh consumes
that attestation and records the vote in the fixture. The per-voter receipt remains
bound to that proof throughout. Batching different voters' proofs would require
a different verifier and has no measured saving here.

## Fees and capital

| Layout | Transactions per vote | Signed bytes, proof 1 | Fee, proof 1 (ADA) | Fee, proof 2 (ADA) |
|---|---:|---:|---:|---:|
| Original verifier | 10 | 92,416 | 10.626773 | 10.641246 |
| Skip fixed identities | 10 | 92,416 | 10.543092 | 10.557565 |
| Cache proof only | 10 | 20,175 | 7.492518 | 7.506527 |
| Cache proof and skip identities | 10 | 20,175 | 7.408373 | 7.423593 |
| Also factor and share gate equations | 8 | 17,323 | 6.369939 | 6.386452 |
| Also precompute round weights | 8 | 17,319 | 6.110156 | 6.126925 |
| Regroup openings, direct proof | 7 | 63,740 | 7.918684 | 7.933416 |
| Regroup openings, cached proof | 7 | 15,595 | 5.829712 | 5.846017 |
| One shared policy family, direct proof | 7 | 63,761 | 7.963302 | 7.978034 |
| Same policy family, cached proof | 7 | 15,623 | 5.860507 | 5.874551 |

The ten-transaction comparisons keep transaction boundaries fixed so the cost of
caching the proof and removing identity terms can be read separately. Later rows
measure the progressively changed verifier and stage boundaries. All four seven-transaction rows hold the arithmetic and the stage boundaries fixed.
The last two additionally fix the on-chain policy IDs.

**Cash required for the cache.** The first mint locks 35.665250 ADA for the proof output. The seventh returns the same amount to the signing wallet. A voter can also reclaim an abandoned proof output using their payment key. That recovery transaction was not measured. In both delivery modes six retired receipt outputs hold a further 6.904620 ADA until the deadline. The fees above exclude refundable deposits.

**Cost shared by voters.** Publishing the seven common policies costs 3.916339 ADA once and holds 275.693460 ADA while those scripts remain available. Direct and cached votes use all seven identical policy IDs. At 100 votes, allocating this publication fee equally adds about 0.039 ADA per vote. The per-use reference-script charge is already in the measured fees.

**Headroom.** For the common cached policy the largest mint across the original two proofs used 9,009,556,514 steps and 5,567,876 memory units. Its largest signed transaction was 8,659 bytes. Publishing the largest script took 14,487 bytes. The budgets were 10 billion steps, 16.5 million memory units on mainnet (17.5 million on preprod), and 16,384 bytes. Individual proof costs can vary.

[Per-transaction records and controls, proof 1](../../experiments/halo2-verification/staged/results/cache-eight.jsonl) · [Proof 2](../../experiments/halo2-verification/staged/results/cache-all.jsonl)

## Evidence and reproduction

The ten-layout comparison is at `042a1ab6fe6658bad6c015a2db86bb727e334555`. The two-wallet replay adds a second public test signing key and ciphertext at `4989905c7c39a1cd55fc5a523b34db188656ffb7`.
Both retained proofs seal the same vote under the round-1000 verification key.
The experiment generated each layout separately for each proof and priced complete
signed transactions against preprod epoch 330. Mainnet epoch 672 had identical
execution prices and Plutus V3 cost parameters. The run carries forward the
[earlier experiment's setup, network snapshots and ballot scope](halo2-staged-verification.md).
Both use synthetic inputs and the preprod address format. Confirmation time and
node acceptance are outside this local measurement.

The comparison reconstructs the original transaction IDs and fees, checks that
the proof-cache deposit comes back in full, and compares intermediate states
for layouts with the same arithmetic boundaries. It repeats the earlier changed
state, skipped stage, false successor, changed public input and late ballot controls.
For each layout it also runs a second chain with an altered final opening point and
requires the actual pairing mint to reject it.

From a clean checkout, enter the pinned shell below. The generator is pinned to
`b95783e64082185f8cbffcf070df2358bab4275b`. The builds used Rust 1.92.0,
Aiken 1.1.21 and stdlib 3.0.0. Choose available CPU masks and new run directories.
The measurement host used its preinstalled copy of this shell and its Cargo cache
on the build volume.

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
taskset -c 3-7,9-11 python3 "$s/compare.py" "$w/cache-eight" eight
taskset -c 3-7,9-31,35-39,41-63 python3 "$s/compare.py" "$w/cache-all" all
for proof in eight all; do
  cmp "$w/cache-$proof/records.jsonl" "$s/results/cache-$proof.jsonl"
done
```

The host was an AMD EPYC 7502P with 32 physical cores, 64 hardware threads and 251 GiB RAM. Proof 1 used eight distinct physical cores and proof 2 used all 56 allocated logical CPUs. These runs overlapped on a shared host. Each row covers regeneration, compilation and all signed-transaction controls. Peak resident memory is in KiB. Ledger fees and execution units are independent of these local timings.

| Layout | Eight CPUs, s / peak KiB | 56 CPUs, s / peak KiB |
|---|---:|---:|
| Original verifier | 29.072 / 262,632 | 19.010 / 309,936 |
| Skip fixed identities | 28.121 / 262,488 | 16.673 / 308,408 |
| Cache proof only | 25.798 / 263,324 | 18.113 / 308,488 |
| Cache proof and skip identities | 30.207 / 264,840 | 17.941 / 306,548 |
| Also factor and share gate equations | 27.824 / 215,700 | 17.545 / 251,728 |
| Also precompute round weights | 32.157 / 208,812 | 22.568 / 253,080 |
| Regroup openings, direct proof | 26.832 / 209,524 | 22.351 / 249,848 |
| Regroup openings, cached proof | 24.092 / 211,680 | 21.693 / 251,840 |
| One shared policy family, direct proof | 25.186 / 212,636 | 19.263 / 252,152 |
| Same policy family, cached proof | 23.075 / 211,980 | 19.244 / 251,856 |

## Two signing wallets, one publication

The first wallet paid **7.963302 ADA** to deliver the proof directly. A second wallet
sealed a different 32-byte message for round 1000 and supplied its proof from a
cache. All 12 public scalars changed. It paid **5.872120 ADA**. The second wallet had
a different payment key, seed input and collateral. Every stage read the same
operator publication transaction ID and output index zero as the first wallet.
The proofs, intermediate attestation names and voter funds stayed separate.
The second wallet's peak was 9,021,245,427 steps. Its transaction records were
identical on both CPU masks.
[First wallet, direct proof](../../experiments/halo2-verification/staged/results/wallet-one-direct.jsonl) ·
[Second wallet, cached proof](../../experiments/halo2-verification/staged/results/wallet-two-cached.jsonl)

In the same shell after the comparison, these commands rebuild and compare both
chains. The second run's proof is retained in `fixtures/vote/second.hex`. To create
another proof for that plaintext, use the [pinned proving recipe](halo2-on-chain-verification-cost.md#network-parameters-and-reproduction)
with relation `vote` and append `000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f`
to the `cardano vote 5 4` command after the key directory. The experiment uses
public test keys and seeded proving parameters.

```bash
driver="$w/evaluation/target/release/examples/staged"
"$driver" "$w/cache-eight/common-direct/stages" "$exp/preprod-330.json" \
  "$exp/fixtures/vote/eight.hex" --either-source --publication-ids > "$w/wallet-one.jsonl"
cmp "$w/wallet-one.jsonl" "$s/results/wallet-one-direct.jsonl"

options=(--share-gates --either-source --skip-identities --round-table --pack-openings --cache-proof --publication-ids)
taskset -c 3-7,9-11 python3 "$s/run.py" "$w/wallet-two-eight" second "${options[@]}"
taskset -c 3-7,9-31,35-39,41-63 python3 "$s/run.py" "$w/wallet-two-all" second "${options[@]}"
for proof in eight all; do
  cmp "$w/wallet-two-$proof/transactions.out" "$s/results/wallet-two-cached.jsonl"
done

for wallet in wallet-one-direct wallet-two-cached; do
  jq -r 'select(has("stage")) | [.policy_id, .reference_tx_id] | @tsv' \
    "$s/results/$wallet.jsonl" > "$w/$wallet.references"
done
cmp "$w/wallet-one-direct.references" "$w/wallet-two-cached.references"
```

The second wallet's signed-transaction evaluation including controls took 0.837 s
with peak RSS 15,184 KiB on eight CPUs and 0.700 s with peak RSS 15,184 KiB on 56.

## Decision for the ballot maintainer

The ballot can publish the round-specific verifier once and give each voter a
choice between a lower fee with a temporary proof deposit and a higher fee with
direct proof delivery. The density of votes before the deadline, voters' available
ADA and how many ordered transactions they can confirm remain product decisions.
