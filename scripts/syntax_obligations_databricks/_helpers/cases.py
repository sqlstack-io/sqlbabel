"""Cases of the Databricks root: one per distinct rendered SQL text of every catalogued form."""

from __future__ import annotations

import dataclasses
import re
import tempfile
import tomllib
from pathlib import Path

from scripts.grammar_catalogue._helpers.toml_out import write_tables
from scripts.grammar_obligations._helpers.cases import (
    canonical,
    case_prefix,
    current_receipts,
    digest,
    jsonl_text,
    kept_prefixes,
    observed_stage,
    receipt_phases,
    receipt_settlements,
)
from scripts.grammar_obligations._helpers.obligations import family_obligations, obligation_rows
from scripts.grammar_obligations._helpers.render import submissions
from scripts.grammar_obligations.constants import (
    ACTION_HAND,
    EXPECT_ACCEPT,
    EXPECT_OBSERVE,
    KIND_EXTREME,
    STAGE_BY_RECEIPT_PHASE,
)
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, Draft, Node, ReceiptView, Rendered
from scripts.grammar_obligations.types import Row
from scripts.syntax_catalogue_databricks.constants import DECISION_RUNTIME_ONLY, SOURCES_FILE
from scripts.syntax_obligations_databricks._helpers.adapt import db_style_of
from scripts.syntax_obligations_databricks.constants import (
    CAPTURE,
    CASES_DIR,
    CATALOGUE_DIR,
    DIGEST_WIDTH,
    ERROR_CLASS_PATTERN,
    FAMILIES,
    OBLIGATIONS_DIR,
    OBLIGATIONS_HEADER,
    PREVIEW_ONLY_FORMS,
    REJECTING_KINDS,
    RUNTIME_ONLY_CLAUSES,
    RUNTIME_SCOPE_FAMILIES,
    RUNTIME_SETTLING_CLASSES,
    RUNTIME_SETTLING_PHASES,
    SESSION,
    SETUP,
    STAGE_KEY,
    WAREHOUSE_ACCEPTED_PHASE,
)


def runtime_only_forms(*, root: Path, family: str) -> set[str]:
    """The family's forms documented for Databricks Runtime only, by page banner and by clause."""
    if family not in RUNTIME_SCOPE_FAMILIES:
        return set()
    sources: set[str] = {
        str(row["id"])
        for row in tomllib.loads((root / SOURCES_FILE).read_text()).get("source", [])
        if DECISION_RUNTIME_ONLY in row.get("decisions", [])
    }
    catalogue: list[Row] = tomllib.loads((root / CATALOGUE_DIR / f"{family}.toml").read_text()).get(
        "form", []
    )
    found: set[str] = {str(form["id"]) for form in catalogue if form["source"] in sources}
    return found | {form for form in RUNTIME_ONLY_CLAUSES if form.startswith(f"db.{family}.")}


def _on_warehouse(rendered: Rendered) -> Rendered:
    """A Runtime-only positive: observed on the warehouse, not expected, so it stays observed."""
    if rendered.expect != EXPECT_ACCEPT:
        return rendered
    return dataclasses.replace(rendered, expect=EXPECT_OBSERVE, stage="", documented=True)


