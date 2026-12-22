"""Map complete Statement Execution API responses to the importer's journal format."""

from __future__ import annotations

from uuid import uuid4

from scripts.databricks_receipts._helpers.judge import drop, failure_of
from scripts.databricks_receipts._helpers.receipts import digest, now
from scripts.databricks_receipts._helpers.rows import data_array, row_of, rows_of, texts_of
from scripts.databricks_receipts.classes.client import Client
from scripts.databricks_receipts.constants import CATALOG, STATE_FAILED, STATE_SUCCEEDED
from scripts.databricks_receipts.exceptions import RefereeError
from scripts.databricks_receipts.models import Failure
from scripts.databricks_receipts.types import Row
from scripts.databricks_results.constants import COLUMN_FIELDS, CREATE, EFFECT, ROW_COUNT
from scripts.duckdb_databricks.constants import TEMPORAL


def _rows(reply: Row) -> Row:
    """Never certify an incomplete or lossy JSON response as a recorded result."""
    manifest: Row = row_of(reply["manifest"])
    columns: list[Row] = rows_of(row_of(manifest["schema"])["columns"])
    rows: list[list[str]] = data_array(reply)
    if manifest.get("truncated") or len(rows) != manifest["total_row_count"]:
        raise RefereeError("Incomplete inline result")
    if any(len(row) != len(columns) for row in rows):
        raise RefereeError("Result width differs from the schema")
    recorded: list[Row] = []
    for column in columns:
        if TEMPORAL.search(str(column["type_name"])) or TEMPORAL.search(str(column["type_text"])):
            raise RefereeError("Temporal results require Arrow transport")
        recorded.append({key: column.get(key) for key in COLUMN_FIELDS})
    return {
        "columns": recorded,
        "rows": rows,
        "row_count": len(rows),
    }


def _outcome(*, reply: Row, command: str | None, returning: bool) -> Row:
    status: Row = row_of(reply["status"])
    if status["state"] == STATE_FAILED:
        failure: Failure = failure_of(reply)
        return {
            "state": STATE_FAILED,
            "error": {
                "error_code": row_of(status["error"]).get("error_code"),
                "message": failure.message,
                "sqlstate": failure.sqlstate or None,
            },
        }
    if status["state"] != STATE_SUCCEEDED:
        raise RefereeError("Statement did not finish")
    if command is None:
        return {"state": STATE_SUCCEEDED, **_rows(reply)}
    outcome: Row = {"state": STATE_SUCCEEDED, "command": command}
    if returning:
        outcome["returned"] = _rows(reply)
    if reply.get("manifest"):
        manifest: Row = row_of(reply["manifest"])
        schema: Row = row_of(manifest["schema"])
        if schema.get("column_count") == 0 and not schema.get("columns"):
            return outcome
        columns: list[Row] = rows_of(schema["columns"])
        names: list[object] = [c["name"] for c in columns]
        if ROW_COUNT in names:
            counts: list[list[str]] = data_array(reply)
            if command == CREATE and not counts and manifest.get("total_row_count") == 0:
                return outcome
            if len(counts) != 1 or len(counts[0]) != len(names):
                raise RefereeError("Incomplete affected row count")
            outcome["affected_rows"] = int(counts[0][names.index(ROW_COUNT)])
    return outcome


def _probes(*, client: Client, schema: str, probes: list[str]) -> list[Row]:
    return [_rows(client.require(sql=sql, schema=schema)) for sql in probes]


def _effect(*, client: Client, case: Row) -> Row:
    effect: Row = row_of(case[EFFECT])
    schema: str = f"sqb_e2_{uuid4().hex}"
    probes: list[str] = [
        sql.replace("<home_catalog>", CATALOG).replace("<case_schema>", schema)
        for sql in texts_of(effect["probes"])
    ]
    ids: list[str] = []
    outcomes: list[Row] = []
    client.require(sql=f"CREATE SCHEMA {CATALOG}.{schema}", schema=None)
    try:
        for sql in texts_of(case.get("setup", [])):
            client.require(sql=sql, schema=schema)
        before: list[Row] = _probes(client=client, schema=schema, probes=probes)
        for sql in texts_of(effect["statements"]):
            reply: Row = client.execute(sql=sql, schema=schema)
            ids.append(str(reply["statement_id"]))
            outcomes.append(
                _outcome(
                    reply=reply,
                    command=sql.split()[0].upper(),
                    returning=bool(effect.get("returning")),
                )
            )
        after: list[Row] = _probes(client=client, schema=schema, probes=probes)
    finally:
        drop(client=client, schema=schema)
    return {
        "state": STATE_SUCCEEDED,
        "statement_id_sha256": digest("\n".join(ids)),
        EFFECT: {
            "case_hash": case["case_hash"],
            "statements": outcomes,
            "before": before,
            "after": after,
            "names": {"home_catalog": CATALOG, "schema": schema},
        },
    }


def journal_line(*, client: Client, case: Row) -> Row:
    """Bind the answer to the submitted SQL and, for effects, the full pending case."""
    sql: str = str(case["source_sql"])
    reference: str = str(case["case_reference"])
    result: Row
    if case.get(EFFECT):
        result = _effect(client=client, case=case)
    else:
        reply: Row = client.execute(sql=sql, schema=None)
        result = _outcome(reply=reply, command=None, returning=False)
        result["statement_id_sha256"] = digest(str(reply["statement_id"]))
    return {
        "key": f"p:{reference}",
        "kind": EFFECT if case.get(EFFECT) else reference.split("/")[0],
        "construct": reference.split("#")[0],
        "case_hash": case["case_hash"],
        "sql_sha256": digest(sql),
        "recorded_at": now(),
        **result,
    }
