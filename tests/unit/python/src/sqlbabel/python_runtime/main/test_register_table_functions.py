"""Partitioned Python calls from conversion to the DuckDB connection."""

from __future__ import annotations

from typing import Any

import duckdb
import pandas as pd
import pytest

import sqlbabel

_NAME = "ANALYTICS.DEV.RUNNING_TOTAL"
_ARGS = [["group_id", "STRING"], ["seq", "INTEGER"], ["qty", "INTEGER"]]
_OPTIONS = sqlbabel.ConvertOptions(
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
_LINES = """WITH lines AS (
    SELECT 'a' AS group_id, 2 AS seq, 3 AS qty
    UNION ALL SELECT 'b', 1, 7
    UNION ALL SELECT 'a', 1, 2
    UNION ALL SELECT NULL, 1, NULL
)"""
_CALL = """SELECT t.group_id, t.seq, t.total, l.group_id AS input_id, l.qty AS input_qty
FROM lines l CROSS JOIN TABLE(analytics.dev.running_total(l.group_id, l.seq, l.qty)
OVER (PARTITION BY l.group_id)) t"""


def test_repeated_call_runs_once_per_partition() -> None:
    seen: list[str | None] = []

    def totals(columns: dict[str, list[Any]]) -> pd.DataFrame:
        assert list(columns) == ["group_id", "seq", "qty"]
        seen.append(columns["group_id"][0])
        frame = pd.DataFrame(columns).sort_values("seq")
        total = frame["qty"].astype("Int64").fillna(0).cumsum().astype("int64")
        return frame.assign(total=total)[["total", "group_id", "seq"]]

    result = sqlbabel.convert(
        sql=f"{_LINES}, x AS ({_CALL}), y AS ({_CALL}) SELECT * FROM x UNION ALL SELECT * FROM y",
        options=_OPTIONS,
    )
    assert result.converted, result.rendered
    functions = result.report["python_table_functions"]
    assert not result.report["python_functions"] and len(functions) == 1
    with duckdb.connect() as connection:
        sqlbabel.register_table_functions(
            connection=connection, functions=functions, handlers={_NAME: totals}
        )
        assert connection.sql(result.sql).order("1, 2").fetchall() == [
            row
            for row in [
                ("a", 1, 2, "a", None),
                ("a", 2, 5, "a", None),
                ("b", 1, 7, "b", None),
                (None, 1, 0, None, None),
            ]
            for _ in range(2)
        ]
    assert len(seen) == 3 and set(seen) == {"a", "b", None}


@pytest.mark.parametrize(
    "call",
    [
        _CALL.replace("OVER (PARTITION BY l.group_id)", ""),
        _CALL.replace("l.qty)", "outer_row.qty)"),
    ],
)
def test_unsupported_table_calls_have_a_specific_diagnostic(call: str) -> None:
    result = sqlbabel.convert(sql=f"{_LINES} {call}", options=_OPTIONS)
    assert not result.converted
    assert "SBL0010" in [diagnostic.code for diagnostic in result.diagnostics]


@pytest.mark.parametrize("empty_input", [True, False])
def test_empty_frames_and_empty_input_preserve_types(empty_input: bool) -> None:
    seen: list[str | None] = []

    def empty(columns: dict[str, list[Any]]) -> pd.DataFrame:
        seen.append(columns["group_id"][0])
        return pd.DataFrame(columns=pd.Index(["group_id", "seq", "total"]))

    lines = (
        "WITH lines AS (SELECT 'a' AS group_id, 2 AS seq, 3 AS qty WHERE FALSE)"
        if empty_input
        else _LINES
    )
    result = sqlbabel.convert(sql=f"{lines} {_CALL}", options=_OPTIONS)
    assert result.converted, result.rendered
    with duckdb.connect() as connection:
        sqlbabel.register_table_functions(
            connection=connection,
            functions=result.report["python_table_functions"],
            handlers={_NAME: empty},
        )
        relation = connection.sql(result.sql)
        assert relation.fetchall() == []
        assert [str(kind) for kind in relation.types[:3]] == [
            "VARCHAR",
            "DECIMAL(38,0)",
            "DECIMAL(38,0)",
        ]
    assert len(seen) == (0 if empty_input else 3)


def test_handler_and_frame_errors_are_distinct() -> None:
    result = sqlbabel.convert(sql=f"{_LINES} {_CALL}", options=_OPTIONS)
    functions = result.report["python_table_functions"]

    def failed(columns: dict[str, list[Any]]) -> None:
        raise LookupError("unknown line")

    with duckdb.connect() as connection:
        with pytest.raises(sqlbabel.TableHandlerError, match=_NAME) as caught:
            sqlbabel.register_table_functions(
                connection=connection, functions=functions, handlers={_NAME: failed}
            )
        assert isinstance(caught.value.__cause__, LookupError)
        with pytest.raises(
            sqlbabel.TableColumnsError, match="missing .*total.*extra .*other.*repeated .*seq"
        ):
            sqlbabel.register_table_functions(
                connection=connection,
                functions=functions,
                handlers={
                    _NAME: lambda _: pd.DataFrame(
                        columns=pd.Index(["group_id", "seq", "seq", "other"])
                    )
                },
            )
