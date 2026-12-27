"""Writer code lowers named steps instead of expanding the reader's building blocks itself."""

from __future__ import annotations

from fensu import AnalyzerId, Family, Fault, Project, RuleContext, rule

from scripts.fensu_policy._helpers.step_imports import expansion_import_lines, expansion_modules
from scripts.fensu_policy.constants import (
    BLOCKS_CRATE_PATH,
    STEP_SHIMS,
    WRITER_FIXTURES,
    WRITER_ROOTS,
)
from scripts.fensu_policy.models import SourceLine


@rule(
    code="XSQ010",
    family=Family.CUSTOM,
    slug="writer-block-expansions",
    message="writer code lowers named steps instead of importing building-block expansions",
    remediation=(
        "Lower the registered step for this writer in the writer's own module, keyed by step id. "
        "A file on the step_shims list may keep its imports until its family moves to steps, and "
        "leaves the list when it no longer has any."
    ),
    analyzers=(AnalyzerId.RUST,),
    cacheable=False,
    options=(WRITER_ROOTS, STEP_SHIMS),
)
def writer_block_expansions(*, project: Project, ctx: RuleContext) -> list[Fault]:
    del project
    roots: tuple[str, ...] = ctx.option(WRITER_ROOTS)
    shims: frozenset[str] = frozenset(ctx.option(STEP_SHIMS))
    modules: frozenset[str] = expansion_modules(
        sources={
            str(facts.file.path): facts.source
            for facts in ctx.rust.files
            if str(facts.file.path).startswith(BLOCKS_CRATE_PATH)
        }
    )
    importing: set[str] = set()
    faults: list[Fault] = []
    for facts in ctx.rust.files:
        path: str = str(facts.file.path)
        if (
            facts.test
            or path.startswith(WRITER_FIXTURES)
            or not any(path.startswith(f"{root}/") for root in roots)
        ):
            continue
        lines: tuple[SourceLine, ...] = expansion_import_lines(source=facts.source, modules=modules)
        if not lines:
            continue
        importing.add(path)
        if path not in shims:
            faults.append(
                ctx.fault_for(
                    path=ctx.repo_root / path,
                    line=lines[0].line,
                    column=0,
                    message=f"writer code imports a building-block expansion: `{lines[0].text}`",
                )
            )
    faults.extend(
        ctx.path_fault(
            path=ctx.repo_root / shim,
            message="this step shim imports no building-block expansion; remove it from step_shims",
        )
        for shim in sorted(shims - importing)
    )
    return faults
