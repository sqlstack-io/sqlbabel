"""Writer code lowers named steps and DuckDB nodes instead of matching the reader's formulas."""

from __future__ import annotations

from fensu import AnalyzerId, Family, Fault, Project, RuleContext, rule

from scripts.fensu_policy._helpers.formula_matching import formula_matching_lines
from scripts.fensu_policy.constants import FORMULA_MATCHERS, WRITER_FIXTURES, WRITER_ROOTS
from scripts.fensu_policy.models import SourceLine


@rule(
    code="XSQ011",
    family=Family.CUSTOM,
    slug="writer-formula-matching",
    message="writer code lowers named steps instead of matching or copying the reader's formulas",
    remediation=(
        "Lower the registered step for this writer, keyed by step id, or translate the ordinary "
        "DuckDB construct natively. A file on the formula_matchers list may keep its matching "
        "until its family moves to steps, and leaves the list when it no longer has any."
    ),
    analyzers=(AnalyzerId.RUST,),
    cacheable=False,
    options=(WRITER_ROOTS, FORMULA_MATCHERS),
)
def writer_formula_matching(*, project: Project, ctx: RuleContext) -> list[Fault]:
    del project
    roots: tuple[str, ...] = ctx.option(WRITER_ROOTS)
    listed: frozenset[str] = frozenset(ctx.option(FORMULA_MATCHERS))
    matching: set[str] = set()
    faults: list[Fault] = []
    for facts in ctx.rust.files:
        path: str = str(facts.file.path)
        if (
            facts.test
            or path.startswith(WRITER_FIXTURES)
            or not any(path.startswith(f"{root}/") for root in roots)
        ):
            continue
        lines: tuple[SourceLine, ...] = formula_matching_lines(source=facts.source)
        if not lines:
            continue
        matching.add(path)
        if path not in listed:
            faults.append(
                ctx.fault_for(
                    path=ctx.repo_root / path,
                    line=lines[0].line,
                    column=0,
                    message=f"writer code matches or copies a reader formula: `{lines[0].text}`",
                )
            )
    faults.extend(
        ctx.path_fault(
            path=ctx.repo_root / path,
            message="this file no longer matches a reader formula; remove it from formula_matchers",
        )
        for path in sorted(listed - matching)
    )
    return faults
