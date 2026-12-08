"""Each case's outcome on the source engine, read from its receipt, never a translation's."""

from __future__ import annotations

import json
from pathlib import Path

from scripts.obligation_ids.types import Row


def source_outcomes(*, hashes: Path | None, receipts: Path | None, prefix: str) -> dict[str, str]:
    """Each case's receipt outcome keyed `<prefix>/<case reference>`; none without both paths."""
    if hashes is None or receipts is None:
        return {}
    outcomes: dict[str, str] = {}
    listed: list[Row] = json.loads(hashes.read_text())
    for case in listed:
        receipt: Path = receipts / f"{case['case_hash']}.json"
        if receipt.exists():
            outcome: object = json.loads(receipt.read_text()).get("outcome")
            if isinstance(outcome, str):
                outcomes[f"{prefix}/{case['case_reference']}"] = outcome
    return outcomes
