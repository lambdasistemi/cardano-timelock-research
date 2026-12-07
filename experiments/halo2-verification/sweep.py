"""Price the inner commitment fold and final pairing for each estimated layout."""

import json
import re
import subprocess
import sys
from pathlib import Path


def estimate(binary, label, flags, model):
    command = [binary, *flags.split()]
    report = subprocess.check_output(command, text=True)
    terms = sum(json.loads(re.search(r"MSM sizes:\s*(\[.*\])", report)[1]))
    proof = int(re.search(r"proof:\s*(\d+) bytes", report)[1])
    key = int(re.search(r"vk:\s*(\d+) bytes", report)[1])
    # Zero-based Plutus V3 ParamName order. Each inner-fold term uses G1 add,
    # scalarMul and uncompress. Use only the intercept of scalarMul.
    steps = terms * (model[197] + model[208] + model[211]) + 2 * model[231] + model[229]
    print(f"{label}\t{flags}\t{proof}\t{key}\t{terms}\t{steps}")


if __name__ == "__main__":
    binary, snapshot = sys.argv[1:]
    model = json.loads(Path(snapshot).read_text())["cost_models"]["PlutusV3"]
    print("layout\targuments\tproof_bytes\tvk_bytes\topening_terms\tpartial_steps")
    estimate(binary, "narrow", "--pi 8 --native --nr-pow2 1", model)
    estimate(binary, "G1 example", "--pi 4 --ci --bls12-381", model)
    for count in (2, 8, 16, 32):
        estimate(
            binary,
            f"curve and hash, {count} range columns",
            f"--pi 8 --bls12-381 --sha256 --nr-pow2 {count}",
            model,
        )
    estimate(
        binary,
        "extra columns",
        "--pi 8 --bls12-381 --sha256 --nr-pow2 16 --nb-advice 32 --nb-fixed 8",
        model,
    )
