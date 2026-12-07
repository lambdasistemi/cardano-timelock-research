# What a voter pays to prove, with Halo2, that a sealed vote opens

**Question.** A voter seals a vote to a drand round and must convince the chain that the
sealed vote opens at that round
([ways to guarantee a time-locked vote opens](ways-to-guarantee-a-vote-opens.md), "What
any route must prove"). With Halo2 over BLS12-381, the only pairing Cardano verifies, how
long does the voter's computer take, and how much memory does it need?

**Answer.** About 42 seconds on eight cores, with a peak of 4.9 GB of memory. The proof
is 7,376 bytes. The voter also needs a proving key of 487 MB, downloaded or rebuilt
locally from 50 MB of public parameters. This is inside the limit used here to call a
route closed for voters.

The voter's side of the route "every voter proves with Halo2" is therefore **affordable**.
Whether the route stays open is decided by the other half, the cost of verifying this
proof in a Cardano transaction, which is measured separately.

The limit used: one vote proven on a laptop with at most 8 GB of memory in at most two
minutes on eight cores. The maintainer has not yet confirmed this limit.

## What the voter proves

The voter knows a vote and a random `sigma`, 32 bytes each. The chain sees the sealed vote
`(U, V, W)`. The proof says that the sealed vote is drand's time-lock encryption
(`EncryptCCAonG2`, drand/kyber at `3a8c7fdaf54a`) of that vote, for the ballot's round.

```mermaid
flowchart TB
  secrets["Secret: sigma and the vote<br/>32 bytes each"]
  scalar["Scalar r<br/>three SHA-256 blocks,<br/>checked below the group order"]
  power["Round's element raised to r<br/>in the target group"]
  bytes["576 bytes of the power"]
  sigmaMask["Mask of sigma<br/>ten SHA-256 blocks"]
  voteMask["Mask of the vote<br/>one SHA-256 block"]
  multiple["r times the generator of G2"]
  u["Public: U"]
  v["Public: V"]
  w["Public: W"]

  secrets -- "hash sigma and vote" --> scalar
  scalar -- "51 table selections,<br/>50 multiplications" --> power
  power -- "canonical bytes,<br/>drand's order" --> bytes
  bytes -- "hash" --> sigmaMask
  sigmaMask -- "xor with sigma" --> v
  secrets -- "hash sigma" --> voteMask
  voteMask -- "xor with the vote" --> w
  scalar -- "51 table selections,<br/>50 point additions" --> multiple
  multiple -- "coordinates" --> u

  classDef secret fill:#fde2e2,stroke:#7a1f1f,color:#1a1a1a
  classDef heavy fill:#fff1c9,stroke:#7a5b00,color:#1a1a1a
  classDef light fill:#e6f0ff,stroke:#1f3d7a,color:#1a1a1a
  classDef public fill:#e3f6e3,stroke:#1f6b1f,color:#1a1a1a
  class secrets,scalar secret
  class power,multiple heavy
  class bytes,sigmaMask,voteMask light
  class u,v,w public
```

The secret values are red, the two steps computed in the emulated base field are yellow,
the hashing is blue and what the chain sees is green. The power in the target group alone
takes 109,738 of the 172,507 rows.

One restriction is added to drand's encryption. drand derives `r` by hashing until the
result is below the group order, which succeeds at the first try nine times in ten. The
circuit proves only a first-try `r`, so a voter whose `sigma` needs a second try draws
another `sigma`. Every vote sealed this way opens with drand's unmodified decryption.

## The implementation

The circuit is written on the **Midnight Halo2 libraries**: `midnight-proofs` 0.8.0,
`midnight-circuits` 7.0.0, `midnight-curves` 0.3.0 and `midnight-zk-stdlib` 2.3.0
(midnightntwrk/midnight-zk; `midnight-circuits` 7.0.0 is its commit `f9841964600b`).

| Reason | Evidence |
|---|---|
| It is what the Cardano verifier accepts | input-output-hk/plutus-halo2-verifier-gen at `b95783e64082` pins the first three to exactly these versions (`Cargo.toml`), resolves the standard library to 2.3.0 with them, and builds its verifier from their verification keys. |
| It proves over BLS12-381 with KZG commitments | `midnight_proofs::poly::kzg::KZGCommitmentScheme<Bls12>`. |
| It has the emulated base field | `midnight_circuits::field::foreign::FieldChip` with parameters for the BLS12-381 base field over its scalar field: seven limbs of 56 bits (`field/foreign/params.rs`). |
| It has SHA-256 | `midnight_circuits::hash::sha256`. |

It has no gadget for the target group, for the extension fields or for G2. Those are
built here on the field chip, in `experiments/halo2-voter-proof/src/gadgets.rs`, using
only the standard library's gates. No gate was added, so the verifier generator sees a
circuit of the kind it already handles.

## Why the expensive step is cheap here

The earlier estimate placed this step next to an emulated pairing, at millions of
constraints. Three properties of the statement bring it down to about a hundred thousand
rows.

| Property | What it saves |
|---|---|
| The base of the power is public and fixed for the ballot | No squarings. The scalar's 255 bits are cut into 51 windows of five bits. For each window a table of 32 public constants holds the base raised to every value of that window, and the power is the product of one entry per window: 50 multiplications instead of 254 squarings and up to as many multiplications. |
| A target-group element `a + b·w` satisfies `a² - v·b² = 1` | The single element `(1 + a)/b` of the sextic extension determines it. Two such compressed elements multiply with two sextic multiplications, 72 emulated base-field multiplications, instead of the 144 of a degree-twelve multiplication. The result is decompressed once, at the end. |
| `U = r·P` has a public base too | The same windows select from tables of multiples of the generator of G2: 50 point additions, 16 emulated multiplications each. |

One emulated base-field multiplication costs 15 rows with four range-check columns; an
addition costs 7 rows; the canonical bytes of one element cost 589 rows
(`target/release/row_costs`). The field chip multiplies only range-checked operands and
re-checks any other operand at each use, so the circuit keeps every operand a fresh
witness and leaves everything else an unreduced sum of products. This is why it uses
plain rather than Karatsuba multiplication: each multiplication of 15 rows saved would
add two reductions of 15 rows each.

Because the round's element is written into the circuit as constants, **the verification
key depends on the round**. Each ballot has its own verification key, and so its own
verifier parameters on chain.

## The numbers

Everything below is the raw output in
[`measurements/2026-12-07.txt`](../../experiments/halo2-voter-proof/measurements/2026-12-07.txt),
produced at revision `4ee72720d588` by

```sh
cd experiments/halo2-voter-proof
EIGHT_CORES=9-16 REPETITIONS=3 nix develop . --command ./measure.sh
```

| | |
|---|---|
| Machine | AMD EPYC 7502P, 32 cores and 64 threads, 251 GB of memory, Linux 6.12.67, shared with other work (load average 17 to 20 during the run) |
| Eight-core runs | `taskset -c 9-16`: eight physical cores, one thread each. Processors 0 to 2 and 8 are not available to the session, so `taskset -c 0-7` gives only five. |
| All-core runs | the 56 processors available to the session |
| Toolchain | rustc 1.92.0, release profile |
| Libraries | midnight-proofs 0.8.0, midnight-circuits 7.0.0, midnight-curves 0.3.0, midnight-zk-stdlib 2.3.0, blst 0.3.17 |
| Peak memory | the largest resident set of the proving process, from `time`, in units of 10^9 bytes |

### The circuit

| | Power in the target group alone | The whole statement |
|---|---|---|
| Size parameter k | 17 | 18 |
| Rows used | 109,738 of 131,072 | 172,507 of 262,144 |
| Advice columns | 15 | 15 |
| Fixed columns, with selectors, tables and permutation | 43 | 58 |
| Lookup arguments | 5 | 7 |
| Columns under the permutation argument | 18 | 18 |
| Highest constraint degree | 5 | 5 |
| Public inputs | 19 | 12 |
| Command | `target/release/measure power shape 5 4` | `target/release/measure vote shape 5 4` |

The twelve public inputs of the whole statement are two field elements for each of the
four base-field coordinates of `U`, two for `V` and two for `W`.

The library allows at most four range-check columns. With two, the whole statement still
fits k = 18, with fewer lookup arguments:

| Layout of the whole statement | Rows used | Size parameter k | Lookup arguments | Proof |
|---|---|---|---|---|
| Windows of 4 bits, 4 range-check columns | 187,496 | 18 | 7 | not proven |
| Windows of 5 bits, 4 range-check columns | 172,507 | 18 | 7 | 7,376 bytes |
| Windows of 6 bits, 4 range-check columns | 176,639 | 18 | 7 | not proven |
| Windows of 5 bits, 2 range-check columns | 251,915 | 18 | 5 | 6,768 bytes |

None of these layouts brings the whole statement under 131,072 rows, the next smaller
size.

### Proving

Windows of 5 bits and 4 range-check columns, three runs each. The time is that of making
the proof, with the keys already in memory; reading the keys from disk adds 5 seconds
for the power alone and 12 to 14 seconds for the whole statement.

| Statement | Processors | Proving time, three runs | Peak memory |
|---|---|---|---|
| Power in the target group alone | 8 | 22.1 s, 19.3 s, 20.5 s | 1.9 GB |
| Power in the target group alone | 56 | 12.1 s, 12.4 s, 12.5 s | 2.1 GB |
| The whole statement | 8 | 41.7 s, 41.7 s, 42.2 s | 4.9 GB |
| The whole statement | 56 | 25.6 s, 25.6 s, 25.1 s | 5.1 GB |
| The whole statement, 2 range-check columns | 8 | 41.1 s, one run | 4.7 GB |

Commands: `target/release/measure power prove 5 4` and
`target/release/measure vote prove 5 4`, under `taskset -c 9-16` for the eight-core runs.
Verifying a proof off chain takes 5 to 9 milliseconds.

The power alone is far from the limit, and the whole statement uses about a third of the
time and three fifths of the memory the limit allows.

### Sizes

| | Power in the target group alone | The whole statement |
|---|---|---|
| Proof | 6,288 bytes | 7,376 bytes |
| Verification key, uncompressed points | 4,157 bytes | 5,597 bytes |
| Verification key, compressed points | 2,093 bytes | 2,813 bytes |
| Proving key | 180 MB | 487 MB |
| Commitment parameters | 25 MB | 50 MB |
| Building both keys from the parameters, 56 processors | 6.3 s, peak 2.1 GB | 11.8 s, peak 5.1 GB |

Command: `target/release/measure vote keys 5 4`, which writes the files to
`target/measure/vote-window-5-columns-4/`.

A voter needs the proving key and the commitment parameters. They either download them,
537 MB together for each ballot, or download the 50 MB of parameters and build the keys,
which needs 5.1 GB of memory and, on 56 processors, 12 seconds. Building the keys on
eight processors was not timed.

## Checks that the circuit proves the right statement

A circuit that proved something easier would be cheaper, so the numbers count only if the
circuit is checked.

| Check | Command | Result |
|---|---|---|
| The proof verifies for the sealed vote computed outside the circuit by a reference encryption | `target/release/measure vote prove 5 4` | verifies |
| The same proof with one bit of `V` flipped in the public input | same run | rejected |
| A `sigma` that drand's first try rejects, with a sealed vote that agrees with everything else the circuit computes | `target/release/measure vote reject 5 4` | the proof is rejected |
| The reference encryption's sealed vote is opened by an independent implementation, the `tlock` crate 0.0.10 on arkworks, with the signature drand published for round 1000 | `cargo test --release --test independent_implementation` | opens to the vote |
| The control for the previous check: the same sealed vote with one bit flipped | same test file | does not open |
| The reference decryption opens what the independent implementation seals | same test file | opens, ten times |
| The fixed-base tables give the power and the multiple the curve library computes | `cargo test --release --lib tables` | equal |

The independent implementation seals only 16 bytes, so the comparison with it is made at
16 bytes. drand uses the first bytes of each mask, as many as the message has; the
circuit's 32 bytes follow the same steps.

## What this decides

For the route "every voter proves with Halo2" in
[ways to guarantee a time-locked vote opens](ways-to-guarantee-a-vote-opens.md):

- **The voter's cost does not close the route.** A vote is proven in 42 seconds on eight
  cores with 4.9 GB of memory, against a limit of two minutes and 8 GB.
- **The count that carries to other proof systems** is about 4,500 emulated base-field
  multiplications (3,600 for the power, 108 to decompress it, 800 for `U`) and 14
  SHA-256 blocks. The estimate for Groth16 assumed the size of an emulated pairing; it
  was not measured again here.
- **Each ballot needs its own verification key**, fixed by its round.
- **The route now rests on verification**: whether a Cardano transaction can check a
  proof of this shape (k = 18, 15 advice columns, 7 lookup arguments, 12 public inputs).
  That is the finding on the on-chain verification cost.

## Limits

- The circuit is a prototype to be measured. Nobody has audited it. The checks above show
  that it accepts an honest vote and rejects two kinds of false statement, not that no
  false statement can be proven.
- The G2 additions use a formula that leaves the slope free when two points share an `x`
  coordinate. The tables add to each window a point with unknown discrete logarithm, so
  reaching such a pair means finding a relation between those points and the generator.
  The soundness of `U` rests on that argument, not on a constraint.
- The commitment parameters are made in the run with a known secret
  (`ParamsKZG::unsafe_setup`). A ballot would take them from a public ceremony of at least
  2^18 powers. This does not change the proving cost.
- The proofs use the Blake2b transcript of `midnight-proofs`. The Cardano verifier uses
  its own Blake2b transcript, `CardanoFriendlyBlake2b`; the circuit and its verification
  key are the same for both.
- Eight cores of a 2019 server processor stand in for a laptop. No laptop was measured,
  and the machine was busy with other work during the runs.
- Not measured: proving in a browser. A 32-bit WebAssembly program addresses at most
  4.3 GB, less than the 4.9 GB peak measured here, so a voter who votes from a web page
  would need a native prover or a circuit with a smaller footprint.
- The research plan and the constitution name arkworks for prototypes. This one uses the
  Midnight Halo2 libraries, because the question is about Halo2 and the Cardano verifier
  accepts only their proofs.
- Not explored: a dedicated gate that checks a whole sum of products with one reduction.
  It would cut the rows several times, at the price of a custom gate the verifier
  generator must also handle.
