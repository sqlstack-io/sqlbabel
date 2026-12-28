"""Read the same cases and signed files as the strict checker, without replay."""

import hashlib
import json
import re
import subprocess
import tempfile
import tomllib
from functools import cache
from pathlib import Path

from scripts.compatibility._helpers.receipts import fingerprint
from scripts.compatibility.constants import (
    BIGQUERY,
    BLOCK_ID,
    BLOCK_SOURCES,
    CATALOGUE_STEPS,
    DATABRICKS,
    DRIVER_DIGEST,
    DRIVER_RECEIPT,
    EXCLUDED,
    EXTERNAL_DIGEST,
    EXTERNAL_RECEIPT,
    LIFECYCLE_DIGEST,
    LIFECYCLE_LIMITS,
    LIFECYCLE_RECEIPT,
    LITERAL_EXECUTION,
    MANAGED_DIGEST,
    MANAGED_RECEIPT,
    MANAGED_REFUSALS,
    MANAGED_SCRIPTS,
    MATCH,
    METRIC_ASSOCIATIONS,
    MODEL_DIGEST,
    MODEL_RECEIPT,
    NAMESPACE_DIGEST,
    NAMESPACE_RECEIPT,
    NAMESPACE_REFUSALS,
    NAMESPACE_SCRIPTS,
    REFUSED,
    RELATION_DIGEST,
    RELATION_RECEIPT,
    RELATION_REFUSALS,
    RESTORE_DIGEST,
    RESTORE_RECEIPT,
    REVIEW_SCOPES,
    ROUTINE_DIGEST,
    ROUTINE_RECEIPT,
    ROUTINE_REFUSALS,
    ROUTINE_SCRIPTS,
    ROWS,
    SCOPED_DIGEST,
    SCOPED_LIMITS,
    SCOPED_RECEIPT,
    SESSION_DIGEST,
    SESSION_RECEIPT,
    SESSION_REFUSALS,
    STAGE_DIGEST,
    STAGE_OBSERVATIONS,
    STAGE_RECEIPT,
    STAGE_REFUSALS,
    STEP_DEFINITIONS,
    STEP_ID,
    STEP_LITERAL,
    STEP_PROOF_RECEIPT,
    STEP_REFUSALS,
    STEP_SITES,
    STEPS,
    TEMPLATE_DIGEST,
    TEMPLATE_RECEIPT,
    UNMEASURED,
)
from scripts.compatibility.exceptions import InputMismatch
from scripts.compatibility.types import Row
from sqlbabel import _native


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


@cache
def row_forms() -> frozenset[str]:
    """The reviewed session reads are separate from the standalone command receipts."""
    forms: set[str] = set()
    for path in Path("coverage/translation/obligations").glob("*.toml"):
        for item in tomllib.loads(path.read_text())["obligation"]:
            if item["required"] and item.get("expects") == ROWS:
                forms.add(item["form"])
    return frozenset(forms)


@cache
def corrected_rows(*, records: str, reviews: str) -> frozenset[str]:
    """Bind the same corrected-form subject and record digest as the strict checker."""
    signed: set[tuple[str, str]] = {
        (item["subject"], item["sha256"])
        for item in tomllib.loads(reviews)["signoff"]
        if item.get("scope") in REVIEW_SCOPES
        and re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", item.get("reviewed_utc", ""), re.ASCII)
    }
    corrected: set[str] = set()
    for entry in tomllib.loads(records)["corrected"]:
        if (entry["base"], entry["head"]) != (MATCH, REFUSED):
            continue
        form: str = entry["form"]
        text: str = f"{form}\nMatching\nRefused\n{entry['reason']}"
        if (f"corrected-form:{form}", hashlib.sha256(text.encode()).hexdigest()) not in signed:
            raise InputMismatch(f"unsigned or stale correction: {form}")
        corrected.add(form)
    return frozenset(corrected)


def expected_state(form: str) -> str:
    if form in METRIC_ASSOCIATIONS.values():
        return EXCLUDED
    if form not in row_forms():
        return UNMEASURED
    root: Path = Path("coverage/translation")
    corrections: frozenset[str] = corrected_rows(
        records=(root / "corrected-forms.toml").read_text(),
        reviews=(root / "reviews/results.toml").read_text(),
    )
    return REFUSED if form in corrections else MATCH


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
        if forms.get(form) != expected_state(form):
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
                f"{script} Only in isolated transient namespace scripts without comments or "
                "service metadata. The standalone command refuses."
                if script
                else NAMESPACE_REFUSALS[first]
            ),
        }
    for form in assessments:
        if forms.get(form) != expected_state(form):
            raise InputMismatch(
                f"review namespace evidence after the strict outcome changed: {form}"
            )
    return assessments


