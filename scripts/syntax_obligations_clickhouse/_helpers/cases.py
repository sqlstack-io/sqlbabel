"""Cases of the ClickHouse root: one per distinct rendered SQL text of every catalogued form."""

from __future__ import annotations

import tempfile
import tomllib
from pathlib import Path

from scripts.grammar_catalogue._helpers.toml_out import write_tables
from scripts.grammar_obligations._helpers.cases import (
    canonical,
    case_prefix,
    digest,
    jsonl_text,
    kept_prefixes,
    observed_stage,
    receipt_phases,
    receipt_settlements,
)
from scripts.grammar_obligations._helpers.obligations import family_obligations, obligation_rows
from scripts.grammar_obligations._helpers.render import style_of, submissions
from scripts.grammar_obligations._helpers.shared_state import isolated_shared_state
from scripts.grammar_obligations.constants import KIND_EXTREME
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, Draft, Node, ReceiptView, Rendered
from scripts.grammar_obligations.types import Row
from scripts.syntax_obligations_clickhouse._helpers.adapt import clickhouse_config
from scripts.syntax_obligations_clickhouse.constants import (
    CAPTURE,
    CASES_DIR,
    CATALOGUE_DIR,
    DIGEST_WIDTH,
    FAMILIES,
    OBLIGATIONS_DIR,
    OBLIGATIONS_HEADER,
    RECEIPTS_DIR,
    SESSION,
    SETUP,
    STAGE_KEY,
)


def family_cases(  # noqa: PLR0913
    *,
    config: DialectConfig,
    family: str,
    numbered: list[tuple[str, Draft]],
    trees: dict[str, list[tuple[Node, ...]]],
    forms: set[str],
    receipts: ReceiptView,
    kept: dict[str, str],
) -> list[Row]:
    """The cases of the family's forms, settled by their receipts."""
    by_sql: dict[str, tuple[str, Rendered, list[str]]] = {}
    extremes: set[str] = set()
    conflicts: list[str] = []
    for identifier, draft in numbered:
        if draft.form not in forms or draft.spec is None:
            continue
        found: list[Rendered] = submissions(
            config=config,
            trees=trees[draft.form],
            style=style_of(config=config, family=family, form=draft.form),
            spec=draft.spec,
            depths=draft.depths,
        )
        if not found:
            raise ObligationError(f"{identifier}: no case could be rendered")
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
        cases.append(
            observed_stage(
                case=case,
                phase=receipts.phases.get(key),
                extreme=sql in extremes,
                documented=rendered.documented,
                settlement=receipts.settlements.get((*key, str(case["setup_sha256"]), session_sha)),
            )
        )
    return sorted(cases, key=lambda case: str(case["case_id"]))


def receipt_view(directory: Path) -> ReceiptView:
    """The phases and settlements of the receipts in a directory."""
    return ReceiptView(phases=receipt_phases(directory), settlements=receipt_settlements(directory))


def _check_keys(numbered: list[tuple[str, Draft]]) -> None:
    """Refuse two obligations with one key: a rebuild would give both the same kept id."""
    owner: dict[tuple[str, ...], str] = {}
    for identifier, draft in numbered:
        key: tuple[str, ...] = (draft.form, draft.kind, draft.target, draft.note, *draft.pair)
        if key in owner:
            raise ObligationError(f"{owner[key]} and {identifier} share one key; read the form")
        owner[key] = identifier


def family_rows(
    *, config: DialectConfig, root: Path, evidence: Path, family: str, receipts: ReceiptView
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
        receipts=receipts,
        kept=kept_prefixes(path=evidence / CASES_DIR / f"{family}.jsonl"),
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


@isolated_shared_state()
def planned_families(*, root: Path, evidence: Path) -> dict[str, tuple[list[Row], list[Row]]]:
    """Every family's obligations and cases, as the build would write them."""
    config: DialectConfig = clickhouse_config()
    receipts: ReceiptView = receipt_view(evidence / RECEIPTS_DIR)
    return {
        family: family_rows(
            config=config, root=root, evidence=evidence, family=family, receipts=receipts
        )
        for family in FAMILIES
    }
