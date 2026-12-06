"""A page that says naming an argument is optional gives that argument a positional form."""

from __future__ import annotations

import pytest

from scripts.syntax_catalogue_bigquery._helpers.groups import converted, optional_names
from scripts.syntax_catalogue_bigquery.models import BigQueryPage
from tests.unit.scripts.syntax_catalogue_bigquery._test_types import OptionalNameTestCase

OPTIONAL_LEVEL: str = "- The optional `INT64` parameter `level` specifies the level. Naming this argument is optional.\n"


@pytest.mark.parametrize(
    "test_case",
    (
        OptionalNameTestCase(
            description="an optional argument keeps its comma outside the optional name",
            page_text=OPTIONAL_LEVEL,
            block="S2_CELLIDFROMPOINT(point_geography[, level => cell_level])",
            expected_grammar="S2_CELLIDFROMPOINT ( <point_geography> [ , [ level => ] <cell_level> ] )",
        ),
        OptionalNameTestCase(
            description="a required argument keeps its comma and its value",
            page_text="- `tolerance_meters`: `FLOAT64` the tolerance. Naming this argument is optional.\n",
            block="ST_BUFFERWITHTOLERANCE(geography, tolerance_meters => tolerance)",
            expected_grammar="ST_BUFFERWITHTOLERANCE ( <geography> , [ tolerance_meters => ] <tolerance> )",
        ),
        OptionalNameTestCase(
            description="an argument the page does not name stays named",
            page_text=OPTIONAL_LEVEL,
            block="ST_BUFFER(geography[, use_spheroid => boolean_expression])",
            expected_grammar="ST_BUFFER ( <geography> [ , use_spheroid => <boolean_expression> ] )",
        ),
        OptionalNameTestCase(
            description="without the sentence every name stays",
            page_text="- The optional `INT64` parameter `level` specifies the level.\n",
            block="S2_CELLIDFROMPOINT(point_geography[, level => cell_level])",
            expected_grammar="S2_CELLIDFROMPOINT ( <point_geography> [ , level => <cell_level> ] )",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_page_when_converting_a_call_then_only_the_names_it_makes_optional_are_optional(
    test_case: OptionalNameTestCase,
) -> None:
    page: BigQueryPage = BigQueryPage(
        path="standard-sql/geography_functions",
        id="doc.geography-functions",
        url="",
        title="",
        retrieved_utc="",
        page_sha256="",
        blocks=(),
        rows=(),
        text=test_case.page_text,
    )
    grammars: list[tuple[str, str]] = converted(
        text=test_case.block, placeholders=frozenset(), unnamed=optional_names(page)
    )
    assert [grammar for _, grammar in grammars] == [test_case.expected_grammar]
