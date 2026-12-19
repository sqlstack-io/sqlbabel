"""Parsing one pending case file."""

from __future__ import annotations

import hashlib
import json
import re
from pathlib import Path

from sqlbabel_record.recording.constants import (
    CASE_SETUP_KEY,
    COMMENTS_PROBE,
    COMPILE_ERROR_KEY,
    CONSTRAINTS_PROBE,
    EFFECT_FIELDS,
    EFFECT_KEY,
    EVIDENCE_FORMAT,
    EXPECTED_ERROR_KEY,
    FILE_FORMATS_PROBE,
    HASH_NAME_LENGTH,
    HEX_DIGITS,
    OPTIONAL_PENDING_KEYS,
    PENDING_KEYS,
    PINNED_KEY,
    SEQUENCES_PROBE,
    SETUP_KEY,
    SNOWFLAKE_DIALECT,
    STAGES_PROBE,
    TABLES_PROBE,
    VALUES_KEY,
)
from sqlbabel_record.recording.exceptions import RecorderError
from sqlbabel_record.recording.models import PendingCase, PendingEffect
from sqlbabel_record.recording.types import SessionValue


def is_case_file(path: Path) -> bool:
    """Whether `path` is named `<case hash>.json`."""
    return len(path.stem) == HASH_NAME_LENGTH and set(path.stem) <= HEX_DIGITS


def parse_pending(path: Path) -> PendingCase:
    """The pending case in `path`; its keys and hash must match the format exactly."""
    document: object = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(document, dict) or set(document) - OPTIONAL_PENDING_KEYS != PENDING_KEYS:
        raise RecorderError(f"{path.name}: not a pending case file")
    values: object = document.get(VALUES_KEY, True)
    if not isinstance(values, bool):
        raise RecorderError(f"{path.name}: values must be true or false")
    compile_error: object = document.get(COMPILE_ERROR_KEY, False)
    if not isinstance(compile_error, bool):
        raise RecorderError(f"{path.name}: compile_error must be true or false")
    expected_error: object = document.get(EXPECTED_ERROR_KEY, False)
    if not isinstance(expected_error, bool):
        raise RecorderError(f"{path.name}: expected_error must be true or false")
    setup: object = document.get(SETUP_KEY, [])
    if not isinstance(setup, list) or not all(isinstance(statement, str) for statement in setup):
        raise RecorderError(f"{path.name}: setup_sql must be a list of statements")
    case_setup: object = document.get(CASE_SETUP_KEY, [])
    if not isinstance(case_setup, list) or not all(
        isinstance(statement, str) for statement in case_setup
    ):
        raise RecorderError(f"{path.name}: setup must be a list of statements")
    if SETUP_KEY in document and CASE_SETUP_KEY in document:
        raise RecorderError(f"{path.name}: a case has setup or functions, never both")
    if document["format"] != EVIDENCE_FORMAT or document["case_hash"] != path.stem:
        raise RecorderError(f"{path.name}: unexpected format or case hash")
    parameters: object = document["session_parameters"]
    if not isinstance(parameters, dict):
        raise RecorderError(f"{path.name}: session_parameters is not an object")
    pinned: object = document.get(PINNED_KEY, {})
    if not isinstance(pinned, dict):
        raise RecorderError(f"{path.name}: pinned_parameters is not an object")
    effect: PendingEffect | None = None
    if EFFECT_KEY in document:
        if (
            not case_setup
            or document["source_dialect"] != SNOWFLAKE_DIALECT
            or compile_error
            or expected_error
            or not values
        ):
            raise RecorderError(f"{path.name}: effects require Snowflake setup and comparable rows")
        effect = _effect(path=path, value=document[EFFECT_KEY])
        if document["source_sql"] != ";\n".join(effect.statements):
            raise RecorderError(f"{path.name}: effect statements differ from source SQL")
        parts: dict[str, object] = {
            "statements_sha256": effect.statements,
            "setup_sha256": case_setup,
            "parameters_sha256": parameters,
            "state_sha256": [_probe_state(sql) for sql in effect.probes],
        }
        for key, part in parts.items():
            data: str = json.dumps(
                part,
                sort_keys=isinstance(part, dict),
                separators=(",", ":"),
                ensure_ascii=False,
            )
            if hashlib.sha256(data.encode()).hexdigest() != effect.parts[key]:
                raise RecorderError(f"{path.name}: stale effect {key}")
    return PendingCase(
        case_hash=str(document["case_hash"]),
        case_reference=str(document["case_reference"]),
        source_dialect=str(document["source_dialect"]),
        session_parameters=tuple(
            sorted((str(key), _value(path=path, value=value)) for key, value in parameters.items())
        ),
        source_sql=str(document["source_sql"]),
        duckdb_version=str(document["duckdb_version"]),
        values=values,
        setup_sql=tuple(setup),
        setup=tuple(case_setup),
        pinned_parameters=tuple(
            sorted((str(key), _value(path=path, value=value)) for key, value in pinned.items())
        ),
        compile_error=compile_error,
        expected_error=expected_error,
        effect=effect,
    )


