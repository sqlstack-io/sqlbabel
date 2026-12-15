"""Snowflake values and guarded reads after projection through composed relations."""

from __future__ import annotations

from decimal import Decimal
from pathlib import Path
from typing import Any

import duckdb
import pytest

from tests.unit.python.src.sqlbabel.api.main._test_types import (
    ChainGuardTestCase,
    ChainReasonTestCase,
    ChainRowsTestCase,
)
from tests.unit.python.src.sqlbabel.api.main.helpers import command_report, typed


@pytest.mark.parametrize(
    "test_case",
    (
        ChainRowsTestCase(
            description="sibling nulls",
            sql=r"""WITH docs AS (
 SELECT OBJECT_CONSTRUCT_KEEP_NULL('amount',column1::FLOAT,'seq',column2::INT)::VARIANT AS obj
 FROM VALUES (1.5,2),(2.5,NULL)
)
SELECT obj:amount::FLOAT AS amount, obj:seq IS NULL AS absent, IS_NULL_VALUE(obj:seq) AS json_null
FROM docs ORDER BY amount;""",
            expected_rows=[(1.5, False, False), (2.5, False, True)],
        ),
        ChainRowsTestCase(
            description="computed position",
            sql=r"""WITH a AS (
 SELECT ARRAY_AGG(column1::FLOAT) WITHIN GROUP (ORDER BY column2) AS xs,
 MAX(column2) AS n FROM VALUES (1.5,1),(2.5,2),(3.5,3)
)
SELECT IFF(n < 2,NULL,xs[n-2]::FLOAT) AS v, xs[n]::FLOAT AS past_end FROM a;""",
            expected_rows=[(2.5, None)],
        ),
        ChainRowsTestCase(
            description="computed key",
            sql=r"""WITH d AS (
 SELECT OBJECT_AGG(column1::VARCHAR,column2::FLOAT::VARIANT) AS vals
 FROM VALUES ('2',1.5),('3',2.5)
), p AS (
 SELECT OBJECT_INSERT(PARSE_JSON('{}'),'vals',vals,TRUE) AS doc FROM d
)
SELECT k.column1 AS idx, GET(p.doc:vals,k.column1::VARCHAR)::FLOAT AS v
FROM p CROSS JOIN (VALUES (2),(4)) k ORDER BY idx;""",
            expected_rows=[(Decimal(2), 1.5), (Decimal(4), None)],
        ),
        ChainRowsTestCase(
            description="two expansions",
            sql=r"""WITH docs AS (
 SELECT OBJECT_CONSTRUCT('groups',ARRAY_CONSTRUCT(OBJECT_CONSTRUCT_KEEP_NULL(
 'total',1.5::FLOAT,'items',ARRAY_CONSTRUCT(OBJECT_CONSTRUCT('id',7))))) AS doc
)
SELECT g.value:total IS NULL AS missing_total, i.value:id::INT AS id
FROM docs, LATERAL FLATTEN(INPUT=>doc:groups) g, LATERAL FLATTEN(INPUT=>g.value:items) i;""",
            expected_rows=[(False, Decimal(7))],
        ),
        ChainRowsTestCase(
            description="lookup pattern",
            sql=r"""WITH patterns AS (
 SELECT column1 AS family, column2 AS pat FROM VALUES ('a','^([0-9]{4})$'),('b','^X([0-9]{4})$')
), items AS (
 SELECT column1 AS code FROM VALUES ('a:1234'),('b:X1234'),('a:bad')
)
SELECT code, REGEXP_SUBSTR(SPLIT_PART(code,':',2),pat,1,1,'e',1) AS part
FROM items JOIN patterns ON SPLIT_PART(code,':',1)=family ORDER BY code;""",
            expected_rows=[("a:1234", "1234"), ("a:bad", None), ("b:X1234", "1234")],
        ),
        ChainRowsTestCase(
            description="array replacement",
            sql=r"""WITH d AS (
 SELECT 'line/12,/34' AS txt, ARRAY_CONSTRUCT('x','y') AS parts
)
SELECT REGEXP_REPLACE(txt,'/[0-9]+(,/[0-9]+)*','/' || ARRAY_TO_STRING(parts,',/')) AS v FROM d;""",
            expected_rows=[("line/x,/y",)],
        ),
        ChainRowsTestCase(
            description="whole span",
            sql=r"""WITH d AS (SELECT 'A (x) B (y)' AS txt)
SELECT CASE TRIM(REGEXP_REPLACE(txt,'\\(.*?\\)','')) WHEN 'A' THEN 1 ELSE 0 END AS v FROM d;""",
            expected_rows=[(Decimal(1),)],
        ),
        ChainRowsTestCase(
            description="projected casts",
            sql=r"""WITH a AS (
 SELECT column1::NUMBER AS qty,column2::FLOAT AS factor FROM VALUES(7,1.5),(NULL,NULL)
), b AS (
 SELECT qty::VARCHAR(16777216) AS q, factor::VARCHAR(16777216) AS f FROM a
), c AS (SELECT q,f FROM b)
SELECT COUNT(*) AS violations FROM c
WHERE SYSTEM$TYPEOF(q) NOT LIKE 'VARCHAR%' OR SYSTEM$TYPEOF(f) NOT LIKE 'VARCHAR%';""",
            expected_rows=[(Decimal(0),)],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_query_chain_when_converted_then_it_preserves_the_rows(
    test_case: ChainRowsTestCase, tmp_path: Path
) -> None:
    report: dict[str, Any] = command_report(test_case.sql, ("--no-config",), tmp_path)
    assert report["converted"], report["refusals"]
    with duckdb.connect() as connection:
        connection.execute("SET TimeZone='UTC'; SET disabled_optimizers='statistics_propagation'")
        for macro in report["macros"]:
            connection.execute(macro)
        assert typed(connection.execute(report["sql"]).fetchall()) == typed(test_case.expected_rows)


@pytest.mark.parametrize(
    "test_case",
    (
        ChainReasonTestCase(
            description="ranking a document",
            sql=r"""WITH d AS (
 SELECT OBJECT_CONSTRUCT_KEEP_NULL('x',column1::FLOAT) AS doc, column2 AS seq
 FROM VALUES (1.5,1),(2.5,2)
 QUALIFY ROW_NUMBER() OVER (ORDER BY seq DESC)=1
)
SELECT TO_JSON(FIRST_VALUE(doc) IGNORE NULLS OVER (ORDER BY seq)) AS v FROM d;""",
            expected_construct="node:column",
            expected_code="SBL0003",
            expected_reason="a VARIANT built from a FLOAT, which this construct reads only as JSON, where the FLOAT's type is lost",
        ),
        ChainReasonTestCase(
            description="conditional array update",
            sql=r"""WITH a AS (
 SELECT ARRAY_AGG(OBJECT_CONSTRUCT_KEEP_NULL('x',column1::FLOAT,'id',column2))
 WITHIN GROUP (ORDER BY column2) AS xs FROM VALUES (1.5,1),(2.5,2)
)
SELECT TO_JSON(IFF(TRUE,ARRAY_CONSTRUCT(OBJECT_INSERT(xs[0]::OBJECT,'id',3,TRUE),xs[1]),xs)) AS v FROM a;""",
            expected_construct="fn:ARRAY_CONSTRUCT",
            expected_code="SBL0003",
            expected_reason="a VARIANT built from a FLOAT, which this construct reads only as JSON, where the FLOAT's type is lost",
        ),
        ChainReasonTestCase(
            description="winning date",
            sql=r"""WITH d AS (
 SELECT column1 AS id, OBJECT_CONSTRUCT_KEEP_NULL('day',column2::DATE) AS doc
 FROM VALUES (1,'2025-01-01'),(2,'2025-01-02')
)
SELECT TYPEOF(MAX_BY(doc,id):day) AS winner_type, TO_JSON(ARRAY_AGG(doc) WITHIN GROUP (ORDER BY id)) AS arr FROM d;""",
            expected_construct="fn:MAX_BY",
            expected_code="SBL0003",
            expected_reason="a VARIANT compared by its text where a VARIANT may hold a DATE or timestamp, which Snowflake keeps typed and DuckDB writes as text",
        ),
        ChainReasonTestCase(
            description="empty array comparison",
            sql=r"""WITH d AS (
 SELECT ARRAY_CONSTRUCT_COMPACT(column1,column2) AS xs FROM VALUES ('x',NULL),(NULL,NULL)
)
SELECT TO_JSON(NULLIF(xs,ARRAY_CONSTRUCT())) AS v FROM d ORDER BY v NULLS LAST;""",
            expected_construct="fn:NULLIF",
            expected_code="SBL0003",
            expected_reason="comparing VARIANT with VARIANT needs an implicit conversion",
        ),
        ChainReasonTestCase(
            description="union widths",
            sql=r"""WITH a AS (
 SELECT 'one'::VARCHAR(12) AS label, 1.25::FLOAT AS amount
 UNION ALL SELECT 42::VARCHAR AS label, 2.5::FLOAT AS amount
), b AS (
 SELECT label, label::VARCHAR(16777216) AS explicit_label, amount FROM a
)
SELECT label,SYSTEM$TYPEOF(label) AS t1,SYSTEM$TYPEOF(explicit_label) AS t2,
 SYSTEM$TYPEOF(amount) AS t3 FROM b ORDER BY amount;""",
            expected_construct="fn:SYSTEM$TYPEOF",
            expected_code="SBL0003",
            expected_reason="SYSTEM$TYPEOF of VARCHAR, whose length or kind is not tracked",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_query_chain_when_converted_then_it_preserves_the_reason(
    test_case: ChainReasonTestCase, tmp_path: Path
) -> None:
    report: dict[str, Any] = command_report(test_case.sql, ("--no-config",), tmp_path)
    assert not report["converted"]
    (item,) = report["refusals"]
    assert item["construct"] == test_case.expected_construct
    assert item["code"] == test_case.expected_code
    assert item["reason"] == test_case.expected_reason


@pytest.mark.parametrize(
    "test_case",
    (
        ChainGuardTestCase(
            description="malformed text",
            sql=r"""WITH docs AS (
 SELECT column1 AS id, TRY_PARSE_JSON(column2) AS doc
 FROM VALUES (1,'bad-token'),(2,'broken'),(3,'{"id":7}')
)
SELECT id,doc:id::INT AS v FROM docs WHERE doc:id IS NOT NULL;""",
            expected_guard="json_fidelity#[0-9a-f]+: text DuckDB does not read as JSON, which Snowflake may read",
        ),
        ChainGuardTestCase(
            description="undefined element",
            sql=r"""WITH d AS (
 SELECT ARRAY_CONSTRUCT(1,NULL,PARSE_JSON('null'),4) AS xs
)
SELECT f.index AS pos, TYPEOF(f.value) AS kind FROM d,
LATERAL FLATTEN(INPUT=>d.xs) f ORDER BY pos;""",
            expected_guard="json_fidelity#[0-9a-f]+: an array element Snowflake keeps as undefined",
        ),
        ChainGuardTestCase(
            description="fractional timestamp",
            sql=r"""WITH d AS (
 SELECT OBJECT_CONSTRUCT('t','2025-01-02 01:02:03.123456'::TIMESTAMP_NTZ,'label','x')::VARIANT AS v
)
SELECT v:label::VARCHAR AS label, TO_JSON(v:t) AS rendered FROM d;""",
            expected_guard="variant_typed_values#[0-9a-f]+: a value whose VARIANT text Snowflake writes with fewer digits or another offset",
        ),
        ChainGuardTestCase(
            description="array of dates",
            sql=r"""WITH d AS (
 SELECT column1 AS id, OBJECT_CONSTRUCT_KEEP_NULL('day',column2::DATE) AS doc
 FROM VALUES (1,'2025-01-01'),(2,'2025-01-02')
), g AS (
 SELECT ARRAY_AGG(doc) WITHIN GROUP (ORDER BY id) AS history FROM d
)
SELECT TYPEOF(history[0]:day) AS day_type,TO_JSON(history) AS arr FROM g;""",
            expected_guard="variant_typed_values#[0-9a-f]+: TYPEOF of a string that may be a typed value in Snowflake",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_query_chain_when_converted_then_it_preserves_the_guard(
    test_case: ChainGuardTestCase, tmp_path: Path
) -> None:
    report: dict[str, Any] = command_report(test_case.sql, ("--no-config",), tmp_path)
    assert report["converted"], report["refusals"]
    with duckdb.connect() as connection:
        connection.execute("SET TimeZone='UTC'; SET disabled_optimizers='statistics_propagation'")
        for macro in report["macros"]:
            connection.execute(macro)
        with pytest.raises(duckdb.ConversionException, match=test_case.expected_guard):
            connection.execute(report["sql"]).fetchall()
