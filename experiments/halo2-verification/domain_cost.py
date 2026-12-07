"""Generate Aiken tests for the emitted x^(2^k - 1) * x expression at fixed x."""

from pathlib import Path
import sys

modulus = int("73eda753299d7d483339d80809a1d80553bda402fffe5bfeffffffff00000001", 16)
x = int("2452ac92f8e394549b275d5745fc827a2a27aa2a10d352cf959af9545ca9c8b7", 16)
tests = ["use aiken/crypto/bls12_381/scalar.{from_int, mul, scale}\n"]
for k in range(16, 25):
    n = 2**k
    tests.append(f"""test k{k}() {{
  let x = from_int({x})
  mul(scale(x, {n} - 1), x) == from_int({pow(x, n, modulus)})
}}
""")
Path(sys.argv[1]).write_text("\n".join(tests))
