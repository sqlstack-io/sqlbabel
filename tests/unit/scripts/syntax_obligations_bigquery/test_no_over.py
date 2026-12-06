"""An aggregate's every-option case also comes without OVER, which BigQuery refuses beside some options."""

from __future__ import annotations

from operator import attrgetter

import pytest

from scripts.grammar_obligations._helpers.render import style_of, submissions
from scripts.grammar_obligations.models import Draft, FormStyle, Rendered, Spec
from scripts.syntax_obligations_bigquery._helpers.adapt import bigquery_config
from scripts.syntax_obligations_bigquery.constants import NO_OVER_NOTE
from tests.unit.scripts.syntax_obligations_bigquery._test_types import NoOverTestCase
from tests.unit.scripts.syntax_obligations_bigquery.helpers import ROOT


@pytest.mark.parametrize(
    "test_case",
    (
        NoOverTestCase(
            description="an aggregate with OVER gets every option without it",
            form="bq.functions.aggregate.avg",
            grammar=[
                "AVG ( [ DISTINCT ] <expression> [ WHERE <where_expression> ] ) "
                "[ OVER <over_clause> ]"
            ],
            expected_sql=[["SELECT AVG ( DISTINCT 1 WHERE TRUE ) FROM SQLQUACK_DATASET.t1"]],
        ),
        NoOverTestCase(
            description="of several lines with OVER, the one with the most options goes without it",
            form="bq.functions.aggregate.count",
            grammar=[
                "COUNT ( * ) [ OVER <over_clause> ]",
                "COUNT ( [ DISTINCT ] <expression> [ WHERE <where_expression> ] ) "
                "[ OVER <over_clause> ]",
            ],
            expected_sql=[["SELECT COUNT ( DISTINCT 1 WHERE TRUE ) FROM SQLQUACK_DATASET.t1"]],
        ),
        NoOverTestCase(
            description="a function without OVER gets no second every-option case",
            form="bq.functions.aggregate.avg",
            grammar=["AVG ( [ DISTINCT ] <expression> [ WHERE <where_expression> ] )"],
            expected_sql=[],
        ),
        NoOverTestCase(
            description="an expression form with OVER gets none either",
            form="bq.expressions.window-function-calls.window-function-syntax",
            grammar=["<function_name> ( [ <argument_list> ] [ <extra> ] ) [ OVER <over_clause> ]"],
            expected_sql=[],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_form_with_options_when_deriving_then_only_function_forms_with_over_add_a_case_without_it(
    test_case: NoOverTestCase,
) -> None:
    config, _ = bigquery_config(ROOT)
    family: str = test_case.form.split(".")[1]
    drafts, trees, _ = config.derive_trees(
        config=config, form=test_case.form, grammar=test_case.grammar
    )
    found: list[Draft] = list(filter(lambda draft: draft.note == NO_OVER_NOTE, drafts))
    style: FormStyle = style_of(config=config, family=family, form=test_case.form)
    rendered: list[list[Rendered]] = [
        submissions(config=config, trees=trees, style=style, spec=draft.spec or Spec(""), depths=())
        for draft in found
    ]

    assert [list(map(attrgetter("sql"), case)) for case in rendered] == test_case.expected_sql