def script_assessments(*, snapshot: Path, forms: dict[str, str], managed: bool) -> dict[str, Row]:
    receipt, expected, scripts, refusals = (
        (MANAGED_RECEIPT, MANAGED_DIGEST, MANAGED_SCRIPTS, MANAGED_REFUSALS)
        if managed
        else (ROUTINE_RECEIPT, ROUTINE_DIGEST, ROUTINE_SCRIPTS, ROUTINE_REFUSALS)
    )
    path: Path = snapshot / receipt
    if digest(path) != expected:
        raise InputMismatch(f"observations differ from the reviewed receipt: {receipt}")
    packet: Row = json.loads(path.read_text())
    assessments: dict[str, Row] = {
        form: {**item, "receipt": receipt} for form, item in packet["offline"].items()
    }
    for form, item in packet["observed"].items():
        first: int = item["steps"][0]
        script: str | None = scripts.get(first)
        assessments[form] = {
            **item,
            "receipt": receipt,
            "outcome": "partial" if script else "refused",
            "sql": packet["steps"][first - 1]["sql"],
            "reason": (
                f"{script} Only in isolated scripts with unqualified names. "
                "The standalone command refuses."
                if script
                else refusals[first]
            ),
        }
    for form in assessments:
        if forms.get(form) != expected_state(form):
            raise InputMismatch(f"review script evidence after the strict outcome changed: {form}")
    return assessments


def lifecycle_observations(snapshot: Path) -> dict[str, Row]:
    """Keep the original standalone refusals distinct from the grouped source checks."""
    path: Path = snapshot / LIFECYCLE_RECEIPT
    if digest(path) != LIFECYCLE_DIGEST:
        raise InputMismatch("plan and lifecycle observations differ from the reviewed receipt")
    packet: Row = json.loads(path.read_text())
    links: dict[str, Row] = {}
    for form, position in packet["plan"]["forms"].items():
        links[form] = {
            "source_observation": {
                "receipt": LIFECYCLE_RECEIPT,
                "definition": position,
                "deployments": packet["plan"]["deployments"],
            }
        }
    for form, steps in packet["forms"].items():
        links[form] = {
            "source_observation": {"receipt": LIFECYCLE_RECEIPT, "steps": steps},
            "reason": LIFECYCLE_LIMITS[form],
        }
    path = snapshot / RESTORE_RECEIPT
    if digest(path) != RESTORE_DIGEST:
        raise InputMismatch("experiment and restore observations differ from the reviewed receipt")
    packet = json.loads(path.read_text())
    for form, steps in packet["forms"].items():
        links[form] = {"source_observation": {"receipt": RESTORE_RECEIPT, "steps": steps}}
    for receipt, expected, reason in (
        (
            TEMPLATE_RECEIPT,
            TEMPLATE_DIGEST,
            "A supplied numeric array works in a create, insert and ordered read script. "
            "The later insert, read and description check local state.",
        ),
        (
            SCOPED_RECEIPT,
            SCOPED_DIGEST,
            "Only the selected metadata and rows match in isolated scripts. "
            "This does not reproduce scheduling or retention policies.",
        ),
    ):
        path = snapshot / receipt
        if digest(path) != expected:
            raise InputMismatch(f"observations differ from the reviewed receipt: {receipt}")
        packet = json.loads(path.read_text())
        for form, steps in packet["forms"].items():
            links[form] = {
                "outcome": "partial",
                "source_observation": {"receipt": receipt, "steps": steps},
                "reason": f"{reason} Use unqualified names. The standalone command refuses.",
            }
    for form, limitation in SCOPED_LIMITS.items():
        links[form].update(outcome="refused", reason=limitation)
    return links


