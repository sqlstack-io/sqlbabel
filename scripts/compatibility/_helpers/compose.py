"""Join exact reader and writer inputs to immutable observations, outside strict scoring."""

import json
import re
import tomllib
from collections import Counter
from collections.abc import Iterator
from pathlib import Path

import duckdb

from scripts.compatibility._helpers.inputs import pinned_snapshot
from scripts.compatibility._helpers.receipts import (
    backfill,
    digest,
    observations,
    payload,
    supplements,
)
from scripts.compatibility._helpers.route_forms import route_forms
from scripts.compatibility._helpers.route_history import form_diff, history_diff, obligation_diff
from scripts.compatibility._helpers.route_rows import compare_rows
from scripts.compatibility._helpers.writers import (
    attach_supplements,
    reader_rows,
    route_sample,
    setup_link,
    setup_programs,
    writer_link,
)
from scripts.compatibility.constants import (
    ALLOW,
    ALLOW_OPTION,
    ALLOWED,
    CANDIDATE,
    CASE_MAPPING,
    CURRENT_TIME,
    DATABRICKS,
    DIRECT_ONLY,
    LOUD,
    MATCH,
    ROWS,
    SHAPE_ONLY,
    SNOWFLAKE,
    UTC,
    UTC_ASSUMPTION,
    UTC_PROFILE,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from scripts.duckshop_measure.constants import REPLAY_SESSION
from sqlbabel import _native


def _gap(
    *,
    row: Row,
    link: Row,
    previous: Row,
    supplemental: Row | None,
) -> str | None:
    if link["state"] != DIRECT_ONLY:
        return link["state"]
    if supplemental is not None:
        if supplemental["hash"] != row["hash"]:
            return "changed_source"
        if link["program"]["setup"]:
            return "context_review"
    elif link.get("supplements") or row["conversion"]["setup"]:
        return "supplement_review"
    elif (
        previous.get("sql") != link["program"]["sql"]
        or previous.get("setup") != link["program"]["setup"]
    ):
        return "historical_program_review"
    if (
        row["bindings"]
        or row["clock"]
        or (row["source_setup"] and not row["conversion"]["setup"])
        or link["program"]["setup"]
    ):
        return "context_review"
    return None


def _unchanged_rules(*, path: Path, frozen: bytes) -> Row:
    current: Row = tomllib.loads(path.read_text())["divergences"]
    historical: Row = tomllib.loads(frozen.decode())["divergences"]
    return {k: rule for k, rule in current.items() if historical.get(k) == rule}


def _guard_gap(*, conversion: Row, program: Row) -> str | None:
    if not conversion["raises"]:
        return None
    for tag in conversion["raises"]:
        pattern: str = rf"CAST\('([^']*#{re.escape(tag)}:[^']*)' AS INTEGER\)"
        messages: list[str] = re.findall(pattern, conversion["sql"])
        if not messages or any(
            f"RAISE_ERROR('{message}')" not in program["sql"] for message in messages
        ):
            return "guard_transfer_unproved"
    return "guard_trigger_unproved"


def _policies(*, root: Path, target: str, suffix: str) -> tuple[Row, Row]:
    return (
        _unchanged_rules(
            path=Path("crates/sqlbabel-policy/policy.toml"),
            frozen=payload(root=root, name="reader/policy.toml"),
        ),
        _unchanged_rules(
            path=Path(f"crates/sqlbabel-policy/policy-duckdb{suffix}.toml"),
            frozen=payload(root=root, name=f"{target}/policy.toml"),
        ),
    )


def _policy_gap(
    *,
    row: Row,
    program: Row,
    previous: Row | None,
    observed: str,
    rules: tuple[Row, Row],
) -> str | None:
    reader_rules, writer_rules = rules
    conversion: Row = row["conversion"]
    guard: str | None = _guard_gap(conversion=conversion, program=program)
    if guard:
        return guard
    outcome: str = row["baseline_statement"]["outcome"]
    if outcome != MATCH and not (outcome == SHAPE_ONLY and observed == ROWS):
        return "reader_not_exact"
    first: Row = conversion["provenance"]["divergences"]
    second: Row = program.get("divergences", {})
    if (
        row["overrides"]
        or row["expected_divergence"]
        or any(program.get(field) for field in ("warnings", "assumptions", "overrides"))
        or program.get("provenance", {}).get("divergences")
    ):
        return "combined_policy_unproved"
    if first and second:
        return "combined_policy_unproved"
    for notice in first:
        policy: Row = reader_rules.get(notice, {})
        if policy.get("default") != ALLOW:
            return "reader_notice_unproved"
        if policy["failure"] == LOUD:
            continue
        if (
            notice == UTC_ASSUMPTION
            and row["profile"] == UTC_PROFILE
            and row["parameters"]["TIMEZONE"] == UTC
        ):
            continue
        return "reader_clock_unproved" if notice == CURRENT_TIME else "reader_notice_unproved"
    if previous is not None and (
        previous["warnings"] != second
        or previous["notes"] != program.get("notes", [])
        or previous["assumptions"]
    ):
        return "changed_writer_notice"
    if not second:
        return (
            "combined_policy_unproved"
            if any(program.get(k) for k in ("notes", "known_differences", "divergence_failures"))
            else None
        )
    if previous is None or len(second) != 1:
        return "combined_policy_unproved"
    name: str = next(iter(second))
    rule: Row = writer_rules.get(name, {})
    if (
        not rule
        or program["divergence_failures"] != {name: rule["failure"]}
        or rule["reason"] not in program["notes"]
    ):
        return "changed_writer_notice"
    if {(use["name"], use["construct"]) for use in program["known_differences"]} != {
        (name, use) for use in second[name]
    }:
        return "changed_writer_notice"
    if rule["failure"] == LOUD and rule["default"] == ALLOW:
        return None
    if (
        name == CASE_MAPPING
        and row["mode"] == ALLOWED
        and all(use["allowed_by"] == ALLOW_OPTION for use in program["known_differences"])
    ):
        return None
    return "combined_policy_unproved"


def compose(*, directory: Path, root: Path, target: str) -> Row:
    pin: Row = tomllib.loads(Path("evidence.toml").read_text())["pins"][SNOWFLAKE]
    results: Path = pinned_snapshot(dialect=SNOWFLAKE, pin=pin) / "convert/snowflake/results"
    links: Path = directory / "reader-links.json"
    index: Row = json.loads(links.read_bytes())
    if index["policy_sha256"] != digest(Path("crates/sqlbabel-policy/policy.toml").read_bytes()):
        raise InputMismatch("stale reader policy")
    writer: Row = json.loads((directory / f"native-{target}.json").read_bytes())["writer"]
    suffix: str = "-databricks" if target == DATABRICKS else ""
    if (
        writer["target"] != target
        or writer["policy_sha256"]
        != digest(Path(f"crates/sqlbabel-policy/policy-duckdb{suffix}.toml").read_bytes())
        or writer["module_sha256"] != digest(Path(_native.__file__).read_bytes())
    ):
        raise InputMismatch("stale writer")
    rules: tuple[Row, Row] = _policies(root=root, target=target, suffix=suffix)
    receipts: dict[str, Row] = {r["key"]: r for r in observations(root=root, target=target)}
    programs: dict[tuple[str, str], Row] = {}
    for record in payload(root=root, name=f"{target}/programs.jsonl").splitlines():
        old: Row = json.loads(record)
        programs[old["mode"], old["ref"]] = old.get("result") or {}
    extra: dict[tuple[str, str, str], list[Row]] = supplements(root=root, target=target)
    hashes: dict[str, str] = {key: r["metadata_sha256"] for key, r in receipts.items()}
    cases: dict[tuple[str, str], Row] = {}
    setups: dict[tuple[str, str], Row] = (
        setup_programs(directory / "reader-contracts.jsonl") if target == DATABRICKS else {}
    )
    observations_by_sql: dict[tuple[str, str, str], Row] = backfill(root=root, target=target)
    rows: Iterator[Row] = reader_rows(contracts=directory / "reader-contracts.jsonl", links=links)
    with (
        duckdb.connect(config={"enable_external_access": False}) as connection,
        (directory / f"writer-{target}.jsonl").open() as stream,
    ):
        connection.execute(REPLAY_SESSION)
        for row, line in zip(rows, stream, strict=True):
            link: Row = json.loads(line)
            expected: Row = writer_link(row=row, writer=writer, receipts=hashes)
            expected = attach_supplements(link=expected, extra=extra)
            if row["pin"] != pin or link != expected:
                raise InputMismatch(f"stale route: {row['ref']}")
            identity: tuple[str, str] = row["mode"], row["ref"]
            if identity in setups:
                link = setup_link(link=link, program=setups[identity])
            supplemental: Row | None = None
            if link["state"] == DIRECT_ONLY:
                supplemental = observations_by_sql.get(
                    (*identity, digest(link["program"]["sql"].encode()))
                )
            previous: Row = programs.get(identity, {})
            reason: str | None = _gap(
                row=row,
                link=link,
                supplemental=supplemental,
                previous=previous,
            )
            observed: str | None = None
            if reason is None:
                observed = compare_rows(
                    connection=connection,
                    row=row,
                    receipt=supplemental or receipts[link["key"]],
                    results=results,
                )
                reason = (
                    _policy_gap(
                        row=row,
                        program=link["program"],
                        previous=None if supplemental else previous,
                        observed=observed,
                        rules=rules,
                    )
                    or observed
                )
            cases[row["mode"], row["ref"]] = {
                "observation": observed,
                "public_input": not any(
                    (
                        row["bindings"],
                        row["source_setup"],
                        row["effect"],
                        row["clock"],
                        row["overrides"],
                        row["conversion"].get("setup"),
                        row["conversion"].get("python"),
                    )
                ),
                "reader_outcome": row["baseline_statement"]["outcome"],
                "guards": sorted(row["conversion"].get("raises", {})),
                "reader_notices": row["conversion"].get("provenance", {}).get("divergences", {}),
                "writer_notices": link.get("program", {}).get("divergences", {}),
                "supplement_sha256": supplemental["sha256"] if supplemental else None,
                "reason": reason,
                "writer_state": link["state"],
                "effect": bool(row["effect"]),
                "hash": row["hash"],
                "key": link.get("key"),
                "contract": link.get("contract"),
                "invocation": link.get("invocation"),
                "reader_sha256": link["reader_sha256"],
                "metadata_sha256": link.get("metadata_sha256"),
                "refusals": link.get("program", {}).get("refusals", []),
            }
    report: Row = {
        "shadow_only": True,
        "failed": any((item["observation"] or "").endswith("_mismatch") for item in cases.values()),
        "reader_links_sha256": digest(links.read_bytes()),
        "historical_writer_policy_sha256": digest(payload(root=root, name=f"{target}/policy.toml")),
        "writer": writer,
        "pin": pin,
        "required_obligations": obligation_diff(root=root, index=index),
        "history": history_diff(root=root, target=target, keys=set(receipts), cases=cases),
    }
    candidates: dict[str, set[str]] = {}
    for mode in ("default", ALLOWED):
        current: dict[str, Row] = {ref: r for (m, ref), r in cases.items() if m == mode}
        forms: dict[str, Row] = route_forms(index=index, cases=current)
        candidates[mode] = {f for f, item in forms.items() if item["state"] == CANDIDATE}
        report[mode] = {
            "counts": Counter(r["reason"] for r in current.values()),
            "distinct_contracts": len({r["contract"] for r in current.values() if r["contract"]}),
            "historical_only_cases": sorted(
                ref for m, ref in programs if m == mode and ref not in current
            ),
            "current_only_cases": sorted(ref for ref in current if (mode, ref) not in programs),
            "cases": current,
            "forms": forms,
            "diff": form_diff(root=root, target=target, mode=mode, forms=forms, cases=current),
            "candidates": sorted(candidates[mode]),
            "obligations": sum(forms[f]["obligations"] for f in candidates[mode]),
        }
    report["allowed_only"] = sorted(candidates[ALLOWED] - candidates["default"])
    report["default_lost"] = sorted(candidates["default"] - candidates[ALLOWED])
    report["sample"] = route_sample(
        report=report, index=index, directory=directory, source_results=results
    )
    return report
