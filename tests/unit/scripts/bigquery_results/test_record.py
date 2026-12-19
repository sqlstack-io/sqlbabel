"""The BigQuery result recorder against a fake API: each statement runs once, billing nothing."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from scripts.bigquery_receipts._helpers.values import row_of
from scripts.bigquery_receipts.exceptions import StopRun
from scripts.bigquery_receipts.types import Row
from scripts.bigquery_results._helpers.journal import journaled, pending_cases
from scripts.bigquery_results._helpers.record import query_row
from scripts.bigquery_results.classes.scratch import Scratch
from scripts.bigquery_results.constants import FAILED, SCRATCH_DEFAULT, SUCCEEDED
from scripts.bigquery_results.exceptions import SkipCase
from tests.unit.scripts.bigquery_results._test_types import (
    JournalTestCase,
    RecordTestCase,
    ResumeTestCase,
    ScratchTestCase,
    SkipTestCase,
    StopTestCase,
)
from tests.unit.scripts.bigquery_results.helpers import (
    COMPILE_ERROR,
    FAILING,
    PROJECT,
    QUERY,
    SCRIPT,
    FakeBigQuery,
    answered_line,
    case_of,
    engine_of,
    pending_queries,
)

OTHER_ERROR: Row = {"reason": "invalidQuery", "message": "Division by zero: 1 / 0"}
LEAKING_ERROR: Row = {
    "reason": "invalidQuery",
    "message": (
        f"Job sqlbabel_{'1' * 32} after sqlquack_{'0' * 32} of recorder@{PROJECT}.iam.gserviceaccount.com"
        " failed on job_category_id"
    ),
}


@pytest.mark.parametrize(
    "test_case",
    [
        RecordTestCase(
            description="a statement failing to compile runs once where its dry run ran",
            sql=FAILING,
            dry_errors=[COMPILE_ERROR],
            job_errors=[COMPILE_ERROR],
            expected_state=FAILED,
            expected_message=str(COMPILE_ERROR["message"]),
        ),
        RecordTestCase(
            description="a query that compiles runs once, in no dataset",
            sql=QUERY,
            dry_errors=[],
            job_errors=[],
            expected_state=SUCCEEDED,
            expected_message="",
        ),
        RecordTestCase(
            description="a query failing at run time runs once, its job ID and email masked",
            sql=QUERY,
            dry_errors=[],
            job_errors=[LEAKING_ERROR],
            expected_state=FAILED,
            expected_message="Job <job> after <job> of <email> failed on job_category_id",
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
    assert api.caps() == [("0", False)]
    assert str(row_of(api.executed[0]["jobReference"])["jobId"]).startswith("sqlbabel_")
    assert api.defaults() == [""]
    assert api.created == api.dropped == []
    assert row["state"] == test_case.expected_state
    assert row_of(row.get("error")).get("message", "") == test_case.expected_message
    assert row["job_id_sha256"] == api.ids_sha256()


@pytest.mark.parametrize(
    "test_case",
    [
        SkipTestCase(
            description="a script failing on its second statement runs nothing",
            sql=SCRIPT,
            expected_match="would run its first statements",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_script_whose_dry_run_failed_when_recorded_then_nothing_runs(
    test_case: SkipTestCase,
) -> None:
    api: FakeBigQuery = FakeBigQuery(
        dry_errors=[COMPILE_ERROR], job_errors=[COMPILE_ERROR], billed=0
    )
    with pytest.raises(SkipCase, match=test_case.expected_match):
        query_row(engine=engine_of(api), case=case_of(test_case.sql))
    assert api.executed == []


@pytest.mark.parametrize(
    "test_case",
    [
        StopTestCase(
            description="a job that bills a byte stops the run",
            sql=QUERY,
            dry_errors=[],
            job_errors=[],
            billed=1,
            cached=False,
            results_status=200,
            expected_match="bytes billed",
        ),
        StopTestCase(
            description="a statement whose dry run failed but whose run succeeds stops the run",
            sql=FAILING,
            dry_errors=[COMPILE_ERROR],
            job_errors=[],
            billed=0,
            cached=False,
            results_status=200,
            expected_match="ran without error",
        ),
        StopTestCase(
            description="a statement failing otherwise than its dry run stops the run",
            sql=FAILING,
            dry_errors=[COMPILE_ERROR],
            job_errors=[OTHER_ERROR],
            billed=0,
            cached=False,
            results_status=200,
            expected_match="otherwise than its dry run",
        ),
        StopTestCase(
            description="a failed statement's run that bills a byte stops the run",
            sql=FAILING,
            dry_errors=[COMPILE_ERROR],
            job_errors=[COMPILE_ERROR],
            billed=1,
            cached=False,
            results_status=200,
            expected_match="bytes billed",
        ),
        StopTestCase(
            description="a job answered from the query cache stops the run",
            sql=QUERY,
            dry_errors=[],
            job_errors=[],
            billed=0,
            cached=True,
            results_status=200,
            expected_match="query cache",
        ),
        StopTestCase(
            description="rows that do not read stop the run",
            sql=QUERY,
            dry_errors=[],
            job_errors=[],
            billed=0,
            cached=False,
            results_status=404,
            expected_match="did not read",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_job_breaking_the_recorder_s_rules_when_recorded_then_the_run_stops_after_one_run(
    test_case: StopTestCase,
) -> None:
    api: FakeBigQuery = FakeBigQuery(
        dry_errors=test_case.dry_errors,
        job_errors=test_case.job_errors,
        billed=test_case.billed,
        cached=test_case.cached,
        results_status=test_case.results_status,
    )
    with pytest.raises(StopRun, match=test_case.expected_match):
        query_row(engine=engine_of(api), case=case_of(test_case.sql))
    assert len(api.executed) == 1


@pytest.mark.parametrize(
    "test_case",
    [
        ScratchTestCase(
            description="a schema that will not drop leaves the others dropped",
            schemas=["s1", "s2"],
            failing_drops=("s1",),
            expected_dropped=["s2", SCRATCH_DEFAULT],
            expected_match="left behind: s1",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_scratch_dataset_that_will_not_drop_when_the_case_ends_then_the_rest_drop(
    test_case: ScratchTestCase,
) -> None:
    api: FakeBigQuery = FakeBigQuery(
        dry_errors=[], job_errors=[], billed=0, failing_drops=test_case.failing_drops
    )
    with (
        pytest.raises(StopRun, match=test_case.expected_match),
        Scratch(engine=engine_of(api), schemas=test_case.schemas),
    ):
        pass
    assert api.created == [SCRATCH_DEFAULT]
    assert api.dropped == test_case.expected_dropped


@pytest.mark.parametrize(
    "test_case",
    [
        JournalTestCase(
            description="a journal cut off mid-line stops the run",
            text='{"key": "case-1"}\n{"key": "ca',
            expected_match="partial line",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_journal_ending_in_a_partial_line_when_resumed_then_the_run_stops(
    test_case: JournalTestCase, tmp_path: Path
) -> None:
    journal: Path = tmp_path / "journal.jsonl"
    journal.write_text(test_case.text)
    with pytest.raises(StopRun, match=test_case.expected_match):
        journaled(journal)


@pytest.mark.parametrize(
    "test_case",
    [
        ResumeTestCase(
            description="only answers the importer records, to the same SQL, are skipped",
            journal=[
                answered_line("done", QUERY, {"state": SUCCEEDED}),
                answered_line("failed", FAILING, {"state": FAILED, "error": COMPILE_ERROR}),
                answered_line("quota", QUERY, {"state": FAILED, "error": {"reason": "quota"}}),
                answered_line("edited", QUERY, {"state": SUCCEEDED}),
            ],
            expected_pending=["quota", "edited"],
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_journal_when_resumed_then_only_recorded_answers_are_skipped(
    test_case: ResumeTestCase, tmp_path: Path
) -> None:
    pending: Path = pending_queries(
        tmp_path / "pending",
        {"done": QUERY, "failed": FAILING, "quota": QUERY, "edited": FAILING},
    )
    journal: Path = tmp_path / "journal.jsonl"
    journal.write_text("".join(f"{json.dumps(row)}\n" for row in test_case.journal))
    cases: list[Row] = pending_cases(pending=pending, effects=False, done=journaled(journal))
    assert [case["case_reference"] for case in cases] == test_case.expected_pending
