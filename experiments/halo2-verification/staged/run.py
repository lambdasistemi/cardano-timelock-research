"""Generate, build and evaluate a fresh staged verifier from the retained vote proof."""

import argparse
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent))
from measure import WORK, GEN, run

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("directory", type=Path)
parser.add_argument("fixture", choices=["eight", "all"])
args = parser.parse_args()
out = args.directory.resolve()
out.mkdir()
fixture_dir = HERE.parent / "fixtures/vote"
fixture = fixture_dir / (args.fixture + ".hex")
print("CPU affinity", sorted(os.sched_getaffinity(0)), flush=True)
archive = subprocess.check_output(
    ["git", "-C", GEN, "archive", "HEAD", "aiken-verifier", "plinth-verifier"]
)
subprocess.run(["tar", "-x", "-C", out], input=archive, check=True)
run(
    out,
    "emit",
    [
        GEN / "target/release/examples/emit_retained",
        "vote",
        fixture_dir / "verification-key.bin",
        fixture,
    ],
    out,
)
app = out / "stages"
run(
    out,
    "split",
    [
        sys.executable,
        HERE / "generate.py",
        out / "aiken-verifier/aiken_halo2",
        app,
        fixture,
    ],
    out,
)
run(out, "witnesses", ["aiken", "check", "-m", "collect_states"], app)
(out / "witnesses.out").rename(app / "check.json")
run(out, "compile", ["aiken", "build", "-t", "silent"], app)
run(
    out,
    "transactions",
    [
        WORK / "evaluation/target/release/examples/staged",
        app,
        HERE.parent / "preprod-330.json",
        fixture,
    ],
    out,
)