def family_cases(  # noqa: PLR0913
    *,
    config: DialectConfig,
    family: str,
    numbered: list[tuple[str, Draft]],
    trees: dict[str, list[tuple[Node, ...]]],
    forms: set[str],
    receipts: ReceiptView,
    runtime_only: frozenset[str] = frozenset(),
    runtime_settled: dict[tuple[str, str, str, str], tuple[str, str]] | None = None,
    kept: dict[str, str],
) -> list[Row]:
    """The cases of the family's forms, settled by their receipts, keeping earlier case ids."""
    by_sql: dict[str, tuple[str, Rendered, list[str]]] = {}
    extremes: set[str] = set()
    conflicts: list[str] = []
    drafted: list[tuple[str, Draft, list[Rendered]]] = []
    for identifier, draft in numbered:
        if draft.form not in forms or draft.spec is None:
            continue
        found: list[Rendered] = submissions(
            config=config,
            trees=trees[draft.form],
            style=db_style_of(config=config, family=family, form=draft.form),
            spec=draft.spec,
            depths=draft.depths,
        )
        if not found:
            raise ObligationError(f"{identifier}: no case could be rendered")
        drafted.append((identifier, draft, found))
    general: set[str] = _warehouse_accepted(drafted=drafted, runtime_only=runtime_only)
    for identifier, draft, found in drafted:
        if draft.form in runtime_only:
            found = [r if r.sql in general else _on_warehouse(r) for r in found]  # noqa: PLW2901
        for rendered in found:
            form, earlier, cited = by_sql.setdefault(rendered.sql, (draft.form, rendered, []))
            if (earlier.expect, earlier.stage) != (rendered.expect, rendered.stage):
                conflicts.append(
                    f"{identifier} expects {rendered.expect} {rendered.stage} where "
                    f"{cited[0]} expects {earlier.expect} {earlier.stage}: {rendered.sql}"
                )
            cited.append(identifier)
            if draft.kind == KIND_EXTREME:
                extremes.add(rendered.sql)
    if conflicts:
        raise ObligationError("one SQL text with two expectations:\n" + "\n".join(conflicts))
    kinds: dict[str, str] = {
        identifier: draft.kind
        for identifier, draft in numbered
        if draft.spec is not None and draft.spec.action != ACTION_HAND
    }
    session_sha: str = digest(canonical(SESSION))
    setup: list[str] = list(SETUP)
    cases: list[Row] = []
    for sql, (first, rendered, obligations) in by_sql.items():
        sha: str = digest(sql)
        form: str = case_prefix(sha=sha, first=first, obligations=obligations, kept=kept)
        case: Row = {
            "case_id": f"{form}.k{sha[:DIGEST_WIDTH]}",
            "obligations": sorted(set(obligations)),
            "sql": sql,
            "sql_sha256": sha,
            "session": SESSION,
            "session_sha256": session_sha,
            "expect": rendered.expect,
            "capture": CAPTURE,
            "setup": setup,
            "setup_sha256": digest(canonical(setup)),
        }
        if rendered.stage:
            case[STAGE_KEY] = rendered.stage
        key: tuple[str, str] = (str(case["case_id"]), sha)
        full_key: tuple[str, str, str, str] = (*key, str(case["setup_sha256"]), session_sha)
        cited: set[str] = {kinds[identifier] for identifier in obligations if identifier in kinds}
        built: Row = observed_stage(
            case=case,
            phase=receipts.phases.get(key),
            extreme=sql in extremes,
            documented=rendered.documented,
            settlement=kind_settlement(
                case=case, settlement=receipts.settlements.get(full_key), kinds=cited
            ),
        )
        if rendered.documented and built["expect"] == EXPECT_OBSERVE:
            built = _settle_on_warehouse(
                case=built,
                settlement=kind_settlement(
                    case=built, settlement=(runtime_settled or {}).get(full_key), kinds=cited
                ),
            )
        cases.append(built)
    return sorted(cases, key=lambda case: str(case["case_id"]))


def _settle_on_warehouse(*, case: Row, settlement: tuple[str, str] | None) -> Row:
    """A documented Runtime-only positive takes the accept its warehouse receipts settle."""
    if settlement is None:
        return case
    case["expect"], stage = settlement
    if stage:
        case[STAGE_KEY] = stage
    return case


def runtime_settlements(directory: Path) -> dict[tuple[str, str, str, str], tuple[str, str]]:
    """The accept a Runtime-only positive settles to: every receipt allowed, in one phase."""
    answers: dict[tuple[str, str, str, str], set[tuple[str, str] | None]] = {}
    for receipt in current_receipts(directory):
        key: tuple[str, str, str, str] = (
            str(receipt["case_id"]),
            str(receipt["sql_sha256"]),
            str(receipt.get("setup_sha256", "")),
            str(receipt.get("session_sha256", "")),
        )
        answers.setdefault(key, set()).add(_warehouse_answer(receipt))
    settled: dict[tuple[str, str, str, str], tuple[str, str]] = {}
    for key, found in answers.items():
        answer: tuple[str, str] | None = next(iter(found)) if len(found) == 1 else None
        if answer is not None:
            settled[key] = answer
    return settled


def _warehouse_answer(receipt: Row) -> tuple[str, str] | None:
    """The accept and stage one receipt shows for a Runtime-only positive, or none."""
    phase: str = str(receipt["phase"])
    if phase == WAREHOUSE_ACCEPTED_PHASE:
        return (EXPECT_ACCEPT, STAGE_BY_RECEIPT_PHASE[phase])
    found: re.Match[str] | None = re.match(ERROR_CLASS_PATTERN, str(receipt.get("message") or ""))
    if phase in RUNTIME_SETTLING_PHASES and found and found.group(1) in RUNTIME_SETTLING_CLASSES:
        return (EXPECT_ACCEPT, STAGE_BY_RECEIPT_PHASE[phase])
    return None


def kind_settlement(
    *, case: Row, settlement: tuple[str, str] | None, kinds: set[str]
) -> tuple[str, str] | None:
    """The receipts' settlement, unless a preview gates the form or a citing kind refutes it."""
    if settlement is None or case["expect"] != EXPECT_OBSERVE:
        return settlement
    if str(case["case_id"]).rsplit(".k", 1)[0] in PREVIEW_ONLY_FORMS:
        return None
    contradicting: list[str] = sorted(
        kinds & REJECTING_KINDS if settlement[0] == EXPECT_ACCEPT else kinds - REJECTING_KINDS
    )
    if not contradicting:
        return settlement
    against_kinds: str = ", ".join(contradicting)
    print(f"unsettled {case['case_id']}: settles to {settlement[0]} against {against_kinds}")
    return None


