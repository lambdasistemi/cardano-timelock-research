"""Run once per CPU affinity, with fresh test setup and a separate output directory."""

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
    directory = Path(sys.argv[1]).resolve()
    directory.mkdir()  # A fresh run includes generation of test-only KZG parameters.
    archive = subprocess.check_output(
        ["git", "-C", GEN, "archive", "HEAD", "aiken-verifier"]
    )
    subprocess.run(["tar", "-x", "-C", directory], input=archive, check=True)
    print("logical CPUs:", sorted(os.sched_getaffinity(0)), flush=True)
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
    run(directory, "generate", [GEN / "target/release/examples/bls12381"], directory)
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
    measure_domain(directory)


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
