# Ways to guarantee a time-locked vote opens

**Question.** The chain cannot see whether a sealed vote opens at the round
([on-chain decryption is impossible](on-chain-decryption-is-impossible.md)). Which other
ways could guarantee it, and which of them fit Cardano?

**Answer so far.** None is impossible in principle, and two remain open. A proof by every
voter that their vote opens is measured, by analogy, at several gigabytes of proving key
and about a minute on a 32-core server. That is far beyond a voter's laptop with
Groth16, and unknown with Halo2. A proof by a watcher that a cheating vote does not open
moves the cost from every honest voter to whoever catches a cheat. The rest are closed,
each for the reason given.

The limit used to call a route closed for voters: one vote proven on a laptop with at
most 8 GB of memory in at most two minutes. The maintainer has not yet confirmed this
limit.

## What any route must prove

The voter's vote is sealed with drand's time-lock encryption for the fast network
(`ibe.EncryptCCAonG2`, drand/kyber at `3a8c7fdaf54a`). To prove it opens is to prove,
for a secret `sigma` and vote:

1. `r` is the SHA-256 hash, with rejection sampling, of `sigma` and the vote;
2. `U = r·P` in G2;
3. `V` is `sigma` masked with SHA-256 of the bytes of `g^r`, where `g` is the pairing of
   the round's identity with the network key. `g` is public and fixed for the ballot, so
   it is computed once, outside the proof;
4. `W` is the vote masked with SHA-256 of `sigma`.

Steps 2 and 3 work in the base field of BLS12-381. Every proof Cardano verifies works in
its scalar field, so that arithmetic must be emulated. Step 3, raising an element of the
target group to a 255-bit power, is the expensive part.

## The routes

| Route | Status | Why |
|---|---|---|
| Every voter proves with Groth16 over BLS12-381 | **closed for voters**, by analogy | See "The measured analogy" below. The statement needs a target-group power, a G2 scalar multiplication and about a dozen SHA-256 blocks, all emulated. Its size is of the order of one pairing: millions of constraints and gigabytes of proving key. To be confirmed by measuring step 3 alone (research question 1). |
| Every voter proves with Halo2 (KZG on BLS12-381) | **open** | Lookups make emulated arithmetic several times cheaper than in Groth16, and a Halo2 verifier for Cardano exists as a proof of concept (input-output-hk/plutus-halo2-verifier-gen, Aiken and Plinth emitters, a cost estimator). Neither the voter's proving cost nor the on-chain verification cost for this statement is measured. |
| A watcher proves that a cheating vote does not open | **open, promising** | After the round, the round's signature is public, so "this sealed vote does not open" involves no secret. Anyone who finds such a vote proves it once with a succinct proof (one pairing and a few hashes, emulated: server-sized, about a minute), and the ballot voids that vote even if its voter reveals it. Honest voters prove nothing. The ballot checks the round's signature on chain, which Plutus can do, so the watcher cannot lie about it. It needs one honest watcher per ballot, and a deposit makes cheating cost something. |
| A proving service proves for the voter | **closed** | The service needs the vote and `sigma`, so it reads the vote before the close. It is a key holder under another name. |
| A two-curve chain makes the base field native (BW6-767 over BLS12-381) | **closed** | The proof would be over BW6-767, which Plutus cannot verify: its pairing built-ins are for BLS12-381 only (IntersectMBO/plutus at `eb881523adce`, `Builtins.hs`). Wrapping it in a BLS12-381 proof means emulating a BW6-767 pairing, which is worse than the original. Reopens only if Plutus adds BW6-767. |
| Folding schemes (Nova and its successors) | **closed for now** | They make the repeated squarings cheaper, but their final proof relies on a cycle of curves. BLS12-381 has none that Cardano verifies. |
| A general-purpose proving machine with BLS12-381 support, wrapped for Cardano | **open, unlikely** | Such machines prove pairings with built-in acceleration and fit a laptop. Their proofs must be wrapped into a BLS12-381 Groth16 proof to verify on Cardano, and the common wrappers target BN254. The inner proofs are usually not zero knowledge, so wrapping on a server could reveal the vote. Needs a source for a BLS12-381 wrapper that keeps the vote secret. |
| Replace the time-lock with an encryption the chain checks with pairings | **closed** | The chain compares pairing values built from public points. Anything it could compare with the mask before the round is something anyone could compute before the round, so the mask would leak. After the round, it needs the bytes of a pairing value, which Plutus never exposes. |
| Time-lock puzzles (sequential squaring in an RSA group) | **closed** | Proving a puzzle is well formed is arithmetic modulo a 2048-bit number, emulated, which is worse than the pairing route. Someone must also spend the sequential work to open it. And it drops drand, which was the point. |

## The measured analogy

The only public measurement found of emulated BLS12-381 pairing arithmetic is the
`circom-pairing` project (yi-sun/circom-pairing at `107c316223a0`, README, Benchmarks), on
a 32-core machine with 256 GB of memory, in circom over BN254, whose field is about the
size of BLS12-381's scalar field:

| Circuit | Constraints | Proving key | Proving time |
|---|---|---|---|
| One optimal Ate pairing | 11.4 million | 6.5 GB | 52 s |
| A BLS signature verification | 19.2 million | 12 GB | 2 min |
| A G2 subgroup check | 0.8 million | 445 MB | 3 s |

Raising to a 255-bit power in the target group costs the same kind of work as the final
step of a pairing, so the voter's statement sits in the same range. These numbers are
from another proof system and machine. They place the route but do not replace our own
measurement.

## What this decides

If the watcher route holds up, the ballot needs no key holder and no proof from voters:
votes are sealed to the round, revealed by anyone after it, and any vote proven not to
open is void. The next steps:

1. state the watcher rule in Lean together with the withholding analysis (research
   question 2), since a cheating voter now loses the vote instead of keeping a choice;
2. measure the watcher's proof (one emulated pairing and the hashes);
3. measure the target-group power alone, to confirm the voter route closed for Groth16
   and to price it for Halo2.
