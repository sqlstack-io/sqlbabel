"""Fixtures for the stable obligation id tests, shared by the PostgreSQL and SQLite builds."""

from __future__ import annotations

from collections.abc import Callable
from pathlib import Path

from scripts.translation_obligations_postgres.main.build import run_build as postgres_build
from scripts.translation_obligations_sqlite.main.build import run_build as sqlite_build

FORM: str = "functions.abs"
CATALOGUE: str = f'[[form]]\nid = "{FORM}"\nstatus = "catalogued"\n'
CASE_FILE: str = f"""
construct = "{FORM}"

[[case]]
id = "t001"
description = "types"
columns = [{{ name = "x1", type = "integer" }}]
tags = ["type-combination"]

[[case]]
id = "t002"
description = "null"
columns = [{{ name = "x1", type = "integer" }}]
tags = ["null"]

[[case]]
id = "t003"
description = "other types"
columns = [{{ name = "x1", type = "text" }}]
tags = ["type-combination"]
"""
EARLY_CASE: str = f"""
construct = "{FORM}"

[[case]]
id = "h001"
description = "a hand-written case whose file sorts before the generated one"
columns = [{{ name = "x1", type = "real" }}]
tags = ["type-combination", "hand-written"]
"""
FIRST: str = "cases/translation/functions/abs.toml#t001"
NULL: str = "cases/translation/functions/abs.toml#t002"
OTHER: str = "cases/translation/functions/abs.toml#t003"
EARLY: str = "cases/translation/functions/abs.early.hand.toml#h001"
EVERY_KEPT: tuple[tuple[str, tuple[str, ...]], ...] = (
    (f"{FORM}.t004", (EARLY,)),
    (f"{FORM}.t001", (FIRST,)),
    (f"{FORM}.t002", (NULL,)),
    (f"{FORM}.t003", (OTHER,)),
)
PAST_RETIRED: tuple[tuple[str, tuple[str, ...]], ...] = (
    (f"{FORM}.t005", (EARLY,)),
    (f"{FORM}.t001", (FIRST,)),
    (f"{FORM}.t002", (NULL,)),
    (f"{FORM}.t003", (OTHER,)),
)
PAST_DROPPED: tuple[tuple[str, tuple[str, ...]], ...] = (
    (f"{FORM}.t004", (EARLY,)),
    (f"{FORM}.t001", (FIRST,)),
    (f"{FORM}.t003", (OTHER,)),
)
BUILDS: dict[str, tuple[Callable[[list[str] | None], int], tuple[str, ...]]] = {
    "postgres": (postgres_build, ("--declared", "{root}/absent.toml")),
    "sqlite": (sqlite_build, ()),
}


def small_root(*, root: Path, extra: tuple[str, ...]) -> tuple[list[str], Path]:
    """Build arguments over a catalogue and one form's cases under `root`, and the output."""
    catalogue: Path = root / "catalogue"
    functions: Path = root / "cases" / "translation" / "functions"
    functions.mkdir(parents=True)
    catalogue.mkdir()
    (catalogue / "functions.toml").write_text(CATALOGUE)
    (functions / "abs.toml").write_text(CASE_FILE)
    out: Path = root / "out"
    arguments: list[str] = ["--cases", str(root / "cases"), "--catalogue", str(catalogue)]
    arguments += ["--out", str(out)]
    arguments += [item.format(root=root) for item in extra]
    return arguments, out


def add_early_case(*, root: Path, null_tags: str) -> None:
    """Add a case whose reference sorts first, and retag the NULL case with `null_tags`."""
    functions: Path = root / "cases" / "translation" / "functions"
    (functions / "abs.early.hand.toml").write_text(EARLY_CASE)
    generated: Path = functions / "abs.toml"
    generated.write_text(generated.read_text().replace('tags = ["null"]', f"tags = {null_tags}"))


def retired_list(*, root: Path, ids: tuple[str, ...]) -> list[str]:
    """Build arguments naming a retired list that withdraws `ids`."""
    retired: Path = root / "retired.toml"
    retired.write_text(
        "".join(
            f'[[retired]]\nid = "{obligation_id}"\nform = "{FORM}"\nreason = "r"\n'
            for obligation_id in ids
        )
    )
    return ["--retired", str(retired)]
