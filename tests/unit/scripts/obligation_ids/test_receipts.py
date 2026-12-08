"""A generated error-parity case becomes a type combination only when its source returned rows."""

from __future__ import annotations

from collections.abc import Callable
from pathlib import Path

import pytest

from tests.unit.scripts.obligation_ids._test_types import SourceOutcomeTestCase
from tests.unit.scripts.obligation_ids.helpers import (
    RECEIPT_BUILDS,
    RECEIPT_ROOTS,
    labelled_case,
    labelled_kind,
)

GENERATED: str = '["error-parity"]'
HAND_WRITTEN: str = '["error-parity", "hand-written"]'


@pytest.mark.parametrize(
    "test_case",
    (
        SourceOutcomeTestCase(
            description="databricks: a generated case the source returned rows for is a type combination",
            dialect="databricks",
            tags=GENERATED,
            source="rows",
            receipt_hash="h9",
            expected_kind="type_combination",
        ),
        SourceOutcomeTestCase(
            description="databricks: a generated case the source rejected stays error parity",
            dialect="databricks",
            tags=GENERATED,
            source="error",
            receipt_hash="h9",
            expected_kind="error_parity",
        ),
        SourceOutcomeTestCase(
            description="databricks: a hand-written case stays error parity though the source returned rows",
            dialect="databricks",
            tags=HAND_WRITTEN,
            source="rows",
            receipt_hash="h9",
            expected_kind="error_parity",
        ),
        SourceOutcomeTestCase(
            description="databricks: a generated case whose hash has no receipt stays error parity",
            dialect="databricks",
            tags=GENERATED,
            source="rows",
            receipt_hash="h8",
            expected_kind="error_parity",
        ),
        SourceOutcomeTestCase(
            description="postgres: a generated case the source returned rows for is a type combination",
            dialect="postgres",
            tags=GENERATED,
            source="rows",
            receipt_hash="h9",
            expected_kind="type_combination",
        ),
        SourceOutcomeTestCase(
            description="postgres: a generated case the source rejected stays error parity",
            dialect="postgres",
            tags=GENERATED,
            source="error",
            receipt_hash="h9",
            expected_kind="error_parity",
        ),
        SourceOutcomeTestCase(
            description="postgres: a hand-written case stays error parity though the source returned rows",
            dialect="postgres",
            tags=HAND_WRITTEN,
            source="rows",
            receipt_hash="h9",
            expected_kind="error_parity",
        ),
        SourceOutcomeTestCase(
            description="postgres: a generated case whose hash has no receipt stays error parity",
            dialect="postgres",
            tags=GENERATED,
            source="rows",
            receipt_hash="h8",
            expected_kind="error_parity",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_error_parity_case_when_building_then_only_source_rows_make_it_a_type_combination(
    tmp_path: Path, test_case: SourceOutcomeTestCase
) -> None:
    root_arguments: tuple[list[str], Path] = RECEIPT_ROOTS[test_case.dialect](root=tmp_path)
    receipt_arguments: list[str] = labelled_case(
        root=tmp_path,
        tags=test_case.tags,
        source=test_case.source,
        receipt_hash=test_case.receipt_hash,
    )
    build: Callable[[list[str] | None], int] = RECEIPT_BUILDS[test_case.dialect]

    code: int = build(root_arguments[0] + receipt_arguments)

    kind: object = labelled_kind(out=root_arguments[1])
    assert (code, kind) == (0, test_case.expected_kind), test_case.description
