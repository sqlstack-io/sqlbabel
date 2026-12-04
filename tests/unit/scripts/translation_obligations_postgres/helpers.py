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
