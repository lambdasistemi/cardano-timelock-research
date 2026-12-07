#!/usr/bin/env bash
# Build the proof-producing driver in a private copy of the measured circuit.
set -euo pipefail
exp=$(cd "$(dirname "$0")" && pwd)
work=$(git -C "$exp" rev-parse --show-toplevel)/target/verification
prover=${1:?pass the circuit checkout experiments/halo2-voter-proof directory}
dst=$work/voter-proof
mkdir -p "$dst"
cp -R "$prover/src" "$dst/"
# The generator dependency provides the same transcript used in verification.
sed '/^\[dependencies\]/a anyhow = "1"\nplutus-halo2-verifier-gen = { path = "../generator" }' \
    "$prover/Cargo.toml" > "$dst/Cargo.toml"
patch --silent --output="$dst/Cargo.lock" "$exp/Cargo.lock" "$exp/prover-lock.patch"
cp "$exp/prove_statement.rs" "$dst/src/bin/cardano.rs"
cargo build --manifest-path "$dst/Cargo.toml" --locked --release --jobs 8 --bin measure --bin cardano