def _warehouse_accepted(
    *, drafted: list[tuple[str, Draft, list[Rendered]]], runtime_only: frozenset[str]
) -> set[str]:
    """The texts a form that applies to Databricks SQL expects to be accepted."""
    accepted: set[str] = set()
    for _, draft, found in drafted:
        if draft.form not in runtime_only:
            accepted.update(rendered.sql for rendered in found if rendered.expect == EXPECT_ACCEPT)
    return accepted


def receipt_view(
    directory: Path,
) -> tuple[ReceiptView, dict[tuple[str, str, str, str], tuple[str, str]]]:
    """The phases and settlements of the receipts in a directory, and its Runtime-only accepts."""
    return (
        ReceiptView(phases=receipt_phases(directory), settlements=receipt_settlements(directory)),
        runtime_settlements(directory),
    )


def _check_keys(numbered: list[tuple[str, Draft]]) -> None:
    """Refuse two obligations with one key: a rebuild would give both the same kept id."""
    owner: dict[tuple[str, ...], str] = {}
    for identifier, draft in numbered:
        key: tuple[str, ...] = (draft.form, draft.kind, draft.target, draft.note, *draft.pair)
        if key in owner:
            raise ObligationError(f"{owner[key]} and {identifier} share one key; read the form")
        owner[key] = identifier


def family_rows(  # noqa: PLR0913
    *,
    config: DialectConfig,
    root: Path,
    evidence: Path,
    family: str,
    receipts: ReceiptView,
    runtime_settled: dict[tuple[str, str, str, str], tuple[str, str]] | None = None,
) -> tuple[list[Row], list[Row]]:
    """One family's obligation rows and cases; a family with no form has neither."""
    if not tomllib.loads((root / CATALOGUE_DIR / f"{family}.toml").read_text()).get("form"):
        return [], []
    numbered, trees, _, _, _ = family_obligations(config=config, root=root, family=family)
    _check_keys(numbered)
    cases: list[Row] = family_cases(
        config=config,
        family=family,
        numbered=numbered,
        trees=trees,
        forms=set(trees),
        kept=kept_prefixes(path=evidence / CASES_DIR / f"{family}.jsonl"),
        receipts=receipts,
        runtime_only=frozenset(runtime_only_forms(root=root, family=family)),
        runtime_settled=runtime_settled,
    )
    return obligation_rows(numbered), cases


def write_family(
    *, root: Path, evidence: Path, family: str, rows: list[Row], cases: list[Row]
) -> None:
    """Write a family's obligations/<family>.toml under root and its cases under evidence."""
    path: Path = root / OBLIGATIONS_DIR / f"{family}.toml"
    path.parent.mkdir(parents=True, exist_ok=True)
    write_tables(
        path=path, header=OBLIGATIONS_HEADER.format(family=family), tables=[("obligation", rows)]
    )
    cases_path: Path = evidence / CASES_DIR / f"{family}.jsonl"
    cases_path.parent.mkdir(parents=True, exist_ok=True)
    cases_path.write_text(jsonl_text(cases))


def stale_files(
    *, root: Path, evidence: Path, planned: dict[str, tuple[list[Row], list[Row]]]
) -> list[Path]:
    """Committed family files that are missing, differ from the build, or the build never writes."""
    expected: list[Path] = _family_files()
    with tempfile.TemporaryDirectory() as directory:
        written: Path = Path(directory)
        for family, (rows, cases) in planned.items():
            write_family(root=written, evidence=written, family=family, rows=rows, cases=cases)
        differing: list[Path] = [
            _base(root=root, evidence=evidence, relative=relative) / relative
            for relative in expected
            if not (_base(root=root, evidence=evidence, relative=relative) / relative).exists()
            or (_base(root=root, evidence=evidence, relative=relative) / relative).read_bytes()
            != (written / relative).read_bytes()
        ]
    return differing + _unexpected_files(root=root, evidence=evidence, expected=expected)


def _base(*, root: Path, evidence: Path, relative: Path) -> Path:
    """The directory a family file lives under: evidence for cases, root for obligations."""
    return evidence if relative.parts[0] == CASES_DIR else root


def _family_files() -> list[Path]:
    """The obligations and cases file of every family, relative to the root."""
    files: list[Path] = []
    for family in FAMILIES:
        files.append(Path(OBLIGATIONS_DIR) / f"{family}.toml")
        files.append(Path(CASES_DIR) / f"{family}.jsonl")
    return files


def _unexpected_files(*, root: Path, evidence: Path, expected: list[Path]) -> list[Path]:
    """Files under the obligations and cases directories that no family's build writes."""
    committed: list[tuple[Path, Path]] = sorted(
        [
            *((root, path) for path in (root / OBLIGATIONS_DIR).rglob("*")),
            *((evidence, path) for path in (evidence / CASES_DIR).rglob("*")),
        ]
    )
    return [
        path
        for base, path in committed
        if path.is_file() and path.relative_to(base) not in expected
    ]
