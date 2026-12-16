"""Recording pending cases against a fake warehouse session."""

from __future__ import annotations

from pathlib import Path

import pytest

from sqlbabel_record.recording.exceptions import RecorderError
from tests.unit.recorder.src.sqlbabel_record.recording._test_types import (
    BrokenCaseTestCase,
    EffectTestCase,
    ParametersTestCase,
    PrecheckTestCase,
    RecordedFile,
    RecordTestCase,
    SetupTestCase,
)
from tests.unit.recorder.src.sqlbabel_record.recording.helpers import (
    SETUP_QUERY,
    broken_case_message,
    precheck,
    record,
    record_effect,
    record_setup,
    recorded_parameters,
)

_UTC: tuple[tuple[str, bool | int | str], ...] = (("TIMEZONE", "UTC"),)
_WEEKS: tuple[tuple[str, bool | int | str], ...] = (("TIMEZONE", "UTC"), ("WEEK_START", 1))
_ROWS: RecordedFile = ("rows", True, True, True, "2")
_ERROR: RecordedFile = ("error", True, True, True, "null")
_EXISTING: RecordedFile = ("preexisting", False, True, True, "null")
_TYPES: RecordedFile = ("types", True, True, True, "2")
_ALIAS: str = "SELECT 1 AS order"
_TABLE: tuple[str, ...] = ("CREATE TABLE t (c NUMBER(10,0))", "INSERT INTO t VALUES (10), (NULL)")


