"""The DuckDB referee records receipts with the DuckDB release the repository installs."""

from __future__ import annotations

import re

import pytest

from scripts.duckdb_receipts._helpers.receipts import engine_sha256
from tests.unit.scripts.duckdb_receipts._test_types import EngineDigestTestCase


@pytest.mark.parametrize(
    "test_case",
    (EngineDigestTestCase(description="the dev environment", expected_pattern="[0-9a-f]{64}"),),
    ids=lambda case: case.description,
)
def test_given_the_installed_duckdb_when_digesting_the_engine_then_a_sha256_returns(
    test_case: EngineDigestTestCase,
) -> None:
    assert re.fullmatch(test_case.expected_pattern, engine_sha256())
