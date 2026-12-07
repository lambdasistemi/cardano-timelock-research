"""Generate, build and evaluate a fresh staged verifier from the retained vote proof."""

import argparse
import json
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
parser.add_argument("fixture", choices=["eight", "all", "second"])
parser.add_argument("--cache-proof", action="store_true")
parser.add_argument("--skip-identities", action="store_true")
parser.add_argument("--share-gates", action="store_true")
parser.add_argument("--round-table", action="store_true")
parser.add_argument("--pack-openings", action="store_true")
parser.add_argument("--either-source", action="store_true")
parser.add_argument("--publication-ids", action="store_true")
args = parser.parse_args()
options = [
    option
    for option, active in [
        ("--cache-proof", args.cache_proof),
        ("--skip-identities", args.skip_identities),
        ("--share-gates", args.share_gates),
        ("--round-table", args.round_table),
        ("--pack-openings", args.pack_openings),
        ("--either-source", args.either_source),
    ]
    if active
]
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
        "-B",
        HERE / "generate.py",
        out / "aiken-verifier/aiken_halo2",
        app,
        fixture,
        *options,
    ],
    out,
)
if args.round_table:
    results = json.loads(
        run(out, "rotations", ["aiken", "check", "-m", "rotation_"], app)
    )
    assert results["summary"]["passed"] == results["summary"]["total"] == 3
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
        *(["--cache-proof"] if args.cache_proof else []),
        *(["--either-source"] if args.either_source else []),
        *(["--publication-ids"] if args.publication_ids else []),
        *(["--second-voter"] if args.fixture == "second" else []),
    ],
    out,
)