def _probe_state(sql: str) -> dict[str, object]:
    """Keep StateProbe's serialized field order: catalogue, table, names."""
    table: re.Match[str] | None = re.fullmatch(
        r"SELECT \* FROM ([A-Za-z][A-Za-z0-9_]*) ORDER BY 1", sql
    )
    if table:
        return {"table": table[1]}
    stage: re.Match[str] | None = re.fullmatch(
        r"SELECT \$1::INT AS id, \$2::INT AS units FROM @([a-z][a-z0-9_]*) ORDER BY 1, 2", sql
    )
    if stage:
        return {"catalogue": "stage_rows", "table": stage[1]}
    if sql == TABLES_PROBE:
        return {"catalogue": "tables"}
    names: list[str] = re.findall(r"'([a-z][a-z0-9_]*)'", sql)
    if names:
        if sql == COMMENTS_PROBE.format(table=names[0]):
            return {"catalogue": "comments", "table": names[0]}
        quoted: list[str] = [f"'{name}'" for name in names]
        if len(names) > 1 and sql == CONSTRAINTS_PROBE.format(
            table=names[0], names=", ".join(quoted[1:])
        ):
            return {"catalogue": "constraints", "table": names[0], "names": names[1:]}
        if sql == STAGES_PROBE.format(names=", ".join(quoted)):
            return {"catalogue": "stages", "names": names}
        if sql == FILE_FORMATS_PROBE.format(names=", ".join(quoted)):
            return {"catalogue": "file_formats", "names": names}
        if sql == SEQUENCES_PROBE.format(names=", ".join(quoted)):
            return {"catalogue": "sequences", "names": names}
    raise RecorderError("unsupported Snowflake effect probe")


def _effect(*, path: Path, value: object) -> PendingEffect:
    if not isinstance(value, dict) or set(value) != EFFECT_FIELDS:
        raise RecorderError(f"{path.name}: expected effect statements, probes and parts")
    for key in ("statements", "probes"):
        items: object = value[key]
        if (
            not isinstance(items, list)
            or not items
            or not all(isinstance(sql, str) and sql.strip() for sql in items)
        ):
            raise RecorderError(f"{path.name}: effect {key} must be a nonempty list of SQL strings")
    parts: object = value["parts"]
    keys: set[str] = {"statements_sha256", "setup_sha256", "state_sha256", "parameters_sha256"}
    if (
        not isinstance(parts, dict)
        or set(parts) != keys
        or not all(
            isinstance(digest, str)
            and len(digest) == HASH_NAME_LENGTH
            and set(digest) <= HEX_DIGITS
            for digest in parts.values()
        )
    ):
        raise RecorderError(f"{path.name}: invalid effect part hashes")
    return PendingEffect(tuple(value["statements"]), tuple(value["probes"]), parts)


def _value(*, path: Path, value: object) -> SessionValue:
    if isinstance(value, bool | int | str):
        return value
    raise RecorderError(f"{path.name}: unsupported session parameter value {value!r}")
