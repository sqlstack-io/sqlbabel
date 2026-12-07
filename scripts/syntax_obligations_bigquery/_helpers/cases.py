"""Cases of the BigQuery root: one per distinct rendered SQL text of every catalogued form."""

from __future__ import annotations

from dataclasses import replace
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
from scripts.grammar_obligations.constants import CLOSE_PAREN, KIND_EXTREME, OPEN_PAREN
from scripts.grammar_obligations.exceptions import ObligationError
from scripts.grammar_obligations.models import DialectConfig, Draft, Node, ReceiptView, Rendered
from scripts.grammar_obligations.types import Row
from scripts.syntax_obligations_bigquery._helpers.adapt import is_suppressed, suppress_rows
from scripts.syntax_obligations_bigquery._helpers.fixtures import case_setup
from scripts.syntax_obligations_bigquery.classes.withdrawals import Withdrawals
from scripts.syntax_obligations_bigquery.constants import (
    ALIAS_KEYWORD,
    CAPTURE,
    CASES_DIR,
    DIGEST_WIDTH,
    DISPOSITION_OBSERVE,
    EXPECT_OBSERVE,
    EXPECT_REJECT,
    HIVE_LOAD_OPTIONS,
    JSON_LOAD_OPTIONS,
    HIVE_PARTITIONS,
    HPARAM_SEARCH,
    LIMITS_FILE,
    LOAD_OPTIONS,
    LOAD_TABLE,
    NESTED_COLUMN,
    MODEL_TYPE_OPTION,
    OBLIGATIONS_DIR,
    OBLIGATIONS_HEADER,
    PARTITIONED_LOAD,
    PARTITIONED_TABLE,
    QUALIFIED_TABLE,
    QUOTE_ACTION,
    QUOTE_SPAN,
    QUOTED_IDENTIFIER,
    RESERVED_ACTION,
    RESERVED_BACKQUOTED,
    RESERVED_QUOTED,
    SCRIPT_CONTEXT,
    SCRIPT_ONLY,
    SESSION,
    SIGNATURE_FAMILY,
    STAGE_KEY,
    STRUCT_KEYWORD,
    TUNED_MODEL_TYPE,
    TUNING_OPTION,
)
from scripts.syntax_obligations_bigquery.models import FamilyPlan


def family_cases(  # noqa: PLR0913
    *,
    config: DialectConfig,
    family: str,
    numbered: list[tuple[str, Draft]],
    trees: dict[str, list[tuple[Node, ...]]],
    receipts: ReceiptView,
    kept: dict[str, str],
    observed: list[Row],
) -> tuple[list[Row], set[str]]:
    """The family's cases, settled by receipts, and the texts the gate settles."""
    by_sql: dict[str, tuple[str, Rendered, list[str]]] = {}
    settle: set[str] = set()
    extremes: set[str] = set()
    conflicts: list[str] = []
    for identifier, draft in numbered:
        if draft.form not in trees or draft.spec is None:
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
        if draft.spec.action in (QUOTE_ACTION, RESERVED_ACTION):
            found = [backquoted(rendered) for rendered in found]
        found = [scripted(loaded(tuned(unqualified(rendered)))) for rendered in found]
        if is_suppressed(draft=draft, rows=observed):
            found = [observed_reject(rendered) for rendered in found]
            settle |= {r.sql for r in found if r.expect == EXPECT_OBSERVE}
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
    repeating: list[str] = [
        f"{cited[0]}: {', '.join(names)}: {sql}"
        for sql, (_, _, cited) in by_sql.items()
        if family == SIGNATURE_FAMILY and (names := repeated_settings(sql))
    ]
    if repeating:
        raise ObligationError(
            "cases that write one STRUCT setting field twice, which BigQuery refuses "
            "('Found duplicated setting field'):\n" + "\n".join(repeating)
        )
    session_sha: str = digest(canonical(SESSION))
    cases: list[Row] = []
    for sql, (first, rendered, obligations) in by_sql.items():
        sha: str = digest(sql)
        form: str = case_prefix(sha=sha, first=first, obligations=obligations, kept=kept)
        setup: list[str] = case_setup(sql)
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
    return sorted(cases, key=lambda case: str(case["case_id"])), settle


def repeated_settings(sql: str) -> list[str]:
    """The setting fields a STRUCT ( ... ) of a function call in `sql` names twice."""
    tokens: list[str] = sql.split()
    repeated: list[str] = []
    for start, (token, following) in enumerate(zip(tokens, tokens[1:], strict=False)):
        if token.upper() != STRUCT_KEYWORD or following != OPEN_PAREN:
            continue
        depth: int = 0
        names: list[str] = []
        for index in range(start + 1, len(tokens)):
            depth += {OPEN_PAREN: 1, CLOSE_PAREN: -1}.get(tokens[index], 0)
            if depth == 0:
                break
            if depth == 1 and tokens[index].upper() == ALIAS_KEYWORD and index + 1 < len(tokens):
                names.append(tokens[index + 1].upper())
        repeated += sorted({name for name in names if names.count(name) > 1})
    return repeated


