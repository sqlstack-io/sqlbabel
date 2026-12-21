"""Exact programs, not spelling or raw receipt matches, identify writer evidence."""

import base64
import json

import pytest

from scripts.compatibility._helpers.receipts import digest, direct_key, validate_receipt
from scripts.compatibility._helpers.writers import contract_key, writer_link
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from tests.unit.scripts.compatibility._test_types import WriterTestCase


@pytest.mark.parametrize(
    "test_case",
    (
        WriterTestCase("Databricks", "databricks", "bigquery"),
        WriterTestCase("BigQuery", "bigquery", "databricks"),
    ),
    ids=lambda case: case.description,
)
def test_given_a_direct_receipt_when_modes_share_sql_then_neither_inherits_a_verdict(
    test_case: WriterTestCase,
) -> None:
    row: Row = {
        "hash": "source",
        "ref": "q",
        "mode": "default",
        "order": "Bag",
        "conversion": {"sql": "SELECT CAST(1 AS DECIMAL(3,2)) AS amount", "setup": []},
        "inputs": [],
        "bindings": [],
        "clock": None,
        "effect": None,
        "values": True,
        "family": None,
        "profile": "default",
        "parameters": {},
        "pinned": {},
        "fixture_schema": {},
        "policy_sha256": "policy",
        "expected_divergence": None,
        "expected": {"outcome": "rows", "columns": [{"scale": 2}]},
    }
    writer: Row = {"target": test_case.target, "revision": "reader-test"}
    missing: Row = writer_link(row=row, writer=writer, receipts={})
    assert missing["state"] == "unproved"
    receipts: dict[str, str] = {missing["key"]: "raw"}
    default: Row = writer_link(row=row, writer=writer, receipts=receipts)
    allowed: Row = writer_link(row={**row, "mode": "allowed"}, writer=writer, receipts=receipts)
    assert default["state"] == allowed["state"] == test_case.expected_state
    assert default["invocation"] != allowed["invocation"]
    assert default["contract"] == allowed["contract"]
    for change in (
        {"order": "Ordered"},
        {"bindings": [{"marker": "?", "value": "1"}]},
        {"conversion": {"sql": "SELECT CAST(1 AS DECIMAL(2,2)) AS amount", "setup": []}},
        {"expected": {"outcome": "rows", "columns": [{"scale": 1}]}},
    ):
        assert contract_key({**row, **change}) != default["contract"]
    script: Row = {**row["conversion"], "setup": ["CREATE TABLE orders(id INTEGER)"]}
    assert (
        writer_link(row={**row, "conversion": script}, writer=writer, receipts=receipts)["state"]
        == "requires_script"
    )
    assert direct_key(target=test_case.target, source_hash="source", program=script) != direct_key(
        target=test_case.target, source_hash="source", program=row["conversion"]
    )


@pytest.mark.parametrize(
    "test_case",
    (
        WriterTestCase("Databricks", "databricks", "bigquery"),
        WriterTestCase("BigQuery", "bigquery", "databricks"),
    ),
    ids=lambda case: case.description,
)
def test_given_corrupt_or_cross_target_receipts_when_indexing_then_reject_them(
    test_case: WriterTestCase,
) -> None:
    metadata: str = json.dumps(
        {
            "case_hash": "x",
            "source_dialect": test_case.target,
            "outcome": "rows",
            "arrow_sha256": digest(b"a"),
        }
    )
    record: Row = {
        "key": "x",
        "metadata": metadata,
        "metadata_sha256": digest(metadata.encode()),
        "arrow": base64.b64encode(b"a").decode(),
    }
    validate_receipt(record=record, target=test_case.target)
    with pytest.raises(InputMismatch) as mismatch:
        validate_receipt(record=record, target=test_case.other)
    assert test_case.expected_error in str(mismatch.value)
    with pytest.raises(InputMismatch, match="Arrow"):
        validate_receipt(record={**record, "arrow": "Yg=="}, target=test_case.target)
