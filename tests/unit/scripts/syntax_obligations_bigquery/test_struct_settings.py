"""A BigQuery ML or AI STRUCT names each setting field once: BigQuery refuses a duplicated one."""

from __future__ import annotations

from itertools import chain

import pytest

from scripts.grammar_obligations._helpers.render import style_of, submissions
from scripts.grammar_obligations.models import FormStyle, Rendered, Spec
from scripts.syntax_obligations_bigquery._helpers.adapt import bigquery_config
from scripts.syntax_obligations_bigquery._helpers.cases import repeated_settings
from tests.unit.scripts.syntax_obligations_bigquery._test_types import (
    RepeatedSettingTestCase,
    SettingListTestCase,
)
from tests.unit.scripts.syntax_obligations_bigquery.helpers import ROOT


@pytest.mark.parametrize(
    "test_case",
    (
        RepeatedSettingTestCase(
            description="a field written twice is named",
            sql="SELECT * FROM ML . GENERATE_TEXT ( MODEL m , TABLE t , STRUCT ( 40 AS TOP_K , 40 AS TOP_K ) )",
            expected_fields=["TOP_K"],
        ),
        RepeatedSettingTestCase(
            description="two different fields are not",
            sql="SELECT * FROM ML . GENERATE_TEXT ( MODEL m , TABLE t , STRUCT ( 40 AS TOP_K , 0.95 AS TOP_P ) )",
            expected_fields=[],
        ),
        RepeatedSettingTestCase(
            description="a nested STRUCT's fields belong to that STRUCT alone",
            sql="SELECT * FROM ML . GENERATE_TEXT ( MODEL m , TABLE t , STRUCT ( 0.5 AS THRESHOLD , "
            "[ STRUCT ( 'a' AS category , 'b' AS threshold ) ] AS SAFETY_SETTINGS ) )",
            expected_fields=[],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_case_sql_when_reading_its_struct_then_only_a_field_named_twice_is_repeated(
    test_case: RepeatedSettingTestCase,
) -> None:
    assert repeated_settings(test_case.sql) == test_case.expected_fields


@pytest.mark.parametrize(
    "test_case",
    (
        SettingListTestCase(
            description="a generation STRUCT's continued list names a second field",
            form="bq.functions.bqml.ml-generate-text",
            grammar=[
                "ML.GENERATE_TEXT ( MODEL <`PROJECT_ID.DATASET.MODEL_NAME`> , "
                "TABLE <`PROJECT_ID.DATASET.TABLE_NAME`> , STRUCT ( [ { <TOP_K> AS TOP_K "
                "| <TOP_P> AS TOP_P | <TEMPERATURE> AS TEMPERATURE } [ , ... ] ] ) )"
            ],
            expected_repeated=[],
        ),
        SettingListTestCase(
            description="a two-field evaluation STRUCT's continued list names the other field",
            form="bq.functions.bqml.ml-evaluate",
            grammar=[
                "ML.EVALUATE ( MODEL <`PROJECT_ID.DATASET.MODEL`> , TABLE <`PROJECT_ID.DATASET.TABLE`> "
                ", STRUCT ( [ { <THRESHOLD> AS THRESHOLD | <TRIAL_ID> AS TRIAL_ID } [ , ... ] ] ) )"
            ],
            expected_repeated=[],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_setting_list_when_rendering_every_case_then_no_case_repeats_a_field(
    test_case: SettingListTestCase,
) -> None:
    config, _ = bigquery_config(ROOT)
    drafts, trees, _ = config.derive_trees(
        config=config, form=test_case.form, grammar=test_case.grammar
    )
    style: FormStyle = style_of(config=config, family="functions", form=test_case.form)
    rendered: list[Rendered] = list(
        chain.from_iterable(
            submissions(
                config=config, trees=trees, style=style, spec=draft.spec or Spec(""), depths=()
            )
            for draft in drafts
        )
    )

    assert rendered
    assert list(chain.from_iterable(repeated_settings(case.sql) for case in rendered)) == (
        test_case.expected_repeated
    )
