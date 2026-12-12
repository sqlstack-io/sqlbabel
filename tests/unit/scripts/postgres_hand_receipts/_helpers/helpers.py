"""A hand case and its 18.6 receipt for the hand-receipt checker's tests."""

from __future__ import annotations

from scripts.postgres_hand_receipts._helpers.entries import hand_case
from scripts.postgres_hand_receipts.constants import IMAGE_SHA256
from scripts.postgres_receipts.types import Row

ENTRY: Row = {"id": "join-using-alias", "reason": "why", "sql": "SELECT 1"}
CASE: Row = hand_case(entry=ENTRY)
CASE_ID: str = str(CASE["case_id"])


def recorded(**changes: object) -> Row:
    """A receipt of CASE as the 18.6 recorder writes it, with `changes` applied."""
    receipt: Row = {
        "case_id": CASE_ID,
        "sql_sha256": CASE["sql_sha256"],
        "setup_sha256": CASE["setup_sha256"],
        "session_sha256": CASE["session_sha256"],
        "capture_method": CASE["capture"],
        "engine": "postgres",
        "engine_version": "18.6",
        "engine_image_sha256": IMAGE_SHA256,
        "phase": "accepted",
        "outcome": "accepted",
    }
    receipt.update(changes)
    return receipt


def recorded_without_outcome() -> Row:
    """A receipt of CASE that names no outcome."""
    receipt: Row = recorded()
    del receipt["outcome"]
    return receipt
