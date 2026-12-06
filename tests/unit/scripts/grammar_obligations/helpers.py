"""Drafts of one form for the obligation row tests."""

from __future__ import annotations

import re
from pathlib import Path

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
    listed: re.Match[str] = re.search(
        r"^DIALECT_CASE_DIALECTS \?= (.+)$", makefile_text(), re.MULTILINE
    )
    return listed.group(1).split()


def builder_dialects() -> frozenset[str]:
    """The dialects that have a syntax obligation builder under scripts/."""
    return frozenset(
        path.name.removeprefix("build_syntax_obligations_").removesuffix(".py")
        for path in (REPOSITORY / "scripts").glob("build_syntax_obligations_*.py")
    )
