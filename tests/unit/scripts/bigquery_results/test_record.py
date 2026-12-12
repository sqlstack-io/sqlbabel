"""The BigQuery result recorder against a fake API: each statement runs once, billing nothing."""

from __future__ import annotations

import pytest

from scripts.bigquery_receipts.exceptions import StopRun
from scripts.bigquery_receipts.types import Row
from scripts.bigquery_results._helpers.record import query_row
from scripts.bigquery_results.constants import FAILED, ISOLATED_PREFIX, SUCCEEDED
from tests.unit.scripts.bigquery_results._test_types import RecordTestCase, StopTestCase
from tests.unit.scripts.bigquery_results.helpers import (
    COMPILE_ERROR,
    QUERY,
    SCRIPT,
    FakeBigQuery,
    case_of,
    engine_of,
)


@pytest.mark.parametrize(
    "test_case",
    [
        RecordTestCase(
            description="a script failing to compile on its second statement runs once, isolated",
            sql=SCRIPT,
            dry_errors=[COMPILE_ERROR],
            job_errors=[COMPILE_ERROR],
            expected_state=FAILED,
            expected_isolated=True,
        ),
        RecordTestCase(
            description="a query that compiles runs once, in no dataset",
            sql=QUERY,
            dry_errors=[],
            job_errors=[],
            expected_state=SUCCEEDED,
            expected_isolated=False,
        ),
        RecordTestCase(
            description="a query failing at run time runs once, in no dataset",
            sql=QUERY,
            dry_errors=[],
            job_errors=[COMPILE_ERROR],
            expected_state=FAILED,
            expected_isolated=False,
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_query_case_when_recorded_then_one_unbilled_uncached_job_runs(
    test_case: RecordTestCase,
) -> None:
    api: FakeBigQuery = FakeBigQuery(
        dry_errors=test_case.dry_errors, job_errors=test_case.job_errors, billed=0
    )
    row: Row = query_row(engine=engine_of(api), case=case_of(test_case.sql))
    defaults: list[str] = api.defaults()
    assert api.caps() == [("0", False)]
    assert [name.startswith(ISOLATED_PREFIX) for name in defaults] == [test_case.expected_isolated]
    assert set(api.created) == set(api.dropped) == set(defaults) - {""}
    assert row["state"] == test_case.expected_state
    assert row["job_id_sha256"] == api.ids_sha256()


@pytest.mark.parametrize(
    "test_case",
    [
        StopTestCase(
            description="a job that bills a byte stops the run",
            dry_errors=[],
            billed=1,
            expected_match="bytes billed",
        ),
        StopTestCase(
            description="a statement whose dry run failed but whose run succeeds stops the run",
            dry_errors=[COMPILE_ERROR],
            billed=0,
            expected_match="ran without error",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_job_breaking_the_recorder_s_rules_when_recorded_then_the_run_stops_after_one_run(
    test_case: StopTestCase,
) -> None:
    api: FakeBigQuery = FakeBigQuery(
        dry_errors=test_case.dry_errors, job_errors=[], billed=test_case.billed
    )
    with pytest.raises(StopRun, match=test_case.expected_match):
        query_row(engine=engine_of(api), case=case_of(SCRIPT))
    assert len(api.executed) == 1
    assert set(api.created) == set(api.dropped)
