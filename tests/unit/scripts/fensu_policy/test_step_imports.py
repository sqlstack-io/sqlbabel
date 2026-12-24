"""How writer imports of building-block expansions are found."""

from __future__ import annotations

import pytest

from scripts.fensu_policy._helpers.step_imports import expansion_import_lines, expansion_modules
from scripts.fensu_policy.models import SourceLine
from tests.unit.scripts.fensu_policy._test_types import (
    ExpansionImportTestCase,
    ExpansionModulesTestCase,
)

BLOCKS: dict[str, str] = {
    "crates/sqlbabel-blocks/src/blocks/main/exact_decimal_divide.rs": (
        "pub fn exact_decimal_divide(log: &ProvenanceLog) {\n    log.building_block(X);\n}\n"
    ),
    "crates/sqlbabel-blocks/src/raises/main/raised.rs": "pub fn raised() {}\n",
    "crates/sqlbabel-blocks/src/blocks/models.rs": "fn f(log: &L) { log.building_block(X); }\n",
    "crates/sqlbabel-blocks/src/text/main/folded_text.rs": (
        "// building_block( is only mentioned here\npub fn folded_text() {}\n"
    ),
}
MODULES: frozenset[str] = expansion_modules(sources=BLOCKS)


@pytest.mark.parametrize(
    "test_case",
    [
        ExpansionModulesTestCase(
            "only main modules recording a building block in code are expansions",
            BLOCKS,
            frozenset({"blocks::main::exact_decimal_divide"}),
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_block_sources_when_finding_expansions_then_lists_main_modules_recording_a_block(
    test_case: ExpansionModulesTestCase,
) -> None:
    modules: frozenset[str] = expansion_modules(sources=test_case.sources)
    assert modules == test_case.expected_modules, test_case.description


@pytest.mark.parametrize(
    "test_case",
    [
        ExpansionImportTestCase(
            "a direct import of an expansion fails on its line",
            "use serde_json::Value;\nuse sqlbabel_blocks::blocks::main::exact_decimal_divide::exact_decimal_divide;\n",
            (2,),
        ),
        ExpansionImportTestCase(
            "an expansion inside a grouped import fails",
            "use sqlbabel_blocks::blocks::{\n    main::exact_decimal_divide::exact_decimal_divide,\n    models::Divisor,\n};\n",
            (1,),
        ),
        ExpansionImportTestCase(
            "raises, models and blocks that record nothing pass",
            "use sqlbabel_blocks::raises::main::raised::raised;\nuse sqlbabel_blocks::blocks::models::Divisor;\n"
            "use sqlbabel_blocks::text::main::folded_text::folded_text;\n",
            (),
        ),
        ExpansionImportTestCase(
            "a module whose name only starts with an expansion's passes",
            "use sqlbabel_blocks::blocks::main::exact_decimal_divide_v2::f;\n",
            (),
        ),
        ExpansionImportTestCase(
            "an import in a comment passes",
            "// use sqlbabel_blocks::blocks::main::exact_decimal_divide::exact_decimal_divide;\n",
            (),
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_writer_source_when_finding_expansion_imports_then_each_import_line_is_reported(
    test_case: ExpansionImportTestCase,
) -> None:
    lines: tuple[SourceLine, ...] = expansion_import_lines(source=test_case.source, modules=MODULES)
    assert tuple(line.line for line in lines) == test_case.expected_lines, test_case.description