def observed_reject(rendered: Rendered) -> Rendered:
    """A reject text of an `observe` suppression, observed until the parser gate settles it."""
    if rendered.expect != EXPECT_REJECT:
        return rendered
    return replace(rendered, expect=EXPECT_OBSERVE)


def withdrawn_texts(
    *,
    config: DialectConfig,
    family: str,
    drafts: list[Draft],
    trees: dict[str, list[tuple[Node, ...]]],
) -> list[tuple[str, str]]:
    """(form, SQL) of each reject text a `documented` suppression withdrew from the family."""
    texts: list[tuple[str, str]] = []
    for draft in drafts:
        if draft.form not in trees or draft.spec is None:
            continue
        for rendered in submissions(
            config=config,
            trees=trees[draft.form],
            style=style_of(config=config, family=family, form=draft.form),
            spec=draft.spec,
            depths=draft.depths,
        ):
            if rendered.expect == EXPECT_REJECT:
                texts.append((draft.form, scripted(loaded(tuned(unqualified(rendered)))).sql))
    return texts


def backquoted(rendered: Rendered) -> Rendered:
    """A quoted-identifier case with BigQuery's backquotes: double quotes delimit strings."""
    sql: str = QUOTE_SPAN.sub(QUOTED_IDENTIFIER, rendered.sql)
    return replace(rendered, sql=RESERVED_QUOTED.sub(RESERVED_BACKQUOTED, sql))


def unqualified(rendered: Rendered) -> Rendered:
    """A case whose grammar writes the qualifier: a table fill after `x .` keeps its own name."""
    return replace(rendered, sql=QUALIFIED_TABLE.sub("", rendered.sql))


def tuned(rendered: Rendered) -> Rendered:
    """A CREATE MODEL case with a hyperparameter search space, given the NUM_TRIALS tuning needs."""
    if not HPARAM_SEARCH.search(rendered.sql) or TUNING_OPTION in rendered.sql:
        return rendered
    return replace(rendered, sql=MODEL_TYPE_OPTION.sub(TUNED_MODEL_TYPE, rendered.sql, count=1))


def loaded(rendered: Rendered) -> Rendered:
    """LOAD DATA: hive files for partition columns, JSON for nested columns, a new table unless it writes partitions."""
    sql: str = rendered.sql
    if HIVE_PARTITIONS in sql:
        sql = sql.replace(LOAD_OPTIONS, HIVE_LOAD_OPTIONS)
    elif NESTED_COLUMN.search(sql):
        sql = sql.replace(LOAD_OPTIONS, JSON_LOAD_OPTIONS)
    if PARTITIONED_LOAD in sql:
        sql = LOAD_TABLE.sub(PARTITIONED_TABLE, sql)
    return replace(rendered, sql=sql)


def scripted(rendered: Rendered) -> Rendered:
    """A statement BigQuery runs only in a script, such as LOAD DATA into a temporary table."""
    if not SCRIPT_ONLY.match(rendered.sql):
        return rendered
    prefix, suffix = SCRIPT_CONTEXT
    return replace(rendered, sql=f"{prefix}{rendered.sql}{suffix}")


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
    *, config: DialectConfig, root: Path, family: str, receipts: ReceiptView, withdrawn: Withdrawals
) -> FamilyPlan:
    """One family's obligation rows and cases, as the build would write them."""
    start: int = len(withdrawn.drafts)
    numbered, trees, _, _, _ = family_obligations(config=config, root=root, family=family)
    _check_keys(numbered)
    observed: list[Row] = suppress_rows(path=root / LIMITS_FILE, disposition=DISPOSITION_OBSERVE)
    cases, settle = family_cases(
        config=config,
        family=family,
        numbered=numbered,
        trees=trees,
        receipts=receipts,
        kept=kept_prefixes(path=root / CASES_DIR / f"{family}.jsonl"),
        observed=observed,
    )
    return FamilyPlan(
        rows=obligation_rows(numbered),
        cases=cases,
        settle=frozenset(settle),
        withdrawn=tuple(
            withdrawn_texts(
                config=config, family=family, drafts=withdrawn.drafts[start:], trees=trees
            )
        ),
    )


def write_family(*, root: Path, family: str, rows: list[Row], cases: list[Row]) -> None:
    """Write one family's obligations and cases."""
    path: Path = root / OBLIGATIONS_DIR / f"{family}.toml"
    path.parent.mkdir(parents=True, exist_ok=True)
    write_tables(
        path=path, header=OBLIGATIONS_HEADER.format(family=family), tables=[("obligation", rows)]
    )
    cases_path: Path = root / CASES_DIR / f"{family}.jsonl"
    cases_path.parent.mkdir(parents=True, exist_ok=True)
    cases_path.write_text(jsonl_text(cases))
