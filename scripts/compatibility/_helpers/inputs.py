"""Read the same cases and signed files as the strict checker, without replay."""

import hashlib
import json
import subprocess
import tempfile
import tomllib
from pathlib import Path

from scripts.compatibility.constants import (
    EXCLUDED,
    EXTERNAL_DIGEST,
    EXTERNAL_RECEIPT,
    NAMESPACE_DIGEST,
    NAMESPACE_RECEIPT,
    NAMESPACE_REFUSALS,
    NAMESPACE_SCRIPTS,
    UNMEASURED,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def external_assessments(*, snapshot: Path, forms: dict[str, str]) -> dict[str, Row]:
    """Keep partial reads and named refusals outside the strict translation score."""
    path: Path = snapshot / EXTERNAL_RECEIPT
    if digest(path) != EXTERNAL_DIGEST:
        raise InputMismatch("external table observations differ from the reviewed receipt")
    assessments: dict[str, Row] = {}
    for step in json.loads(path.read_text())["steps"]:
        form: str | None = step.get("form")
        if form is None:
            continue
        if forms.get(form) != UNMEASURED:
            raise InputMismatch(
                f"review external evidence after the strict outcome changed: {form}"
            )
        assessments[form] = {
            "outcome": step["outcome"],
            "reason": step["reason"],
            "receipt": EXTERNAL_RECEIPT,
            "step": step["step"],
            "observed_at": step["observed_at"],
            "command_refusals": step["refusals"],
        }
    return assessments


def namespace_assessments(*, snapshot: Path, forms: dict[str, str]) -> dict[str, Row]:
    """A syntax receipt identifies a refusal, never a successful catalogue change."""
    path: Path = snapshot / NAMESPACE_RECEIPT
    if digest(path) != NAMESPACE_DIGEST:
        raise InputMismatch("namespace observations differ from the reviewed receipt")
    packet: Row = json.loads(path.read_text())
    assessments: dict[str, Row] = {}
    for form, item in packet["offline"].items():
        assessments[form] = {**item, "receipt": NAMESPACE_RECEIPT}
    for form, item in packet["observed"].items():
        first: int = item["steps"][0]
        script: str | None = NAMESPACE_SCRIPTS.get(first)
        assessments[form] = {
            **item,
            "receipt": NAMESPACE_RECEIPT,
            "outcome": "partial" if script else "refused",
            "sql": packet["steps"][first - 1]["sql"],
            "reason": (
                f"{script} Only in isolated transient integer scripts without comments or "
                "service metadata. The standalone command refuses."
                if script
                else NAMESPACE_REFUSALS[first]
            ),
        }
    for form in assessments:
        if forms.get(form) != UNMEASURED:
            raise InputMismatch(
                f"review namespace evidence after the strict outcome changed: {form}"
            )
    return assessments


def pinned_snapshot(*, dialect: str, pin: Row) -> Path:
    snapshot: Path = Path(".evidence/pinned") / pin["commit"]
    marker: Path = snapshot.with_suffix(".verified")
    if not marker.exists() or marker.read_text().strip() != pin["content_sha256"]:
        raise InputMismatch(f"prepare evidence first: scripts/evidence.sh refresh {dialect}")
    return snapshot


def case_index(*, dialect: str, snapshot: Path, syntax: Path, policy: Path) -> list[Row]:
    root: Path = snapshot / "convert" / dialect
    subprocess.run(
        [
            "target/gate/syntax-coverage",
            "results",
            "--files-only",
            "--root",
            syntax,
            "--evidence",
            snapshot / "syntax" / dialect,
            "--cases",
            root / "cases",
        ],
        check=True,
        stdout=subprocess.DEVNULL,
    )
    with tempfile.TemporaryDirectory() as temp:
        hashes: Path = Path(temp) / "hashes.json"
        subprocess.run(
            [
                "target/gate/sqlbabel",
                "pending",
                "--evidence",
                policy,
                "--cases",
                root / "cases",
                "--results",
                root / "results",
                "--out",
                Path(temp) / "pending",
                "--hashes",
                hashes,
            ],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        return json.loads(hashes.read_text())


def exclusions(*, root: Path, baseline: Row) -> list[Row]:
    groups: list[Row] = tomllib.loads((root / "not-translatable.toml").read_text()).get("group", [])
    signed: dict[str, str] = {
        item["subject"]: item["sha256"]
        for item in tomllib.loads((root / "reviews/results.toml").read_text())["signoff"]
    }
    reviewed: list[Row] = [group for group in groups if "not-translatable:" + group["id"] in signed]
    expected: dict[str, str] = {}
    for group in reviewed:
        lines: list[str] = [group["reason"], *group["forms"]]
        lines.extend(f"duckdb_absent:{name}" for name in group.get("duckdb_absent", []))
        if (
            hashlib.sha256("\n".join(lines).encode()).hexdigest()
            != signed["not-translatable:" + group["id"]]
        ):
            raise InputMismatch(f"stale exclusion review: {group['id']}")
        expected.update(dict.fromkeys(group["forms"], group["id"]))
    if expected != baseline["not_translatable"] or expected.keys() != {
        k for k, v in baseline["forms"].items() if v == EXCLUDED
    }:
        raise InputMismatch("reviewed exclusions disagree with baseline")
    return reviewed


def versions(*, syntax: Path, root: Path, policy: Path, pin: Row) -> Row:
    dirty: bytes = subprocess.check_output(
        ["git", "status", "--porcelain", "--", syntax, root, policy, "evidence.toml"]
    )
    if dirty:
        raise InputMismatch("commit or restore edited compatibility inputs first")
    return {
        "revision": subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
        "evidence": pin,
        "policy_sha256": digest(policy),
        "syntax_sha256": digest(syntax / "baseline.json"),
        "results_sha256": digest(root / "results-baseline.json"),
        "translation_tree": subprocess.check_output(
            ["git", "rev-parse", f"HEAD:{root}"], text=True
        ).strip(),
    }
