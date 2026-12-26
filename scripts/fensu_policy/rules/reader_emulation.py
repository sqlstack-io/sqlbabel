"""The reader emits no new emulation outside the step registry."""

from __future__ import annotations

from pathlib import Path

from fensu import AnalyzerId, Family, Fault, Project, RuleContext, rule

from scripts.fensu_policy._helpers.reader_emulation import (
    helper_macro_versions,
    recorded_blocks,
    step_blocks,
)
from scripts.fensu_policy.constants import (
    BLOCKS_CRATE_PATH,
    HELPER_MACRO_REGISTRY,
    HELPER_MACRO_VERSIONS,
    UNREGISTERED_BLOCKS,
)


@rule(
    code="XSQ012",
    family=Family.CUSTOM,
    slug="reader-unregistered-emulation",
    message="the reader adds no building block or helper macro outside the step registry",
    remediation=(
        "Register the new emulation as a step with its proofs, so every writer lowers it. An "
        "entry on unregistered_blocks or helper_macro_versions leaves the list when it becomes a "
        "step's block or is removed."
    ),
    analyzers=(AnalyzerId.RUST,),
    cacheable=False,
    options=(UNREGISTERED_BLOCKS, HELPER_MACRO_VERSIONS),
)
def reader_unregistered_emulation(*, project: Project, ctx: RuleContext) -> list[Fault]:
    del project
    sources: dict[str, str] = {
        str(facts.file.path): facts.source
        for facts in ctx.rust.files
        if not facts.test and str(facts.file.path).startswith(BLOCKS_CRATE_PATH)
    }
    blocks: frozenset[str] = recorded_blocks(sources=sources) - step_blocks(sources=sources)
    macros: frozenset[str] = helper_macro_versions(sources=sources)
    listed_blocks: frozenset[str] = frozenset(ctx.option(UNREGISTERED_BLOCKS))
    listed_macros: frozenset[str] = frozenset(ctx.option(HELPER_MACRO_VERSIONS))
    crate: Path = ctx.repo_root / BLOCKS_CRATE_PATH
    registry: Path = ctx.repo_root / HELPER_MACRO_REGISTRY
    return [
        *(
            ctx.path_fault(
                path=crate,
                message=f"building block {name} is no registered step's block; make it a step",
            )
            for name in sorted(blocks - listed_blocks)
        ),
        *(
            ctx.path_fault(
                path=crate,
                message=f"{name} is a step's block or gone; remove it from unregistered_blocks",
            )
            for name in sorted(listed_blocks - blocks)
        ),
        *(
            ctx.path_fault(
                path=registry,
                message=f"helper macro {name} is new reader emulation; make it a step",
            )
            for name in sorted(macros - listed_macros)
        ),
        *(
            ctx.path_fault(
                path=registry,
                message=f"helper macro {name} is gone; remove it from helper_macro_versions",
            )
            for name in sorted(listed_macros - macros)
        ),
    ]
