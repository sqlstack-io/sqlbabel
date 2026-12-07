"""A form's written clause stands for its optional part, except where a case drops its value."""

from __future__ import annotations

from importlib import import_module

import pytest

from scripts.grammar_obligations._helpers.derive import derive_trees
from scripts.grammar_obligations._helpers.dialect import shared_config
from scripts.grammar_obligations._helpers.render import (
    catalogue_ids,
    form_key_tables,
    marker_problems,
    names_form,
    submissions,
)
from scripts.grammar_obligations.constants import ACTION_ALL_OPTIONS
from scripts.grammar_obligations.models import Draft, FormStyle, Spec
from scripts.syntax_obligations_databricks import constants as databricks_constants
from scripts.syntax_obligations_databricks.constants import UNREVIEWED_SIBLING_KEYS
from tests.unit.scripts.grammar_obligations._test_types import (
    ClauseTestCase,
    DialectMarkerTestCase,
    DistinctListTestCase,
    MarkerProblemTestCase,
    NamesFormTestCase,
    UnreviewedMarkerTestCase,
)
from tests.unit.scripts.grammar_obligations.helpers import REPOSITORY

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
            description="a parenthesised list after a comma in a GROUP BY holds positions",
            grammar="SELECT 1 GROUP BY 1 , ( <expression> , <expression> )",
            fills={"expression": "1"},
            expected_sql=["SELECT 1 GROUP BY 1 , ( 1 , 1 )"],
        ),
        DistinctListTestCase(
            description="a parenthesised list nested in a GROUP BY list holds positions",
            grammar="SELECT 1 GROUP BY ROLLUP ( 1 , ( <expression> , <expression> ) )",
            fills={"expression": "1"},
            expected_sql=["SELECT 1 GROUP BY ROLLUP ( 1 , ( 1 , 1 ) )"],
        ),
        DistinctListTestCase(
            description="each grouping set's parenthesised list holds positions",
            grammar=(
                "SELECT 1 GROUP BY GROUPING SETS ( ( <expression> , <expression> ) ,"
                " ( <expression> , <expression> ) )"
            ),
            fills={"expression": "1"},
            expected_sql=["SELECT 1 GROUP BY GROUPING SETS ( ( 1 , 1 ) , ( 1 , 1 ) )"],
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


def test_given_a_clause_that_references_a_placeholder_when_its_list_continues_then_each_item_reuses_the_declared_name() -> (
    None
):
    grammar: str = (
        "G TABLES ( <table_alias> AS <table_name> ) METRICS ( <table_alias> . <metric> [ , ... ] )"
    )
    _, trees, _ = derive_trees(config=shared_config(), form="sf.functions.g", grammar=[grammar])
    style: FormStyle = FormStyle(
        prefix="",
        suffix="",
        fills={"metric": "m1"},
        terminate=False,
        distinct_list_items=True,
        references={"METRICS": frozenset({"table_alias"})},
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

    assert sql == ["G TABLES ( v1 AS v1 ) METRICS ( v1 . m1 , v1 . m2 )"]


@pytest.mark.parametrize(
    "test_case",
    (
        NamesFormTestCase(
            description="a key names its own form",
            key="pg.security_admin.create-user",
            form="pg.security_admin.create-user",
            expected_named=True,
        ),
        NamesFormTestCase(
            description="a key names the forms it heads at a dot",
            key="pg.security_admin.create-user",
            form="pg.security_admin.create-user.syntax",
            expected_named=True,
        ),
        NamesFormTestCase(
            description="a key does not name a sibling that only shares its spelling",
            key="pg.security_admin.create-user",
            form="pg.security_admin.create-user-mapping",
            expected_named=False,
        ),
        NamesFormTestCase(
            description="a marked key names its siblings",
            key="ch.functions.other.formatquery*",
            form="ch.functions.other.formatquerysingleline",
            expected_named=True,
        ),
        NamesFormTestCase(
            description="a marked key still names its own form",
            key="ch.functions.other.formatquery*",
            form="ch.functions.other.formatquery",
            expected_named=True,
        ),
        NamesFormTestCase(
            description="a key ending in a dash is a declared prefix",
            key="db.expressions.names.identifier-",
            form="db.expressions.names.identifier-2",
            expected_named=True,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_form_id_key_when_matched_then_it_names_only_its_form_its_children_or_marked_siblings(
    test_case: NamesFormTestCase,
) -> None:
    assert names_form(key=test_case.key, form=test_case.form) == test_case.expected_named


@pytest.mark.parametrize(
    "test_case",
    (
        MarkerProblemTestCase(
            description="a marked key with siblings",
            keys=("sf.functions.to-time*",),
            expected_problems=[],
        ),
        MarkerProblemTestCase(
            description="a marked key without siblings",
            keys=("sf.functions.to-timestamp*",),
            expected_problems=["t: sf.functions.to-timestamp* heads no sibling form"],
        ),
        MarkerProblemTestCase(
            description="a key written both bare and marked",
            keys=("sf.functions.to-time", "sf.functions.to-time*"),
            expected_problems=["t: sf.functions.to-time is written both bare and marked"],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_marked_keys_when_checked_then_each_marker_must_cover_a_sibling(
    test_case: MarkerProblemTestCase,
) -> None:
    forms: set[str] = {"sf.functions.to-time", "sf.functions.to-timestamp"}

    problems: list[str] = marker_problems(tables={"t": test_case.keys}, forms=forms)

    assert problems == test_case.expected_problems, test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        DialectMarkerTestCase(
            description="bigquery",
            constants="scripts.syntax_obligations_bigquery.constants",
            root="coverage/syntax-bigquery",
            prefix="bq.",
        ),
        DialectMarkerTestCase(
            description="clickhouse",
            constants="scripts.syntax_obligations_clickhouse.constants",
            root="coverage/syntax-clickhouse",
            prefix="ch.",
        ),
        DialectMarkerTestCase(
            description="databricks",
            constants="scripts.syntax_obligations_databricks.constants",
            root="coverage/syntax-databricks",
            prefix="db.",
        ),
        DialectMarkerTestCase(
            description="duckdb",
            constants="scripts.syntax_obligations_duckdb.constants",
            root="coverage/syntax-duckdb",
            prefix="dd.",
        ),
        DialectMarkerTestCase(
            description="postgres",
            constants="scripts.syntax_obligations_postgres.constants",
            root="coverage/syntax-postgres",
            prefix="pg.",
        ),
        DialectMarkerTestCase(
            description="sqlite",
            constants="scripts.syntax_obligations_sqlite.constants",
            root="coverage/syntax-sqlite",
            prefix="sl.",
        ),
        DialectMarkerTestCase(
            description="snowflake",
            constants="scripts.grammar_obligations.constants",
            root="coverage/syntax",
            prefix="sf.",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_dialects_marked_keys_when_checked_against_its_catalogue_then_each_covers_a_sibling(
    test_case: DialectMarkerTestCase,
) -> None:
    tables: dict[str, list[str]] = form_key_tables(
        module=import_module(test_case.constants), prefix=test_case.prefix
    )

    problems: list[str] = marker_problems(
        tables=tables, forms=catalogue_ids(REPOSITORY / test_case.root)
    )

    assert problems == test_case.expected_problems, test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        UnreviewedMarkerTestCase(
            description="the Databricks markers not yet checked one by one", expected_count=0
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_unreviewed_databricks_markers_when_counted_then_they_only_fall(
    test_case: UnreviewedMarkerTestCase,
) -> None:
    marked: set[str] = set().union(
        *form_key_tables(module=databricks_constants, prefix="db.").values()
    )

    assert (len(UNREVIEWED_SIBLING_KEYS), UNREVIEWED_SIBLING_KEYS - marked) == (
        test_case.expected_count,
        frozenset(),
    ), test_case.description
