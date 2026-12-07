"""A small root: the committed catalogue and limits, with only transaction_session obligations."""

from __future__ import annotations

import re
import shutil
import tomllib
from collections.abc import Callable
from functools import cache
from itertools import chain
from pathlib import Path

from scripts.bigquery_receipts.constants import FIXTURES
from scripts.grammar_obligations._helpers.render import style_of, submissions
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import FormStyle, Rendered, Spec
from scripts.syntax_obligations_bigquery._helpers.adapt import bigquery_config
from scripts.syntax_obligations_bigquery.constants import (
    DATASET_TOKEN,
    EXPECT_ACCEPT,
    FAMILIES,
    GRAPH_PREFIX,
)
from scripts.syntax_obligations_bigquery.main.build import run_build

ROOT: Path = Path(__file__).parents[4] / "coverage" / "syntax-bigquery"
FAMILY: str = "transaction_session"
POSITIVE_ID: str = "bq.transaction_session.set.set.o001"
SUPPRESS_POSITIVE: str = (
    '[[suppress]]\nform = "bq.transaction_session.set.set"\nkind = "positive"\ntarget = ""\n'
    'note = "the documented form with every required part and no optional part"\n'
    'disposition = "documented"\nreason = "test"\n'
)
RETIRE_POSITIVE: str = (
    f'[[retired]]\nretired_in = "test"\nreason = "test"\nids = ["{POSITIVE_ID}"]\n'
)
MISSING_PARSER: str = "no-parser-here"


def small_root(*, directory: Path, limits: str, retired: str) -> Path:
    """The committed catalogue and signatures, one family's obligations, limits plus extras."""
    root: Path = directory / "root"
    (root / "catalogue").mkdir(parents=True)
    (root / "obligations").mkdir()
    for family in FAMILIES:
        shutil.copy(ROOT / "catalogue" / f"{family}.toml", root / "catalogue" / f"{family}.toml")
    shutil.copy(ROOT / "obligations" / f"{FAMILY}.toml", root / "obligations" / f"{FAMILY}.toml")
    shutil.copy(ROOT / "signatures.toml", root / "signatures.toml")
    (root / "limits.toml").write_text((ROOT / "limits.toml").read_text() + "\n" + limits)
    (root / "retired.toml").write_text(retired)
    return root


def obligations_text(root: Path) -> str:
    """The family's obligations file as it stands."""
    return (root / "obligations" / f"{FAMILY}.toml").read_text()


def build_error(*, root: Path, parser: Path) -> str:
    """The build's refusal; with no parser, a build the guard passes stops before writing."""
    try:
        run_build(["--root", str(root), "--parser", str(parser)])
    except ObligationError as raised:
        return str(raised)
    return ""


UNALIASED_LITERAL: re.Pattern[str] = re.compile(r"\bRETURN 1(?! AS)")
BARE_ELEMENT: re.Pattern[str] = re.compile(
    r"^(?:(?:ALL|DISTINCT) )?(?:[A-Za-z_]\w*|\*)(?: , [A-Za-z_]\w*)*"
    r"\s*(?:$|GROUP|ORDER|LIMIT|\)|\})"
)
LABELLED_NODE: re.Pattern[str] = re.compile(
    r"\( \w* ?(?:IS|:) ([^(){}]*?)(?: WHERE [^()]*| \{[^{}]*\})? \)"
)
LABEL: re.Pattern[str] = re.compile(r"[A-Za-z_]\w*")
QUOTED: re.Pattern[str] = re.compile(r"`[^`]*`|\"[^\"]*\"")
GRAPH_FIXTURE: str = "g1"


@cache
def graph_cases() -> tuple[str, ...]:
    """Every accepted case of every catalogued form that runs in a graph query, as its reading writes it."""
    config, _ = bigquery_config(ROOT)
    readings: dict[str, list[str]] = {
        row["form"]: row["grammar"]
        for row in tomllib.loads((ROOT / "limits.toml").read_text()).get("reading", [])
    }
    texts: list[str] = []
    for family in FAMILIES:
        for form in tomllib.loads((ROOT / "catalogue" / f"{family}.toml").read_text())["form"]:
            drafts, trees, _ = config.derive_trees(
                config=config, form=form["id"], grammar=readings.get(form["id"], form["grammar"])
            )
            style: FormStyle = style_of(config=config, family=family, form=form["id"])
            rendered: list[Rendered] = list(
                chain.from_iterable(
                    submissions(
                        config=config,
                        trees=trees,
                        style=style,
                        spec=draft.spec or Spec(""),
                        depths=(),
                    )
                    for draft in drafts
                )
            )
            texts += [r.sql for r in filter(accepted_graph_case, rendered)]
    return tuple(texts)


def accepted_graph_case(rendered: Rendered) -> bool:
    """Whether a rendered case is expected to be accepted and runs in a graph query."""
    return rendered.expect == EXPECT_ACCEPT and GRAPH_PREFIX in rendered.sql


def g1_labels() -> set[str]:
    """The labels g1 has: the names of its node and edge tables."""
    ddl: str = {fixture.name: fixture.ddl for fixture in FIXTURES}[GRAPH_FIXTURE]
    return set(re.findall(rf"{DATASET_TOKEN}\.(\w+) KEY", ddl))


def unaliased(sql: str) -> bool:
    """Whether the case returns a literal with no name."""
    return bool(UNALIASED_LITERAL.search(sql))


def element(sql: str) -> bool:
    """Whether the case's final RETURN returns a graph element."""
    return bool(BARE_ELEMENT.match(sql.rsplit("RETURN ", 1)[-1]))


def foreign_label(sql: str) -> bool:
    """Whether a node pattern of the case writes a label g1 does not have."""
    labels: set[str] = set()
    for written in LABELLED_NODE.findall(QUOTED.sub("", sql)):
        labels.update(LABEL.findall(written))
    return bool(labels - g1_labels())


FAULTS: dict[str, Callable[[str], bool]] = {
    "unaliased": unaliased,
    "element": element,
    "label": foreign_label,
}


def faulty(fault: str) -> list[str]:
    """The graph cases with one fault BigQuery refuses at analysis."""
    return list(filter(FAULTS[fault], graph_cases()))
