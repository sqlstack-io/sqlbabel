"""A form's written clause stands for its optional part, except where a case drops its value."""

from __future__ import annotations

import pytest

from scripts.grammar_obligations._helpers.derive import derive_trees
from scripts.grammar_obligations._helpers.dialect import shared_config
from scripts.grammar_obligations._helpers.render import submissions
from scripts.grammar_obligations.constants import ACTION_ALL_OPTIONS
from scripts.grammar_obligations.models import Draft, FormStyle, Spec
from tests.unit.scripts.grammar_obligations._test_types import ClauseTestCase, DistinctListTestCase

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
    drafts, trees, _ = derive_trees(
        config=shared_config(), form="sf.functions.f", grammar=[GRAMMAR]
    )
    found: dict[tuple[str, str], Draft] = {(draft.kind, draft.target): draft for draft in drafts}
    draft: Draft = found[(test_case.kind, test_case.target)]
    assert draft.spec is not None

    sql: tuple[str, ...] = tuple(
        case.sql
        for case in submissions(
            config=shared_config(), trees=trees, style=STYLE, spec=draft.spec, depths=draft.depths
        )
    )

    assert sql == test_case.expected_sql, test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        DistinctListTestCase(
            description="a list inside the branch that continues the outer list copies its own item",
            grammar="G { A <a> [ , ... ] | B <b> [ , ... ] } [ , ... ]",
            expected_sql=["G A v1 , v2 , B v1 , v2"],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_distinct_list_items_when_a_branch_holds_its_own_list_then_that_list_copies_its_item(
    test_case: DistinctListTestCase,
) -> None:
    _, trees, _ = derive_trees(
        config=shared_config(), form="sf.functions.g", grammar=[test_case.grammar]
    )
    style: FormStyle = FormStyle(
        prefix="",
        suffix="",
        fills={"a": "v1", "b": "v1"},
        terminate=False,
        distinct_list_items=True,
    )

    sql: list[str] = [
        case.sql
        for case in submissions(
            config=shared_config(),
            trees=trees,
            style=style,
            spec=Spec(ACTION_ALL_OPTIONS, 0),
            depths=(),
        )
    ]

    assert sql == test_case.expected_sql, test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        DistinctListTestCase(
            description="a copied list item names the next identifier",
            grammar="G <table_name> [ , ... ]",
            expected_sql=["G v1 , v2"],
        ),
        DistinctListTestCase(
            description="the next branch of a list names the next identifier",
            grammar="G { OLD AS <alias> | NEW AS <alias> } [ , ... ]",
            expected_sql=["G OLD AS v1 , NEW AS v2"],
        ),
        DistinctListTestCase(
            description="an item the grammar writes out after its separator names the next identifier",
            grammar="G <column_name> = 1 [ , <column_name> = 1 ]",
            expected_sql=["G v1 = 1 , v2 = 1"],
        ),
        DistinctListTestCase(
            description="a copied string-literal name takes a number",
            grammar="G ( '<label>' [ , ... ] )",
            expected_sql=["G ( 'm' , 'm2' )"],
        ),
        DistinctListTestCase(
            description="a later item's string value takes the next value",
            grammar="G ( <value> [ , ... ] )",
            fills={"value": "'m'"},
            expected_sql=["G ( 'm' , 'm2' )"],
        ),
        DistinctListTestCase(
            description="a later item's integer value takes the next value",
            grammar="G <value> [ , ... ]",
            fills={"value": "2"},
            expected_sql=["G 2 , 3"],
        ),
        DistinctListTestCase(
            description="an expression outside the position clauses takes the next value",
            grammar="SELECT <expression> [ , ... ]",
            fills={"expression": "1"},
            expected_sql=["SELECT 1 , 2"],
        ),
        DistinctListTestCase(
            description="a GROUP BY position is copied as it is",
            grammar="SELECT 1 GROUP BY <expression> [ , ... ]",
            fills={"expression": "1"},
            expected_sql=["SELECT 1 GROUP BY 1 , 1"],
        ),
        DistinctListTestCase(
            description="an ORDER BY position is copied as it is past its direction",
            grammar="SELECT 1 ORDER BY <expression> [ ASC ] [ , ... ]",
            fills={"expression": "1"},
            expected_sql=["SELECT 1 ORDER BY 1 ASC , 1 ASC"],
        ),
        DistinctListTestCase(
            description="an ORDER BY position is copied as it is past its USING operator",
            grammar="SELECT 1 ORDER BY <expression> USING < , <expression>",
            fills={"expression": "1"},
            expected_sql=["SELECT 1 ORDER BY 1 USING < , 1"],
        ),
        DistinctListTestCase(
            description="a value after a closed window ORDER BY takes the next value",
            grammar="SELECT f ( ) OVER ( ORDER BY 1 ) , <value> [ , ... ]",
            fills={"value": "2"},
            expected_sql=["SELECT v1 ( ) OVER ( ORDER BY 1 ) , 2 , 3"],
        ),
        DistinctListTestCase(
            description="a call's arguments in a GROUP BY are values, not positions",
            grammar="SELECT 1 GROUP BY CUBE ( 1 ) , f ( <expression> , <expression> )",
            fills={"expression": "1"},
            expected_sql=["SELECT 1 GROUP BY CUBE ( 1 ) , v1 ( 1 , 2 )"],
        ),
        DistinctListTestCase(
            description="a DISTINCT ON position is copied as it is",
            grammar="SELECT DISTINCT ON ( <expression> [ , ... ] ) 1",
            fills={"expression": "1"},
            expected_sql=["SELECT DISTINCT ON ( 1 , 1 ) 1"],
        ),
        DistinctListTestCase(
            description="a closing parenthesis ends the list its items are numbered in",
            grammar="G ( <table_name> [ , ... ] ) <table_name>",
            expected_sql=["G ( v1 , v2 ) v1"],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_distinct_list_items_when_a_list_continues_then_it_names_a_distinct_identifier(
    test_case: DistinctListTestCase,
) -> None:
    _, trees, _ = derive_trees(
        config=shared_config(), form="sf.functions.g", grammar=[test_case.grammar]
    )
    style: FormStyle = FormStyle(
        prefix="", suffix="", fills=test_case.fills, terminate=False, distinct_list_items=True
    )

    sql: list[str] = [
        case.sql
        for case in submissions(
            config=shared_config(),
            trees=trees,
            style=style,
            spec=Spec(ACTION_ALL_OPTIONS, 0),
            depths=(),
        )
    ]

    assert sql == test_case.expected_sql, test_case.description
