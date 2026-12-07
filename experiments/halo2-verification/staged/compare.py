"""Measure caching options on one retained proof. The baseline must reproduce the published ledger records."""

import argparse
import json
import os
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
cache = ["--cache-proof"]
skip = ["--skip-identities"]
factored = ["--share-gates"]
table = ["--round-table"]
pack = ["--pack-openings"]
variants = {
    "baseline": [],
    "identities": skip,
    "proof-cache": cache,
    "both": cache + skip,
    "shared-gates": cache + skip + factored,
    "round-table": cache + skip + factored + table,
    "packed-direct": skip + factored + table + pack,
    "packed-cache": cache + skip + factored + table + pack,
    "common-direct": skip + factored + table + pack + ["--either-source"],
    "common-cache": cache + skip + factored + table + pack + ["--either-source"],
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("fixture", choices=["eight", "all"])
    args = parser.parse_args()
    out = args.directory.resolve()
    out.mkdir()
    states = {}
    common_policies = {}
    for variant, options in variants.items():
        dest = out / variant
        command = [sys.executable, HERE / "run.py", dest, args.fixture, *options]
        start = time.monotonic()
        with (out / (variant + ".log")).open("wb") as log:
            proc = subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT)
            _, status, usage = os.wait4(proc.pid, 0)
            proc.returncode = os.waitstatus_to_exitcode(status)
        if proc.returncode:
            raise RuntimeError(f"{variant} failed: see {out}/{variant}.log")
        timing = dict(
            variant=variant,
            seconds=round(time.monotonic() - start, 3),
            max_rss_KiB=usage.ru_maxrss,
        )
        with (out / "time.jsonl").open("a") as f:
            print(json.dumps(timing), file=f)
        raw = (dest / "transactions.out").read_text()
        if variant == "baseline":
            assert raw == (HERE / "results" / (args.fixture + ".jsonl")).read_text()
        rows = list(map(json.loads, raw.splitlines()))
        mints = [r for r in rows if "stage" in r]
        assert [r["stage"] for r in mints] == list(range(len(mints)))
        if "--either-source" in options:
            common_policies[variant] = [r["policy_id"] for r in mints]
        assert mints[-1]["label"].startswith("Record vote")
        assert any(r.get("prior_stages_accepted") == len(mints) - 2 for r in rows)
        assert (
            sum(r.get("cache_locked", 0) - r.get("cache_released", 0) for r in mints)
            == 0
        )
        if "--cache-proof" in options:
            assert mints[0]["cache_locked"] > 0
        test = json.loads((dest / "stages/check.json").read_text())["modules"][0][
            "tests"
        ][0]
        states[variant] = test["traces"]
        with (out / "records.jsonl").open("a") as f:
            for r in rows:
                print(
                    json.dumps(dict(variant=variant, **r), separators=(",", ":")),
                    file=f,
                )
        print(variant, sum(r["fee"] for r in mints), flush=True)
    assert common_policies["common-direct"] == common_policies["common-cache"]
    for group in [
        ["baseline", "identities", "proof-cache", "both"],
        ["shared-gates", "round-table"],
        ["packed-direct", "packed-cache", "common-direct", "common-cache"],
    ]:
        assert all(states[n] == states[group[0]] for n in group)


if __name__ == "__main__":
    main()
