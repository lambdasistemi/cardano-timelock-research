# Cardano time-lock research

Can a Cardano ballot seal its votes until a deadline without anyone holding a key?

## The story

A ballot on Cardano lets DReps vote while hiding the direction and amount of each vote
until the close, so that nobody can follow the trend. After the close every vote opens
next to its DRep and a contract counts the votes on chain.

Something must open the votes at the close. The simplest design names a key holder, who
receives the votes sealed to its key and releases the key after the deadline. That key
holder can read every vote while voting is open, and can refuse to release the key. It is
a party the design would rather not have.

[drand](https://drand.love) is a public randomness network run by independent
organisations. Every few seconds a threshold of them jointly signs the round number.
Time-lock encryption seals a message to a future round: the signature of that round is
the decryption key, and nobody holds it before the network publishes it. Sealing votes
to the round after the deadline removes the key holder: nobody can read early, nobody
can withhold.

This repository decides whether that can work, and at what cost, before the ballot
depends on it. The ballot is designed in
[cardano-secret-ballot](https://github.com/lambdasistemi/cardano-secret-ballot), and the encryption it would replace
comes from
[cardano-verifiable-encryption](https://github.com/lambdasistemi/cardano-verifiable-encryption).

## The questions

```mermaid
flowchart TB
  q1["Can a vote be proven<br/>to open at the round?"]
  q2["If it is not proven,<br/>what can a voter do?"]
  q3["What must the chain<br/>check about the round?"]
  a1["Proven time-lock votes:<br/>no key holder, every vote opens"]
  a2["Unproven time-lock votes:<br/>no key holder, a voter may withdraw"]
  a3["Key holder"]
  q1 -- "affordable" --> a1
  q1 -- "too expensive" --> q2
  q2 -- "tolerable" --> a2
  q2 -- "not tolerable" --> a3
  q3 --> a1
  q3 --> a2
```

1. **The cost of proving a sealed vote opens at the round.** The voter would prove, in
   zero knowledge, that the sealed vote is a correct time-lock encryption of the vote
   behind its public commitment. The encryption raises a public element, fixed by the
   round, to a secret power, in arithmetic over a different field than the circuit's.
   Measure, with a Rust prototype on arkworks, the constraints, the proving time and the
   memory, and compare them with what a voter can run.
2. **What a voter can do when nothing proves the vote opens.** Each vote carries a
   commitment, and a reveal is accepted only when it matches. A voter who sealed
   something that does not open, or who keeps their own reveal back, cannot be forced
   open. Every honest vote opens at the round, so such a voter sees the other votes and
   then decides whether their own counts. They cannot change it, only withdraw it. State
   this exactly, say what it lets a voter achieve under each passing rule, and decide
   whether it is tolerable.
3. **What the chain must check about the round.** Reveals are checked against
   commitments, so the chain may not need the round at all. A contract cannot decrypt a
   time-locked vote itself: the pairing built-ins of Plutus compare pairing results but
   do not turn one into bytes to hash, and decryption hashes one. Confirm both, and
   measure the cost of checking a round signature on chain in case a design needs it.

## Status

Planning. The [research plan](docs/research-plan.md) lists the facts to confirm, the
experiments and what each answer decides.
