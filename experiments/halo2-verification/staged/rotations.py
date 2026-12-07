"""Generate interpolation for the rotation sets from the pinned verification key."""

from math import prod
import re
from gates import PRIME, product


def rotation_table(key, points):
    omega = int(re.search(r"pub const omega:.*?from_int\( (0x\w+) \)", key)[1], 16)
    blind = int(re.search(r"pub const blinding_factors: Int = (\d+)", key)[1])
    exponents = {"x_current": 0, "x_prev": -1, "x_next": 1, "x_last": -(1 + blind)}
    groups = [part.split(",") for part in re.findall(r"\[([a-z0-9_,]+)\]", points)]
    assert list(map(len, groups)) == [1, 2, 2, 3, 3]
    rotations = {k: pow(omega, n, PRIME) for k, n in exponents.items()}
    assert len(set(rotations.values())) == len(rotations)
    defs = []

    def define(name, value):
        defs.append(f"let {name} = {value}")

    for k, r in rotations.items():
        define(f"d_{k}", f"sub(x3,mul(x,from_int({hex(r)})))")
    inverse_names = ["ix", *("inv_" + k for k in rotations)]
    denominators = ["x", *("d_" + k for k in rotations)]
    defs.append(
        f"expect [{','.join(inverse_names)}] = batch_inverses([{','.join(denominators)}])"
    )
    for k in rotations:
        define("u_" + k, f"mul(d_{k},ix)")
    for i, group in enumerate(groups):
        terms = []
        for j, k in enumerate(group):
            others = [l for l in group if l != k]
            weight = pow(prod(rotations[k] - rotations[l] for l in others), -1, PRIME)
            factors = [f"y_{i}_{j}", *("u_" + l for l in others)]
            if weight != 1:
                factors.append(f"from_int({hex(weight)})")
            terms.append(product(factors))
        total = terms[0]
        for term in terms[1:]:
            total = f"add({total},{term})"
        define(
            f"term_{i}", product([f"sub(q_{i},{total})", *("inv_" + k for k in group)])
        )
    accumulator = "from_int(0)"
    for i in reversed(range(len(groups))):
        accumulator = f"add(mul({accumulator},x2),term_{i})"
    y_pattern = (
        "["
        + ",".join(
            "[" + ",".join(f"y_{i}_{j}" for j in range(len(g))) + "]"
            for i, g in enumerate(groups)
        )
        + "]"
    )
    q_pattern = "[" + ",".join(f"q_{i}" for i in range(len(groups))) + "]"
    zero_points = (
        "[" + ",".join("[" + ",".join("x" for _ in g) + "]" for g in groups) + "]"
    )
    output = """use aiken/crypto/bitwise.{State}
use aiken/crypto/bls12_381/scalar.{Scalar, add, sub, mul, from_int}
use lagrange.{batch_inverses}
use halo2_kzg.{compute_f_eval}

pub fn evaluate(x: State<Scalar>, x2: State<Scalar>, x3: State<Scalar>,
  evals: List<List<State<Scalar>>>, qs: List<State<Scalar>>) -> State<Scalar> {
"""
    output += f"if x == from_int(0) {{ compute_f_eval({zero_points},evals,x2,x3,qs) }} else {{\n"
    output += f"expect {y_pattern} = evals\nexpect {q_pattern} = qs\n"
    output += "\n".join(defs + [accumulator, "}", "}"])
    # Directly compare against the original routine, including the coincident-point case.
    upstream_points = (
        "["
        + ",".join(
            "[" + ",".join(f"mul(x,from_int({hex(rotations[k])}))" for k in g) + "]"
            for g in groups
        )
        + "]"
    )
    evals = (
        "["
        + ",".join(
            "[" + ",".join(f"from_int({10 * i + j + 1})" for j in range(len(g))) + "]"
            for i, g in enumerate(groups)
        )
        + "]"
    )
    output += f"""
fn agrees(a: Int,b: Int) {{
 let x=from_int(a)
 let x2=from_int(17)
 let x3=from_int(b)
 let evals={evals}
 let qs=[from_int(8),from_int(2),from_int(0),from_int(7),from_int(6)]
 evaluate(x,x2,x3,evals,qs) == compute_f_eval({upstream_points},evals,x2,x3,qs)
}}
test rotation_distinct_points() {{ agrees(7,11) && agrees(1,2) && agrees(3,0) }}
test rotation_coincident_points() {{ agrees(0,13) }}
test rotation_pole() fail {{ agrees(5,5) }}
"""
    return output
