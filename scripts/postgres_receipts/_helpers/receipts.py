"""Receipts, private raw records and the run audit of one referee run."""

from __future__ import annotations

import hashlib
import json
from datetime import UTC, datetime
from pathlib import Path

from scripts.postgres_receipts.constants import (
    ACCEPTED,
    ENGINE,
    ENGINE_BUILD,
    ENGINE_VERSION,
    IMAGE,
    OUTCOME_ACCEPTED,
    OUTCOME_ERROR,
    RECEIPT_FORMAT,
    RUN_AUDIT_FORMAT,
)
from scripts.postgres_receipts.models import Observation
from scripts.postgres_receipts.types import Row


def canonical(value: object) -> str:
    """The canonical JSON text the hashes are taken over."""
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


def digest(text: str) -> str:
    """SHA-256 of UTF-8 text, in hex."""
    return hashlib.sha256(text.encode()).hexdigest()


def now() -> str:
    """The current time, RFC 3339 in UTC."""
    return datetime.now(UTC).isoformat()


def image_sha256(image_digest: str) -> str:
    """The image digest's hex, as engine_image_sha256 carries it."""
    return image_digest.removeprefix("sha256:")


def capture_sha256(*, run_audit_sha256: str, packet_sha256: str) -> str:
    """The published capture hash: the run audit's and the packet's hashes joined by a space."""
    return digest(f"{run_audit_sha256} {packet_sha256}")


def raw_record(*, case: Row, observation: Observation, evidence: Row, context: Row) -> Row:
    """The private record of one case: the case as submitted and everything observed."""
    return {
        "case": case,
        "observation": observation.__dict__,
        "evidence": evidence,
        "server": {"image": IMAGE, "build": ENGINE_BUILD, "digest": context["image_digest"]},
        "recorded_at": context["recorded_at"],
    }


def receipt(*, case: Row, observation: Observation, context: Row) -> Row:
    """The published receipt of one case, format /3: bound to its run only by capture_sha256."""
    return {
        "format": RECEIPT_FORMAT,
        "case_id": case["case_id"],
        "sql_sha256": case["sql_sha256"],
        "setup_sha256": case["setup_sha256"],
        "session_sha256": case["session_sha256"],
        "session_parameters": case["session"],
        "capture_method": case["capture"],
        "capture_sha256": context["capture_sha256"],
        "engine": ENGINE,
        "engine_version": ENGINE_VERSION,
        "engine_image_sha256": image_sha256(str(context["image_digest"])),
        "engine_code": observation.engine_code,
        "parser_check": observation.parser_check,
        "parse_only_sqlstate": observation.parse_only_code,
        "recorded_at": context["recorded_at"],
        "outcome": OUTCOME_ACCEPTED if observation.phase == ACCEPTED else OUTCOME_ERROR,
        "sqlstate": observation.engine_code,
        "phase": observation.phase,
        "phase_basis": observation.basis,
        "message": observation.message,
        "raw_record_sha256": context["raw_record_sha256"],
    } | ({} if observation.raw_parser is None else {"raw_parser": observation.raw_parser})


def run_audit(
    *, run_id: str, image_digest: str, raw_digests: list[str], phases: Row, raw_parser: str
) -> Row:
    """A run's private audit: the image and raw parser that answered, each raw record's digest."""
    return {
        "format": RUN_AUDIT_FORMAT,
        "run_id": run_id,
        "engine": ENGINE,
        "engine_version": ENGINE_VERSION,
        "engine_build": ENGINE_BUILD,
        "image": IMAGE,
        "image_digest": image_digest,
        "raw_parser": raw_parser,
        "raw_records_sha256": digest(canonical(raw_digests)),
        "receipts": len(raw_digests),
        "phases": phases,
    }


def write_jsonl(*, path: Path, rows: list[Row]) -> None:
    """One canonical JSON object per line."""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("".join(canonical(row) + "\n" for row in rows))
