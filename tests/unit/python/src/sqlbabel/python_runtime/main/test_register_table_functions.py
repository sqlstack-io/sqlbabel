"""Partitioned Python calls from conversion to the DuckDB connection."""

from __future__ import annotations

from typing import Any

import duckdb
import pandas as pd
import pytest

import sqlbabel
from tests.unit.python.src.sqlbabel.python_runtime.main._test_types import (
    PartitionTestCase,
    QualifiedRefusalTestCase,
    TableErrorTestCase,
)

_NAME: str = "ANALYTICS.DEV.RUNNING_TOTAL"
_ARGS: list[list[str]] = [["group_id", "STRING"], ["seq", "INTEGER"], ["qty", "INTEGER"]]
_OPTIONS: sqlbabel.ConvertOptions = sqlbabel.ConvertOptions(
    no_config=True,
    python_runtime=True,
    schema={
        "functions": {
            _NAME: {
                "language": "python",
                "arguments": _ARGS,
                "returns": [*_ARGS[:2], ["total", "INTEGER"]],
            }
        }
    },
)
_LINES: str = """WITH lines AS (
    SELECT 'a' AS group_id, 2 AS seq, 3 AS qty
    UNION ALL SELECT 'b', 1, 7
    UNION ALL SELECT 'a', 1, 2
    UNION ALL SELECT NULL, 1, NULL
)"""
_CALL: str = """SELECT t.group_id, t.seq, t.total, l.group_id AS input_id, l.qty AS input_qty
FROM lines l CROSS JOIN TABLE(analytics.dev.running_total(l.group_id, l.seq, l.qty)
OVER (PARTITION BY l.group_id)) t"""


