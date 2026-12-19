"""Pending case files in the format `sqlbabel pending` writes."""

from __future__ import annotations

from pathlib import Path

from sqlbabel_record.pending.main.evidence_directories import evidence_directories
from sqlbabel_record.pending.main.load_pending import load_pending
from sqlbabel_record.recording.constants import REPOSITORY_MARKER
from sqlbabel_record.recording.exceptions import RecorderError

CASE_HASH: str = "29c5ebb55926dab5055ab46ba08e010c775eab2da0124ac636ed33d87f56376c"
PENDING_FILE: str = """{
  "format": 1,
  "case_hash": "29c5ebb55926dab5055ab46ba08e010c775eab2da0124ac636ed33d87f56376c",
  "case_reference": "numeric/addition.toml#mixed_scales",
  "source_dialect": "snowflake",
  "session_parameters": {
    "TIMEZONE": "UTC",
    "USE_CACHED_RESULT": false,
    "WEEK_START": 0
  },
  "source_sql": "SELECT 1 AS ordinal",
  "duckdb_version": "v2.0.0"
}
"""

STORAGE_EFFECT: str = """
  "setup": ["CREATE FILE FORMAT csv_in TYPE = CSV", "CREATE STAGE inbox"],
  "source_sql": "ALTER FILE FORMAT csv_in SET FIELD_DELIMITER = '|'",
  "effect": {
    "statements": ["ALTER FILE FORMAT csv_in SET FIELD_DELIMITER = '|'"],
    "probes": [
      "SELECT LOWER(file_format_name) AS name, file_format_type, field_delimiter, skip_header, \
comment FROM information_schema.file_formats WHERE file_format_schema = CURRENT_SCHEMA() \
AND LOWER(file_format_name) IN ('csv_in', 'bar_in') ORDER BY 1",
      "SELECT LOWER(stage_name) AS name, stage_type, comment FROM information_schema.stages \
WHERE stage_schema = CURRENT_SCHEMA() AND LOWER(stage_name) IN ('inbox') ORDER BY 1",
      "SELECT $1::INT AS id, $2::INT AS units FROM @inbox ORDER BY 1, 2"
    ],
    "parts": {
      "statements_sha256": "dc4c5ccced05777deee555e0cd06b46d23b0a388fe099af321206fe1a9c06481",
      "setup_sha256": "00d8c74bc0b1085675bde19abbf37c4bb77c2d94736afc8a1ccc2ac1dfbac60d",
      "state_sha256": "8fd74898a8c4a94ca29681f07fac99606db0a6dbe61d1b4cbf9bd894b44840f5",
      "parameters_sha256": "36fc486c60c75074e924b789b2169463612777f76bdb79b3f4ee5d4e4a6ada86"
    }
  }"""

CONSTRAINT_EFFECT: str = """
  "setup": ["CREATE TABLE orders (id INT, units INT)",
            "INSERT INTO orders VALUES (1, 4)", "INSERT INTO orders VALUES (2, -2)"],
  "source_sql": "ALTER TABLE orders ADD CONSTRAINT orders_key PRIMARY KEY (id)",
  "effect": {
    "statements": ["ALTER TABLE orders ADD CONSTRAINT orders_key PRIMARY KEY (id)"],
    "probes": [
      "SELECT LOWER(constraint_name) AS name, constraint_type, enforced \
FROM information_schema.table_constraints WHERE table_schema = CURRENT_SCHEMA() \
AND LOWER(table_name) = 'orders' AND LOWER(constraint_name) IN ('orders_key') ORDER BY 1",
      "SELECT * FROM orders ORDER BY 1"
    ],
    "parts": {
      "statements_sha256": "361f2fd8d156639cc9516f2dc111f9507c4a41ba25c2c7b7088d85aae480d27e",
      "setup_sha256": "f70a9100489779205da0a1bc113e92974b5f0c4da2ebc2a969d40adea9206b87",
      "state_sha256": "b2a4d6ebdf55bac0b9e9f474ff8b18ebe7eb7dc6061b347f8f6d1f88d4976ac9",
      "parameters_sha256": "36fc486c60c75074e924b789b2169463612777f76bdb79b3f4ee5d4e4a6ada86"
    }
  }"""


def references(*, directory: Path, file_name: str, text: str) -> tuple[str, ...] | None:
    """The case references loaded from one pending file, or `None` when it is rejected."""
    (directory / file_name).write_text(text, encoding="utf-8")
    try:
        return tuple(case.case_reference for case in load_pending(directory))
    except RecorderError:
        return None


def missing_directory_references(directory: Path) -> tuple[str, ...] | None:
    """The references loaded from a directory that does not exist, or `None` when refused."""
    try:
        return tuple(case.case_reference for case in load_pending(directory / "missing"))
    except RecorderError:
        return None


def resolved_directories(
    *,
    root: Path,
    marker_at: str | None,
    working_directory: str,
    pending: str | None,
    results: str | None,
) -> tuple[str, str] | None:
    """The resolved directories relative to `root`, or `None` when resolution fails."""
    for directory in filter(None, (marker_at,)):
        (root / directory).mkdir(parents=True, exist_ok=True)
        (root / directory / REPOSITORY_MARKER).write_text("schema_version = 1\n", encoding="utf-8")
    start: Path = root / working_directory
    start.mkdir(parents=True, exist_ok=True)
    explicit: dict[str, Path | None] = {
        name: next(map(root.joinpath, filter(None, (value,))), None)
        for name, value in (("pending", pending), ("results", results))
    }
    try:
        found: tuple[Path, Path] = evidence_directories(
            pending=explicit["pending"], results=explicit["results"], working_directory=start
        )
    except RecorderError:
        return None
    return (found[0].relative_to(root).as_posix(), found[1].relative_to(root).as_posix())