@pytest.mark.parametrize(
    "test_case",
    (
        RecordTestCase(
            description="rows are stored as the connector's Arrow table in one batch, unconverted",
            statements=("SELECT 1", "SELECT 22"),
            failing=frozenset(),
            batch_fails=False,
            parameters=(_UTC,),
            preexisting=(),
            without_values=frozenset(),
            expected_recorded=2,
            expected_failures=0,
            expected_log=("open", "batch", "close"),
            expected_files=(_ROWS, _ROWS),
        ),
        RecordTestCase(
            description="a batch with a SQL error is rerun case by case and the error recorded",
            statements=("SELECT 1", "SELECT 1 / 0"),
            failing=frozenset({"SELECT 1 / 0"}),
            batch_fails=True,
            parameters=(_UTC,),
            preexisting=(),
            without_values=frozenset(),
            expected_recorded=2,
            expected_failures=1,
            expected_log=("open", "batch", "one", "one", "close"),
            expected_files=(_ROWS, _ERROR),
        ),
        RecordTestCase(
            description="a case creating functions runs alone, then drops its functions",
            statements=("SELECT 1", "SELECT order_total(2)", "SELECT 22"),
            failing=frozenset(),
            batch_fails=False,
            parameters=(_UTC,),
            preexisting=(),
            without_values=frozenset(),
            with_functions=frozenset({"SELECT order_total(2)"}),
            expected_recorded=3,
            expected_failures=0,
            expected_log=(
                "open",
                "batch",
                "create function",
                "one",
                "drop function",
                "close",
            ),
            expected_files=(_ROWS, _ROWS, _ROWS),
        ),
        RecordTestCase(
            description="an existing result is never re-recorded",
            statements=("SELECT 1", "SELECT 22"),
            failing=frozenset(),
            batch_fails=False,
            parameters=(_UTC,),
            preexisting=("SELECT 1",),
            without_values=frozenset(),
            expected_recorded=1,
            expected_failures=0,
            expected_log=("open", "one", "close"),
            expected_files=(_EXISTING, _ROWS),
        ),
        RecordTestCase(
            description="each set of session parameters gets its own session",
            statements=("SELECT 1", "SELECT 22"),
            failing=frozenset(),
            batch_fails=False,
            parameters=(_UTC, _WEEKS),
            preexisting=(),
            without_values=frozenset(),
            expected_recorded=2,
            expected_failures=0,
            expected_log=("open", "open", "one", "close", "one", "close"),
            expected_files=(_ROWS, _ROWS),
        ),
        RecordTestCase(
            description="a typing case without values stores its types and row count, no Arrow",
            statements=("SELECT 1", "SELECT 22"),
            failing=frozenset(),
            batch_fails=False,
            parameters=(_UTC,),
            preexisting=(),
            without_values=frozenset({"SELECT 22"}),
            expected_recorded=2,
            expected_failures=0,
            expected_log=("open", "batch", "close"),
            expected_files=(_ROWS, _TYPES),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_pending_cases_when_recording_then_results_are_stored_once_and_unconverted(
    test_case: RecordTestCase, tmp_path: Path
) -> None:
    recorded, failures, log, files = record(
        directory=tmp_path,
        statements=test_case.statements,
        failing=test_case.failing,
        batch_fails=test_case.batch_fails,
        parameters=test_case.parameters,
        preexisting=test_case.preexisting,
        without_values=test_case.without_values,
        with_functions=test_case.with_functions,
    )

    assert recorded == test_case.expected_recorded
    assert failures == test_case.expected_failures
    assert tuple(log) == test_case.expected_log
    assert tuple(files) == test_case.expected_files


@pytest.mark.parametrize(
    "test_case",
    (
        BrokenCaseTestCase(
            description="a statement that does not compile stops the run and names its case",
            statements=("SELECT 1", "SELECT NO_SUCH_FUNCTION(1)", "SELECT 22"),
            broken="SELECT NO_SUCH_FUNCTION(1)",
            expected_mention="case fake.toml#26 (pending file",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_case_that_does_not_compile_when_recording_then_the_error_names_the_case(
    test_case: BrokenCaseTestCase, tmp_path: Path
) -> None:
    message: str = broken_case_message(
        directory=tmp_path, statements=test_case.statements, broken=test_case.broken
    )

    assert test_case.expected_mention in message


@pytest.mark.parametrize(
    "test_case",
    (
        PrecheckTestCase(
            description="a case that does not compile stops the run before any case runs, "
            "listing it",
            statements=("SELECT 1", _ALIAS, "SELECT 22"),
            uncompilable=frozenset({_ALIAS}),
            declared=frozenset(),
            with_functions=frozenset(),
            expected_message="1 cases do not compile on Snowflake, so none was run: "
            "fake.toml#17 (pending file",
            expected_log=("open", "close"),
            expected_files_written=0,
        ),
        PrecheckTestCase(
            description="a case declaring compile_error is recorded with its refusal",
            statements=("SELECT 1", _ALIAS),
            uncompilable=frozenset({_ALIAS}),
            declared=frozenset({_ALIAS}),
            with_functions=frozenset(),
            expected_message="",
            expected_log=("open", "batch", "close"),
            expected_files_written=2,
        ),
        PrecheckTestCase(
            description="a case creating functions is not compiled before its functions exist",
            statements=("SELECT 1", "SELECT order_total(2)"),
            uncompilable=frozenset({"SELECT order_total(2)"}),
            declared=frozenset(),
            with_functions=frozenset({"SELECT order_total(2)"}),
            expected_message="",
            expected_log=("open", "one", "create function", "one", "drop function", "close"),
            expected_files_written=2,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_cases_that_do_not_compile_when_recording_then_nothing_runs_unless_declared(
    test_case: PrecheckTestCase, tmp_path: Path
) -> None:
    message, log, files_written = precheck(
        directory=tmp_path,
        statements=test_case.statements,
        uncompilable=test_case.uncompilable,
        declared=test_case.declared,
        with_functions=test_case.with_functions,
    )

    assert test_case.expected_message in message
    assert bool(message) == bool(test_case.expected_message)
    assert tuple(log) == test_case.expected_log
    assert files_written == test_case.expected_files_written


@pytest.mark.parametrize(
    "test_case",
    (
        ParametersTestCase(
            description="case and pinned parameters are stored with their reported values",
            parameters=(("TIMEZONE", "UTC"), ("WEEK_START", 0)),
            expected_effective={
                "DATE_OUTPUT_FORMAT": "YYYY-MM-DD",
                "TIMEZONE": "UTC",
                "WEEK_START": "0",
            },
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_pinned_parameters_when_recording_then_effective_values_are_stored(
    test_case: ParametersTestCase, tmp_path: Path
) -> None:
    assert recorded_parameters(directory=tmp_path, parameters=test_case.parameters) == (
        test_case.expected_effective,
        True,
    )


@pytest.mark.parametrize(
    "test_case",
    (
        SetupTestCase(
            description="a setup case runs its statements, then its query, alone in a fresh "
            "session after the other cases, compiled only once its setup ran",
            setup=_TABLE,
            failing_setup=frozenset(),
            uncompilable=frozenset(),
            expected_refusals=(),
            expected_log=(
                "open",
                "one",
                "close",
                "open",
                "create table",
                "insert into",
                "one",
                "close",
            ),
            expected_setup_recorded=True,
        ),
        SetupTestCase(
            description="a failing setup statement refuses the case before its query, records "
            "nothing for it and still closes its session",
            setup=_TABLE,
            failing_setup=frozenset({_TABLE[1]}),
            uncompilable=frozenset(),
            expected_refusals=(
                "setup statement 2 failed, so its query was not run: setup "
                "statement failed: 002003",
            ),
            expected_log=("open", "one", "close", "open", "create table", "insert into", "close"),
            expected_setup_recorded=False,
        ),
        SetupTestCase(
            description="a query that does not compile after its setup is refused, not recorded "
            "as its error",
            setup=_TABLE,
            failing_setup=frozenset(),
            uncompilable=frozenset({SETUP_QUERY}),
            expected_refusals=("does not compile on Snowflake after its setup",),
            expected_log=("open", "one", "close", "open", "create table", "insert into", "close"),
            expected_setup_recorded=False,
        ),
        SetupTestCase(
            description="an unsubstituted run placeholder refuses the case before any setup runs",
            setup=("CREATE TABLE {{run_schema}}.t (c NUMBER)",),
            failing_setup=frozenset(),
            uncompilable=frozenset(),
            expected_refusals=("names a run placeholder that was never substituted",),
            expected_log=("open", "one", "close", "open", "close"),
            expected_setup_recorded=False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_case_with_setup_when_recording_then_setup_runs_first_and_fails_closed(
    test_case: SetupTestCase, tmp_path: Path
) -> None:
    log, refusals, plain_recorded, setup_recorded = record_setup(
        directory=tmp_path,
        setup=test_case.setup,
        failing_setup=test_case.failing_setup,
        uncompilable=test_case.uncompilable,
    )

    assert tuple(log) == test_case.expected_log
    assert len(refusals) == len(test_case.expected_refusals)
    assert all(
        expected in reason
        for expected, reason in zip(test_case.expected_refusals, refusals, strict=True)
    )
    assert plain_recorded
    assert setup_recorded == test_case.expected_setup_recorded


@pytest.mark.parametrize(
    "test_case",
    (
        EffectTestCase(
            description="both readings and their hashes",
            stale=False,
            failed=False,
            expected_log=[
                "create table",
                "SELECT * FROM orders ORDER BY 1",
                "insert into",
                "SELECT * FROM orders ORDER BY 1",
                "close",
                "True",
                "True",
                "effect",
                "done",
            ],
            expected_counts=[0, 1],
        ),
        EffectTestCase(
            description="stale setup",
            stale=True,
            failed=False,
            expected_log=["stale effect"],
            expected_counts=[],
        ),
        EffectTestCase(
            description="failed second reading",
            stale=False,
            failed=True,
            expected_log=["effect probe"],
            expected_counts=[],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_effect_when_recording_then_only_complete_readings_are_stored(
    tmp_path: Path, test_case: EffectTestCase
) -> None:
    try:
        log, counts = record_effect(tmp_path, stale=test_case.stale, failed=test_case.failed)
    except RecorderError as error:
        assert test_case.expected_log[0] in str(error)
        assert not list((tmp_path / "results").glob("*"))
        return
    assert log == test_case.expected_log
    assert counts == test_case.expected_counts
