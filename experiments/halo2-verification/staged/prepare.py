"""Add an upper validity bound to the fixture transaction builder, keeping the pinned source intact."""

from pathlib import Path
import shutil
import sys

repo = Path(sys.argv[1])
target = repo / "onchain-evaluation/examples"
target.mkdir(exist_ok=True)
shutil.copy(Path(__file__).with_name("staged.rs"), target)
s = (repo / "onchain-evaluation/src/signed.rs").read_text()
for old, new in [
    (
        "TEST_KEY_LABEL.as_bytes()",
        "crate::VOTER_KEY_LABEL.get().copied().unwrap_or(TEST_KEY_LABEL).as_bytes()",
    ),
    ("pub struct Plan<'a> {", "pub struct Plan<'a> {\n    pub ttl: u64,"),
    ("pub struct Body<'a> {", "pub struct Body<'a> {\n    pub ttl: u64,"),
    ("let mut keys = 4;", "let mut keys = 5;"),
    (
        "writer.unsigned(2).unsigned(fee);",
        "writer.unsigned(2).unsigned(fee);\n    writer.unsigned(3).unsigned(parts.ttl);",
    ),
    ("let parts = Body {", "let parts = Body {\n            ttl: self.ttl,"),
]:
    assert s.count(old) == 1
    s = s.replace(old, new)
(target / "staged_support").mkdir(exist_ok=True)
(target / "staged_support/signed.rs").write_text(s)
