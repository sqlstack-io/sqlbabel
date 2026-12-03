"""Fixtures for the PostgreSQL translation obligation build tests."""

from __future__ import annotations

from pathlib import Path

CATALOGUE: str = """
[[form]]
id = "pg.functions.math.abs"
status = "catalogued"
"""
CASE_FILE: str = """
construct = "pg.functions.math.abs"

[[case]]
id = "t001"
description = "types"
columns = [{ name = "x1", type = "integer" }]
tags = ["type-combination"]

[[case]]
id = "t002"
description = "null"
columns = [{ name = "x1", type = "integer" }]
tags = ["null"]

[[case]]
id = "t003"
description = "wrong kind"
columns = [{ name = "x1", type = "text" }]
tags = ["error-parity"]
"""
EARLY_CASE: str = """
construct = "pg.functions.math.abs"

[[case]]
id = "h001"
description = "a hand-written case whose file sorts before the generated one"
columns = [{ name = "x1", type = "bigint" }]
tags = ["type-combination", "hand-written"]
"""
FIRST: str = "cases/translation/functions/math.abs.toml#t001"
NULL: str = "cases/translation/functions/math.abs.toml#t002"
WRONG_KIND: str = "cases/translation/functions/math.abs.toml#t003"
EARLY: str = "cases/translation/functions/math.abs.early.hand.toml#h001"


def small_root(*, root: Path) -> tuple[list[str], Path]:
    """Build arguments over a catalogue and one form's cases under `root`, and the output."""
    catalogue: Path = root / "catalogue"
    functions: Path = root / "cases" / "translation" / "functions"
    functions.mkdir(parents=True)
    catalogue.mkdir()
    (catalogue / "functions.toml").write_text(CATALOGUE)
    (functions / "math.abs.toml").write_text(CASE_FILE)
    out: Path = root / "out"
    arguments: list[str] = ["--cases", str(root / "cases"), "--catalogue", str(catalogue)]
    arguments += ["--out", str(out), "--declared", str(root / "absent.toml")]
    return arguments, out


def add_early_case(*, root: Path, null_tags: str) -> None:
    """Add a case whose reference sorts first, and retag the NULL case with `null_tags`."""
    functions: Path = root / "cases" / "translation" / "functions"
    (functions / "math.abs.early.hand.toml").write_text(EARLY_CASE)
    generated: Path = functions / "math.abs.toml"
    generated.write_text(generated.read_text().replace('tags = ["null"]', f"tags = {null_tags}"))


def retired_list(*, root: Path, ids: tuple[str, ...]) -> list[str]:
    """Build arguments naming a retired list that withdraws `ids`."""
    retired: Path = root / "retired.toml"
    retired.write_text(
        "".join(
            f'[[retired]]\nid = "{obligation_id}"\nform = "pg.functions.math.abs"\nreason = "r"\n'
            for obligation_id in ids
        )
    )
    return ["--retired", str(retired)]
