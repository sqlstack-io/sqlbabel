"""Keep construct predictions separate from the exact observations used to evaluate them."""

import tomllib
from collections import defaultdict
from pathlib import Path

import duckdb

from scripts.compatibility._helpers.receipts import digest, fingerprint
from scripts.compatibility._helpers.writers import (
    contract_key,
    reader_rows,
    setup_link,
    setup_programs,
    writer_link,
)
from scripts.compatibility.constants import (
    BIGQUERY,
    DATABRICKS,
    REFUSAL,
    REPLAY_ENGINES,
    ROWS,
    SNOWFLAKE,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from scripts.constructs._helpers.count_contracts import count_contract
from scripts.constructs._helpers.text_predicates import select_witnesses, text_prediction
from scripts.constructs.constants import (
    COUNT_INPUTS,
    COUNT_METRICS,
    COUNT_MODES,
    COUNT_PANEL,
    COUNT_PROBES,
    COUNT_RULES,
    COUNT_SAMPLE_SIZE,
    COUNT_WITNESSES,
    COUNT_WRITER_POLICY,
    TEXT_PANEL,
    VALUES_EQUAL,
    WRITER_REFUSED,
)


def _negative(*, row: Row, program: Row) -> None:
    """A count with a different cast, input cardinality or NULL policy needs another proof."""
    sql: str = program["sql"]
    for before, after in (
        ("DECIMAL(18,0)", "DECIMAL(18,1)"),
        ("UNION ALL", "UNION"),
        ("THEN 1 END", "THEN 1 ELSE 0 END"),
        ("DISTINCT `X`", "`X`"),
        ("NOT BETWEEN", "BETWEEN"),
        (" DIV 2", " DIV 3"),
        ("NULLIF(COUNT(*), 0)", "COUNT(`X`)"),
        ("0.0001", "0.00001"),
        ("0.000000001", "0.00000001"),
        ("WEEKDAY(`X`) + 1", "WEEKDAY(`X`)"),
    ):
        if before in sql and count_contract(
            row=row, program={**program, "sql": sql.replace(before, after)}
        ):
            raise InputMismatch(f"unprotected count interaction: {row['ref']}")


def _prediction(*, row: Row, program: Row, writer: Row) -> Row | None:
    match: tuple[str, bool] | None = count_contract(row=row, program=program)
    if not match:
        return None
    operation, eligible = match
    _negative(row=row, program=program)
    probe: str | None = COUNT_WITNESSES.get(fingerprint(row["inputs"][0])) if eligible else None
    link: Row = writer_link(row=row, writer=writer, receipts={})
    return {
        "operation": operation,
        "probe": probe,
        "contract": link["contract"],
        "invocation": setup_link(link=link, program=program)["invocation"],
        "writer_sql": digest(program["sql"].encode()),
        "reader": fingerprint(row),
    }


def _scan(
    *, source: str, directory: Path, writer: Row, connection: duckdb.DuckDBPyConnection
) -> Row:
    path: Path = directory / "reader-contracts.jsonl"
    programs: dict[tuple[str, str], Row] = setup_programs(contracts=path, target=DATABRICKS)
    pin: Row = tomllib.loads(Path("evidence.toml").read_text())["pins"][source]
    scope: dict[str, set[str]] = defaultdict(set)
    contracts: set[str] = set()
    predictions: Row = {mode: {} for mode in COUNT_MODES}
    text: Row = {mode: {} for mode in COUNT_MODES}
    for row in reader_rows(contracts=path, links=directory / "reader-links.json", source=source):
        if row["pin"] != pin:
            raise InputMismatch(f"stale {source} evidence")
        conversion: Row = row["conversion"]
        if REFUSAL in conversion:
            continue
        contract: str = contract_key(row)
        contracts.add(contract)
        rules: tuple[str, ...] = tuple(sorted(conversion.get("provenance", {}).get("shapes", {})))
        if rules == COUNT_RULES and len(row["inputs"]) == 1:
            kind: str = row["inputs"][0]["type"]
            if kind in COUNT_INPUTS:
                scope[kind].add(contract)
        mode, ref = row["mode"], row["ref"]
        program: Row | None = programs.get((mode, ref))
        if program and (prediction := _prediction(row=row, program=program, writer=writer)):
            predictions[mode][ref] = prediction
        elif program and (
            candidate := text_prediction(
                connection=connection, row=row, program=program, writer=writer
            )
        ):
            text[mode][ref] = candidate
    return {
        "contracts": len(contracts),
        "count_groups": {k: len(v) for k, v in scope.items()},
        "new_contracts": 0,
        "new_cases": 0,
        "predictions": predictions,
        "text_predictions": text,
    }


def _roles(probes: set[str | tuple[str, ...]]) -> set[str]:
    roles: set[str] = set()
    for probe in probes:
        if isinstance(probe, str):
            roles.add(probe)
        else:
            roles.update(probe)
    roles.discard("shared")
    return roles


def _compare(*, exact: Row, predictions: Row, panel_digest: str) -> Row:
    probes: dict[str, dict[str, set[str | tuple[str, ...]]]] = defaultdict(lambda: defaultdict(set))
    conflicts: Row = {}
    unavailable: Row = {}
    operations: set[str] = set()
    held_out: set[str] = set()
    witness_sql: set[str] = set()
    compared_sql: set[str] = set()
    cases: set[str] = set()
    contracts: set[str] = set()
    for mode in COUNT_MODES:
        records: Row = predictions[mode]
        panel: Row = {}
        for ref, record in records.items():
            panel[ref] = {k: record[k] for k in ("operation", "probe", "contract", "writer_sql")}
        if fingerprint(panel) != panel_digest:
            raise InputMismatch(f"changed COUNT witnesses or holdouts: {mode}")
        for ref, candidate in records.items():
            observation: Row = exact[mode]["cases"][ref]
            if (
                candidate["reader"] != observation["reader_sha256"]
                or candidate["invocation"] != observation["invocation"]
                or candidate["contract"] != observation["contract"]
            ):
                raise InputMismatch(f"route changed during comparison: {ref}")
            operation: str = candidate["operation"]
            operations.add(operation)
            if observation["observation"] is None or not observation["supplement_sha256"]:
                unavailable[f"{mode}:{ref}"] = observation["reason"]
                continue
            if observation["reason"] != ROWS or observation["observation"] != ROWS:
                conflicts[f"{mode}:{ref}"] = observation["reason"]
                continue
            candidate["observation"] = observation["supplement_sha256"]
            cases.add(ref)
            contracts.add(candidate["contract"])
            compared_sql.add(candidate["writer_sql"])
            if candidate["probe"]:
                witness_sql.add(candidate["writer_sql"])
                probes[operation][mode].add(candidate["probe"])
            else:
                held_out.add(candidate["contract"])
    missing: list[str] = []
    for op in sorted(operations):
        if any(_roles(probes[op][mode]) != set(COUNT_PROBES) for mode in COUNT_MODES):
            missing.append(op)
    failed: bool = bool(missing or conflicts or unavailable or not held_out or exact["failed"])
    return {
        "failed": failed,
        "disagreements": conflicts,
        "unavailable": unavailable,
        "incomplete": missing,
        "interactions": [] if failed else sorted(operations),
        "compared_cases": len(cases),
        "compared_contracts": len(contracts),
        "held_out_contracts": len(held_out),
        "compared_writer_sql": len(compared_sql),
        "witness_writer_sql": len(witness_sql),
        "held_out_writer_sql": len(compared_sql - witness_sql),
    }


def comparison(*, exact: Row, directory: Path, bigquery: Path) -> Row:
    base: Path = Path("crates/sqlbabel-convert/src/duckdb/conversion/_helpers/databricks")
    rules: Row = {str(f): f.read_text() for f in (*base.glob("metric*.rs"), base / "fixtures.rs")}
    if (
        fingerprint({"inputs": rules}) != COUNT_METRICS
        or exact["writer"]["policy_sha256"] != COUNT_WRITER_POLICY
        or exact["engine"] != REPLAY_ENGINES[1]
    ):
        raise InputMismatch("review the changed metric writer, policy or engine")
    sample: Row = exact["sample"]["cases"]
    if len(sample) != COUNT_SAMPLE_SIZE:
        raise InputMismatch("incomplete route sample")
    for ref, case in sample.items():
        for mode in COUNT_MODES:
            check: Row = case[mode]
            if not check["converted"] and check["reason"] == WRITER_REFUSED:
                continue
            if check["reason"] != ROWS or check["reader_control"]["state"] != VALUES_EQUAL:
                raise InputMismatch(f"failed route sample: {mode}:{ref}")
    with duckdb.connect(config={"enable_external_access": False}) as connection:
        snow: Row = _scan(
            source=SNOWFLAKE, directory=directory, writer=exact["writer"], connection=connection
        )
        other: Row = _scan(
            source=BIGQUERY, directory=bigquery, writer=exact["writer"], connection=connection
        )
    if any(other["predictions"].values()) or any(other["text_predictions"].values()):
        raise InputMismatch("BigQuery needs its own reader controls and whole-route sample")
    counts: Row = _compare(exact=exact, predictions=snow["predictions"], panel_digest=COUNT_PANEL)
    panels: Row = {m: select_witnesses(snow["text_predictions"][m]) for m in COUNT_MODES}
    text: Row = _compare(exact=exact, predictions=snow["text_predictions"], panel_digest=TEXT_PANEL)
    return {
        "method": "shadow",
        "fresh_executions": 0,
        "sample": sample,
        "writer": exact["writer"],
        "engine": exact["engine"],
        SNOWFLAKE: snow,
        BIGQUERY: other,
        **counts,
        "text_predicates": {**text, "panels": panels},
        "failed": counts["failed"] or text["failed"],
    }
