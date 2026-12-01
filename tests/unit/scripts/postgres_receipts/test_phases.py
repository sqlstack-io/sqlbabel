"""Only the parse-only check's 42601 is a syntax error; execution's SQLSTATE class decides the rest."""

from __future__ import annotations

import pytest

from scripts.postgres_receipts._helpers.phases import decide
from scripts.postgres_receipts.models import Failure, Observation
from tests.unit.scripts.postgres_receipts._test_types import PhaseTestCase

SYNTAX: Failure = Failure(sqlstate="42601", message='syntax error at or near "FROM"')


@pytest.mark.parametrize(
    "test_case",
    (
        PhaseTestCase(
            description="parsed and ran",
            refusal=None,
            failure=None,
            expected_phase="accepted",
            expected_basis="ran",
            expected_engine_code=None,
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="the parse-only check refuses with 42601",
            refusal=SYNTAX,
            failure=None,
            expected_phase="syntax_error",
            expected_basis="parse-only sqlstate 42601",
            expected_engine_code="42601",
            expected_parse_only="42601",
        ),
        PhaseTestCase(
            description="42601 raised only by execution, after the text parsed",
            refusal=None,
            failure=Failure(sqlstate="42601", message="SELECT * with no tables specified"),
            expected_phase="semantic_error",
            expected_basis="sqlstate_after_parse 42601",
            expected_engine_code="42601",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="an unknown relation is class 42",
            refusal=None,
            failure=Failure(sqlstate="42P01", message='relation "t1" does not exist'),
            expected_phase="semantic_error",
            expected_basis="sqlstate class 42",
            expected_engine_code="42P01",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="an unknown cursor is class 34",
            refusal=None,
            failure=Failure(sqlstate="34000", message='cursor "k1" does not exist'),
            expected_phase="semantic_error",
            expected_basis="sqlstate class 34",
            expected_engine_code="34000",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="an unknown schema is class 3F",
            refusal=None,
            failure=Failure(sqlstate="3F000", message='schema "v1" does not exist'),
            expected_phase="semantic_error",
            expected_basis="sqlstate class 3F",
            expected_engine_code="3F000",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="feature_not_supported",
            refusal=None,
            failure=Failure(sqlstate="0A000", message="m"),
            expected_phase="unsupported_feature",
            expected_basis="sqlstate 0A000",
            expected_engine_code="0A000",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="a parse-only 0A000 is no syntax error; execution's same error decides",
            refusal=Failure(sqlstate="0A000", message="m"),
            failure=Failure(sqlstate="0A000", message="m"),
            expected_phase="unsupported_feature",
            expected_basis="sqlstate 0A000",
            expected_engine_code="0A000",
            expected_parse_only="0A000",
        ),
        PhaseTestCase(
            description="another 0A class code is a runtime error",
            refusal=None,
            failure=Failure(sqlstate="0A001", message="m"),
            expected_phase="runtime_error",
            expected_basis="sqlstate 0A001",
            expected_engine_code="0A001",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="bad input to a function is class 22, a runtime error",
            refusal=None,
            failure=Failure(sqlstate="22023", message="m"),
            expected_phase="runtime_error",
            expected_basis="sqlstate 22023",
            expected_engine_code="22023",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="no active transaction is class 25, a runtime error",
            refusal=None,
            failure=Failure(sqlstate="25P01", message="m"),
            expected_phase="runtime_error",
            expected_basis="sqlstate 25P01",
            expected_engine_code="25P01",
            expected_parse_only=None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_parse_only_and_execution_answers_when_decided_then_the_phase_follows(
    test_case: PhaseTestCase,
) -> None:
    observation: Observation = decide(
        check="do_block", refusal=test_case.refusal, failure=test_case.failure
    )
    assert (
        observation.phase,
        observation.basis,
        observation.engine_code,
        observation.parse_only_code,
    ) == (
        test_case.expected_phase,
        test_case.expected_basis,
        test_case.expected_engine_code,
        test_case.expected_parse_only,
    )
