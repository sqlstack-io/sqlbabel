"""Apply the pilot witness rule only after accounting for every linked case."""

import json
import re
from collections import defaultdict
from pathlib import Path

import duckdb

from scripts.compatibility._helpers.receipts import fingerprint
from scripts.compatibility.constants import (
    CANDIDATE,
    CAST_NODE,
    CATALOGUE_STEPS,
    CLOSED_SETUP,
    CTE_MAP,
    DECIMAL_TYPE,
    EFFECT,
    EMPTY,
    EMULATED,
    EXCLUDED,
    FIXTURE_INPUT,
    HELPER_SETUP,
    LOAD_H3,
    MATCH,
    MATCHING_ERROR,
    MET,
    NATIVE,
    OUTPUT_ALIASES,
    REJECTION,
    ROUTE_PROFILES,
    ROWS,
    SPELLING_BLOCKS,
    STAR_NODE,
    STEP_CALL,
    STEPPED,
    SUPPLEMENT,
    UNMEASURED,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row

_METRIC_FORMS: frozenset[str] = frozenset(
    f"sf.functions.dmf-{name}"
    for name in (
        "blank-count",
        "contains-spaces-count",
        "duplicate-count",
        "empty-string-count",
        "false-count",
        "invalid-latitude-count",
        "invalid-longitude-count",
        "invalid-percentage-range-count",
        "invalid-probability-range-count",
        "max",
        "min",
        "negative-count",
        "not-friday-count",
        "not-monday-count",
        "not-null-count",
        "not-saturday-count",
        "not-sunday-count",
        "not-thursday-count",
        "not-tuesday-count",
        "not-wednesday-count",
        "not-weekday-count",
        "null-count",
        "special-character-count",
        "string-length-max",
        "string-length-min",
        "true-count",
        "unique-count",
        "unix-zero-count",
        "untrimmed-string-count",
        "zero-count",
    )
)


def route_forms(
    *,
    index: Row,
    cases: dict[str, Row],
    proven: frozenset[str] = frozenset(),
    blocks: dict[str, str] | None = None,
) -> dict[str, Row]:
    required: dict[str, list[Row]] = defaultdict(list)
    refs: dict[str, set[str]] = defaultdict(set)
    effects: set[str] = set()
    for item in index["obligations"]:
        if item["required"]:
            required[item["form"]].append(item)
            if item["kind"] == EFFECT:
                effects.add(item["form"])
    for ref, links in index["forms"].items():
        for form in links:
            if form not in effects or cases[ref]["effect"]:
                refs[form].add(ref)
    result: dict[str, Row] = {}
    for entry in index["catalogue"]:
        if entry["state"] == EXCLUDED:
            continue
        key: str = entry["id"]
        linked: set[str] = refs[key]
        if len(linked) != entry["statements"]:
            raise InputMismatch(f"inconsistent form links: {key}")
        missing: list[str] = []
        for obligation in required[key]:
            cited: list[str] = [s.removeprefix("cases/") for s in obligation.get("cases", [])]
            if (
                not cited
                or index["states"][obligation["id"]] != MET
                or obligation.get("expects") == REJECTION
                or any(cases[r]["reason"] not in (ROWS, EMPTY, MATCHING_ERROR) for r in cited)
            ):
                missing.append(obligation["id"])
        gaps: list[str] = sorted(
            ref for ref in linked if cases[ref]["reason"] not in (ROWS, EMPTY, MATCHING_ERROR)
        )
        witnesses: int = sum(cases[ref]["reason"] == ROWS for ref in linked)
        unproven: list[str] = unproven_steps(linked=linked, cases=cases, proven=proven)
        state: str = "partial" if linked else UNMEASURED
        if (
            witnesses
            and not gaps
            and required[key]
            and not missing
            and not unproven
            and entry["state"].startswith(MATCH)
        ):
            state = CANDIDATE
        result[key] = {
            "reader_state": entry["state"],
            "linked_cases": sorted(linked),
            "state": state,
            "nonempty": witnesses,
            "missing_obligations": missing,
            "unmet_cases": gaps,
            "obligations": len(required[key]),
            "credit": credit(linked=linked, cases=cases, blocks=blocks or {}, form=key),
            **({"unproven_steps": unproven} if unproven else {}),
        }
    return result


def unproven_steps(*, linked: set[str], cases: dict[str, Row], proven: frozenset[str]) -> list[str]:
    """Return the steps the linked cases' conversions use that the writer has not proven."""
    used: set[str] = set()
    for ref in linked:
        used.update(cases[ref].get("steps", ()))
    return sorted(used - proven)


def uncovered_cast(*, connection: duckdb.DuckDBPyConnection, sql: str, steps: set[str]) -> bool:
    """Inspect the writer's placed calls, including expressions inside their operands."""
    parsed: Row = json.loads(
        connection.execute("SELECT json_serialize_sql(?)", [sql]).fetchall()[0][0]
    )
    if parsed.get("error") or len(parsed["statements"]) != 1:
        return True
    root: Row = parsed["statements"][0]["node"]
    pending: list[object] = [root]
    source: Row = root.get("from_table") or {}
    while (
        not root.get(CTE_MAP, {}).get("map")
        and source.get("alias") in OUTPUT_ALIASES
        and source.get("subquery")
        and [item.get("class") for item in root.get("select_list", ())] == [STAR_NODE]
    ):
        root = source["subquery"]["node"]
        source = root.get("from_table") or {}
    while pending:
        node: object = pending.pop()
        if isinstance(node, list):
            pending.extend(node)
        elif isinstance(node, dict):
            if node.get("class") == CAST_NODE:
                return True
            if node is root and CTE_MAP in node:
                pending.extend(
                    item
                    for item in node.pop(CTE_MAP)["map"]
                    if item["key"].upper() != FIXTURE_INPUT
                )
            if node.get("function_name") == STEP_CALL:
                arguments: list[Row] = node.pop("arguments")
                if not arguments:
                    return True
                name: str = arguments[0]["expression"].get("literal", {}).get("text", "")
                signatures: list[list[str]] = [
                    re.findall(r"number\(\d+,\d+\)|[^,()]+", step[len(name) + 1 : -1])
                    for step in steps
                    if step.startswith(f"{name}(")
                ]
                for index, argument in enumerate(arguments[1:]):
                    operand: Row = argument["expression"]
                    if (
                        operand.get("class") == CAST_NODE
                        and not operand["try_cast"]
                        and operand["type_expr"].get("type_name") == DECIMAL_TYPE
                    ):
                        digits: str = ",".join(
                            x["literal"]["text"] for x in operand["type_expr"]["children"]
                        )
                        signatures = [
                            s
                            for s in signatures
                            if index < len(s) and s[index] == f"number({digits})"
                        ]
                        if signatures:
                            operand = operand["child"]
                    pending.append(operand)
            pending.extend(node.values())
    return False


def metric_steps(form: str) -> tuple[str, ...]:
    if form not in _METRIC_FORMS:
        return ()
    operation: str = form.removeprefix("sf.functions.dmf-").replace("-", "_")
    return (
        "snowflake.metric_projection",
        f"snowflake.metric_{operation}",
        "snowflake.metric_result_cast",
    )


def credit(
    *, linked: set[str], cases: dict[str, Row], blocks: dict[str, str], form: str = ""
) -> str:
    """Whether the linked cases' non-spelling blocks are none, all their own steps', or not."""
    emulated: bool = False
    for ref in linked:
        if cases[ref].get("uncovered_cast"):
            return EMULATED
        steps: set[str] = set(cases[ref].get("steps", ()))
        if cases[ref].get("scripted"):
            step: str = cases[ref].get("catalogue_step", "")
            catalogue: bool = (
                step in CATALOGUE_STEPS and step in blocks and step in cases[ref].get("steps", ())
            )
            if not catalogue:
                required: tuple[str, ...] = metric_steps(form)
                if (
                    not required
                    or cases[ref].get("metric_steps") != required
                    or not blocks.keys() >= set(required)
                ):
                    return EMULATED
                steps.update(required)
            emulated = True
        meaning: set[str] = set(cases[ref].get("blocks", ())) - SPELLING_BLOCKS
        stepped: set[str] = {
            blocks[name] for step in steps if (name := step.split("(")[0]) in blocks
        }
        if meaning - stepped:
            return EMULATED
        emulated = emulated or bool(meaning)
    return STEPPED if emulated else NATIVE


def catalogue_step(
    *, row: Row, program: Row, receipt: Row, proofs: dict[str, set[str]], positive: frozenset[str]
) -> str | None:
    """Match the fresh converter's entire closed program and its exact live observation."""
    step: str = program.get("catalogue_step", "")
    if step not in CATALOGUE_STEPS or step not in proofs:
        return None
    source: Row = row["conversion"]
    setup: list[str] = source.get("setup", [])
    observation: Row = receipt.get(SUPPLEMENT, {})
    if (
        not setup
        or not positive.issuperset(source.get("steps", ()))
        or not row.get("source_setup")
        or not row.get("source_sql")
        or setup != program.get(CLOSED_SETUP)
        or source.get("python")
        or source.get("statements")
        or row.get("effect")
        or row.get("overrides")
        or program.get("setup") != []
        or not receipt.get("rechecked")
        or not observation.get("statement_sha256")
        or observation.get("source") != row["hash"]
        or ROUTE_PROFILES.get(observation.get("target", "")) != program["profile"]
    ):
        return None
    binding: str = fingerprint(
        {
            "source_setup": row["source_setup"],
            "source_sql": row["source_sql"],
            "setup": setup,
            "read": source["sql"],
            "profile": program["profile"],
            "writer": program["sql"],
            "receipt": receipt["sha256"],
        }
    )
    return step if binding in proofs[step] else None


def scripted(conversion: Row) -> bool:
    """Whether a conversion runs a script, Python or setup beyond the H3 load and helper macros."""
    setup: list[str] = conversion.get("setup") or []
    return bool(
        conversion.get("python")
        or conversion.get("statements")
        or any(s != LOAD_H3 and not s.startswith(HELPER_SETUP) for s in setup)
    )


def pin_losses(*, base: Path, head: Path) -> list[str]:
    """A different form gaining credit cannot offset a loss on the same source cases."""
    before: dict[tuple[str, str, str, str], dict[str, Row]] = {}
    with base.open() as stream:
        for line in stream:
            row: Row = json.loads(line)
            if row["credited"]:
                key: tuple[str, str, str, str] = (
                    row["writer"],
                    row["input"],
                    row["mode"],
                    row["form"],
                )
                before.setdefault(key, {})[row["case"]] = row
    if not before:
        raise InputMismatch(f"no baseline credit in {base}")
    changed: set[tuple[str, str, str, str]] = set()
    unchanged_failures: set[tuple[str, str, str, str]] = set()
    with head.open() as stream:
        for line in stream:
            row = json.loads(line)
            key = row["writer"], row["input"], row["mode"], row["form"]
            if key not in before:
                continue
            if row["credited"]:
                del before[key]
                continue
            old: Row = before[key].pop(row["case"], {})
            if (
                row["unproven_steps"]
                or row["missing_obligations"]
                or not row["obligations"]
                or not row["reader_state"].startswith(MATCH)
            ):
                unchanged_failures.add(key)
            if not row["case_passed"] or (not row["nonempty"] and old.get("reason") == ROWS):
                if (
                    old.get("source_hash")
                    and row["source_hash"]
                    and old["source_hash"] != row["source_hash"]
                ):
                    changed.add(key)
                else:
                    unchanged_failures.add(key)
    return [
        " / ".join(key)
        for key, missing in sorted(before.items())
        if missing or key not in changed or key in unchanged_failures
    ]
