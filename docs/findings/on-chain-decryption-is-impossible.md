# A Cardano validator cannot open a time-locked vote

**Question.** Once drand publishes the round's signature, can a Plutus validator decrypt
a vote sealed to that round, or at least check that the sealed vote opens under it?

**Answer.** No to both. A validator can check that a round signature is genuine, and it
can check a plaintext that someone else claims against the sealed vote. It cannot derive
the plaintext from the round signature, and it cannot tell whether a sealed vote is one
the round signature opens.

## Evidence

### What opening a time-locked vote requires

drand's fast network (`quicknet`) uses the scheme `bls-unchained-g1-rfc9380`: signatures in
G1, the network's public key in G2, a 3-second period. Source: the network's information,
`https://api.drand.sh/52db9ba70e0cc0f6eaf7803dd07447a1f5477735fd3f661792ba94600c84e971/info`,
read on 2026-12-07.

For that scheme the time-lock library encrypts with `ibe.EncryptCCAonG2`
(`tlock.go`, case `crypto.SigsOnG1ID`, drand/tlock at `11afe7ed34ed`). A ciphertext has
three parts:

| Part | What it is |
|---|---|
| `U` | `r·P`, a point of G2, where `r` is derived from a random `sigma` and the message |
| `V` | `sigma` masked with a hash of the pairing value `e(Q_id, master)^r` |
| `W` | the message masked with a hash of `sigma` |

Decryption with the round's signature `s` (drand/kyber at `3a8c7fdaf54a`,
`encrypt/ibe/ibe.go`, `DecryptCCAonG2`):

1. compute the pairing `e(s, U)`, an element of the target group;
2. **hash that element's bytes** (`gtToHash` writes `gt.MarshalTo(hash)`) and unmask `V`
   to get `sigma`;
3. unmask `W` with a hash of `sigma` to get the message;
4. check that `U = r·P` for `r` derived from `sigma` and the message.

Step 2 needs the bytes of a pairing value.

### What a validator can do with a pairing value

Plutus offers three operations on pairing values, and nothing else
(IntersectMBO/plutus at `eb881523adce`,
`plutus-core/plutus-core/src/PlutusCore/Default/Builtins.hs` and
`plutus-core/plutus-core/src/PlutusCore/Crypto/BLS12_381/Pairing.hs`):

| Built-in | Type |
|---|---|
| `bls12_381_millerLoop` | G1 point, G2 point → pairing value |
| `bls12_381_mulMlResult` | pairing value, pairing value → pairing value |
| `bls12_381_finalVerify` | pairing value, pairing value → whether they are equal |

The source states the limit outright: "Values of this type are ephemeral, only created
during script execution. We do not provide any means of serialising, deserialising,
printing, or parsing MlResult values." Decoding one from a script fails on chain.

So a validator can compare two pairing values, but it can never obtain the bytes of one,
nor accept bytes from a transaction as one. Step 2 is out of reach.

### Why no workaround exists

- **Supplying the bytes from the transaction.** A revealer could submit bytes claimed to
  be `e(s, U)`. The validator would have to check them against the pairing, and that
  needs either the bytes of the pairing (unavailable) or a pairing value built from the
  bytes (no built-in does this).
- **Expressing the value as a pairing of known points.** The validator compares values it
  builds from points. Writing `e(s, U)` as `e(A, B)` for other points that the
  validator can relate to the bytes means knowing a discrete logarithm in the target
  group, which is the hardness the encryption rests on.

### What a validator can do

- **Check that a round's signature is genuine.** Hash the round number to G1 with
  `bls12_381_G1_hashToGroup` and the network's domain tag, then compare
  `e(s, G2 generator)` with `e(H(round), master)` through two Miller loops and
  `bls12_381_finalVerify`. The cost is not yet measured.
- **Check a claimed plaintext against a sealed vote.** Given `sigma` and the message from
  the revealer, the validator can recompute `W` from a hash of `sigma` and check
  `U = r·P` with `bls12_381_G2_scalarMul`, where `r` is a SHA-256 hash of `sigma` and the
  message with rejection sampling (`h3` in the same file), which `sha2_256` reproduces.
  Finding a second pair `(sigma, message)` that passes for the same `U` means finding a
  second preimage of that hash, so a sealed vote binds its plaintext the way a hash
  commitment does. What
  this check cannot see is `V`. It accepts the plaintext whoever supplies it, and it says
  nothing about whether the round's signature would have produced it.

## What this decides

On chain, a reveal is always someone presenting a plaintext, checked against what was
sealed. Whether every sealed vote opens at the round is invisible to the chain. It is
either proven by the voter when voting (research question 1) or not guaranteed, and then
a voter who sealed something the round does not open can keep their vote back after
seeing the others (research question 2).

The ballot can drop its separate commitment: the sealed vote already binds its
plaintext.

## Open

The cost of checking a round signature on chain, which matters only if the ballot's
close must know that the round was published.
