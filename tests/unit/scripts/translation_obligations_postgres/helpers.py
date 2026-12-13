"""Fixtures for the PostgreSQL translation obligations build: a signed group over one case."""

from __future__ import annotations

import hashlib
from pathlib import Path

from tests.unit.scripts.obligation_ids.helpers import FIRST, NULL, OTHER

GROUPED: str = "translation/functions/abs.toml#t002"
REASON: str = "a reason"
DECLARED: str = (
    f'[[declared]]\nid = "g"\ndivergence = "d"\nreason = "{REASON}"\nstatements = ["{GROUPED}"]\n'
)
REFUSED: str = (
    f'[[refused]]\nid = "g"\nrefusal = "SBL0002"\nconstruct = "syntax:k"\nreason = "{REASON}"\n'
    f'receipts = ["{GROUPED}"]\nstatements = ["{GROUPED}"]\n'
)
SUBJECTS: dict[str, tuple[str, str, str]] = {
    "declared": (DECLARED, "declared-refusal:g", f"d\n{REASON}\n{GROUPED}"),
    "refused": (
        REFUSED,
        "declared-convert-refusal:g",
        f"convert-refusal:SBL0002\nsyntax:k\n{REASON}\nreceipt {GROUPED}\n{GROUPED}",
    ),
}
EVERY_CASE: tuple[str, ...] = (FIRST, NULL, OTHER)
WITHOUT_GROUPED: tuple[str, ...] = (FIRST, OTHER)


def signed_group(*, root: Path, group: str) -> list[str]:
    """Build arguments naming a declared-refusals file with one `group` group, and its sign-off."""
    text, subject, signed = SUBJECTS[group]
    declared: Path = root / "declared-refusals.toml"
    review: Path = root / "results.toml"
    declared.write_text(text)
    sha256: str = hashlib.sha256(signed.encode()).hexdigest()
    review.write_text(
        f'[[signoff]]\nsubject = "{subject}"\nsha256 = "{sha256}"\nscope = "full"\n'
        'reviewed_utc = "2026-12-04T00:00:00Z"\n'
    )
    return ["--declared", str(declared), "--review", str(review)]


ROWS_FILE: str = """
construct = "functions.abs"

[[case]]
id = "p001"
description = "abs on values it accepts, for the integer type obligation"
columns = [{ name = "x1", type = "integer" }]
tags = ["type-combination"]

[[case]]
id = "p002"
description = "abs on a type no generated case covers"
columns = [{ name = "x1", type = "real" }]
tags = ["type-combination"]
"""
ROWS: str = "cases/translation/functions/abs.rows.hand.toml"


def add_rows_cases(*, root: Path, outcome: str, queries: tuple[str, str]) -> list[str]:
    """Add the rows cases, the integer case and first rows case running `queries`; label `outcome`."""
    own, query = queries
    cases: Path = root / "cases" / "translation" / "functions"
    generated: Path = cases / "abs.toml"
    generated.write_text(
        generated.read_text().replace('id = "t001"', f'id = "t001"\nquery = "{own}"', 1)
    )
    rows: str = ROWS_FILE.replace('id = "p001"', f'id = "p001"\nquery = "{query}"', 1)
    (cases / "abs.rows.hand.toml").write_text(rows)
    hashes: Path = root / "hashes.json"
    reference: str = FIRST.removeprefix("cases/")
    hashes.write_text(f'[{{"case_hash": "h1", "case_reference": "{reference}"}}]')
    (root / "receipts").mkdir()
    (root / "receipts" / "h1.json").write_text(f'{{"outcome": "{outcome}"}}')
    return ["--hashes", str(hashes), "--receipts", str(root / "receipts")]
