"""Join exact reader and writer inputs to immutable observations, outside strict scoring."""

import json
import tomllib
from collections import Counter
from collections.abc import Iterator
from pathlib import Path

import duckdb

from scripts.compatibility._helpers.inputs import pinned_snapshot
from scripts.compatibility._helpers.receipts import digest, observations, payload, supplements
from scripts.compatibility._helpers.route_forms import route_forms
from scripts.compatibility._helpers.route_history import form_diff, history_diff
from scripts.compatibility._helpers.route_rows import compare_rows
from scripts.compatibility._helpers.writers import attach_supplements, reader_rows, writer_link
from scripts.compatibility.constants import ALLOWED, CANDIDATE, DATABRICKS, DIRECT_ONLY, SNOWFLAKE
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from scripts.duckshop_measure.constants import REPLAY_SESSION
from sqlbabel import _native


def _gap(
    *,
    row: Row,
    link: Row,
    previous: Row,
) -> str | None:
    if link["state"] != DIRECT_ONLY:
        return link["state"]
    if link.get("supplements"):
        return "supplement_review"
    if (
        previous.get("sql") != link["program"]["sql"]
        or previous.get("setup") != link["program"]["setup"]
    ):
        return "historical_program_review"
    if row["bindings"] or row["clock"] or row["source_setup"] or link["program"]["setup"]:
        return "context_review"
    if (
        row["conversion"]["raises"]
        or row["overrides"]
        or previous["warnings"]
        or previous["notes"]
        or previous["assumptions"]
        or row["conversion"]["provenance"]["divergences"]
        or row["expected_divergence"]
        or any(
            link["program"][field]
            for field in (
                "warnings",
                "assumptions",
                "notes",
                "divergences",
                "known_differences",
                "overrides",
                "divergence_failures",
            )
        )
    ):
        return "policy_review"
    return None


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
    receipts: dict[str, Row] = {r["key"]: r for r in observations(root=root, target=target)}
    programs: dict[tuple[str, str], Row] = {}
    for record in payload(root=root, name=f"{target}/programs.jsonl").splitlines():
        old: Row = json.loads(record)
        programs[old["mode"], old["ref"]] = old.get("result") or {}
    extra: dict[tuple[str, str, str], list[Row]] = supplements(root=root, target=target)
    hashes: dict[str, str] = {key: r["metadata_sha256"] for key, r in receipts.items()}
    cases: dict[tuple[str, str], Row] = {}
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
            reason: str = _gap(
                row=row,
                link=link,
                previous=programs.get((row["mode"], row["ref"]), {}),
            ) or compare_rows(
                connection=connection, row=row, receipt=receipts[link["key"]], results=results
            )
            cases[row["mode"], row["ref"]] = {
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
        "failed": any(item["reason"].endswith("_mismatch") for item in cases.values()),
        "reader_links_sha256": digest(links.read_bytes()),
        "historical_writer_policy_sha256": digest(payload(root=root, name=f"{target}/policy.toml")),
        "writer": writer,
        "pin": pin,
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
            "diff": form_diff(root=root, target=target, mode=mode, forms=forms),
            "candidates": sorted(candidates[mode]),
            "obligations": sum(forms[f]["obligations"] for f in candidates[mode]),
        }
    report["allowed_only"] = sorted(candidates[ALLOWED] - candidates["default"])
    report["default_lost"] = sorted(candidates["default"] - candidates[ALLOWED])
    return report
