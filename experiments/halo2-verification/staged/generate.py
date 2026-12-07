"""Split the pinned vote verifier. Each stage appends fixed-width fields to an authenticated byte string."""

import argparse
import ast
import hashlib
import itertools
from rotations import rotation_table
from gates import factored_gate
import re
import shutil
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
for argument in ("src", "dest", "fixture"):
    parser.add_argument(argument, type=Path)
parser.add_argument("--cache-proof", action="store_true")
parser.add_argument("--skip-identities", action="store_true")
parser.add_argument("--share-gates", action="store_true")
parser.add_argument("--round-table", action="store_true")
parser.add_argument("--pack-openings", action="store_true")
parser.add_argument("--either-source", action="store_true")
args = parser.parse_args()
if args.pack_openings and not args.share_gates:
    parser.error("packing uses the factored gate layout")
src, dest, fixture = args.src, args.dest, args.fixture
dest.mkdir(parents=True, exist_ok=True)
for path in ["aiken.toml", "aiken.lock"]:
    shutil.copy(src / path, dest / path)
lib = dest / "lib"
validators = dest / "validators"
for path in (lib, validators):
    path.mkdir(exist_ok=True)
for name in [
    "bls_utils",
    "lagrange",
    "halo2_kzg",
    "omega_rotations",
    "transcript",
    "verifier_key",
]:
    shutil.copy(src / "lib" / (name + ".ak"), lib)
