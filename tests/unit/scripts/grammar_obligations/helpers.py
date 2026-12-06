"""Drafts of one form for the obligation row tests, and the dialect builds run in one process."""

from __future__ import annotations

import os
import re
from contextlib import redirect_stderr, redirect_stdout
from importlib import import_module
from io import StringIO
from multiprocessing import get_context
from pathlib import Path
from types import ModuleType

from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import Draft

FORM: str = "db.ddl.f"
OPTION: str = "[ COMMENT <c> ]"
CHOICE: str = "{ ROW FORMAT <r> | STORED AS <s> } → STORED AS <s>"
SHARED: str = "[ LOCATION <p> ]"


def numbered_with(pair: tuple[str, str]) -> list[tuple[str, Draft]]:
    """The form's options and alternatives, then an interaction of `pair`."""
    return [
        (f"{FORM}.o001", Draft(form=FORM, kind="option_present", target=OPTION, note="")),
        (f"{FORM}.o002", Draft(form=FORM, kind="alternative", target=CHOICE, note="")),
        (f"{FORM}.o003", Draft(form=FORM, kind="alternative", target=SHARED, note="")),
        (f"{FORM}.o004", Draft(form=FORM, kind="option_present", target=SHARED, note="")),
        (f"{FORM}.o005", Draft(form=FORM, kind="interaction", target="", note="", pair=pair)),
    ]


REPOSITORY: Path = Path(__file__).parents[4]


def makefile_text() -> str:
    """The repository's Makefile, which names the checks CI runs."""
    return (REPOSITORY / "Makefile").read_text()


def case_check_dialects() -> list[str]:
    """The dialects `make dialect-cases` runs each obligation builder's --check for."""
    listed: list[str] = re.findall(
        r"^DIALECT_CASE_DIALECTS \?= (.+)$", makefile_text(), re.MULTILINE
    )
    return listed[0].split()


def builder_dialects() -> frozenset[str]:
    """The dialects that have a syntax obligation builder under scripts/."""
    return frozenset(
        path.name.removeprefix("build_syntax_obligations_").removesuffix(".py")
        for path in (REPOSITORY / "scripts").glob("build_syntax_obligations_*.py")
    )


def check_arguments() -> dict[str, list[str]]:
    """Each dialect's build --check arguments: its committed root and pinned evidence."""
    families: list[str] = re.findall(r"^SYNTAX_FAMILIES = (.+)$", makefile_text(), re.MULTILINE)
    arguments: dict[str, list[str]] = {
        dialect: [
            "--check",
            "--root",
            str(REPOSITORY / "coverage" / f"syntax-{dialect}"),
            "--evidence",
            str(Path(os.environ[f"SQLBABEL_EVIDENCE_ROOT_{dialect.upper()}"]) / "syntax" / dialect),
        ]
        for dialect in builder_dialects() - {"snowflake"}
    }
    arguments["snowflake"] = [
        "--check",
        "--root",
        str(REPOSITORY / "coverage" / "syntax"),
        *families[0].split(),
    ]
    return arguments


def checks_in_one_process(orders: tuple[tuple[str, ...], ...]) -> dict[str, list[str]]:
    """Each dialect's --check outcome per run, every order built in one fresh interpreter."""
    with get_context("spawn").Pool(1) as pool:
        return pool.apply(_checks, (orders,))


def _checks(orders: tuple[tuple[str, ...], ...]) -> dict[str, list[str]]:
    """Import every builder first, as test collection does, then run each order's checks."""
    builds: dict[str, ModuleType] = {
        dialect: import_module(f"scripts.syntax_obligations_{dialect}.main.build")
        for dialect in builder_dialects()
    }
    arguments: dict[str, list[str]] = check_arguments()
    outcomes: dict[str, list[str]] = {dialect: [] for dialect in builds}
    for order in orders:
        for dialect in order:
            with redirect_stdout(StringIO()), redirect_stderr(StringIO()):
                try:
                    outcome: str = f"exit {builds[dialect].run_build(arguments[dialect])}"
                except ObligationError as error:
                    outcome = f"{type(error).__name__}: {str(error)[:200]}"
            outcomes[dialect].append(outcome)
    return outcomes
