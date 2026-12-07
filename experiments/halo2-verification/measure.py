"""Run once per CPU affinity, with fresh test setup and a separate output directory."""

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

SOURCE = Path(__file__).resolve().parent
WORK = SOURCE.parents[1] / "target/verification"
GEN = WORK / "generator"


def run(directory, label, command, cwd):
    start = time.monotonic()
    with (directory / (label + ".out")).open("wb") as out:
        proc = subprocess.Popen(command, cwd=cwd, stdout=out)
        _, status, usage = os.wait4(proc.pid, 0)
        proc.returncode = os.waitstatus_to_exitcode(status)
    print(
        json.dumps(
            dict(
                stage=label,
                seconds=round(time.monotonic() - start, 3),
                max_rss_KiB=usage.ru_maxrss,
                status=proc.returncode,
            )
        ),
        flush=True,
    )
    if proc.returncode:
        raise subprocess.CalledProcessError(proc.returncode, command)
    return (directory / (label + ".out")).read_text()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--multiplication",
        action="store_true",
        help="measure native multiplication at k=16",
    )
    mode.add_argument(
        "--statement", choices=["power", "vote"], help="verify a retained circuit proof"
    )
    parser.add_argument(
        "--fixture",
        choices=["eight", "all"],
        default="eight",
        help="select the retained proof from the specified CPU run",
    )
    args = parser.parse_args()
    directory = args.directory.resolve()
    directory.mkdir()  # A fresh run includes generation of test-only KZG parameters.
    archive = subprocess.check_output(
        ["git", "-C", GEN, "archive", "HEAD", "aiken-verifier", "plinth-verifier"]
    )
    subprocess.run(["tar", "-x", "-C", directory], input=archive, check=True)
    print("logical CPUs:", sorted(os.sched_getaffinity(0)), flush=True)
    if args.statement:
        fixtures = SOURCE / "fixtures" / args.statement
        run(
            directory,
            "generate",
            [
                GEN / "target/release/examples/emit_retained",
                args.statement,
                fixtures / "verification-key.bin",
                fixtures / (args.fixture + ".hex"),
            ],
            directory,
        )
        evaluate(directory)
        return
    estimate = GEN / "target/release/estimate"
    snapshot = SOURCE / "preprod-330.json"
    print(
        run(
            directory,
            "sweep",
            [sys.executable, SOURCE / "sweep.py", estimate, snapshot],
            directory,
        ),
        end="",
    )
    example = "simple_mul" if args.multiplication else "bls12381"
    run(directory, "generate", [GEN / "target/release/examples" / example], directory)
    if args.multiplication:
        submitter = directory / "aiken-verifier/submitter"
        proof = (submitter / "serialized_proof.hex").read_text().strip()
        inputs = (submitter / "serialized_public_input.hex").read_text().strip()
        (directory / "redeemer.hex").write_text(proof + "\n" + inputs)

    evaluate(directory)
    if not args.multiplication:
        measure_domain(directory)


def evaluate(directory):
    snapshot = SOURCE / "preprod-330.json"
    project = directory / "aiken-verifier/aiken_halo2"
    cases = json.loads(
        run(
            directory,
            "check",
            ["aiken", "check", "-t", "silent", "-m", "proof_verifier.{check_}"],
            project,
        )
    )
    assert cases["summary"]["total"] == cases["summary"]["passed"] == 4, cases[
        "summary"
    ]
    run(directory, "build", ["aiken", "build", "-t", "silent"], project)
    print(
        run(
            directory,
            "mint",
            [
                WORK / "evaluation/target/release/examples/measure_mint",
                directory,
                snapshot,
                directory / "redeemer.hex",
            ],
            directory,
        ),
        end="",
    )


def measure_domain(directory):
    project = directory / "aiken-verifier/aiken_halo2"
    subprocess.run(
        [sys.executable, SOURCE / "domain_cost.py", project / "lib/row_domain.ak"],
        check=True,
    )
    cases = json.loads(
        run(
            directory,
            "domain",
            ["aiken", "check", "-t", "silent", "-m", "row_domain.{k}"],
            project,
        )
    )
    assert cases["summary"]["total"] == cases["summary"]["passed"] == 9, cases[
        "summary"
    ]


if __name__ == "__main__":
    main()
