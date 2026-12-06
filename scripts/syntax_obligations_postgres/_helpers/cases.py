"""Cases of the PostgreSQL root: one per distinct rendered SQL text of the focus forms."""

from __future__ import annotations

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
from scripts.grammar_obligations.constants import KIND_EXTREME
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, Draft, Node, ReceiptView, Rendered
from scripts.grammar_obligations.types import Row
from scripts.syntax_obligations_postgres.constants import (
    AUTOCOMMIT_PATTERNS,
    CAPTURE_AUTOCOMMIT,
    CAPTURE_ROLLED_BACK,
    CASED_FAMILIES,
    CASES_DIR,
    DIGEST_WIDTH,
    LEADING_WORD,
    OBLIGATIONS_DIR,
    OBLIGATIONS_HEADER,
    SESSION,
    STAGE_KEY,
)


def focus_forms(path: Path) -> list[str]:
    """The form ids of a focus file, in its order."""
    return [str(row["form"]) for row in tomllib.loads(path.read_text()).get("focus", [])]


def follows(*, words: tuple[str, ...], pattern: str) -> bool:
    """Whether `words` start with the pattern's first group and hold each later one in order."""
    groups: list[tuple[str, ...]] = [tuple(group.split()) for group in pattern.split("...")]
    first, *rest = groups
    if words[: len(first)] != first:
        return False
    at: int = len(first)
    for group in rest:
        found: int | None = next(
            (
                i
                for i in range(at, len(words) - len(group) + 1)
                if words[i : i + len(group)] == group
            ),
            None,
        )
        if found is None:
            return False
        at = found + len(group)
    return True


def capture_for(sql: str) -> str:
    """The capture the statement's words call for, as the referee decides it."""
    words: tuple[str, ...] = tuple(word.upper() for word in LEADING_WORD.findall(sql))
    autocommit: bool = any(follows(words=words, pattern=pattern) for pattern in AUTOCOMMIT_PATTERNS)
    return CAPTURE_AUTOCOMMIT if autocommit else CAPTURE_ROLLED_BACK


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
    """The cases of the family's focus forms, settled by their receipts."""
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
    setup: list[str] = []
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
            "capture": capture_for(sql),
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


def write_family(
    *, config: DialectConfig, root: Path, family: str, focus: set[str], receipts: ReceiptView
) -> tuple[int, int]:
    """Write one family's obligations and focus cases; return their counts."""
    numbered, trees, _, _, _ = family_obligations(config=config, root=root, family=family)
    if family in CASED_FAMILIES:
        focus = focus | set(trees)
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
        forms=focus,
        receipts=receipts,
        kept=kept_prefixes(path=root / CASES_DIR / f"{family}.jsonl"),
    )
    cases_path: Path = root / CASES_DIR / f"{family}.jsonl"
    cases_path.parent.mkdir(parents=True, exist_ok=True)
    cases_path.write_text(jsonl_text(cases))
    return len(rows), len(cases)
