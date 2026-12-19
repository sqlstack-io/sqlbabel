"""Cases of the DuckDB root: one per distinct rendered SQL text of every catalogued form."""

from __future__ import annotations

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
from scripts.grammar_obligations.constants import EXPECT_OBSERVE, KIND_EXTREME
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, Draft, Node, ReceiptView, Rendered
from scripts.grammar_obligations.types import Row
from scripts.syntax_obligations_duckdb.constants import (
    ALTER_DATABASE,
    CAPTURE_FRESH,
    CASES_DIR,
    DATABASE_RENAME,
    DIGEST_WIDTH,
    FAMILIES,
    FORM_SETUPS,
    OBLIGATIONS_DIR,
    OBLIGATIONS_HEADER,
    SESSION,
    STAGE_KEY,
    UNOBSERVABLE_FORMS,
    UNOBSERVABLE_TEXTS,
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
    """The family's cases, settled by their receipts unless unobservable."""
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
    cases: list[Row] = []
    for sql, (first, rendered, obligations) in by_sql.items():
        sha: str = digest(sql)
        setup: list[str] = FORM_SETUPS.get(first, [])
        if first == ALTER_DATABASE and not DATABASE_RENAME.search(sql):
            setup = ["ATTACH ':memory:' AS d1"]
        form: str = case_prefix(sha=sha, first=first, obligations=obligations, kept=kept)
        case: Row = {
            "case_id": f"{form}.k{sha[:DIGEST_WIDTH]}",
            "obligations": sorted(set(obligations)),
            "sql": sql,
            "sql_sha256": sha,
            "session": SESSION,
            "session_sha256": session_sha,
            "expect": rendered.expect,
            "capture": CAPTURE_FRESH,
            "setup": setup,
            "setup_sha256": digest(canonical(setup)),
        }
        if rendered.stage:
            case[STAGE_KEY] = rendered.stage
        if form in UNOBSERVABLE_FORMS or any(p.search(sql) for p in UNOBSERVABLE_TEXTS):
            case["expect"] = EXPECT_OBSERVE
            case.pop(STAGE_KEY, None)
            cases.append(case)
            continue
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


def write_family(
    *, config: DialectConfig, root: Path, family: str, receipts: ReceiptView
) -> tuple[int, int]:
    """Write one family's obligations and cases; return their counts."""
    numbered, trees, _, _, _ = family_obligations(config=config, root=root, family=family)
    _check_keys(numbered)
    rows: list[Row] = obligation_rows(numbered)
    path: Path = root / OBLIGATIONS_DIR / f"{family}.toml"
    path.parent.mkdir(parents=True, exist_ok=True)
    write_tables(
        path=path, header=OBLIGATIONS_HEADER.format(family=family), tables=[("obligation", rows)]
    )
    cases: list[Row] = family_cases(
        config=config,
        family=family,
        numbered=numbered,
        trees=trees,
        forms=set(trees),
        receipts=receipts,
        kept=kept_prefixes(path=root / CASES_DIR / f"{family}.jsonl"),
    )
    cases_path: Path = root / CASES_DIR / f"{family}.jsonl"
    cases_path.parent.mkdir(parents=True, exist_ok=True)
    cases_path.write_text(jsonl_text(cases))
    return len(rows), len(cases)


def stale_files(*, root: Path, evidence: Path, built: Path) -> list[Path]:
    """Committed obligations, and the evidence's cases, missing, differing from `built` or stray."""
    expected: dict[Path, Path] = {}
    for family in FAMILIES:
        obligations: Path = Path(OBLIGATIONS_DIR) / f"{family}.toml"
        cases: Path = Path(CASES_DIR) / f"{family}.jsonl"
        expected[root / obligations] = built / obligations
        expected[evidence / cases] = built / cases
    differing: list[Path] = [
        path
        for path, written in expected.items()
        if not path.exists() or path.read_bytes() != written.read_bytes()
    ]
    committed: list[Path] = sorted(
        [*(root / OBLIGATIONS_DIR).rglob("*"), *(evidence / CASES_DIR).rglob("*")]
    )
    return differing + [path for path in committed if path.is_file() and path not in expected]