original = (src / "lib/proof_verifier.ak").read_text().split("test check_")[0]
assert (
    hashlib.sha256(original.encode()).hexdigest()
    == "a1422ec39dc50d04dd3cbc18d831a57e72bca3d6858c374edbc3b9061e570356"
)
imports = original.split("pub fn verifier(")[0]
imports += """
use aiken/builtin
use aiken/collection/list
use aiken/crypto/bls12_381/scalar.{from_bytes, from_bytes_little_endian, to_bytes}
use halo2_kzg.{compute_f_eval}
use transcript.{Transcript}
"""
words = fixture.read_text().splitlines()
assert [len(w) // 2 for w in words] == [7376, 48] + [32] * 12
identity = "c0" + "00" * 47
assert words[1] == identity
# A different verification key or transcript schedule must be reviewed before reuse.
key = (src / "lib/verifier_key.ak").read_bytes()
assert (
    hashlib.sha256(key).hexdigest()
    == "2b33ed6e2ff1b5aad7908361598f570b59868de191dc66a552d8de71e4cd95da"
)
names = []
length = 0
declarations = {}


def declare(name, expr):
    declarations[name] = "let " + name + " = " + expr


def slot(name, offset, width, scalar=True):
    expr = f"builtin.slice_bytearray({offset}, {width}, old)"
    declare(name, f"from_bytes({expr})" if scalar else expr)


def cross(name, width=32):
    global length
    slot(name, length, width, width == 32)
    length += width


def concat(items):
    return (
        "builtin.append_bytearray(" + items[0] + ", " + concat(items[1:]) + ")"
        if len(items) > 1
        else items[0]
    )


def emit(label, body, helpers=""):
    module = f"step_{len(names):02d}"
    names.append((module, label))
    (lib / (module + ".ak")).write_text(
        imports
        + helpers
        + "\npub fn advance(words: List<ByteArray>, old: ByteArray) -> ByteArray {\n"
        "expect [proof, ci_1, ..inputs] = words\n" + body + "\n}\n"
    )


# Use exactly the upstream order and widths, compacting repeated reads into loops.
schedule = re.findall(
    r"let \((\w+), (?:transcript|_)\) =\s*(read_scalar|read_point|squeeze_challenge)\(transcript\)",
    original,
)
body = f'''expect builtin.length_of_bytearray(proof) == 7376
expect ci_1 == #"{identity}"
expect list.length(inputs) == 12
expect list.all(inputs, fn(b) {{ builtin.length_of_bytearray(b) == 32 && builtin.bytearray_to_integer(True,b) < field_prime }})
let t = common_scalar(from_int(12), common_g1(ci_1, construct_transcript(proof, transcript_rep)))
let t = list.foldl(inputs, t, fn(b, t) {{ common_scalar(from_bytes(b), t) }})
'''
offset = 0
challenges = []
for op, runs in itertools.groupby(schedule, key=lambda x: x[1]):
    group = list(runs)
    if op == "squeeze_challenge":
        for name, _ in group:
            body += f"let ({name}, t) = squeeze_challenge(t)\n"
            challenges.append(name)
            cross(name)
    else:
        width = 32 if op == "read_scalar" else 48
        for name, _ in group:
            expr = f"builtin.slice_bytearray({offset}, {width}, proof)"
            declare(name, f"from_bytes_little_endian({expr})" if width == 32 else expr)
            offset += width
        body += f"let t = absorb(t, {width}, {len(group)})\n"
assert offset == 7376
emit(
    "Transcript",
    body
    + 'expect t.remaining_proof == #""\n'
    + concat(["to_bytes(" + n + ")" for n in challenges]),
    """
fn absorb(t: Transcript, width: Int, count: Int) -> Transcript {
  if count == 0 { t } else {
    let b = builtin.slice_bytearray(0,width,t.remaining_proof)
    absorb(Transcript { remaining_proof: bytearray.drop(t.remaining_proof,width),
      accumulated_for_hash: builtin.append_bytearray(t.accumulated_for_hash, builtin.cons_bytearray(1,b)) }, width, count - 1)
  }
}
""",
)


# Reuse the generated field equations and emit their dependency closure at each boundary.
def all_declarations(start, end):
    section = original.split(start, 1)[1].split(end, 1)[0]
    section = re.sub(r"//[^\n]*", "", section)
    for m in re.finditer(
        r"(?ms)^\s*(let|expect)\s+([^=]+?)\s*=\s*(.*?)(?=^\s*(?:let|expect)\s+|\Z)",
        section,
    ):
        kind, lhs, rhs = m.groups()
        text = f"{kind} {lhs.strip()} = {rhs.strip()}"
        for n in re.findall(r"\b[a-zA-Z_]\w*\b", lhs):
            if n not in ("Some", "_"):
                declarations[n] = text


all_declarations("let (pi_term, _) =  read_point(transcript)", "let commitment_data")
for i in range(1, 13):
    declare(f"i_{i}", f"from_bytes(at(inputs,{i - 1}))")
for n in [
    "scalarZero",
    "scalarOne",
    "scalarDelta",
    "xn_minus_one",
    "xn",
    "rotations_for_instances",
    "lagrange_polynomial_instances",
    "instance_eval_2",
]:
    declarations[n] = re.search(r"let " + n + r" = [^\n]+", original)[0]
for i in range(1, 5):
    n = f"vanishing_split_{i}"
    declarations[n] = declarations[n].replace("= ", "= decompress(") + ")"
declare(
    "vanishing_g",
    "compress(addG1(scaleG1(hCommitment3,xn_minus_one),vanishing_split_1))",
)


def dependencies(body):
    emitted = set()
    lines = []

    def visit(text):
        for name in re.findall(r"\b\w+\b", text):
            if name in declarations:
                line = declarations[name]
                if line not in emitted:
                    emitted.add(line)
                    visit(line.split("=", 1)[1])
                    lines.append(line)

    visit(body)
    return "\n".join(lines + [body])


at = """
fn at(xs: List<ByteArray>, i: Int) -> ByteArray {
  expect Some(b) = list.at(xs,i)
  b
}
"""
declare("fold_start", "from_int(0)")


# Shared subexpressions occur frequently in the generated non-native arithmetic gates.
# Naming them before compilation avoids duplicating large gate polynomials.
def share_calls(expr, known):
    tree = ast.parse(expr.strip(), mode="eval").body
    lines = []

    def lower(node):
        if not isinstance(node, ast.Call):
            return ast.unparse(node)
        args = [lower(a) for a in node.args]
        call = node.func.id + "(" + ", ".join(args) + ")"
        if call not in known:
            name = "shared_" + str(len(known))
            known[call] = name
            lines.append("let " + name + " = " + call)
        return known[call]

    result = lower(tree)
    return lines, result


boundaries = (
    [22, 28, 34, 40, 53, 88]
    if args.share_gates
    else [12, 22, 28, 31, 34, 37, 40, 53, 88]
)
start = 1
for end in boundaries:
    statements = []
    shared = {}
    for i in range(start, end + 1):
        eq = declarations[f"expression{i}"].split("=", 1)[1].strip()
        if eq.startswith("gate_eq"):
            expr = declarations[eq].split("=", 1)[1]
            if args.share_gates:
                lines, result = share_calls(factored_gate(expr), shared)
                statements.extend(lines)
                statements.append("let item = " + result)
            else:
                lines, result = share_calls(expr, {})
                statements.append(
                    "let item = {\n" + "\n".join(lines) + "\n" + result + "\n}"
                )

        else:
            statements.append("let item = " + eq)
        statements.append("let acc = add(mul(acc,y),item)")
    body = dependencies(
        "let acc = fold_start\n"
        + "\n".join(statements)
        + "\nbuiltin.append_bytearray(old,to_bytes(acc))"
    )
    emit(f"Equations {start}-{end}", body, at)
    cross("fold_start")
    start = end + 1
declare("hEval", "fold_start")
assert re.findall(
    r"expression(\d+)", re.search(r"let hEval = (.+)", original)[1]
) == list(map(str, range(1, 89)))

# For each opening set, retain its compressed point sum and each scalar evaluation sum.
section = original.split("let commitment_data = ", 1)[1].split("let point_sets", 1)[0]
groups = ast.literal_eval(re.sub(r"\b(\w+)\b", r"'\1'", section.strip()))
assert list(map(len, groups)) == [69, 10, 8, 11, 5]
known_identities = set(
    re.findall(
        r'pub const ([fp]\d+_commitment): ByteArray = #"' + identity + '"', key.decode()
    )
)
assert sum(point in known_identities for group in groups for point, _ in group) == 9
for group_no, group in enumerate(groups):
    arity = len(group[0][1])
    cuts = (
        [0, 36, 64, 69]
        if args.pack_openings and group_no == 0
        else [*range(0, len(group), 32), len(group)]
    )
    for start, stop in zip(cuts, cuts[1:]):
        part = group[start:stop]
        exprs = []
        for point, evals in part:
            assert len(evals) == arity
            # Only key constants can take the shortcut. Each row still advances its power and scalar sums.
            encoded_point = (
                '#""' if args.skip_identities and point in known_identities else point
            )
            exprs.append("(" + encoded_point + ", [" + ", ".join(evals) + "])")
        initial = "zero" if not start else f"decompress(sum_g_{group_no})"
        sums = ", ".join(
            [
                "from_int(0)" if not start else f"sum_s_{group_no}_{i}"
                for i in range(arity)
            ]
        )
        body = f"""let rows = [{", ".join(exprs)}]
let (point, sums, _) = list.foldl(rows, ({initial}, [{sums}], scale(x1,{start})),
  fn(row, acc) {{
    let (p, es) = row
    let (point, sums, power) = acc
    (addG1(point,scaleG1(decompress(p),power)), list.map2(sums,es,fn(a,e) {{add(a,mul(e,power))}}), mul(power,x1))
  }})
list.foldl(sums, builtin.append_bytearray(old,compress(point)), fn(s,b) {{builtin.append_bytearray(b,to_bytes(s))}})"""
        if args.skip_identities and any(point in known_identities for point, _ in part):
            body = body.replace(
                "addG1(point,scaleG1(decompress(p),power))",
                'if p == #"" { point } else { addG1(point,scaleG1(decompress(p),power)) }',
            )
        emit(
            f"Opening set {group_no + 1}, terms {start + 1}-{start + len(part)}",
            dependencies(body),
            at,
        )
        cross(f"sum_g_{group_no}", 48)
        for i in range(arity):
            cross(f"sum_s_{group_no}_{i}")
# Same interpolation, final opening terms and pairing as the pinned verifier.
points = re.search(r"let point_sets = (\[.*\])", original)[1]
q = (
    "["
    + ", ".join(
        "[" + ", ".join(f"sum_s_{g}_{i}" for i in range(len(group[0][1]))) + "]"
        for g, group in enumerate(groups)
    )
    + "]"
)
proof_q = "[" + ", ".join(f"q_eval_on_x3_{i}" for i in range(1, 6)) + "]"
final = f"""let fp = compute_f_eval({points}, {q}, x2, x3, {proof_q})
let ps = powers(6,x4)
let v = inner_product(ps,list.concat({proof_q},[fp]))
let combined = list.foldl(list.zip([{", ".join(f"sum_g_{g}" for g in range(5))},f_commitment],ps),zero,
  fn(pair,acc) {{ let (p,s) = pair
    addG1(acc,scaleG1(decompress(p),s)) }})
let right = addG1(combined,addG1(scaleG1(decompress(neg_g1_generator),v),scaleG1(decompress(pi_term),x3)))
expect final_exponentiation(miller_loop(decompress(pi_term),g2_const),miller_loop(right,generatorG2))
#"" """
if args.round_table:
    (lib / "round_table.ak").write_text(rotation_table(key.decode(), points))
    final = final.replace(
        f"compute_f_eval({points}, {q}, x2, x3, {proof_q})",
        f"round_table.evaluate(x,x2,x3,{q},{proof_q})",
    )
emit(
    "Final pairing",
    dependencies(final),
    ("use round_table\n" if args.round_table else "") + at,
)

emit("Record vote (ballot acceptance fixture)", '#""')
# The archive unlocks after the fixture deadline with the seed owner's signature.
deadline_slot = 37_120_000
deadline_ms = 1_655_769_600_000 + (deadline_slot - 86_400) * 1000
native_prefix = (
    bytes.fromhex("0082018282041a")
    + deadline_slot.to_bytes(4, "big")
    + bytes.fromhex("8200581c")
).hex()
# Combine consecutive pieces when the resulting published script and its mint both fit.
pieces = names
names = []
layout = [
    [0, 1, 2, 3],
    [4],
    [5],
    [6],
    [7, 8],
    [9, 10],
    [11, 12],
    [13, 14, 15],
    [16, 17],
    [18],
]
if args.share_gates:
    layout = [[0, 1, 2], [3], [4, 5], [6, 7], [8, 9], [10, 11, 12], [13, 14], [15]]
if args.pack_openings:
    layout = [[0, 1, 2], [3], [4, 5], [6, 7], [8, 9, 10], [11, 12, 13, 14], [15]]
assert [j for group in layout for j in group] == list(range(len(pieces)))
for group in layout:
    module = f"receipt_{len(names):02d}"
    label = " / ".join(pieces[j][1] for j in group)
    components = [pieces[j][0] for j in group]
    code = "\n".join("use " + n for n in components)
    code += "\npub fn advance(words: List<ByteArray>, old: ByteArray) -> ByteArray {\n"
    code += "\n".join("let old = " + n + ".advance(words,old)" for n in components)
    (lib / (module + ".ak")).write_text(code + "\nold\n}\n")
    names.append((module, label))
for i, (module, label) in enumerate(names):
    previous = (
        f"""expect list.any(tx.inputs, fn(input) {{ assets.quantity_of(input.output.value, previous, prior_name) == 1 }})
    expect list.any(tx.outputs, fn(out) {{ out.address.payment_credential == Script(archive) && assets.quantity_of(out.value,previous,prior_name) == 1 }})"""
        if i
        else """expect old == #""
    expect list.any(tx.inputs, fn(input) { input.output_reference.transaction_id == builtin.slice_bytearray(0,32,seed) && input.output.address.payment_credential == VerificationKey(owner) && input.output_reference.output_index == 0 })"""
    )
    redeemer = "(List<ByteArray>,ByteArray,ByteArray)"
    unpack = "let (words,seed,old) = r"
    datum_import = ""
    source_type = ""
    if args.cache_proof or args.either_source:
        redeemer = "(ByteArray,ByteArray)"
        datum_import = ", InlineDatum"
        candidates = (
            "tx.outputs"
            if i == 0
            else "list.map(tx.inputs, fn(input) { input.output })"
            if i == len(names) - 1
            else "list.map(tx.reference_inputs, fn(input) { input.output })"
        )
        unpack = f"""let (seed,old) = r
          expect Some(cache) = list.find({candidates},fn(o) {{ when o.datum is {{ InlineDatum(_) -> True
              _ -> False }} }})
          expect InlineDatum(content) = cache.datum
          expect words: List<ByteArray> = content"""
        if args.either_source:
            redeemer = "(ProofSource,ByteArray,ByteArray)"
            source_type = (
                "pub type ProofSource { Delivered(List<ByteArray>) Cached(Int) }\n"
            )
            unpack = f"""let (source,seed,old) = r
            let words = when source is {{
              Delivered(words) -> words
              Cached(index) -> {{
                expect index >= 0
                expect Some(cache) = list.at({candidates},index)
                expect InlineDatum(content) = cache.datum
                expect result: List<ByteArray> = content
                result
              }}
            }}"""
    (validators / ("mint_" + module + ".ak")).write_text(
        f"""
use aiken/builtin
use aiken/collection/list
use aiken/interval
use cardano/address.{{Script, VerificationKey}}
use cardano/assets
use cardano/transaction.{{Transaction{datum_import}}}
use {module} as computation
{source_type}validator attest(previous: ByteArray) {{
  mint(r: {redeemer}, policy: ByteArray, tx: Transaction) {{
    {unpack}
    expect builtin.length_of_bytearray(seed) == 60
    expect interval.is_entirely_before(tx.validity_range, {deadline_ms})
    let owner = builtin.slice_bytearray(32,28,seed)
    let archive = builtin.blake2b_224(builtin.append_bytearray(#"{native_prefix}",owner))
    let domain = builtin.blake2b_256(builtin.append_bytearray("vote-opening/quicknet/1000/ballot-1",seed))
    let scope = list.foldl(words,domain,fn(w,h) {{ builtin.blake2b_256(builtin.append_bytearray(h,builtin.blake2b_256(w))) }})
    let prior_name = builtin.blake2b_256(builtin.append_bytearray(scope,old))
    {previous}
    let next = computation.advance(words,old)
    assets.has_nft_strict(tx.mint,policy,builtin.blake2b_256(builtin.append_bytearray(scope,next)))
  }}
  else(_) {{ fail }}
}}
"""
    )
# The prover-side witness for each hand-off is printed by a separate local test.
test = (
    "\n".join("use " + n for n, _ in names)
    + "\n\ntest collect_states() {\nlet words = ["
    + ", ".join('#"' + w + '"' for w in words)
    + ']\nlet state = #""\n'
)
for n, _ in names:
    test += f'let state = {n}.advance(words,state)\ntrace @"{n}": state\n'
(lib / "collect.ak").write_text(test + 'state == #""\n}\n')
(dest / "stages.txt").write_text(
    "\n".join(n + " " + label for n, label in names) + "\n"
)
