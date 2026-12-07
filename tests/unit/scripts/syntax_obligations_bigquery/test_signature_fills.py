"""Function operands: a fill whose type the documented signature does not take gets one it does."""

from __future__ import annotations

import pytest

from scripts.grammar_obligations._helpers.render import style_of
from scripts.grammar_obligations.models import FormStyle
from scripts.syntax_obligations_bigquery._helpers.adapt import bigquery_config
from scripts.syntax_obligations_bigquery.constants import JSON_FILL, JSON_STRING_FILL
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
            description="an integer coerces to FLOAT64, so ACOS keeps its integer operand",
            form="bq.functions.mathematical.acos",
            family="functions",
            expected_fills={"x": "1"},
        ),
        SignatureFillTestCase(
            description="PERCENTILE_CONT's unfilled FLOAT64 value gets a FLOAT64 fill",
            form="bq.functions.navigation.percentile-cont",
            family="functions",
            expected_fills={"value_expression": "1.5", "percentile": "0.5"},
        ),
        SignatureFillTestCase(
            description="IFNULL keeps its own fills, not those of IF, whose id begins IFNULL's",
            form="bq.functions.conditional-expressions.ifnull",
            family="functions",
            expected_fills={"expr": "1"},
        ),
        SignatureFillTestCase(
            description="a template array operand gets an array of the bound type, not a scalar",
            form="bq.functions.array.array-reverse",
            family="functions",
            expected_fills={"value": "[1]"},
        ),
        SignatureFillTestCase(
            description="an unfilled template array operand gets one too",
            form="bq.functions.array.array-slice",
            family="functions",
            expected_fills={"array_to_slice": "[1]", "start_offset": "1"},
        ),
        SignatureFillTestCase(
            description="an array fill's element type is read, so an INT64 array becomes a STRING one",
            form="bq.functions.array.array-to-string",
            family="functions",
            expected_fills={"array_expression": "['a']"},
        ),
        SignatureFillTestCase(
            description="the STRING overload gets JSON text in a string, the JSON one a JSON value",
            form="bq.functions.json.json-extract",
            family="functions",
            expected_fills={"json_string_expr": JSON_STRING_FILL, "json_expr": JSON_FILL},
        ),
        SignatureFillTestCase(
            description="JSON_OBJECT continues its key-value list with a whole pair",
            form="bq.functions.json.json-object",
            family="functions",
            expected_fills={"json_key_array": "[ 'a' ]"},
            expected_clauses={"[ , ... ]": ", 'b' , 2"},
        ),
        SignatureFillTestCase(
            description="an aggregate's WHERE modifier filters by a boolean and ORDER BY sorts by a column",
            form="bq.functions.aggregate.array-agg",
            family="functions",
            expected_fills={"where_expression": "TRUE", "key": "c1"},
        ),
        SignatureFillTestCase(
            description="a WHERE modifier after two arguments is not typed as a third argument",
            form="bq.functions.approximate-aggregate.approx-quantiles",
            family="functions",
            expected_fills={"where_expression": "TRUE", "number": "1"},
        ),
        SignatureFillTestCase(
            description="HAVING MAX keeps an orderable value, since it picks a row rather than filters",
            form="bq.functions.aggregate.any-value",
            family="functions",
            expected_fills={"having_expression": "1"},
        ),
        SignatureFillTestCase(
            description="ROUND with a rounding mode takes NUMERIC, so its operand is one",
            form="bq.functions.mathematical.round",
            family="functions",
            expected_fills={"x": "NUMERIC '1'"},
        ),
        SignatureFillTestCase(
            description="a range function's template binds to DATE, so its range operand is a date range",
            form="bq.functions.range.range-start",
            family="functions",
            expected_fills={"range_to_check": "RANGE<DATE> '[2020-01-01, 2020-02-01)'"},
        ),
        SignatureFillTestCase(
            description="a KEYS function names a key type, not a data type",
            form="bq.functions.aead-encryption.keys-new-keyset",
            family="functions",
            expected_fills={"key_type": "'AEAD_AES_GCM_256'"},
        ),
        SignatureFillTestCase(
            description="a raw-bytes key takes a raw key type and a 16-byte AES key",
            form="bq.functions.aead-encryption.keys-add-key-from-raw-bytes",
            family="functions",
            expected_fills={"key_type": "'AES_CBC_PKCS'", "raw_key_bytes": "b'0123456789012345'"},
        ),
        SignatureFillTestCase(
            description="GAP_FILL reads the time-series fixture and fills each named option",
            form="bq.functions.time-series.gap-fill",
            family="functions",
            expected_fills={
                "time_series_table": "SQLQUACK_DATASET.h1",
                "bucket_width": "INTERVAL 1 HOUR",
            },
            expected_clauses={
                "[ , partitioning_columns => <value> ]": ", partitioning_columns => [ 'c1' ]",
                "[ , value_columns => <value> ]": ", value_columns => [ ( 'v1' , 'null' ) ]",
            },
        ),
        SignatureFillTestCase(
            description="EXTERNAL_OBJECT_TRANSFORM reads the object table fixture, not a standard table",
            form="bq.functions.table-functions-built-in.external-object-transform",
            family="functions",
            expected_fills={
                "object_table_name": "SQLQUACK_DATASET.ot1",
                "transform_types_array": "[ 'SIGNED_URL' ]",
            },
        ),
        SignatureFillTestCase(
            description="OBJ.LIST lists public objects that exist, since the dry run lists the path",
            form="bq.functions.objectref.obj-list",
            family="functions",
            expected_fills={
                "uri": "'gs://cloud-samples-data/bigquery/tutorials/cymbal-pets/images/*.png'",
            },
        ),
        SignatureFillTestCase(
            description="a KLL point quantile takes phi between 0 and 1, not any FLOAT64",
            form="bq.functions.kll.kll-quantiles-extract-point-float64",
            family="functions",
            expected_fills={"phi": "0.5"},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_typed_function_form_when_its_operands_are_filled_then_each_fill_has_a_documented_type(
    test_case: SignatureFillTestCase,
) -> None:
    config, _ = bigquery_config(ROOT)
    found: FormStyle = style_of(config=config, family=test_case.family, form=test_case.form)

    assert (
        {name: found.fills.get(name) for name in test_case.expected_fills},
        {part: found.clauses.get(part) for part in test_case.expected_clauses},
    ) == (test_case.expected_fills, test_case.expected_clauses)
