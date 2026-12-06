"""A form's written clause stands for its optional part, except where a case drops its value."""

from __future__ import annotations

import pytest

from scripts.grammar_obligations._helpers.derive import derive_trees
from scripts.grammar_obligations._helpers.render import submissions
from scripts.grammar_obligations.models import Draft, FormStyle
from tests.unit.scripts.grammar_obligations._test_types import ClauseTestCase

GRAMMAR: str = "F ( <x> [ , opt => <value> ] )"
STYLE: FormStyle = FormStyle(
    prefix="SELECT ",
    suffix="",
    fills={"x": "1", "value": "1"},
    clauses={"[ , opt => <value> ]": ", opt => 'a'"},
    terminate=False,
)


@pytest.mark.parametrize(
    "test_case",
    (
        ClauseTestCase(
            description="the option present writes the clause, not the shared placeholder's fill",
            kind="option_present",
            target="[ , opt => <value> ]",
            expected_sql=("SELECT F ( 1 , opt => 'a' )",),
        ),
        ClauseTestCase(
            description="the option's value missing renders as written, without the clause",
            kind="required_operand_missing",
            target="<value> in [ , opt => <value> ]",
            expected_sql=("SELECT F ( 1 , opt => )",),
        ),
        ClauseTestCase(
            description="the option absent writes neither",
            kind="option_absent",
            target="[ , opt => <value> ]",
            expected_sql=("SELECT F ( 1 )",),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_written_clause_when_rendering_then_only_a_dropped_value_bypasses_it(
    test_case: ClauseTestCase,
) -> None:
    drafts, trees, _ = derive_trees(form="sf.functions.f", grammar=[GRAMMAR])
    found: dict[tuple[str, str], Draft] = {(draft.kind, draft.target): draft for draft in drafts}
    draft: Draft = found[(test_case.kind, test_case.target)]
    assert draft.spec is not None

    sql: tuple[str, ...] = tuple(
        case.sql
        for case in submissions(trees=trees, style=STYLE, spec=draft.spec, depths=draft.depths)
    )

    assert sql == test_case.expected_sql, test_case.description
