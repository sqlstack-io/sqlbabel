"""Check command refusals separately from successful source execution."""

import json
import os
from pathlib import Path

import pytest

import sqlbabel
from scripts.compatibility._helpers.inputs import standalone_refusals
from scripts.compatibility.constants import METRIC_ASSOCIATIONS
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import ScriptTestCase


@pytest.mark.parametrize(
    "test_case",
    (ScriptTestCase("default", False, 0), ScriptTestCase("strict", True, 0)),
    ids=lambda case: case.description,
)
def test_given_standalone_statements_when_converting_then_driver_results_do_not_count(
    test_case: ScriptTestCase,
) -> None:
    root: Path = Path(os.environ["SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE"])
    baseline: Row = json.loads(Path("coverage/translation/results-baseline.json").read_text())
    items: dict[str, Row] = standalone_refusals(snapshot=root, forms=baseline["forms"])
    assert len(items) == 62
    assert sum("case_id" in item for item in items.values()) == 21
    assert items["sf.dml.copy-files.from-select-from"]["steps"] == [13, 14]
    assert items["sf.ddl.alter-stage.refresh"]["steps"] == [10, 11]
    restored: Row = items["sf.ddl.undrop-stage"]["source_observation"]
    steps: list[Row] = json.loads((root / restored["receipt"]).read_text())["steps"]
    assert steps[24]["rows"] == []
    assert steps[29]["rows"] == steps[20]["rows"] == [["2", "11"], ["7", "-3"]]
    assert 30 in restored["steps"]
    transfer: Row = items["sf.dml.get"]["source_observation"]
    files: Row = json.loads((root / transfer["receipt"]).read_text())
    assert files["downloaded_utf8"] == files["uploaded_utf8"] == "7,-3\n2,11\n"
    assert (
        sum(item["outcome"] != "refused" for item in items.values()) == test_case.expected_partial
    )
    bindings: list[Row] = items["sf.expressions.bind-variables"]["bindings"]
    assert [b["sql"] for b in bindings] == ["SELECT ?", "SELECT :1"]
    assert all(b["parameters"] == [17] and b["snowflake"] == [["17"]] for b in bindings)
    semantic: list[Row] = items["sf.query.semantic-view"]["commands"]
    assert semantic[0]["rows"] == [["18"]]
    assert semantic[2]["rows"] == [["2"], ["5"], ["11"]]
    assert semantic[3]["rows"] == [["A", "7"], ["B", "11"]]
    assert [c["rows"] for c in items["sf.query.at-before.iceberg-version"]["commands"]] == [
        [["7"]],
        [["7"]],
    ]
    options: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
        strict=test_case.strict, no_config=True
    )
    for metric in METRIC_ASSOCIATIONS.values():
        assert "ADD DATA METRIC FUNCTION" in items[metric]["sql"]
        assert "rows" not in items[metric]
    for form, item in items.items():
        for command in item.get("bindings", item.get("commands", [item])):
            assert "source_error" not in command
            conversion: sqlbabel.Conversion = sqlbabel.convert(sql=command["sql"], options=options)
            assert not conversion.converted and not conversion.sql, form
            assert [d.code for d in conversion.diagnostics] == command["refusals"], form
    baseline["forms"]["sf.expressions.bind-variables"] = "matching"
    with pytest.raises(InputMismatch, match="bind-variables"):
        standalone_refusals(snapshot=root, forms=baseline["forms"])
