"""Reconcile frozen receipt identities, not just the number of direct observations."""

import csv
import json
import tomllib
from collections import Counter, defaultdict
from pathlib import Path

from scripts.compatibility._helpers.receipts import frozen_files, frozen_target, payload
from scripts.compatibility.constants import CANDIDATE, DATABRICKS, TAG_READ
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row


def obligation_diff(*, root: Path, index: Row) -> Row:
    previous: dict[str, Row] = {}
    for name in frozen_files(root):
        if name.startswith("reader/obligations/"):
            file: Row = tomllib.loads(payload(root=root, name=name).decode())
            previous.update({o["id"]: o for o in file["obligation"] if o.get("required")})
    current: dict[str, Row] = {o["id"]: o for o in index["obligations"] if o["required"]}
    changed: dict[str, list[str]] = {}
    for key in previous.keys() & current.keys():
        fields: list[str] = [
            field
            for field in ("form", "cases", "kind", "expects", "held")
            if previous[key].get(field) != current[key].get(field)
        ]
        if fields:
            changed[key] = fields
    return {
        "historical": len(previous),
        "current": len(current),
        "removed": sorted(previous.keys() - current.keys()),
        "added": sorted(current.keys() - previous.keys()),
        "changed": changed,
    }


def history_diff(
    *, root: Path, target: str, keys: set[str], cases: dict[tuple[str, str], Row]
) -> Row:
    missing: set[str] = keys - {item.get("key", "") for item in cases.values()}
    reasons: dict[str, list[Row]] = defaultdict(list)
    for name in frozen_files(root):
        if not name.startswith(target + "/") or not name.removesuffix(".gz").endswith(
            ("/cases.jsonl", "/final.jsonl")
        ):
            continue
        for line in payload(root=root, name=name).splitlines():
            old: Row = json.loads(line)
            if old.get("key") not in missing:
                continue
            current: Row | None = cases.get((old["mode"], old["ref"]))
            reason: str = "outside_current_scope"
            if current is not None:
                reason = current["writer_state"]
                if current["hash"] != old["hash"]:
                    reason = "source_changed"
                elif current.get("key"):
                    reason = "program_changed"
            reasons[old["key"]].append(
                {
                    "mode": old["mode"],
                    "ref": old["ref"],
                    "reason": reason,
                    "comparison": old["comparison"],
                    "file": name,
                    "replacement": current.get("key") if current else None,
                }
            )
    if reasons.keys() != missing:
        raise InputMismatch("missing case provenance for historical receipts")
    counts: Counter[str] = Counter()
    for links in reasons.values():
        counts["+".join(sorted({item["reason"] for item in links}))] += 1
    return {
        "total": len(keys),
        "matched": len(keys) - len(missing),
        "by_reason": counts,
        "unmatched": reasons,
    }


def _snapshot(*, root: Path, name: str, mode: str) -> dict[str, Row]:
    data: bytes = payload(root=root, name=name)
    limit: int = csv.field_size_limit(len(data))
    try:
        return {
            row["form"]: row
            for row in csv.DictReader(data.decode().splitlines())
            if row["mode"] == mode
        }
    finally:
        csv.field_size_limit(limit)


def form_diff(
    *, root: Path, target: str, mode: str, forms: dict[str, Row], cases: dict[str, Row]
) -> Row:
    before: dict[str, Row] = (
        _snapshot(root=root, name=f"{target}/forms.csv", mode=mode)
        if frozen_target(root=root, target=target)
        else {}
    )
    pilot: dict[str, Row] = (
        _snapshot(root=root, name="databricks/supplements/cells/forms.csv", mode=mode)
        if target == DATABRICKS
        else before
    )
    old: set[str] = {key for key, item in before.items() if item["state"] == CANDIDATE}
    credited: set[str] = {key for key, item in pilot.items() if item["state"] == CANDIDATE}
    new: set[str] = {key for key, result in forms.items() if result["state"] == CANDIDATE}
    gaps: dict[str, Row] = {}
    for key in sorted(credited - new):
        if key not in forms:
            gaps[key] = {"reason": "outside_current_scope"}
            continue
        form: Row = forms[key]
        gaps[key] = {
            "causes": sorted({cases[ref]["reason"] for ref in form["unmet_cases"]}),
            "observations": Counter(
                cases[ref]["observation"] or "unobserved" for ref in form["unmet_cases"]
            ),
            "cases": {ref: cases[ref]["reason"] for ref in form["unmet_cases"]},
            "missing_obligations": form["missing_obligations"],
            "nonempty": form["nonempty"],
            "reader_state": form["reader_state"],
        }
    return {
        "pilot": {
            "credited": len(credited),
            "credited_obligations": sum(int(pilot[f]["obligations"]) for f in credited),
            "reproduced": sorted(credited & new),
            "by_cause": Counter(
                "+".join(gap.get("causes", [])) or gap.get("reason", "obligation_or_witness")
                for gap in gaps.values()
            ),
            "not_reproduced": gaps,
            "additional": sorted(new - credited),
        },
        "historical_eligible": len(before),
        "current_eligible": len(forms),
        "including_direct_tag_reads": {
            "eligible": len(forms.keys() | {TAG_READ}),
            "candidates": len(new),
        },
        "excluding_direct_tag_reads": {
            "eligible": len(forms.keys() - {TAG_READ}),
            "candidates": len(new - {TAG_READ}),
        },
        "historical_only": sorted(before.keys() - forms.keys()),
        "current_only": sorted(forms.keys() - before.keys()),
        "retained": sorted(old & new),
        "added": sorted(new - old),
        "lost": sorted(old - new),
    }
