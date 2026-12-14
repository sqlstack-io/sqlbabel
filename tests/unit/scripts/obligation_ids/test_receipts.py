"""A generated error-parity case becomes a type combination only when its source returned rows."""

from __future__ import annotations

import tomllib
from collections.abc import Callable
from pathlib import Path

import pytest

from scripts.translation_obligations_bigquery.main.build import run_build as bigquery_build
from tests.unit.scripts.obligation_ids._test_types import PairedRowsTestCase, SourceOutcomeTestCase
from tests.unit.scripts.obligation_ids.helpers import (
    FIRST,
    NULL,
    RECEIPT_BUILDS,
    RECEIPT_ROOTS,
    labelled_case,
    labelled_kind,
    paired_root,
)

GENERATED: str = '["error-parity"]'
HAND_WRITTEN: str = '["error-parity", "hand-written"]'


@pytest.mark.parametrize(
    "test_case",
    (
        PairedRowsTestCase(
            description="same query and type",
            query="SELECT ABS(x1) FROM input",
            expected_cases=(FIRST, NULL),
        ),
        PairedRowsTestCase(
            description="different query or type",
            query="SELECT x1 FROM input",
            expected_cases=(FIRST,),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_bigquery_error_when_rebuilt_then_only_like_rows_share_its_obligation(
    tmp_path: Path,
    test_case: PairedRowsTestCase,
) -> None:
    arguments, out = paired_root(root=tmp_path, query=test_case.query)
    assert bigquery_build(arguments) == 0
    assert bigquery_build([*arguments, "--check"]) == 0
    rows: list[dict[str, list[str]]] = tomllib.loads((out / "functions.toml").read_text())[
        "obligation"
    ]
    assert tuple(rows[0]["cases"]) == test_case.expected_cases
    assert rows[1]["cases"] == [NULL]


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
