"""Fixtures for the Databricks translation obligation build tests."""

from __future__ import annotations

import hashlib
from pathlib import Path

CATALOGUE: str = """
[[form]]
id = "db.functions.abs"
status = "catalogued"

[[form]]
id = "db.functions.gone"
status = "absent_from_source"
"""
CASE_FILE: str = """
construct = "{form}"

[[case]]
id = "t001"
description = "types"
columns = [{{ name = "x1", type = "INT" }}]
tags = ["type-combination"]

[[case]]
id = "t002"
description = "boundary"
columns = [{{ name = "x1", type = "INT" }}]
tags = ["boundary"]

[[case]]
id = "t003"
description = "null"
columns = [{{ name = "x1", type = "INT" }}]
tags = ["null", "hand-written"]
"""
GRAMMAR_CASE: str = """
[[case]]
id = "p001"
description = "the documented call"
tags = ["grammar:abs.call", "hand-written"]
"""
GRAMMAR: str = """
[[obligation]]
key = "abs.call"
form = "db.functions.abs"
kind = "grammar_alternative"
target = "ABS ( <expr> )"
note = "n"
catches = "c"
reading = "r"
required = true

[[obligation]]
key = "abs.unrecorded"
form = "db.functions.abs"
kind = "grammar_alternative"
target = "ABS ( <expr> ) again"
note = "n"
catches = "c"
reading = "r"
required = true
"""


def small_root(*, root: Path) -> tuple[Path, Path, Path]:
    """A catalogue, a live and an absent form's cases, and an output directory under `root`."""
    catalogue: Path = root / "catalogue"
    cases: Path = root / "cases"
    functions: Path = cases / "translation" / "functions"
    functions.mkdir(parents=True)
    catalogue.mkdir()
    (catalogue / "functions.toml").write_text(CATALOGUE)
    (functions / "abs.toml").write_text(CASE_FILE.format(form="db.functions.abs") + GRAMMAR_CASE)
    (functions / "gone.toml").write_text(CASE_FILE.format(form="db.functions.gone"))
    return catalogue, cases, root / "out"


GRAMMAR_SHA256: str = hashlib.sha256(GRAMMAR.encode()).hexdigest()


def grammar_list(*, root: Path, digest: str) -> list[str]:
    """Build arguments naming a grammar list for abs and a review signing `digest`."""
    grammar: Path = root / "grammar-obligations.toml"
    review: Path = root / "results.toml"
    grammar.write_text(GRAMMAR)
    review.write_text(
        f'[[signoff]]\nsubject = "grammar-obligations"\nsha256 = "{digest}"\n'
        'scope = "full"\nreviewed_utc = "2026-11-29T00:00:00Z"\n'
    )
    return ["--grammar", str(grammar), "--review", str(review)]
