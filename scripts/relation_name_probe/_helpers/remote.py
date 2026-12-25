"""Probes of the hosted engines, whose statements cannot write."""

from __future__ import annotations

import base64
import importlib
import json
import os
import urllib.request
from typing import Any, cast

from scripts.relation_name_probe._helpers.words import common_words, quoted_words
from scripts.relation_name_probe.constants import (
    BACKTICKS,
    BIGQUERY_ATTEMPTS,
    BIGQUERY_BAD_REQUEST,
    BIGQUERY_BARE,
    BIGQUERY_OK,
    BIGQUERY_PARSE_POSITION,
    BIGQUERY_QUALIFIED,
    BIGQUERY_VERDICT_STATUSES,
    DATABRICKS_BARE,
    DATABRICKS_CANCELED,
    DATABRICKS_QUALIFIED,
    DATABRICKS_SYNTAX_ERRORS,
    REMOTE_WORKERS,
    SNOWFLAKE_ACCESS_VARIABLE,
    SNOWFLAKE_BARE,
    SNOWFLAKE_JOIN_WORDS,
    SNOWFLAKE_QUALIFIED,
    SNOWFLAKE_SYNTAX_PHASE,
)
from scripts.relation_name_probe.exceptions import ProbeError
from scripts.relation_name_probe.models import Probe


def probe_snowflake() -> Probe:
    """Snowflake from `SNOWFLAKE_*` with no current database, also asked its parser's words."""
    from scripts.syntax_receipts._helpers.receipts import classify

    connector: Any = importlib.import_module("snowflake.connector")
    connection: Any = connector.connect(
        account=os.environ["SNOWFLAKE_ACCOUNT"],
        user=os.environ["SNOWFLAKE_USER"],
        authenticator="PROGRAMMATIC_ACCESS_TOKEN",
        token=os.environ[SNOWFLAKE_ACCESS_VARIABLE],
        role=os.environ["SNOWFLAKE_ROLE"],
        warehouse=os.environ["SNOWFLAKE_WAREHOUSE"],
    )
    cursor: Any = connection.cursor()
    cursor.execute("SELECT CURRENT_DATABASE(), CURRENT_VERSION()")
    database, version = cursor.fetchone()
    if database is not None:
        raise ProbeError("Snowflake opened a current database, so a probe statement could write")

    def fails_to_parse(sql: str) -> bool:
        try:
            connection.cursor().execute(sql)
        except connector.errors.ProgrammingError as error:
            phase: tuple[str, str] | None = classify(
                errno=error.errno, message=error.raw_msg or "", sqlstate=error.sqlstate
            )
            return phase is not None and phase[0] == SNOWFLAKE_SYNTAX_PHASE
        return False

    parser_words: set[str] = quoted_words(path="sqlbabel-syntax-snowflake/src/parser/constants.rs")
    return Probe(
        engine="snowflake",
        version=str(version),
        words=frozenset(common_words() | parser_words | SNOWFLAKE_JOIN_WORDS),
        fails_to_parse=fails_to_parse,
        bare=SNOWFLAKE_BARE,
        qualified=SNOWFLAKE_QUALIFIED,
        workers=REMOTE_WORKERS,
    )


