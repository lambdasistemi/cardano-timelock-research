#!/usr/bin/env bash
# Runs every measurement the finding page reports and prints the raw output.
#
#   nix develop . --command ./measure.sh > measurements/<date>.txt
#
# EIGHT_CORES names the eight processors that stand in for a laptop
# (default 0-7). REPETITIONS is how often each proof is timed (default 3).
set -euo pipefail
cd "$(dirname "$0")"

eight_cores=${EIGHT_CORES:-0-7}
repetitions=${REPETITIONS:-3}
measure=target/release/measure

section() { printf '\n## %s\n' "$*"; }
timed() {
  env time -f 'wall clock: %e s; peak memory of the process: %M kB' "$@" 2>&1
}

section "machine and revision"
date -u +'date: %Y-%m-%dT%H:%M:%SZ'
echo "revision: $(git rev-parse HEAD)$(git diff --quiet HEAD -- . || echo ' with uncommitted changes')"
lscpu | grep -E 'Model name|^CPU\(s\)|Thread\(s\) per core|Core\(s\) per socket'
echo "processors available to this run: $(nproc)"
echo "processors in the eight-core runs ($eight_cores): $(taskset -c "$eight_cores" nproc)"
free -g | sed -n 1,2p
echo "load average: $(cut -d' ' -f1-3 /proc/loadavg)"
uname -sr
rustc --version
cargo --version
grep -A1 -E 'name = "(midnight-[a-z-]+|blst|tlock)"' Cargo.lock | grep -E 'name|version' | paste - - | sed 's/name = //; s/version = //'

section "build and tests"
cargo build --release --locked 2>&1 | tail -1
cargo test --release --locked 2>&1 | grep -E '^test |^test result'

section "rows used by single operations of the emulated base field"
target/release/row_costs

for statement in power vote; do
  for window in 4 5 6; do
    section "shape: $statement, window width $window, 4 range-check columns"
    "$measure" "$statement" shape "$window" 4
  done
done
section "shape: vote, window width 5, 2 range-check columns"
"$measure" vote shape 5 2

for statement in power vote; do
  section "keys: $statement, window width 5, 4 range-check columns"
  timed "$measure" "$statement" keys 5 4 | grep -Ev 'rows|columns|argument|degree|queries|point sets|cost model|size parameter'
  ls -l "target/measure/$statement-window-5-columns-4" | awk 'NR>1 {print $5 " bytes  " $9}'

  for run in $(seq "$repetitions"); do
    section "prove: $statement, eight processors ($eight_cores), run $run"
    timed taskset -c "$eight_cores" "$measure" "$statement" prove 5 4
  done
  for run in $(seq "$repetitions"); do
    section "prove: $statement, every available processor, run $run"
    timed "$measure" "$statement" prove 5 4
  done
done

section "a vote whose sigma drand's sampling rejects"
timed "$measure" vote reject 5 4

section "keys and proof: vote, window width 5, 2 range-check columns, eight processors ($eight_cores)"
timed "$measure" vote keys 5 2 | grep -Ev 'rows|columns|argument|degree|queries|point sets|cost model|size parameter'
timed taskset -c "$eight_cores" "$measure" vote prove 5 2
