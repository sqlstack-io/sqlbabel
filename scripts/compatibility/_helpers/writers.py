"""Bind one writer invocation to an exact reader emission, independently per mode."""

import json
import re
import subprocess
from collections.abc import Iterator
from itertools import product
from pathlib import Path

import duckdb

from scripts.compatibility._helpers.receipts import digest, direct_key, fingerprint
from scripts.compatibility._helpers.route_rows import (
    closing,
    masked,
    reader_control,
    replay_connection,
)
from scripts.compatibility.constants import (
    ALLOWED,
    BIGQUERY,
    CLICKHOUSE,
    CLOSED_SETUP,
    DATABRICKS,
    DIRECT_ONLY,
    OBSERVED,
    OFFSET_TIMESTAMP,
    POLICY_REPORT,
    REFERENCE,
    REFUSAL,
    ROUTE_SAMPLE,
    ROWS,
    SNOWFLAKE,
    TIMESTAMP_PROBES,
    UNPROVED,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from sqlbabel import Conversion, ConvertOptions, convert
from sqlbabel._native import _convert_open_input
from sqlbabel.api.constants import DEFAULT_PATH


def reader_rows(*, contracts: Path, links: Path, source: str = SNOWFLAKE) -> Iterator[Row]:
    data: bytes = links.read_bytes()
    scope: str = digest(data)
    index: Row = json.loads(data)
    expected: set[tuple[str, str]] = set(product(("default", "allowed"), index["forms"]))
    hashes: dict[str, str] = {item["reference"]: item["hash"] for item in index["statements"]}
    revisions: set[str] = set()
    with contracts.open() as stream:
        for line in stream:
            row: Row = json.loads(line)
            key: tuple[str, str] = row["mode"], row["ref"]
            revisions.add(row["revision"])
            if (
                key not in expected
                or row["source"] != source
                or row["version"] != 1
                or row["links_sha256"] != scope
                or row["hash"] != hashes[row["ref"]]
                or row["expected"]["case_hash"] != row["hash"]
                or row["forms"] != index["forms"][row["ref"]]
                or row["policy_sha256"] != index["policy_sha256"]
                or len(revisions) != 1
            ):
                raise InputMismatch(f"duplicate or stale reader link: {key}")
            expected.remove(key)
            yield row
    if expected:
        raise InputMismatch(f"missing reader link: {min(expected)}")


def contract_key(row: Row) -> str:
    fields: tuple[str, ...] = (
        "conversion",
        "inputs",
        "bindings",
        "order",
        "clock",
        "effect",
        "values",
        "family",
        "profile",
        "parameters",
        "pinned",
        "fixture_schema",
        "policy_sha256",
        "expected_divergence",
    )
    observation: Row = {k: row["expected"].get(k) for k in ("columns", "outcome", "duckdb_version")}
    return fingerprint({**{k: row[k] for k in fields}, "observation": observation})


def writer_link(
    *, row: Row, writer: Row, receipts: dict[str, str], open_input: bool = False
) -> Row:
    source: Row = row["conversion"]
    link: Row = {
        "version": 1,
        "writer": writer,
        "reader_sha256": fingerprint(row),
        "ref": row["ref"],
        "mode": row["mode"],
        "hash": row["hash"],
    }
    if REFUSAL in source:
        return {**link, "state": "reader_refused"}
    link["contract"] = contract_key(row)
    link["shape"] = {
        "rules": sorted(source.get("provenance", {}).get("shapes", {})),
        "inputs": [item["type"] for item in row["inputs"]],
        "order": row["order"],
        "effect": bool(row["effect"]),
        "guards": sorted(source.get("raises", {})),
    }
    if (
        row["effect"]
        or source["setup"]
        or source.get("python")
        or (open_input and row.get("source_setup"))
    ):
        return {**link, "state": "requires_script"}
    target: str = writer["target"]
    program: Row = writer_report(
        sql=source["sql"], target=target, mode=row["mode"], open_input=open_input
    )
    link["program"] = program
    link["invocation"] = fingerprint(link)
    if not program["converted"]:
        return {**link, "state": "writer_refused"}
    reference, key = direct_key(target=target, source_hash=row["hash"], program=program)
    if key in receipts:
        return {
            **link,
            "state": "direct_only",
            "reference": reference,
            "key": key,
            "metadata_sha256": receipts[key],
        }
    return {**link, "state": "unproved", "reference": reference, "key": key}


def writer_report(*, sql: str, target: str, mode: str, open_input: bool) -> Row:
    """Return the writer's report of `sql`; `open_input` reads nothing of its closed inputs."""
    allow: dict[str, bool] = {"all": True} if mode == ALLOWED else {}
    if open_input:
        request: Row = {"dialect": "duckdb", "target": target, "no_config": True, "allow": allow}
        return json.loads(_convert_open_input(sql, json.dumps(request), DEFAULT_PATH))["report"]
    options: ConvertOptions = ConvertOptions(
        dialect="duckdb", target=target, no_config=True, allow=allow
    )
    return dict(convert(sql=sql, options=options).report)


def input_end(sql: str) -> int:
    cte: re.Match[str] | None = re.match(r'WITH\s+"?input"?\s+AS\s*\(', sql, re.I)
    return closing(text=sql, start=cte.end() - 1) if cte else -1


def reader_follows_input(*, connection: duckdb.DuckDBPyConnection, row: Row) -> bool:
    """Compare the unchanged read on changed fixture rows to a fresh source conversion."""
    columns: list[Row] = row["inputs"]
    if not any(column["type"].startswith(OFFSET_TIMESTAMP) for column in columns):
        return True
    source: str = row["source_sql"]
    sql: str = row["conversion"]["sql"]
    start: int = input_end(source)
    end: int = input_end(sql)
    if min(start, end) < 0:
        return False
    options: ConvertOptions = ConvertOptions(
        dialect="snowflake",
        target="duckdb",
        no_config=True,
        allow={"all": True} if row["mode"] == ALLOWED else {},
    )
    cells: list[re.Match[str]] = list(
        re.finditer(r"CAST\(('(?:[^']|'')*'|NULL) AS TIMESTAMP_TZ\b", source[:start], re.I)
    )
    if not cells or len(cells) != sum(
        len(c["cells"]) for c in columns if c["type"].startswith(OFFSET_TIMESTAMP)
    ):
        return False
    for cell in cells:
        for value in TIMESTAMP_PROBES:
            changed: str = source[: cell.start(1)] + value + source[cell.end(1) :]
            fresh: Conversion = convert(sql=changed, options=options)
            if not fresh.report["converted"] or fresh.report["setup"]:
                return False
            emitted: str = fresh.report["sql"]
            boundary: int = input_end(emitted)
            if boundary < 0 or (emitted[:boundary] == sql[:end] and cell[1] != value):
                return False
            try:
                if fresh.report["macros"]:
                    with replay_connection() as isolated:
                        for statement in fresh.report["macros"]:
                            isolated.execute(statement)
                        expected: list[tuple] = isolated.execute(emitted).fetchall()
                else:
                    expected = connection.execute(emitted).fetchall()
                if connection.execute(emitted[:boundary] + sql[end:]).fetchall() != expected:
                    return False
            except duckdb.Error:
                return False
    return True


def attach_supplements(*, link: Row, extra: dict[tuple[str, str, str], list[Row]]) -> Row:
    if REFERENCE not in link:
        return link
    key: str = link["reference"].split("#")[1]
    matches: list[Row] = extra.get((link["mode"], link["ref"], key), [])
    if not matches:
        return link
    state: str = link["state"]
    if state == UNPROVED:
        states: set[str] = {item["state"] for item in matches}
        state = DIRECT_ONLY if states == {OBSERVED} else "held_or_failed"
    return {**link, "state": state, "supplements": matches}


def metric_probe(row: Row) -> Row | None:
    """Add a row to the table consumed by the metric, including its reader CTE copy."""
    source: Row = row["conversion"]
    setup: list[str] = source.get("setup", [])
    if len(setup) != 1:
        return None
    create: str = setup[0]
    match: re.Match[str] | None = re.match(r'CREATE TEMPORARY TABLE ("[A-Za-z0-9_]+") AS ', create)
    if not match or f"FROM {match[1]}" not in source["sql"]:
        return None
    body: str = create[match.end() :]
    start: int = 0
    if body.startswith("SELECT * REPLACE "):
        before, separator, _ = body.partition(" FROM (SELECT ")
        if not separator:
            return None
        start = len(before) + len(" FROM (")
    end: int = closing(text=body, start=start - 1) if start else len(body)
    rows: str = body[start:end]
    if not rows.startswith("SELECT ") or end < 0 or body not in source["sql"]:
        return None
    last: int = masked(rows).rfind(" UNION ALL ")
    extra: str = rows[last + len(" UNION ALL ") :] if last >= 0 else rows
    changed: str = body[:end] + " UNION ALL " + extra + body[end:]
    return {
        **row,
        "conversion": {
            **source,
            "setup": [create[: match.end()] + changed],
            "sql": source["sql"].replace(body, changed),
        },
    }


def metric_read(*, sql: str, target: str) -> str | None:
    """Remove just the input rows; keep the runtime operation that must not change."""
    read: str = ""
    alias: re.Match[str] | None = re.match(r"WITH (`[A-Za-z0-9_]+`) AS \(", sql)
    if target == DATABRICKS and alias:
        end: int = closing(text=sql, start=alias.end() - 1)
        if end > 0:
            read = sql[end + 1 :]
    if target in (BIGQUERY, CLICKHOUSE):
        suffix: str = " AS metric_input" if target == BIGQUERY else " AS `src`"
        for match in re.finditer(r"'(?:''|[^'])*'|( FROM \()", sql):
            if not match[1]:
                continue
            end = closing(text=sql, start=match.end() - 1)
            if end > 0 and sql.startswith(suffix, end + 1):
                read = sql[: match.start()] + sql[end + 1 :]
                break
    operation: str = re.sub(r"'(?:''|[^'])*'", "", read)
    if alias and f"FROM {alias[1]}" not in operation:
        return None
    aggregate: str = r"COUNT|MIN|MAX|SUM|AVG|MEDIAN|VAR_SAMP|STDDEV_SAMP"
    if target == CLICKHOUSE:
        aggregate = rf"(?:{aggregate})(?:OrNull)?|countIf|uniqExact"
    if re.search(r";|--|/\*", operation) or not re.search(rf"\b(?:{aggregate})\(", operation, re.I):
        return None
    return read


def require_metric_variation(
    *,
    cases: dict[tuple[str, str], Row],
    programs: dict[tuple[str, str], Row],
    values: dict[tuple[str, str], list[tuple]],
    target: str,
) -> dict[tuple[str, str], Row]:
    """Identical operations must have matched different live results on different inputs."""
    groups: dict[tuple[str, str], dict[str, object]] = {}
    operations: dict[tuple[str, str], str] = {}
    for key, rows in values.items():
        selected: tuple[str, str] = cases[key]["selected_mode"], key[1]
        if selected not in programs or len(rows) != 1 or len(rows[0]) != 1:
            continue
        sql: str = programs[selected]["sql"]
        read: str | None = metric_read(sql=sql, target=target)
        if read:
            operations[key] = read
            groups.setdefault((key[0], read), {})[sql] = rows[0][0]
    for key in values:
        operation: str | None = operations.get(key)
        if not operation or len(set(groups[key[0], operation].values())) <= 1:
            cases[key]["reason"] = UNPROVED
    return cases


def setup_programs(
    *, contracts: Path, target: str, open_input: bool = False
) -> dict[tuple[str, str], Row]:
    """Require a fresh runtime read under a changed input before accepting a setup query."""
    binary: Path = Path("target/gate/examples/route_setup")
    arguments: list[str] = ([] if target == DATABRICKS else [target]) + (
        ["--open-input"] if open_input else []
    )
    with contracts.open("rb") as stream:
        data: bytes = subprocess.check_output([binary, *arguments], stdin=stream)
    identity: str = digest(binary.read_bytes())
    programs: dict[tuple[str, str], Row] = {
        (r["mode"], r["ref"]): {**r, "binary_sha256": identity}
        for r in map(json.loads, data.splitlines())
    }
    if not open_input:
        return programs
    probes: list[str] = []
    pending: dict[tuple[str, str], tuple[Row, list[str]]] = {}
    with contracts.open() as stream:
        for row in map(json.loads, stream):
            key: tuple[str, str] = row["mode"], row["ref"]
            if key not in programs or row["effect"] or not row["source_setup"]:
                continue
            program: Row = programs.pop(key)
            probe: Row | None = metric_probe(row)
            if probe and program.get(CLOSED_SETUP) == row["conversion"]["setup"]:
                pending[key] = program, probe["conversion"]["setup"]
                probes.append(json.dumps(probe))
    if probes:
        changed: bytes = subprocess.check_output(
            [binary, *arguments], input="\n".join(probes).encode()
        )
        for result in map(json.loads, changed.splitlines()):
            key = result["mode"], result["ref"]
            original, expected = pending[key]
            read: str | None = metric_read(sql=original["sql"], target=target)
            if (
                read
                and result.get(CLOSED_SETUP) == expected
                and result["sql"].count(" UNION ALL ") == original["sql"].count(" UNION ALL ") + 1
                and read == metric_read(sql=result["sql"], target=target)
            ):
                programs[key] = original
    return programs


def setup_link(*, link: Row, program: Row) -> Row:
    bound: Row = {**link, "program": program.copy()}
    if POLICY_REPORT in program:
        report: Row = bound["program"].pop(POLICY_REPORT)
        if (
            not report["converted"]
            or report["refusals"]
            or any(report[key] != program[key] for key in ("sql", "setup", "profile"))
            or report["divergences"] != program["provenance"]["divergences"]
        ):
            raise InputMismatch("writer policy report does not match the stepped program")
        bound[POLICY_REPORT] = report
    return {**bound, "invocation": fingerprint(bound), "state": DIRECT_ONLY}


def _selection(*, report: Row, index: Row, seed: str) -> dict[str, str]:
    selected: dict[str, str] = {}
    for group, refs in ROUTE_SAMPLE.items():
        selected.update(dict.fromkeys(refs, group))
    for group in ROUTE_SAMPLE:
        pool: list[str] = []
        for ref in index["forms"]:
            if group not in ref or ref in selected:
                continue
            if all(
                report[m]["cases"][ref]["public_input"]
                and report[m]["cases"][ref]["observation"] == ROWS
                for m in ("default", ALLOWED)
            ):
                pool.append(ref)
        if not pool:
            raise InputMismatch(f"no rotation for {group}")
        chosen: str = min(
            pool, key=lambda ref: (-len(index["forms"][ref]), digest((seed + ref).encode()))
        )
        selected[chosen] = group
    return selected


def _repeat(*, row: Row, target: str, link: Row, requested: str, program: Row) -> Row:
    allow: dict[str, bool] = {"all": True} if row["mode"] == ALLOWED else {}
    reader: Conversion = convert(
        sql=row["source_sql"], options=ConvertOptions(no_config=True, compact=True, allow=allow)
    )
    if (
        not reader.converted
        or reader.sql != row["conversion"]["sql"]
        or reader.setup
        or reader.macros
        or reader.report["divergences"] != row["conversion"]["provenance"]["divergences"]
    ):
        raise InputMismatch(f"public reader changed: {row['ref']}")
    writer: Conversion = convert(
        sql=reader.sql,
        options=ConvertOptions(dialect="duckdb", target=target, no_config=True, allow=allow),
    )
    if writer.report != link["program"]:
        raise InputMismatch(f"public writer changed: {row['ref']}")
    route: Conversion = convert(
        sql=row["source_sql"],
        options=ConvertOptions(
            no_config=True,
            compact=True,
            target=target,
            allow={"all": True} if requested == ALLOWED else {},
        ),
    )
    if route.converted != program["converted"] or (
        route.converted and (route.sql != program["sql"] or list(route.setup) != program["setup"])
    ):
        raise InputMismatch(f"public route changed: {row['ref']}")
    return {
        "reader": fingerprint(dict(reader.report)),
        "writer": fingerprint(dict(route.report["steps"][1]["report"])),
        "converted": route.converted,
    }


def route_sample(
    *,
    report: Row,
    index: Row,
    directory: Path,
    source_results: Path,
    setups: dict[tuple[str, str], Row],
) -> Row:
    target: str = report["writer"]["target"]
    seed: str = target + ":" + report["reader_links_sha256"]
    selected: dict[str, str] = _selection(report=report, index=index, seed=seed)
    results: Row = {
        ref: {"group": group, "fixed": ref in ROUTE_SAMPLE[group]}
        for ref, group in selected.items()
    }
    defaults: dict[str, tuple[Row, Row]] = {}
    with (
        (directory / "reader-contracts.jsonl").open() as rows,
        (directory / f"writer-{target}.jsonl").open() as links,
    ):
        for line, record in zip(rows, links, strict=True):
            row: Row = json.loads(line)
            ref: str = row["ref"]
            if ref not in selected:
                continue
            mode: str = row["mode"]
            case: Row = report[mode]["cases"][ref]
            link: Row = json.loads(record)
            if mode != ALLOWED:
                defaults[ref] = row, link
            elif case["selected_mode"] != ALLOWED:
                row, link = defaults[ref]
            if not case["public_input"] or fingerprint(row) != case["reader_sha256"]:
                raise InputMismatch(f"unsupported sample context: {ref}")
            program: Row = setups.get((row["mode"], ref), {}).get(POLICY_REPORT, link["program"])
            results[ref][mode] = {
                **_repeat(row=row, target=target, link=link, requested=mode, program=program),
                "reader_control": reader_control(row=row, results=source_results),
                "observation": case["observation"],
                "reason": case["reason"],
            }
    return {"seed": seed, "cases": results, "unavailable": ["setup", "effects"]}
