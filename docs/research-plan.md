# Research plan

What decides the outcome, in the order that spends the least first. Every answer is
recorded in `docs/findings/` with the command or source that produced it, including
answers that close a door.

## Facts to confirm before any experiment

These are believed true. Each is checked against its source, and the source is recorded.

| Fact | Where to confirm it |
|---|---|
| drand's fast network signs every 3 seconds on BLS12-381, signatures in G1 and the public key in G2, hashing round numbers to G1 as RFC 9380 describes | the network's published information and the drand documentation |
| Time-lock encryption to a round is identity-based encryption in the Boneh and Franklin style, made secure against chosen ciphertexts by the Fujisaki and Okamoto transform, with the round as the identity | the drand time-lock specification and its reference implementation |
| The element raised to a secret power depends only on the round and the network's public key, so it can be computed once per ballot | the same specification |
| The Plutus built-ins for BLS12-381 offer group operations, hashing to the groups, Miller loops and a final equality check, but no way to turn a pairing result into bytes | the Plutus built-in function list of the current protocol version |
| A message of 32 bytes is enough for a vote: a choice, an amount and a salt | the ballot's design |

## First: what a voter can do without a proof

Cheapest, and it may make the rest unnecessary.

1. Write, in Lean, the ballot's reveal stage with votes that may never open, and the
   options a voter has once the round is public: reveal or withhold.
2. State, for each passing rule of the ballot (a threshold of the votes cast, a
   threshold of the electorate, a minimum turnout), which outcomes a withholding voter
   can force or prevent.
3. Take the result to the maintainer as a user story: the starting conditions, what a
   withholding voter achieves, and the decision needed.

**Decides:** if withdrawal is tolerable, the ballot uses unproven time-lock votes and
needs no key holder and no proof of encryption.

## Second: the cost of the proof

1. Write the statement the voter proves: the sealed vote is the time-lock encryption,
   to the ballot's round, of the vote and salt behind the public commitment.
2. Build it as a circuit in Rust with arkworks, over the field the Cardano verifier
   uses, with the round's element as a public constant.
3. Measure constraints, proving time and peak memory on a stated machine, with the exact
   command. Measure the arithmetic over the foreign field alone first, so that a hopeless
   cost is known within a day.
4. Look for constructions that avoid the foreign-field work, and record each with why it
   does or does not fit Cardano's verifier.

**Decides:** if a voter can prove a vote on ordinary hardware in reasonable time, the
ballot uses proven time-lock votes.

## Third: the round on chain

1. Confirm that no design here needs the chain to decrypt.
2. Measure the cost of a Plutus validator checking a round signature, in case a design
   needs to know that the round was published.

**Decides:** whether the ballot's close depends on the published round or only on the
deadline.

## Outside this repository

The ballot itself, its rules and its contracts belong to `cardano-secret-ballot`. A
finding here that changes the ballot is taken there as a decision for the maintainer.