def model_refusals(snapshot: Path) -> dict[str, Row]:
    """Cite successful source reads and associations, never invalid controls."""
    path: Path = snapshot / MODEL_RECEIPT
    if digest(path) != MODEL_DIGEST:
        raise InputMismatch("model observations differ from the reviewed receipt")
    reads, associations = json.loads(path.read_text())["sessions"]
    items: dict[str, Row] = {}
    for form, steps, reason in (
        (
            "sf.query.semantic-view",
            [4, 5, 6, 7, 8],
            "The grouped totals and facts depend on the named semantic model.",
        ),
        (
            "sf.query.at-before.iceberg-version",
            [16, 17],
            "The tag and reference read 7, whereas the current table also contains 13.",
        ),
    ):
        commands: list[Row] = [row for row in reads["steps"] if row["step"] in steps]
        items[form] = {
            "receipt": MODEL_RECEIPT,
            "session": 1,
            "steps": steps,
            "commands": commands,
            "refusals": commands[0]["refusals"],
            "outcome": "refused",
            "reason": reason,
        }
    for row in associations["steps"]:
        if row["step"] in METRIC_ASSOCIATIONS:
            items[METRIC_ASSOCIATIONS[row["step"]]] = {
                **row,
                "receipt": MODEL_RECEIPT,
                "session": 2,
                "steps": [row["step"]],
                "outcome": "refused",
                "reason": (
                    "Snowflake attached the metric. DuckDB has no metric associations or "
                    "scheduler. Running the SQL directly does not install the association."
                ),
            }
    return items


