"""Function operands: a fill whose type the documented signature does not take gets one it does."""

from __future__ import annotations

import pytest

from scripts.syntax_obligations_bigquery._helpers.adapt import (
    catalogue_fills,
    signature_fills,
    style,
)
from tests.unit.scripts.syntax_obligations_bigquery._test_types import SignatureFillTestCase
from tests.unit.scripts.syntax_obligations_bigquery.helpers import ROOT


@pytest.mark.parametrize(
    "test_case",
    (
        SignatureFillTestCase(
            description="COUNTIF counts a boolean, not the number its operand's name suggests",
            form="bq.functions.aggregate.countif",
            family="functions",
            expected_fills={"expression": "TRUE"},
        ),
        SignatureFillTestCase(
            description="STRING_AGG aggregates a string",
            form="bq.functions.aggregate.string-agg",
            family="functions",
            expected_fills={"expression": "'a'"},
        ),
        SignatureFillTestCase(
            description="AEAD's additional data is bytes, not a string",
            form="bq.functions.aead-encryption.aead-decrypt-bytes",
            family="functions",
            expected_fills={"additional_data": "b'a'"},
        ),
        SignatureFillTestCase(
            description="PARSE_TIME's unnamed time string gets a string; its format keeps its own",
            form="bq.functions.time.parse-time",
            family="functions",
            expected_fills={"format_string": "'%Y'", "time_string": "'a'"},
        ),
        SignatureFillTestCase(
            description="an integer coerces to FLOAT64, so PERCENTILE_CONT keeps it and fills the rest",
            form="bq.functions.aggregate-dp.percentile-cont",
            family="functions",
            expected_fills={"expression": "1", "percentile": "1.5"},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_typed_function_form_when_its_operands_are_filled_then_each_fill_has_a_documented_type(
    test_case: SignatureFillTestCase,
) -> None:
    fills: dict[str, str] = catalogue_fills(ROOT)
    typed: dict[str, str] = signature_fills(root=ROOT, fills=fills).get(test_case.form, {})

    filled: dict[str, str] = style(
        form=test_case.form, family=test_case.family, fills={**fills, **typed}
    ).fills

    assert {name: filled.get(name) for name in test_case.expected_fills} == test_case.expected_fills
