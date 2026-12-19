"""Record the affected rows returned by a Snowflake MERGE."""

import pytest

from sqlbabel_record.recording.exceptions import RecorderError
from sqlbabel_record.recording.models import StatementResult
from tests.unit.recorder.src.sqlbabel_record.snowflake._test_types import MergeCountTestCase
from tests.unit.recorder.src.sqlbabel_record.snowflake.helpers import record_merge

_COLUMNS: tuple[str, ...] = ("number of rows updated", "number of rows inserted")
_SQL: str = "MERGE INTO archived USING orders ON archived.id = orders.id WHEN MATCHED THEN UPDATE SET units = orders.units WHEN NOT MATCHED THEN INSERT (id, units) VALUES (orders.id, orders.units)"


@pytest.mark.parametrize(
    "test_case",
    (
        MergeCountTestCase("sum both actions", _COLUMNS, (2, 3), 5, 5),
        MergeCountTestCase("zero affected", _COLUMNS, (0, 0), 0, 0),
    ),
    ids=lambda case: case.description,
)
def test_given_merge_when_recording_then_both_actions_are_counted(
    test_case: MergeCountTestCase,
) -> None:
    result: StatementResult = record_merge(test_case, _SQL)
    assert result.outcomes == (
        {"command": "MERGE INTO", "outcome": "done", "affected_rows": test_case.expected_count},
    )


@pytest.mark.parametrize(
    "test_case",
    (
        MergeCountTestCase("status alone", ("status",), (1,), 1, None, "MERGE row counts"),
        MergeCountTestCase("missing action", _COLUMNS[:1], (2,), 2, None, "MERGE row counts"),
        MergeCountTestCase("inconsistent total", _COLUMNS, (2, 3), 1, None, "MERGE row counts"),
    ),
    ids=lambda case: case.description,
)
def test_given_merge_when_recording_then_only_complete_counts_are_saved(
    test_case: MergeCountTestCase,
) -> None:
    with pytest.raises(RecorderError, match=test_case.expected_error):
        record_merge(test_case, _SQL)