@pytest.mark.parametrize(
    "test_case",
    (
        PartitionTestCase(
            description="repeated CTEs", lines=_LINES, expected_keys=["a", "b", None]
        ),
        PartitionTestCase(
            description="NaN keys group together within each group id",
            lines=_LINES + ", keyed AS (SELECT *, 'NaN'::FLOAT AS k FROM lines)",
            call=_CALL.replace("FROM lines", "FROM keyed").replace(
                "PARTITION BY l.group_id", "PARTITION BY l.group_id, l.k"
            ),
            expected_keys=["a", "b", None],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_repeated_calls_when_registered_then_each_partition_runs_once(
    test_case: PartitionTestCase,
) -> None:
    seen: list[str | None] = []

    def totals(columns: dict[str, list[Any]]) -> pd.DataFrame:
        assert list(columns) == ["group_id", "seq", "qty"]
        seen.append(columns["group_id"][0])
        frame: pd.DataFrame = pd.DataFrame(columns).sort_values("seq")
        total: pd.Series = frame["qty"].astype("Int64").fillna(0).cumsum().astype("int64")
        return frame.assign(total=total)[["total", "group_id", "seq"]]

    call: str = test_case.call or _CALL
    result: sqlbabel.Conversion = sqlbabel.convert(
        sql=f"{test_case.lines}, x AS ({call}), y AS ({call}) SELECT * FROM x UNION ALL SELECT * FROM y",
        options=_OPTIONS,
    )
    assert result.converted, result.rendered
    functions: list[dict[str, Any]] = result.report["python_table_functions"]
    assert not result.report["python_functions"] and len(functions) == 1
    with duckdb.connect() as connection:
        sqlbabel.register_table_functions(
            connection=connection, functions=functions, handlers={_NAME: totals}
        )
        assert connection.sql(result.sql).order("1, 2").fetchall() == [
            *([("a", 1, 2, "a", None)] * 2),
            *([("a", 2, 5, "a", None)] * 2),
            *([("b", 1, 7, "b", None)] * 2),
            *([(None, 1, 0, None, None)] * 2),
        ]
    assert len(seen) == len(test_case.expected_keys) and set(seen) == set(test_case.expected_keys)


@pytest.mark.parametrize(
    "test_case",
    (
        QualifiedRefusalTestCase(
            description="no window",
            sql=_CALL.replace("OVER (PARTITION BY l.group_id)", ""),
            expected_refusal="SBL0010",
        ),
        QualifiedRefusalTestCase(
            description="outer column",
            sql=_CALL.replace("l.qty)", "outer_row.qty)"),
            expected_refusal="SBL0010",
        ),
        QualifiedRefusalTestCase(
            description="renamed outputs", sql=_CALL + "(a,b,c)", expected_refusal="SBL0010"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_unsupported_calls_when_converted_then_report_a_specific_diagnostic(
    test_case: QualifiedRefusalTestCase,
) -> None:
    result: sqlbabel.Conversion = sqlbabel.convert(
        sql=f"{_LINES} {test_case.sql}", options=_OPTIONS
    )
    assert not result.converted
    assert test_case.expected_refusal in [diagnostic.code for diagnostic in result.diagnostics]


@pytest.mark.parametrize(
    "test_case",
    (
        PartitionTestCase(
            description="empty input",
            lines="WITH lines AS (SELECT 'a' AS group_id, 2 AS seq, 3 AS qty WHERE FALSE)",
            expected_keys=[],
        ),
        PartitionTestCase(description="empty frame", lines=_LINES, expected_keys=["a", "b", None]),
    ),
    ids=lambda case: case.description,
)
def test_given_empty_partitions_when_registered_then_preserve_types(
    test_case: PartitionTestCase,
) -> None:
    seen: list[str | None] = []

    def empty(columns: dict[str, list[Any]]) -> pd.DataFrame:
        seen.append(columns["group_id"][0])
        return pd.DataFrame(columns=pd.Index(["group_id", "seq", "total"]))

    result: sqlbabel.Conversion = sqlbabel.convert(
        sql=f"{test_case.lines} {_CALL}", options=_OPTIONS
    )
    assert result.converted, result.rendered
    with duckdb.connect() as connection:
        sqlbabel.register_table_functions(
            connection=connection,
            functions=result.report["python_table_functions"],
            handlers={_NAME: empty},
        )
        relation: duckdb.DuckDBPyRelation = connection.sql(result.sql)
        assert relation.fetchall() == []
        assert [str(kind) for kind in relation.types[:3]] == [
            "VARCHAR",
            "DECIMAL(38,0)",
            "DECIMAL(38,0)",
        ]
    assert len(seen) == len(test_case.expected_keys)


@pytest.mark.parametrize(
    "test_case",
    (
        TableErrorTestCase(
            description="handler and frame errors",
            expected_cause=LookupError,
            expected_columns="missing .*total.*extra .*other.*repeated .*seq",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_invalid_handlers_when_registered_then_distinguish_frame_errors(
    test_case: TableErrorTestCase,
) -> None:
    result: sqlbabel.Conversion = sqlbabel.convert(sql=f"{_LINES} {_CALL}", options=_OPTIONS)
    functions: list[dict[str, Any]] = result.report["python_table_functions"]

    def failed(columns: dict[str, list[Any]]) -> None:
        raise LookupError("unknown line")

    with duckdb.connect() as connection:
        with pytest.raises(sqlbabel.TableHandlerError, match=_NAME) as caught:
            sqlbabel.register_table_functions(
                connection=connection, functions=functions, handlers={_NAME: failed}
            )
        assert isinstance(caught.value.__cause__, test_case.expected_cause)
        with pytest.raises(sqlbabel.TableColumnsError, match=test_case.expected_columns):
            sqlbabel.register_table_functions(
                connection=connection,
                functions=functions,
                handlers={
                    _NAME: lambda _: pd.DataFrame(
                        columns=pd.Index(["group_id", "seq", "seq", "other"])
                    )
                },
            )
        relation: str = functions[0]["relation"]
        connection.execute(f"CREATE TEMP TABLE {relation} AS SELECT 'keep' AS value")
        with pytest.raises(duckdb.CatalogException, match="already exists"):
            sqlbabel.register_table_functions(
                connection=connection,
                functions=functions,
                handlers={
                    _NAME: lambda _: pd.DataFrame(columns=pd.Index(["group_id", "seq", "total"]))
                },
            )
        assert connection.table(relation).fetchall() == [("keep",)]
