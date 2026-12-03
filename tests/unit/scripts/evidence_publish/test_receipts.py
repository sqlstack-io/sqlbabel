"""Publishing private receipt lines."""

from __future__ import annotations

import hashlib
from typing import Any

import pytest

from scripts.evidence_publish._helpers.receipts import published
from tests.unit.scripts.evidence_publish._test_types import PublishedBasisTestCase

_QUERY_ID: str = "01b2c3d4-0000-4a1b-0000-0123456789ab"
_DIGEST: str = hashlib.sha256(_QUERY_ID.encode("utf-8")).hexdigest()


@pytest.mark.parametrize(
    "test_case",
    (
        PublishedBasisTestCase(
            description="a basis naming the receipt's query id names its SHA-256 instead",
            phase_basis=f"errno; from query history {_QUERY_ID}, the run stopped",
            account_basis=f"shown by {_QUERY_ID}",
            expected_phase_basis=f"errno; from query history {_DIGEST}, the run stopped",
            expected_account_basis=f"shown by {_DIGEST}",
        ),
        PublishedBasisTestCase(
            description="a basis naming no query id is published as it is",
            phase_basis="errno",
            account_basis="shown by SHOW PARAMETERS",
            expected_phase_basis="errno",
            expected_account_basis="shown by SHOW PARAMETERS",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_receipt_when_publishing_then_no_basis_names_its_query_id(
    test_case: PublishedBasisTestCase,
) -> None:
    record: dict[str, Any] = {
        "format": "sqlquack-syntax-receipt/1",
        "case_id": "query.select-17",
        "capture_method": "execute",
        "run_id": "run-1",
        "query_id": _QUERY_ID,
        "run_audit_sha256": "a" * 64,
        "packet_sha256": "b" * 64,
        "phase_basis": test_case.phase_basis,
        "account_state": {"TIMEZONE": {"basis": test_case.account_basis, "value": "UTC"}},
    }

    out: dict[str, Any] = published(record=record, mapping={})

    assert _QUERY_ID not in repr(out)
    assert out["query_id_sha256"] == _DIGEST
    assert out["phase_basis"] == test_case.expected_phase_basis
    assert out["account_state"]["TIMEZONE"]["basis"] == test_case.expected_account_basis
