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
EARLY_CASE: str = """
construct = "db.functions.abs"

[[case]]
id = "e001"
description = "a hand-written case whose file sorts before the generated one"
columns = [{ name = "x1", type = "BIGINT" }]
tags = ["type-combination", "hand-written"]
"""


def add_early_case(*, cases: Path, null_tags: str) -> None:
    """Add an abs case whose reference sorts first, and retag abs t003 with `null_tags`."""
    functions: Path = cases / "translation" / "functions"
    (functions / "abs.early.hand.toml").write_text(EARLY_CASE)
    generated: Path = functions / "abs.toml"
    generated.write_text(
        generated.read_text().replace('tags = ["null", "hand-written"]', f"tags = {null_tags}")
    )


def retired_list(*, root: Path, ids: tuple[str, ...]) -> list[str]:
    """Build arguments naming a retired list that withdraws `ids`."""
    retired: Path = root / "retired.toml"
    retired.write_text(
        "".join(
            f'[[retired]]\nid = "{obligation_id}"\nform = "db.functions.abs"\nreason = "r"\n'
            for obligation_id in ids
        )
    )
    return ["--retired", str(retired)]


def unfitted_list(*, root: Path, cases: tuple[str, ...]) -> list[str]:
    """Build arguments naming an unfitted-cases list of `cases`, each a case of the ABS form."""
    unfitted: Path = root / "unfitted.toml"
    unfitted.write_text(
        "".join(f'[[case]]\nform = "db.functions.abs"\ncase = "{case}"\n' for case in cases)
    )
    return ["--unfitted", str(unfitted)]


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


DECLARED_CASES: str = """
construct = "db.functions.abs"

[[case]]
id = "t001"
description = "types"
columns = [{{ name = "x1", type = "STRING" }}]
query = "SELECT RLIKE ( x1 , x1 ) AS r FROM input"
tags = ["type-combination"]

[[case]]
id = "t002"
description = "boundary"
columns = [{{ name = "x1", type = "STRING" }}]
query = "SELECT RLIKE ( x1 , x1 ) AS r FROM input"
tags = ["boundary"]

[[case]]
id = "t003"
description = "other types"
columns = [{{ name = "x1", type = "{other}" }}]
query = "{other_query}"
tags = ["type-combination"]

[[case]]
id = "t004"
description = "null"
columns = [{{ name = "x1", type = "STRING" }}]
query = "SELECT RLIKE ( x1 , x1 ) AS r FROM input"
tags = ["null"]

[[case]]
id = "t005"
description = "error parity"
columns = [{{ name = "x1", type = "STRING" }}]
query = "SELECT RLIKE ( x1 , x1 ) AS r FROM input"
tags = ["error-parity"]
"""
DECLARED_GROUP: tuple[str, str, str] = (
    "abs_order",
    "a reason",
    "translation/functions/abs.toml#t001",
)


DECLARED_SHA256: str = hashlib.sha256("\n".join(DECLARED_GROUP).encode()).hexdigest()


def declared_root(*, root: Path, other: tuple[str, str], failure: str, digest: str) -> list[str]:
    """Build arguments for abs cases whose STRING type combination a declared group sets aside."""
    catalogue: Path = root / "catalogue"
    functions: Path = root / "cases" / "translation" / "functions"
    functions.mkdir(parents=True)
    catalogue.mkdir()
    (catalogue / "functions.toml").write_text(CATALOGUE)
    other_type, other_query = other
    (functions / "abs.toml").write_text(
        DECLARED_CASES.format(other=other_type, other_query=other_query)
    )
    divergence, reason, statement = DECLARED_GROUP
    (root / "declared.toml").write_text(
        f'[[declared]]\nid = "abs-order"\ndivergence = "{divergence}"\nreason = "{reason}"\n'
        f'statements = ["{statement}"]\n'
    )
    (root / "policy.toml").write_text(f'[divergences.{divergence}]\nfailure = "{failure}"\n')
    (root / "results.toml").write_text(
        f'[[signoff]]\nsubject = "declared-refusal:abs-order"\nsha256 = "{digest}"\n'
    )
    return [
        *("--cases", str(root / "cases"), "--catalogue", str(catalogue)),
        *("--out", str(root / "out"), "--grammar", str(root / "absent.toml")),
        *("--review", str(root / "results.toml"), "--declared", str(root / "declared.toml")),
        *("--policy", str(root / "policy.toml")),
    ]


LOUD_QUERY: str = "SELECT RLIKE ( x1 , x1 ) AS r FROM input"
LOUD_PAIR: str = """
[[case]]
id = "{declared}"
description = "types"
columns = [{{ name = "x1", type = "{type}" }}]
query = "{query}"
tags = ["type-combination"]

[[case]]
id = "{stand_in}"
description = "types"
columns = [{{ name = "x1", type = "{type}" }}]
query = "{query}"
tags = ["type-combination"]
"""


def loud_pair(*, declared: str, stand_in: str, type_name: str) -> str:
    """Two abs cases of one type and query: `declared` is set aside, `stand_in` stands in for it."""
    return LOUD_PAIR.format(declared=declared, stand_in=stand_in, type=type_name, query=LOUD_QUERY)


def loud_root(*, root: Path, statements: tuple[str, ...]) -> list[str]:
    """Build arguments whose signed declared loud group sets aside the abs cases `statements`."""
    catalogue: Path = root / "catalogue"
    catalogue.mkdir(exist_ok=True)
    (catalogue / "functions.toml").write_text(CATALOGUE)
    divergence, reason = DECLARED_GROUP[:2]
    listed: str = ", ".join(f'"{statement}"' for statement in statements)
    (root / "declared.toml").write_text(
        f'[[declared]]\nid = "abs-order"\ndivergence = "{divergence}"\nreason = "{reason}"\n'
        f"statements = [{listed}]\n"
    )
    (root / "policy.toml").write_text(f'[divergences.{divergence}]\nfailure = "loud"\n')
    digest: str = hashlib.sha256("\n".join([divergence, reason, *statements]).encode()).hexdigest()
    (root / "results.toml").write_text(
        f'[[signoff]]\nsubject = "declared-refusal:abs-order"\nsha256 = "{digest}"\n'
    )
    return [
        *("--cases", str(root / "cases"), "--catalogue", str(catalogue)),
        *("--out", str(root / "out"), "--grammar", str(root / "absent.toml")),
        *("--review", str(root / "results.toml"), "--declared", str(root / "declared.toml")),
        *("--policy", str(root / "policy.toml")),
    ]
