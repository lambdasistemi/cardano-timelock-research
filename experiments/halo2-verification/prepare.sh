#!/usr/bin/env bash
set -euo pipefail
source_dir=$(cd "$(dirname "$0")" && pwd)
work=$(git -C "$source_dir" rev-parse --show-toplevel)/target/verification
mkdir -p "$work"
checkout() {
    local repo=$1 dir=$2 revision=$3
    if [[ ! -d "$dir/.git" ]]; then
        git init -q "$dir"
        git -C "$dir" fetch -q --depth=1 "https://github.com/$repo.git" "$revision"
        git -C "$dir" checkout -q --detach FETCH_HEAD
    fi
    [[ $(git -C "$dir" rev-parse HEAD) == "$revision" ]]
}

gen=$work/generator
eval_repo=$work/evaluation
checkout input-output-hk/plutus-halo2-verifier-gen "$gen" b95783e64082185f8cbffcf070df2358bab4275b
checkout lambdasistemi/cardano-verifiable-encryption "$eval_repo" 5669e42b1baf9a110aa84f3e54bff580bf997c79

for patch in "$source_dir/emit-example.patch" "$source_dir/multiplication-domain.patch"; do
    if ! git -C "$gen" apply --reverse --check "$patch" 2>/dev/null; then
        git -C "$gen" apply "$patch"
    fi
done
cp "$source_dir/Cargo.lock" "$gen/"
cp "$source_dir/emit_retained.rs" "$gen/examples/"
mkdir -p "$eval_repo/onchain-evaluation/examples"
cp "$source_dir/measure_mint.rs" "$eval_repo/onchain-evaluation/examples/"
cargo build --manifest-path "$gen/Cargo.toml" --locked --release --jobs 8 --bin estimate --example bls12381 --example simple_mul --example emit_retained
cargo build --manifest-path "$eval_repo/Cargo.toml" --locked --release --jobs 8 \
    -p verifiable-encryption-onchain-evaluation --example measure_mint
