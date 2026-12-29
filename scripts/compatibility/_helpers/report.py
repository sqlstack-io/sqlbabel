"""Report the syntax and translation baselines separately."""

import json
import tomllib
from collections import Counter
from pathlib import Path

from scripts.compatibility._helpers.counts import (
    assessed_states,
    case_refusals,
    fraction,
    query_counts,
    read_cases,
    witnesses,
)
from scripts.compatibility._helpers.inputs import (
    case_index,
    digest,
    exclusions,
    external_assessments,
    lifecycle_observations,
    namespace_assessments,
    pinned_snapshot,
    script_assessments,
    standalone_refusals,
    versions,
)
from scripts.compatibility.constants import (
    ABSENT,
    LITERAL_EXECUTION,
    REFUSED,
    RESULTS_FORMAT,
    SNOWFLAKE,
    SYNTAX_FORMAT,
    TRIAL_LIMITS,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row


def report(dialect: str) -> Row:
    suffix: str = "" if dialect == SNOWFLAKE else "-" + dialect
    root: Path = Path("coverage/translation" + suffix)
    syntax: Path = Path("coverage/syntax" + suffix)
    policy: Path = Path(f"crates/sqlbabel-policy/policy{suffix}.toml")
    pin: Row = tomllib.loads(Path("evidence.toml").read_text())["pins"][dialect]
    snapshot: Path = pinned_snapshot(dialect=dialect, pin=pin)
    inputs: Row = versions(syntax=syntax, root=root, policy=policy, pin=pin)
    catalogue: Row = json.loads((syntax / "baseline.json").read_text())
    baseline: Row = json.loads((root / "results-baseline.json").read_text())
    active: set[str] = {form for form, state in catalogue["forms"].items() if state != ABSENT}
    if baseline["format"] != RESULTS_FORMAT or catalogue["format"] != SYNTAX_FORMAT:
        raise InputMismatch("unsupported baseline format")
    if active != baseline["forms"].keys() or any(
        digest(syntax / path) != sha for path, sha in catalogue["catalogue_files"].items()
    ):
        raise InputMismatch("catalogue and baselines disagree")
    hashes: list[Row] = case_index(dialect=dialect, snapshot=snapshot, syntax=syntax, policy=policy)
    cases: dict[str, Row] = read_cases(
        results=snapshot / "convert" / dialect / "results",
        hashes=hashes,
        outcomes=baseline["statements"],
    )
    obligations: list[Row] = []
    for file in sorted((root / "obligations").glob("*.toml")):
        obligations.extend(tomllib.loads(file.read_text())["obligation"])
    direct: dict[str, Row] = witnesses(baseline=baseline, obligations=obligations, cases=cases)
    eligible: int = len(active) - len(baseline["not_translatable"])
    states: Counter[str] = Counter(baseline["forms"].values())
    routines: dict[str, Row] = {}
    managed: dict[str, Row] = {}
    external: dict[str, Row] = {}
    namespaces: dict[str, Row] = {}
    standalone: dict[str, Row] = {}
    recorded: dict[str, Row] = {}
    if dialect == SNOWFLAKE:
        recorded = case_refusals(baseline=baseline, obligations=obligations, cases=cases)
        external = external_assessments(snapshot=snapshot, forms=baseline["forms"])
        namespaces = namespace_assessments(snapshot=snapshot, forms=baseline["forms"])
        routines = script_assessments(snapshot=snapshot, forms=baseline["forms"], managed=False)
        managed = script_assessments(snapshot=snapshot, forms=baseline["forms"], managed=True)
        standalone = standalone_refusals(snapshot=snapshot, forms=baseline["forms"])
        refusals: dict[str, Row] = namespaces | routines | managed | standalone
        for form, link in lifecycle_observations(snapshot).items():
            if form not in refusals or refusals[form]["outcome"] != REFUSED:
                raise InputMismatch(f"review lifecycle evidence after conversion changed: {form}")
            refusals[form].update(link)
    assessed: Counter[str] = assessed_states(
        forms=baseline["forms"],
        receipts=external | namespaces | routines | managed | standalone | recorded,
    )
    limits: dict[str, str] = TRIAL_LIMITS if dialect == SNOWFLAKE else {}
    if limits:
        for form in limits:
            item: Row = namespaces.get(form) or managed.get(form, {})
            if item.get("outcome") != REFUSED or not item.get("case_id"):
                raise InputMismatch(f"review trial limit after evidence changed: {form}")
        assessed[REFUSED] -= len(limits)
        assessed["not_verifiable_on_trial"] = len(limits)
    return {
        "format": "sqlbabel-compatibility/1",
        "source": dialect,
        "target": "duckdb",
        "inputs": {**inputs, "catalogue_commit": catalogue["catalogue_commit"]},
        "syntax_verified": fraction(
            numerator=list(catalogue["forms"].values()).count("verified"), denominator=len(active)
        ),
        "reviewed_exclusions": exclusions(root=root, baseline=baseline),
        "states": dict(states),
        "assessed_states": dict(assessed),
        "trial_limits": limits,
        "external_tables": external,
        "namespaces": namespaces,
        "routines": routines,
        "managed_tables": managed,
        "standalone_refusals": standalone,
        "case_refusals": recorded,
        "strict": fraction(numerator=states["matching"], denominator=eligible),
        "direct_nonempty": fraction(numerator=len(direct), denominator=eligible),
        "queries": query_counts(cases),
        "witnesses": direct,
        "cases": cases,
    }


def render(data: Row) -> str:
    queries: Row = data["queries"]
    lines: list[str] = [
        f"{data['source']} → DuckDB ({data['format']})",
        "Translation: forms over an inline fixture. Rows are compared with source recordings.",
        "Statement counts do not separate declared tables. Verified syntax measures parsing only.",
        json.dumps(data["inputs"], sort_keys=True),
    ]
    for label, value in [
        ("Verified syntax", data["syntax_verified"]),
        ("Strict forms", data["strict"]),
        ("Forms with a nonempty witness", data["direct_nonempty"]),
        ("Matching row cases", queries["matching"]),
    ]:
        percent: str = "n/a" if value["percent"] is None else f"{value['percent']}%"
        lines.append(f"{label}: {value['count']}/{value['total']} ({percent})")
    lines.extend(
        [
            f"Strict form states: {data['states']}",
            f"Source outcomes: {queries['sources']}",
            f"Row outcomes: {queries['row_outcomes']}",
            f"Empty matches: {queries['empty_matches']}; "
            f"distinct row hashes: {queries['distinct_row_hashes']}",
        ]
    )
    if data["external_tables"]:
        lines.append(f"Form states including supplemental evidence: {data['assessed_states']}")
        for form, item in data["external_tables"].items():
            lines.append(
                f"{form}: {item['outcome']} (step {item['step']}, "
                f"observations {item['observed_at']}): {item['reason']}"
            )
    for form, item in (
        data["namespaces"] | data["routines"] | data["managed_tables"] | data["standalone_refusals"]
    ).items():
        if form in data["trial_limits"]:
            lines.append(
                f"{form}: refused, not verifiable on the trial: {data['trial_limits'][form]}"
            )
            continue
        if item.get("bindings"):
            commands: str = ", ".join(f"{b['sql']}: {b['refusals'][0]}" for b in item["bindings"])
            lines.append(f"{form}: refused ({commands}): {item['reason']}")
            continue
        source: str = item.get("case_id") or f"steps {item['steps']}"
        if position := item.get("source_observation", {}).get("definition"):
            source += f", grouped PLAN definition {position}, no deployment"
        if item.get("session"):
            source = f"session {item['session']}, {source}"
        if form == LITERAL_EXECUTION:
            lines.append(f"{form}: partial ({source}, standalone rows match): {item['reason']}")
            continue
        lines.append(
            f"{form}: {item['outcome']} ({source}, standalone {item['refusals'][0]}): "
            f"{item['reason']}"
        )
    for form, item in data["case_refusals"].items():
        lines.append(f"{form}: required examples refused ({item['sources']}): {item['reason']}")
    for group in data["reviewed_exclusions"]:
        lines.append(f"Excluded: {group['id']} ({len(group['forms'])}): {group['reason']}")
    return "\n".join(lines)