def probe_bigquery() -> Probe:
    """BigQuery through the referee's transport, dry-running each statement."""
    from scripts.bigquery_receipts._helpers.engine import environment_transport
    from scripts.bigquery_receipts.constants import PROJECT_VARIABLE, RETRIED_STATUSES
    from scripts.bigquery_receipts.types import Transport

    send: Transport = environment_transport()
    path: str = f"/projects/{os.environ[PROJECT_VARIABLE]}/queries"

    def fails_to_parse(sql: str) -> bool:
        body: dict[str, object] = {"query": sql, "useLegacySql": False, "dryRun": True}
        for _attempt in range(BIGQUERY_ATTEMPTS):
            status, reply = send(method="POST", path=path, body=body)
            if status in RETRIED_STATUSES:
                continue
            if status == BIGQUERY_OK:
                return False
            error: dict[str, object] = cast("dict[str, object]", reply.get("error", {}))
            if status not in BIGQUERY_VERDICT_STATUSES:
                raise ProbeError(f"BigQuery answered {status} on: {sql}")
            message: str = str(error.get("message", ""))
            return (
                status == BIGQUERY_BAD_REQUEST
                and BIGQUERY_PARSE_POSITION.search(message) is not None
            )
        raise ProbeError(f"BigQuery gave no verdict on: {sql}")

    keywords: set[str] = quoted_words(path="sqlbabel-syntax-bigquery/src/keywords/constants.rs")
    return Probe(
        engine="bigquery",
        version="GoogleSQL",
        words=frozenset(common_words() | keywords),
        fails_to_parse=fails_to_parse,
        bare=BIGQUERY_BARE,
        qualified=BIGQUERY_QUALIFIED,
        workers=REMOTE_WORKERS,
        quotes=BACKTICKS,
    )


def databricks_statement(*, host: str, token: str, sql: str) -> dict[str, object]:
    """Run `sql` on the `DATABRICKS_WAREHOUSE_ID` warehouse and return the API's reply."""
    body: dict[str, str] = {
        "warehouse_id": os.environ["DATABRICKS_WAREHOUSE_ID"],
        "statement": sql,
        "wait_timeout": "50s",
        "on_wait_timeout": "CANCEL",
    }
    request: urllib.request.Request = urllib.request.Request(
        f"https://{host}/api/2.0/sql/statements",
        data=json.dumps(body).encode(),
        headers={"Authorization": f"Bearer {token}", "Content-Type": "application/json"},
    )
    return cast("dict[str, object]", json.loads(urllib.request.urlopen(request).read()))


def databricks_token(*, host: str) -> str:
    """An OAuth token for the `DATABRICKS_CLIENT_ID` service principal."""
    from scripts.databricks_receipts.constants import ENV_CLIENT_ID, ENV_CLIENT_SECRET

    client: str = f"{os.environ[ENV_CLIENT_ID]}:{os.environ[ENV_CLIENT_SECRET]}"
    request: urllib.request.Request = urllib.request.Request(
        f"https://{host}/oidc/v1/token",
        data=b"grant_type=client_credentials&scope=all-apis",
        headers={"Authorization": "Basic " + base64.b64encode(client.encode()).decode()},
    )
    return str(json.loads(urllib.request.urlopen(request).read())["access_token"])


def probe_databricks() -> Probe:
    """Databricks SQL from the `DATABRICKS_*` variables, through the statement execution API."""
    host: str = os.environ["DATABRICKS_HOST"].removeprefix("https://").rstrip("/")
    token: str = databricks_token(host=host)

    def fails_to_parse(sql: str) -> bool:
        reply: dict[str, object] = databricks_statement(host=host, token=token, sql=sql)
        status: dict[str, object] = cast("dict[str, object]", reply.get("status", {}))
        if status.get("state") == DATABRICKS_CANCELED:
            raise ProbeError(f"Databricks gave no verdict on: {sql}")
        error: str = json.dumps(status.get("error", {}))
        return any(code in error for code in DATABRICKS_SYNTAX_ERRORS)

    reply: dict[str, object] = databricks_statement(
        host=host, token=token, sql="SELECT current_version().dbsql_version"
    )
    result: dict[str, list[list[str]]] = cast("dict[str, list[list[str]]]", reply["result"])
    keywords: set[str] = quoted_words(path="sqlbabel-syntax-databricks/src/keywords/constants.rs")
    return Probe(
        engine="databricks",
        version=result["data_array"][0][0],
        words=frozenset(common_words() | keywords),
        fails_to_parse=fails_to_parse,
        bare=DATABRICKS_BARE,
        qualified=DATABRICKS_QUALIFIED,
        workers=REMOTE_WORKERS,
        quotes=BACKTICKS,
    )