def standalone_refusals(*, snapshot: Path, forms: dict[str, str]) -> dict[str, Row]:
    """Distinguish observed commands from offline examples and driver-bound statements."""
    assessments: dict[str, Row] = model_refusals(snapshot)
    for receipt, expected, reasons in (
        (SESSION_RECEIPT, SESSION_DIGEST, SESSION_REFUSALS),
        (RELATION_RECEIPT, RELATION_DIGEST, RELATION_REFUSALS),
        (STAGE_RECEIPT, STAGE_DIGEST, STAGE_REFUSALS),
    ):
        path: Path = snapshot / receipt
        if digest(path) != expected:
            raise InputMismatch(f"observations differ from the reviewed receipt: {receipt}")
        packet: Row = json.loads(path.read_text())
        for form, item in packet["offline"].items():
            assessments[form] = {**item, "receipt": receipt}
        for form, item in packet["observed"].items():
            first: int = item["steps"][0]
            if form == LITERAL_EXECUTION:
                step: Row = packet["steps"][first - 1]
                assessments[form] = {
                    "receipt": receipt,
                    "steps": item["steps"],
                    "outcome": "partial",
                    "sql": step["sql"],
                    "rows": step["observation"],
                    "reason": "Only a literal integer query was compared, without bindings.",
                }
                continue
            assessments[form] = {
                **item,
                "receipt": receipt,
                "outcome": "refused",
                "sql": packet["steps"][first - 1]["sql"],
                "reason": reasons[first],
            }
    for receipt, expected in STAGE_OBSERVATIONS.items():
        path = snapshot / receipt
        if digest(path) != expected:
            raise InputMismatch(f"stage observations differ from the reviewed receipt: {receipt}")
        packet = json.loads(path.read_text())
        for form, steps in packet["forms"].items():
            assessments[form]["source_observation"] = {"receipt": receipt, "steps": steps}
    if digest(snapshot / DRIVER_RECEIPT) != DRIVER_DIGEST:
        raise InputMismatch("driver bindings differ from the reviewed receipt")
    driver: Row = json.loads((snapshot / DRIVER_RECEIPT).read_text())
    assessments[driver["form"]] = {
        "receipt": DRIVER_RECEIPT,
        "outcome": "refused",
        "bindings": driver["steps"],
        "reason": "The driver supplies the parameter. Standalone SQL has no bound value.",
    }
    for form in assessments:
        if forms.get(form) != expected_state(form):
            raise InputMismatch(
                f"review standalone evidence after the strict outcome changed: {form}"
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


def step_blocks() -> dict[str, str]:
    """Return the building block each registered step stands for, by step id."""
    blocks: dict[str, str] = {}
    for path in Path(BLOCK_SOURCES).rglob("*.rs"):
        blocks.update(re.findall(BLOCK_ID, path.read_text(encoding="utf-8")))
    steps: dict[str, str] = {}
    for path in sorted(Path(STEP_DEFINITIONS).rglob("*.rs")):
        source: str = path.read_text(encoding="utf-8")
        found: list[tuple[str, str]] = re.findall(STEP_ID, source, flags=re.S)
        if len(found) != source.count(STEP_LITERAL):
            raise InputMismatch(f"unreadable step definition in {path}")
        steps.update((step, blocks[name]) for step, name in found)
    return steps


def catalogue_proofs(*, pins: Row, target: str) -> dict[str, set[str]]:
    """Index registered proofs whose single text operand binds the whole catalogue program."""
    if STEPS not in pins:
        return {}
    writer: Path = pinned_snapshot(dialect=STEPS, pin=pins[STEPS]) / STEPS / target
    proofs: dict[str, set[str]] = {}
    for step in CATALOGUE_STEPS.intersection(step_blocks()):
        path: Path = (
            Path(_native._proof_directory(writer / step, step, target)) / STEP_PROOF_RECEIPT
        )
        if not path.is_file():
            continue
        receipt: Row = json.loads(path.read_bytes())
        inputs: Path = path.parent / "inputs.jsonl"
        if (
            receipt["writer"] != target
            or receipt["step"] != step
            or receipt["inputs_sha256"] != digest(inputs)
        ):
            raise InputMismatch(f"stale catalogue proof: {target}/{step}")
        proofs[step] = set()
        for line in filter(bytes.strip, inputs.read_bytes().splitlines()):
            match json.loads(line):
                case [str(binding)]:
                    proofs[step].add(hashlib.sha256(binding.encode()).hexdigest())
                case _:
                    raise InputMismatch(f"invalid catalogue proof: {target}/{step}")
    return proofs


def metric_proofs(*, pins: Row, target: str) -> dict[str, dict[str, set[str]]]:
    """Index sealed original/mutation pairs separately for each registered metric step."""
    if STEPS not in pins or target not in (DATABRICKS, BIGQUERY):
        return {}
    writer: Path = pinned_snapshot(dialect=STEPS, pin=pins[STEPS]) / STEPS / target
    proofs: dict[str, dict[str, set[str]]] = {}
    for step in step_blocks():
        if not step.startswith("snowflake.metric_") or not (writer / step).is_dir():
            continue
        active: Path = Path(_native._proof_directory(writer / step, step, target))
        pairs: dict[str, set[str]] = {}
        for line in (active / "inputs.jsonl").read_bytes().splitlines():
            match json.loads(line):
                case [str(binding)]:
                    pair: Row = json.loads(binding)
                case _:
                    raise InputMismatch(f"invalid metric proof: {target}/{step}")
            match pair:
                case {"original": dict(original), "mutation": dict(mutation), **rest} if not rest:
                    pairs.setdefault(fingerprint(original), set()).add(fingerprint(mutation))
                case _:
                    raise InputMismatch(f"missing metric pair: {target}/{step}")
        proofs[step] = pairs
    return proofs


def proven_steps(*, pins: Row, target: str, include_refusals: bool = True) -> frozenset[str]:
    """Return each pinned step `target` proves or refuses by name, typed sites as `step(types)`."""
    if STEPS not in pins:
        return frozenset()
    writer: Path = pinned_snapshot(dialect=STEPS, pin=pins[STEPS]) / STEPS / target
    if not writer.is_dir():
        return frozenset()
    proven: set[str] = set()
    for proof in writer.iterdir():
        if not proof.is_dir():
            continue
        active: Path = Path(_native._proof_directory(proof, proof.name, target))
        if (active / STEP_PROOF_RECEIPT).is_file():
            proven.add(proof.name)
        sites: Path = active / STEP_SITES
        if sites.is_file():
            checked: set[Path] = set()
            for line in sites.read_text(encoding="utf-8").splitlines():
                if not line.strip() or not (site := json.loads(line)):
                    continue
                directory: Path = proof / site["class"]
                if not directory.is_dir():
                    continue
                if directory not in checked:
                    for member in directory.iterdir():
                        if member.is_dir():
                            _native._proof_directory(member, proof.name, target)
                    checked.add(directory)
                proven.add(f"{proof.name}({site['types']})")
    refusals: Path = writer / STEP_REFUSALS
    if include_refusals and refusals.is_file():
        proven.update(
            item["step"] for item in tomllib.loads(refusals.read_text()).get("refusal", [])
        )
    return frozenset(proven)
