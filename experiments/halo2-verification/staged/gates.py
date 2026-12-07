"""Factor the fixed verification-key gate polynomials over the BLS12-381 scalar field."""

import ast
from collections import Counter
from functools import reduce

PRIME = 0x73EDA753299D7D483339D80809A1D80553BDA402FFFE5BFEFFFFFFFF00000001


def expand(node):
    if isinstance(node, ast.Constant):
        return {(): node.value}
    if isinstance(node, ast.Name):
        if node.id == "scalarZero":
            return {}
        if node.id == "scalarOne":
            return {(): 1}
        return {(node.id,): 1}
    op = node.func.id
    terms = [expand(x) for x in node.args]
    if op == "from_int":
        return terms[0]
    if op == "neg":
        return {m: -c % PRIME for m, c in terms[0].items()}
    result = Counter()
    if op == "add":
        for term in terms:
            result.update(term)
    elif op == "mul":
        for a, k in terms[0].items():
            for b, c in terms[1].items():
                result[tuple(sorted(a + b))] += k * c
    else:
        raise ValueError(f"unsupported gate operation {op}")
    return {m: c % PRIME for m, c in result.items() if c % PRIME}


def product(factors):
    return reduce(lambda a, b: f"mul({a},{b})", factors)


def factor(p):
    if not p:
        return "scalarZero"
    if len(p) == 1:
        ((variables, c),) = p.items()
        if c > PRIME // 2:
            return f"neg({factor({variables: PRIME - c})})"
        factors = list(variables)
        if c != 1 or not factors:
            factors.append(f"from_int({hex(c)})")
        return product(factors)
    # Choose the variable used by the most monomials; expose one shared multiply.
    counts = Counter(v for m in p for v in sorted(set(m)))
    v = max(counts, key=lambda x: (counts[x], x))
    with_v, without_v = {}, {}
    for m, c in p.items():
        variables = list(m)
        if v in variables:
            variables.remove(v)
            with_v[tuple(variables)] = c
        else:
            without_v[m] = c
    group = product([v, factor(with_v)])
    return f"add({group},{factor(without_v)})" if without_v else group


def factored_gate(expr):
    original = expand(ast.parse(expr.strip(), mode="eval").body)
    compact = factor(original)
    if expand(ast.parse(compact, mode="eval").body) != original:
        raise ValueError("factoring changed a gate polynomial")
    return compact
