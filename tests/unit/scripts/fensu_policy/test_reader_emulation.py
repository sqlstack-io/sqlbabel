"""How the reader's building blocks, step blocks and helper-macro versions are found."""

from __future__ import annotations

import pytest

from scripts.fensu_policy._helpers.reader_emulation import (
    helper_macro_versions,
    recorded_blocks,
    step_blocks,
)
from tests.unit.scripts.fensu_policy._test_types import ReaderEmulationTestCase


@pytest.mark.parametrize(
    "test_case",
    [
        ReaderEmulationTestCase(
            "blocks come from recording calls in code; steps and macros from their registries",
            {
                "crates/sqlbabel-blocks/src/blocks/main/divide.rs": (
                    "pub fn divide(log: &L) {\n    log.building_block(EXACT_DIVIDE);\n}\n"
                ),
                "crates/sqlbabel-blocks/src/text/main/fold.rs": (
                    "// log.building_block(FOLDED);\npub fn fold(log: &L) {\n"
                    "    log.building_block( TITLE_CASE );\n}\n"
                ),
                "crates/sqlbabel-blocks/src/steps/_helpers/numbers.rs": (
                    "const DIVIDE: Step = Step {\n    block: EXACT_DIVIDE,\n};\n"
                ),
                "crates/sqlbabel-blocks/src/blocks/models.rs": "struct S {\n    block: NOT_A_STEP,\n}\n",
                "crates/sqlbabel-convert/src/snowflake/conversion/main/read.rs": (
                    "log.building_block(JSON_NULL);\n"
                ),
                "crates/sqlbabel-blocks/src/macros/_helpers/registry.rs": (
                    "HelperMacro {\n    name: DATE_TEXT_V1,\n    parameters: &[TEXT_PARAMETER],\n},\n"
                    "HelperMacro { name: DECIMAL_QUOTIENT_V2, body: b },\n"
                ),
            },
            frozenset({"EXACT_DIVIDE", "TITLE_CASE", "JSON_NULL"}),
            frozenset({"EXACT_DIVIDE"}),
            frozenset({"DATE_TEXT_V1", "DECIMAL_QUOTIENT_V2"}),
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_blocks_crate_sources_when_listing_reader_emulation_then_each_kind_is_found(
    test_case: ReaderEmulationTestCase,
) -> None:
    found: tuple[frozenset[str], frozenset[str], frozenset[str]] = (
        recorded_blocks(sources=test_case.sources),
        step_blocks(sources=test_case.sources),
        helper_macro_versions(sources=test_case.sources),
    )
    expected: tuple[frozenset[str], frozenset[str], frozenset[str]] = (
        test_case.expected_blocks,
        test_case.expected_step_blocks,
        test_case.expected_macros,
    )
    assert found == expected, test_case.description
