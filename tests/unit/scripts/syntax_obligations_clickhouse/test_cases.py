"""Cases keep ClickHouse's case-sensitive names and the statements' own spelling."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.grammar_obligations.types import Row
from tests.unit.scripts.syntax_obligations_clickhouse._test_types import CaseTestCase
from tests.unit.scripts.syntax_obligations_clickhouse.helpers import built_cases, small_root


@pytest.mark.parametrize(
    "test_case",
    (
        CaseTestCase(
            description="a lower-case function name is the call's name, not a placeholder",
            family="functions",
            form="ch.functions.aggregate.avg",
            expected_present=(("SELECT avg ( 1 )", "accept"), ("SELECT avg ( 1", "reject")),
            expected_absent_prefix="SELECT v1 (",
        ),
        CaseTestCase(
            description="a search call retains its required array and missing-bracket cases",
            family="functions",
            form="ch.functions.string-search.multisearchany",
            expected_present=(
                ("SELECT multiSearchAny('abc', ['zz', 'bc'])", "accept"),
                ("SELECT multiSearchAny('abc', ['zz', 'bc')", "reject"),
            ),
            expected_absent_prefix="SELECT multiSearchAnyUTF8",
        ),
        CaseTestCase(
            description="a statement read from prose renders as written",
            family="transaction_session",
            form="ch.transaction_session.transactions.begin-transaction",
            expected_present=(("BEGIN TRANSACTION", "accept"),),
            expected_absent_prefix="BEGIN v1",
        ),
        CaseTestCase(
            description="a keyword in place of a name is accepted unquoted and quoted",
            family="ddl",
            form="ch.ddl.drop.user",
            expected_present=(("DROP USER SELECT", "accept"), ('DROP USER "SELECT"', "accept")),
            expected_absent_prefix="DROP USER SELECT ;",
        ),
        CaseTestCase(
            description="the wrong name is a numeric literal, which ClickHouse never reads as one",
            family="ddl",
            form="ch.ddl.drop.user",
            expected_present=(("DROP USER 1", "reject"), ("DROP USER t2 ON CLUSTER 1", "reject")),
            expected_absent_prefix="DROP USER 'v1'",
        ),
        CaseTestCase(
            description="a reading writes the join condition without the grouping parentheses",
            family="query",
            form="ch.query.select.join",
            expected_present=(("SELECT c1 FROM v1 JOIN v1 ON c1", "accept"),),
            expected_absent_prefix="SELECT c1 FROM v1 JOIN v1 ( ON",
        ),
        CaseTestCase(
            description="a form's operand class makes the KILL condition an expression",
            family="utility",
            form="ch.utility.kill.query-where",
            expected_present=(
                ("KILL QUERY ON CLUSTER default WHERE query_id = '1' SYNC FORMAT TSV", "accept"),
            ),
            expected_absent_prefix="KILL QUERY WHERE SELECT",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_one_form_when_built_then_its_cases_spell_it_as_clickhouse_does(
    test_case: CaseTestCase, tmp_path: Path
) -> None:
    root: Path = small_root(directory=tmp_path, family=test_case.family, form=test_case.form)

    cases: list[Row] = built_cases(
        root=root, evidence=tmp_path / "evidence", family=test_case.family
    )

    found: set[tuple[str, str]] = {(str(case["sql"]), str(case["expect"])) for case in cases}
    assert set(test_case.expected_present) <= found
    assert not any(sql.startswith(test_case.expected_absent_prefix) for sql, _ in found)
    assert {case["capture"] for case in cases} == {"execute_autocommit_in_throwaway_database"}
