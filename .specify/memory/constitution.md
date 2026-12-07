# Cardano time-lock research constitution

This repository answers whether votes can be sealed until a deadline with no key holder,
and at what cost. Its products are findings that a design can rely on, not software that
users run.

## 1. A finding carries its evidence

Every finding states the claim, the evidence, the exact command or source that produced
it, the revision measured and the machine it ran on. A number without its command is not
a finding.

**Check.** Rerun the command at the recorded revision and compare.

## 2. Negative answers are findings

An experiment that shows a path does not work is recorded with the same care as one that
works, with the reason and what would have to change for it to work.

**Check.** Each closed path has a page under `docs/findings/`.

## 3. Lean states what a protocol allows

A claim about what a voter, a key holder or an observer can achieve is stated in Lean,
with the premises it rests on. A proof establishes properties of the model; whether the
model is right is checked against the ballot's design.

**Check.** No `sorry` in a result that a finding relies on, and `#print axioms` shows
only standard axioms.

## 4. Prototypes are measured, not shipped

Prototype circuits and validators exist to be measured. They are written in Rust with
arkworks and in Aiken, the languages of the ballot, so that a result carries over. They
are not released.

**Check.** A prototype that a finding relies on builds from a clean checkout with Nix.

## 5. Write for the reader

Use plain language. Open each page with the question it answers. Name things by what
they are, and avoid coined abbreviations. Show structures with diagrams.

## 6. Deliver through reviewed pull requests

All changes to `main` go through pull requests with signed commits, Conventional Commit
messages and merge commits.

**Version 1.0.0** · Drafted 2026-12-07
