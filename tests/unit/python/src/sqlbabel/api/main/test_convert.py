"""`sqlbabel.convert` reports what `sqlbabel convert --json` reports."""

from __future__ import annotations

from dataclasses import replace
from decimal import Decimal
from pathlib import Path

import duckdb
import pytest

import sqlbabel
from sqlbabel import Conversion, ConvertOptions, Diagnostic
from tests.unit.python.src.sqlbabel.api.main._test_types import (
    AllowTestCase,
    AverageTestCase,
    BindCheckTestCase,
    BoundSqliteTestCase,
    ClickHouseRefusalTestCase,
    CommandLineTestCase,
    ConfiguredAllowTestCase,
    DeepChainTestCase,
    DuckdbFixtureTestCase,
    DuckdbGuardTestCase,
    DuckdbJoinTestCase,
    DuckdbPercentileTestCase,
    DuckdbScaleTestCase,
    DuckdbSourceTestCase,
    FailureTestCase,
    JoinGuardTestCase,
    JoinKeyTestCase,
    JoinRaiseTestCase,
    MembershipRefusalTestCase,
    MembershipTestCase,
    ProjectTestCase,
    TypedDiagnosticTestCase,
    VariantTestCase,
)
from tests.unit.python.src.sqlbabel.api.main.helpers import (
    SCHEMA,
    command_report,
    source_project,
    sqlite_rows,
    typed,
)

CONFIG: str = str(Path(__file__).resolve().parents[7] / "sqlbabel.toml")
HASHED: str = "SELECT HASH(order_id) AS h FROM orders"
DATED: str = "SELECT CURRENT_DATE() AS d"


@pytest.mark.parametrize(
    "test_case",
    (
        DuckdbGuardTestCase(
            description="signed overflow inside a cell validity null test",
            query="""WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL",
                CAST(9223372036854775808 AS DECIMAL(38,0)) AS "C")
                SELECT (list_transform([list_transform(["INPUT"."C"], lambda n:
                CASE WHEN n IS NOT NULL AND try_cast(n AS BIGINT) IS NULL THEN
                CAST(CAST('{message}' AS INTEGER) AS "NULL") ELSE try_cast(n AS BIGINT) END)[1]],
                lambda c: list_transform([right(printf('%o',c),15)], lambda d:
                CASE WHEN c IS NULL THEN NULL ELSE (c >> 56) = 8 AND ((c >> 45) & 127) < 122
                AND NOT contains(left(d,((c >> 52) & 15)),'7')
                AND substr(d,((c >> 52) & 15)+1) = repeat('7',15-((c >> 52) & 15))
                AND NOT (((c >> 45) & 127) IN (4,14,24,38,49,58,63,72,83,97,107,117)
                AND regexp_matches(d,'^0*1')) END)[1])[1] IS NULL) AS "N" FROM "INPUT" """,
            message="sqlbabel:100046#2562c770c9f8: H3 index outside signed 64-bit range",
            expected_sql=(
                "WITH `INPUT` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `ORDINAL`, "
                "CAST('9223372036854775808' AS DECIMAL(38,0)) AS `C`) SELECT (TRANSFORM(ARRAY("
                "CASE WHEN `C` IS NOT NULL AND TRY_CAST(`C` AS BIGINT) IS NULL THEN "
                "RAISE_ERROR('{message}') ELSE TRY_CAST(`C` AS BIGINT) END), "
                "c -> H3_ISVALID(c))[0] IS NULL) AS `N` FROM `INPUT`"
            ),
        ),
        DuckdbGuardTestCase(
            description="duplicate map keys with a null lookup key",
            query="""WITH "INPUT" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS "ORDINAL",
                CAST(NULL AS VARCHAR) AS "K") SELECT map_contains(list_transform([list_filter([
                ('a', CAST(CAST(1 AS DECIMAL(1,0)) AS DECIMAL(38,0))),
                ('a', CAST(CAST(2 AS DECIMAL(1,0)) AS DECIMAL(38,0)))],
                lambda pair: pair[1] IS NOT NULL)], lambda pairs: CASE WHEN
                list_unique(list_transform(pairs, lambda pair: pair[1])) < len(pairs) THEN
                CAST(CAST(CAST('{message}' AS INTEGER) AS "NULL") AS MAP(VARCHAR, DECIMAL(38,0)))
                ELSE map_from_entries(pairs) END)[1], "INPUT"."K") AS "R" FROM "INPUT"
                ORDER BY "INPUT"."ORDINAL" ASC NULLS LAST""",
            message="sqlbabel:100103#ea6ccf97a7f6: Duplicate field key",
            expected_sql=(
                "WITH `INPUT` AS (SELECT CAST(CAST('1' AS INT) AS DECIMAL(1,0)) AS `ORDINAL`, "
                "CAST(NULL AS STRING) AS `K`) SELECT CASE WHEN SIZE(ARRAY_DISTINCT(ARRAY('a', 'a'))) "
                "< 2 THEN RAISE_ERROR('{message}') ELSE ARRAY_CONTAINS(ARRAY('a', 'a'), `INPUT`.`K`) "
                "END AS `R` FROM `INPUT` ORDER BY `INPUT`.`ORDINAL` ASC NULLS LAST"
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_guarded_input_when_null_shortcuts_apply_then_preserve_databricks_error(
    test_case: DuckdbGuardTestCase,
) -> None:
    query: str = test_case.query.format(message=test_case.message)
    with duckdb.connect() as connection, pytest.raises(duckdb.ConversionException) as error:
        connection.execute(query).fetchall()
    assert test_case.message in str(error.value).splitlines()[0]
    result: Conversion = sqlbabel.convert(
        sql=query, options=ConvertOptions(dialect="duckdb", target="databricks", no_config=True)
    )
    assert result.sql == test_case.expected_sql.format(message=test_case.message)


@pytest.mark.parametrize(
    "test_case",
    (
        DuckdbFixtureTestCase(
            description="FROM first with an explicit projection",
            subquery="FROM orders SELECT ordinal, qty",
            expected_projection="ordinal, qty",
        ),
        DuckdbFixtureTestCase(
            description="FROM first with an implicit projection",
            subquery="FROM orders",
            expected_projection="ordinal, qty, item",
        ),
        DuckdbFixtureTestCase(
            description="TABLE shorthand",
            subquery="TABLE orders",
            expected_projection="ordinal, qty, item",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_shadowing_fixture_when_read_in_a_subquery_then_use_its_rows(
    test_case: DuckdbFixtureTestCase, tmp_path: Path
) -> None:
    (tmp_path / "sqlbabel.toml").write_text('[project]\nsources = "tables"\n')
    tables: Path = tmp_path / "tables"
    tables.mkdir()
    (tables / "orders.yml").write_text(
        "sources:\n  - name: orders\n    table: orders\n    columns:\n"
        "      - name: status\n        type: VARCHAR\n"
    )
    result: Conversion = sqlbabel.convert(
        sql="WITH orders AS (SELECT 1 AS ordinal, 3 AS qty, 5 AS item UNION ALL SELECT 2, -7, 6) "
        f"SELECT * FROM ({test_case.subquery}) ORDER BY ordinal",
        options=ConvertOptions(dialect="duckdb", target="bigquery", strict=True, project=tmp_path),
    )
    assert result.converted, result.diagnostics
    assert "UNNEST([STRUCT(1 AS ordinal, 3 AS qty, 5 AS item), STRUCT(2, -7, 6)])" in result.sql
    assert f"SELECT {test_case.expected_projection} FROM (" in result.sql


@pytest.mark.parametrize(
    "test_case",
    (
        DuckdbJoinTestCase(
            description="BigQuery equality keys",
            target="bigquery",
            expected_operator="IFNULL",
            expected_week="ISOWEEK",
        ),
        DuckdbJoinTestCase(
            description="Databricks null-safe keys",
            target="databricks",
            expected_operator="<=>",
            expected_week="DATE_TRUNC('WEEK'",
        ),
        DuckdbJoinTestCase(
            description="Snowflake null-safe keys",
            target="snowflake",
            expected_operator="IS NOT DISTINCT FROM",
            expected_week="DAYOFWEEKISO",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_joined_sources_when_converting_then_bind_each_scope(
    test_case: DuckdbJoinTestCase, tmp_path: Path
) -> None:
    (tmp_path / "sqlbabel.toml").write_text('[project]\nsources = "tables"\n')
    tables: Path = tmp_path / "tables"
    tables.mkdir()
    (tables / "orders.yml").write_text(
        "sources:\n  - name: orders\n    table: orders\n    columns:\n"
        "      - name: status\n        type: VARCHAR\n"
        "      - name: opened\n        type: DATE\n"
        "      - name: closed\n        type: DATE\n"
        "      - name: amount\n        type: DECIMAL(12,2)\n"
        "      - name: units\n        type: INTEGER\n"
    )
    options: ConvertOptions = ConvertOptions(
        dialect="duckdb", target=test_case.target, project=tmp_path
    )
    joined: Conversion = sqlbabel.convert(
        sql="WITH active AS (SELECT * FROM orders WHERE status <> 'cancelled'), "
        "pairs AS (SELECT a.status AS s FROM active a LEFT JOIN "
        "(SELECT opened, closed FROM orders) b ON a.opened >= b.opened "
        "AND (a.opened < b.closed OR b.closed IS NULL)) "
        "SELECT COALESCE(p.s, o.status) AS result FROM pairs p "
        "FULL OUTER JOIN orders o ON p.s IS NOT DISTINCT FROM o.status CROSS JOIN active c",
        options=options,
    )
    assert joined.converted, joined.diagnostics
    assert test_case.expected_operator in joined.sql
    for clause in ("LEFT OUTER JOIN", "FULL OUTER JOIN", "CROSS JOIN", "IS NULL", "COALESCE"):
        assert clause in joined.sql
    grouped: Conversion = sqlbabel.convert(
        sql="WITH totals AS (SELECT DATE_TRUNC('week', opened) AS period, "
        "TRUE AS present, status, COUNT(DISTINCT opened) AS days, "
        "SUM(CASE WHEN closed IS NOT NULL THEN 1 ELSE 0 END) AS completed "
        "FROM orders WHERE CAST(opened AS TIMESTAMP) >= CAST('2024-02-29' AS TIMESTAMP) "
        "GROUP BY ALL) SELECT period, status, CASE WHEN present THEN "
        "CAST(completed AS DOUBLE) / CAST(NULLIF(days, 0) AS DOUBLE) END AS ratio FROM totals",
        options=options,
    )
    assert grouped.converted, grouped.diagnostics
    assert test_case.expected_week in grouped.sql
    assert "GROUP BY 1, 3" in grouped.sql
    assert "COUNT(DISTINCT" in grouped.sql
    assert "NULLIF(" in grouped.sql
    daily: str = "WITH daily AS (SELECT opened, COUNT(*) AS n FROM orders GROUP BY ALL) "
    frame: str = (
        "OVER (PARTITION BY DATE_TRUNC('week', opened) ORDER BY opened "
        "ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING)"
    )
    weekly: Conversion = sqlbabel.convert(
        sql=daily + f"SELECT DISTINCT FIRST_VALUE(n) {frame} AS initial, "
        f"AVG(n) {frame} AS mean_value FROM daily",
        options=options,
    )
    assert weekly.converted, weekly.diagnostics
    assert "SELECT DISTINCT FIRST_VALUE(" in weekly.sql
    assert (
        weekly.sql.count("ASC NULLS LAST ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING")
        == 3
    )
    assert "NULLIF(COUNT(" in weekly.sql
    ratio: Conversion = sqlbabel.convert(
        sql="SELECT 1 - amount / units AS remaining FROM orders", options=options
    )
    assert ratio.converted, ratio.diagnostics
    assert ("IEEE_DIVIDE(" in ratio.sql) == (test_case.target == "bigquery")
    with duckdb.connect() as connection:
        connection.execute("CREATE MACRO ieee_divide(x, y) AS (x / y)")
        connection.execute("CREATE TABLE orders(amount DECIMAL(12,2), units INTEGER)")
        connection.execute(
            "INSERT INTO orders VALUES (3, 0), (-2, 0), (0, 0), (NULL, 0), (1, NULL), (1, 4)"
        )
        converted: str = ratio.sql.replace("`", '"').replace("FLOAT64", "DOUBLE")
        assert connection.execute(
            f"SELECT IF(isnan(remaining), 'nan', CAST(remaining AS VARCHAR)) FROM ({converted})"
        ).fetchall() == [("-inf",), ("inf",), ("nan",), (None,), (None,), ("0.75",)]
    percentile: str = "SELECT PERCENTILE_CONT(0.5) WITHIN GROUP (ORDER BY amount) AS p FROM orders"
    ordered: Conversion = sqlbabel.convert(sql=percentile, options=options)
    assert ordered.converted, ordered.diagnostics
    assert " * 100" in ordered.sql
    assert "0.01" in ordered.sql
    assert "FLOOR(" in ordered.sql and "CEIL(" in ordered.sql
    for invalid in (
        percentile.replace("0.5", "1.1"),
        percentile.replace("amount", "amount DESC"),
        percentile.replace("amount", "status"),
    ):
        assert not sqlbabel.convert(sql=invalid, options=options).converted
    for unsafe in (
        frame.replace("ORDER BY opened", "ORDER BY n"),
        frame.replace("ORDER BY opened", "ORDER BY opened DESC"),
        frame.replace("UNBOUNDED FOLLOWING", "CURRENT ROW"),
    ):
        assert not sqlbabel.convert(
            sql=daily + f"SELECT FIRST_VALUE(n) {unsafe} AS initial FROM daily", options=options
        ).converted
    with duckdb.connect() as connection:
        connection.execute("CREATE TABLE orders AS SELECT 'open' AS status FROM range(5)")
        for query in (
            "SELECT (1) AS k, COUNT(*) AS n FROM orders WHERE status = 'closed' GROUP BY ALL",
            "SELECT COALESCE(1, 2) AS k FROM orders GROUP BY ALL",
            "SELECT COALESCE(status, 'closed') AS k FROM orders GROUP BY ALL",
        ):
            result: Conversion = sqlbabel.convert(sql=query, options=options)
            assert result.converted, result.diagnostics
            assert (
                connection.execute(result.sql.replace("`", '"')).fetchall()
                == connection.execute(query).fetchall()
            )
    for sql in (
        "SELECT status, COUNT(*) AS n FROM orders",
        "SELECT status, COUNT(*) AS n FROM orders GROUP BY opened",
        "SELECT CAST('2025-02-29' AS TIMESTAMP) AS d FROM orders",
        "SELECT CAST(1 AS DOUBLE) / CAST(0 AS DOUBLE) AS ratio FROM orders",
        "SELECT status FROM orders a CROSS JOIN orders b",
        "SELECT a.status FROM orders a CROSS JOIN orders A",
        "SELECT a.status FROM orders a JOIN orders b ON a.status = b.closed",
        "WITH x AS (SELECT status FROM orders) SELECT opened FROM x",
        "SELECT o.status FROM (SELECT status FROM orders o) t",
    ):
        assert not sqlbabel.convert(sql=sql, options=options).converted, sql


@pytest.mark.parametrize(
    "test_case",
    (
        DuckdbPercentileTestCase("negative endpoint", "0.9", "(-1.00), (0.00)", "-0.09"),
        DuckdbPercentileTestCase("crossing zero", "0.1", "(-0.11), (0.69)", "-0.02"),
        DuckdbPercentileTestCase("whole cent boundary", "0.7", "(-1.00), (1.00)", "0.39"),
        DuckdbPercentileTestCase("ties and NULL", "0.9", "(-1), (NULL), (-1), (0)", "-0.19"),
        DuckdbPercentileTestCase(
            "18 digit limit", "0.5", "(-9999999999999999.99), (9999999999999999.99)", "0.00", 18
        ),
        DuckdbPercentileTestCase(
            "38 digit limit",
            "0.5",
            "(-999999999999999999999999999999999999.99), (999999999999999999999999999999999999.99)",
            "0.00",
            38,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_duckdb_2_0_1_when_interpolation_is_unproven_then_refuse_decimal_percentiles(
    test_case: DuckdbPercentileTestCase, tmp_path: Path
) -> None:
    assert duckdb.__version__ == "2.0.1"
    declared: str = f"DECIMAL({test_case.precision},2)"
    query: str = f"SELECT PERCENTILE_CONT({test_case.fraction}) WITHIN GROUP (ORDER BY amount) AS p FROM orders"
    with duckdb.connect() as connection:
        connection.execute(f"CREATE TABLE orders(amount {declared})")
        connection.execute(f"INSERT INTO orders VALUES {test_case.values}")
        assert connection.execute(query).fetchone() == (Decimal(test_case.expected_value),)
    (tmp_path / "sqlbabel.toml").write_text('[project]\nsources = "tables"\n')
    tables: Path = tmp_path / "tables"
    tables.mkdir()
    (tables / "orders.yml").write_text(
        "sources:\n  - name: orders\n    table: orders\n    columns:\n"
        f"      - name: amount\n        type: {declared}\n"
    )
    for target in ("bigquery", "databricks", "snowflake"):
        result: Conversion = sqlbabel.convert(
            sql=query, options=ConvertOptions(dialect="duckdb", target=target, project=tmp_path)
        )
        assert not result.converted and not result.sql
        assert "PERCENTILE_CONT" in result.diagnostics[0].label
        assert target in result.diagnostics[0].label.lower()


@pytest.mark.parametrize(
    "test_case",
    (
        DuckdbScaleTestCase(
            description="maximum Snowflake scale", scale=37, expected_converted=True
        ),
        DuckdbScaleTestCase(
            description="unsupported scale cannot round down", scale=38, expected_converted=False
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_snowflake_sum_when_widening_then_respect_the_scale_limit(
    test_case: DuckdbScaleTestCase,
    tmp_path: Path,
) -> None:
    (tmp_path / "sqlbabel.toml").write_text('[project]\nsources = "tables"\n')
    tables: Path = tmp_path / "tables"
    tables.mkdir()
    (tables / "orders.yml").write_text(
        "sources:\n  - name: orders\n    table: orders\n    columns:\n"
        f"      - name: fine\n        type: DECIMAL(38,{test_case.scale})\n"
    )
    options: ConvertOptions = ConvertOptions(dialect="duckdb", target="snowflake", project=tmp_path)
    fine: Conversion = sqlbabel.convert(sql="SELECT SUM(fine) AS s FROM orders", options=options)
    assert fine.converted == test_case.expected_converted
    assert bool(fine.sql) == test_case.expected_converted
    assert (f"NUMBER(38, {test_case.scale})" in fine.sql) == test_case.expected_converted


@pytest.mark.parametrize(
    "test_case",
    (
        DuckdbSourceTestCase(
            description="BigQuery widens the input",
            target="bigquery",
            expected_wide="BIGNUMERIC",
            expected_limit="BIGNUMERIC '1e36'",
            expected_label="sum_Net",
            expected_warning=True,
        ),
        DuckdbSourceTestCase(
            description="Databricks keeps the scale",
            target="databricks",
            expected_wide="DECIMAL(38, 2)",
            expected_limit="DECIMAL(38, 2)",
            expected_label="sum(o.NET)",
            expected_warning=False,
        ),
        DuckdbSourceTestCase(
            description="Snowflake preserves declared case",
            target="snowflake",
            expected_wide="NUMBER(38, 2)",
            expected_limit="NUMBER(38, 2)",
            expected_label="sum(o.NET)",
            expected_warning=False,
            quote='"',
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_duckdb_sources_when_summing_then_widen_before_aggregation(
    test_case: DuckdbSourceTestCase, tmp_path: Path
) -> None:
    config: Path = tmp_path / "sqlbabel.toml"
    config.write_text('[project]\nsources = "tables"\n')
    tables: Path = tmp_path / "tables"
    tables.mkdir()
    (tables / "orders.yml").write_text(
        "sources:\n  - name: orders\n    schema: marts\n    table: Orders\n"
        "    columns:\n      - name: Net\n        type: DECIMAL(12,2)\n"
        "      - name: status\n        type: VARCHAR\n"
        "      - name: orders.status\n        type: INTEGER\n"
    )
    options: ConvertOptions = ConvertOptions(
        dialect="duckdb", target=test_case.target, project=tmp_path
    )
    total: Conversion = sqlbabel.convert(
        sql="SELECT SUM(o.net) AS total FROM marts.orders o", options=options
    )
    assert total.converted, total.diagnostics
    assert (
        f"SUM(CAST(`o`.`Net` AS {test_case.expected_wide}))".replace("`", test_case.quote)
        in total.sql
    )
    assert " AS `total`".replace("`", test_case.quote) in total.sql
    assert "`marts`.`Orders` AS `o`".replace("`", test_case.quote) in total.sql
    unnamed: Conversion = sqlbabel.convert(
        sql="SELECT SUM(o.NET) FROM marts.orders o",
        options=ConvertOptions(dialect="duckdb", target=test_case.target, config=config),
    )
    assert unnamed.converted
    assert test_case.expected_limit in total.sql
    assert f"{test_case.quote}{test_case.expected_label}{test_case.quote}" in unnamed.sql
    assert ("sum(o.NET)" in str(unnamed.report["warnings"])) == test_case.expected_warning
    keyword: Conversion = sqlbabel.convert(
        sql='SELECT SUM("order"."Net") FROM marts.orders "order"', options=options
    )
    assert keyword.converted, keyword.diagnostics
    assert ('sum("order".Net)' in str(keyword.report["warnings"])) == test_case.expected_warning
    label: str = 'sum("order".Net)'.replace(test_case.quote, test_case.quote * 2)
    assert (
        f"{test_case.quote}{label}{test_case.quote}" in keyword.sql
    ) != test_case.expected_warning
    assert sqlbabel.convert(
        sql="SELECT marts.orders.net FROM marts.orders", options=options
    ).converted
    names: Conversion = sqlbabel.convert(
        sql='WITH "order.items" AS (SELECT "orders.status" AS "item code", '
        'orders.status AS "orders.status" FROM marts.orders) '
        'SELECT "item code", "order.items"."orders.status" FROM "order.items"',
        options=options,
    )
    assert names.converted, names.diagnostics
    assert (
        "`orders`.`orders.status` AS `item code`, `orders`.`status` AS `orders.status`".replace(
            "`", test_case.quote
        )
        in names.sql
    )
    assert "`order.items`.`orders.status`".replace("`", test_case.quote) in names.sql
    bad: Conversion = sqlbabel.convert(
        sql="SELECT bad.orders.net FROM marts.orders", options=options
    )
    assert "bad.orders" in bad.diagnostics[0].label
    for sql in (
        "SELECT SUM(status) FROM marts.orders",
        "SELECT SUM(net) FROM marts.orders WHERE net > 0",
        "SELECT SUM(DISTINCT net) FROM marts.orders",
        "SELECT orders.net FROM marts.orders o",
        'SELECT "orders.net" FROM marts.orders',
        'SELECT "marts.orders".status FROM marts.orders',
        'SELECT status FROM "marts.orders"',
        "SELECT missing FROM marts.orders",
        "SELECT net FROM orders",
    ):
        refused: Conversion = sqlbabel.convert(sql=sql, options=options)
        assert not refused.converted and not refused.sql, sql
    (tables / "orders.yml").write_text(
        "sources:\n  - name: orders\n    table: '\"marts.orders\"'\n"
        "    columns:\n      - name: Net\n        type: DECIMAL(12,2)\n"
    )
    assert not sqlbabel.convert(sql="SELECT net FROM marts.orders", options=options).converted


@pytest.mark.parametrize(
    "test_case",
    (
        CommandLineTestCase(
            description="a converted query",
            sql="SELECT order_id, price * 2 AS doubled FROM orders",
            arguments=("--no-config",),
            options=ConvertOptions(no_config=True, schema=SCHEMA),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a converted query on one line",
            sql="SELECT order_id, price * 2 AS doubled FROM orders",
            arguments=("--no-config", "--compact"),
            options=ConvertOptions(no_config=True, schema=SCHEMA, compact=True),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a converted query without DuckDB's bind check",
            sql="SELECT order_id, price * 2 AS doubled FROM orders",
            arguments=("--no-config", "--no-bind-check"),
            options=ConvertOptions(no_config=True, schema=SCHEMA, bind_check=False),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a refused query without DuckDB's bind check",
            sql="SELECT a FROM customers",
            arguments=("--no-config", "--no-bind-check"),
            options=ConvertOptions(no_config=True, schema=SCHEMA, bind_check=False),
            expected_converted=False,
        ),
        CommandLineTestCase(
            description="no --config and no sqlbabel.toml: the defaults",
            sql="SELECT order_id, price * 2 AS doubled FROM orders",
            arguments=(),
            options=ConvertOptions(schema=SCHEMA),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a query refused for an undeclared relation",
            sql="SELECT a FROM customers",
            arguments=("--no-config",),
            options=ConvertOptions(no_config=True, schema=SCHEMA),
            expected_converted=False,
        ),
        CommandLineTestCase(
            description="a query refused under a session no profile covers",
            sql="SELECT order_id FROM orders",
            arguments=("--no-config", "--session", "WEEK_START=3"),
            options=ConvertOptions(no_config=True, schema=SCHEMA, session={"WEEK_START": "3"}),
            expected_converted=False,
        ),
        CommandLineTestCase(
            description="HASH is refused by default, as its value is never Snowflake's",
            sql=HASHED,
            arguments=("--config", CONFIG),
            options=ConvertOptions(config=CONFIG, schema=SCHEMA),
            expected_converted=False,
        ),
        CommandLineTestCase(
            description="CURRENT_DATE relies on value differences the report names",
            sql=DATED,
            arguments=("--config", CONFIG),
            options=ConvertOptions(config=CONFIG, schema=SCHEMA),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="strict mode refuses CURRENT_DATE whatever the configuration allows",
            sql=DATED,
            arguments=("--config", CONFIG, "--strict"),
            options=ConvertOptions(config=CONFIG, schema=SCHEMA, strict=True),
            expected_converted=False,
        ),
        CommandLineTestCase(
            description="a Databricks query the Databricks rules prove",
            sql="SELECT abs(-7) AS r",
            arguments=("--no-config", "--dialect", "databricks"),
            options=ConvertOptions(no_config=True, dialect="databricks"),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a SQLite query with its parameter bound",
            sql="SELECT ? + 1 AS r",
            arguments=("--no-config", "--dialect", "sqlite", "--bind", "?1=41"),
            options=ConvertOptions(no_config=True, dialect="sqlite", bindings={"?1": "41"}),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a SQLite parameter no value is bound to",
            sql="SELECT ? + 1 AS r",
            arguments=("--no-config", "--dialect", "sqlite"),
            options=ConvertOptions(no_config=True, dialect="sqlite"),
            expected_converted=False,
        ),
        CommandLineTestCase(
            description="a SQLite value bound to no marker",
            sql="SELECT ?1 AS r",
            arguments=("--no-config", "--dialect", "sqlite", "--bind", "?1=1", "--bind", ":z=2"),
            options=ConvertOptions(
                no_config=True, dialect="sqlite", bindings={"?1": "1", ":z": "2"}
            ),
            expected_converted=False,
        ),
        CommandLineTestCase(
            description="a SQLite name and the ?N SQLite gives it, bound by the name",
            sql="SELECT :x AS r, ?1 AS s",
            arguments=("--no-config", "--dialect", "sqlite", "--bind", ":x=5"),
            options=ConvertOptions(no_config=True, dialect="sqlite", bindings={":x": "5"}),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a SQLite name bound only as ?N, which --bind does not read as the name",
            sql="SELECT :x AS r",
            arguments=("--no-config", "--dialect", "sqlite", "--bind", "?1=5"),
            options=ConvertOptions(no_config=True, dialect="sqlite", bindings={"?1": "5"}),
            expected_converted=False,
        ),
        CommandLineTestCase(
            description="a SQLite value that is a literal and then a statement",
            sql="SELECT ?1 AS r",
            arguments=("--no-config", "--dialect", "sqlite", "--bind", "?1=1; DROP TABLE t"),
            options=ConvertOptions(
                no_config=True, dialect="sqlite", bindings={"?1": "1; DROP TABLE t"}
            ),
            expected_converted=False,
        ),
        CommandLineTestCase(
            description="a Snowflake projection through DuckDB to Databricks",
            sql="SELECT 1 AS total",
            arguments=("--no-config", "--target", "databricks"),
            options=ConvertOptions(no_config=True, target="databricks"),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="both steps rely on a rounding difference",
            sql="SELECT CBRT(8.0) AS v",
            arguments=("--no-config", "--target", "bigquery", "--allow-differences"),
            options=ConvertOptions(
                no_config=True,
                target="bigquery",
                allow={"all": True},
                allow_location="--allow-differences",
            ),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a typed DuckDB projection for Snowflake",
            sql='SELECT abs(-7) AS "Magnitude"',
            arguments=("--no-config", "--dialect", "duckdb", "--target", "snowflake"),
            options=ConvertOptions(no_config=True, dialect="duckdb", target="snowflake"),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a nullable DuckDB count for ClickHouse",
            sql="WITH t(x) AS (VALUES (1), (NULL)) SELECT count(x) AS present FROM t",
            arguments=("--no-config", "--dialect", "duckdb", "--target", "clickhouse"),
            options=ConvertOptions(no_config=True, dialect="duckdb", target="clickhouse"),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a DuckDB query for BigQuery that needs no temporary function",
            sql="SELECT abs(-7) AS r",
            arguments=("--no-config", "--dialect", "duckdb", "--target", "bigquery"),
            options=ConvertOptions(no_config=True, dialect="duckdb", target="bigquery"),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a DuckDB query for BigQuery that calls a temporary function",
            sql="SELECT gcd(12, 18) AS r",
            arguments=("--no-config", "--dialect", "duckdb", "--target", "bigquery"),
            options=ConvertOptions(no_config=True, dialect="duckdb", target="bigquery"),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a view body that would call a temporary function",
            sql="SELECT gcd(12, 18) AS r",
            arguments=("--no-config", "--dialect", "duckdb", "--target", "bigquery", "--view"),
            options=ConvertOptions(no_config=True, dialect="duckdb", target="bigquery", view=True),
            expected_converted=False,
        ),
        CommandLineTestCase(
            description="a view body that needs no temporary function",
            sql="SELECT abs(-7) AS r",
            arguments=("--no-config", "--dialect", "duckdb", "--target", "bigquery", "--view"),
            options=ConvertOptions(no_config=True, dialect="duckdb", target="bigquery", view=True),
            expected_converted=True,
        ),
        CommandLineTestCase(
            description="a Databricks query no Databricks rule proves",
            sql="SELECT uuid() AS r",
            arguments=("--no-config", "--dialect", "databricks"),
            options=ConvertOptions(no_config=True, dialect="databricks"),
            expected_converted=False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_same_options_when_converting_then_the_report_is_the_command_lines(
    test_case: CommandLineTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    project: Path = source_project(tmp_path / "project")
    elsewhere: Path = tmp_path / "elsewhere"
    elsewhere.mkdir()
    monkeypatch.chdir(elsewhere)
    conversion: Conversion = sqlbabel.convert(sql=test_case.sql, options=test_case.options)
    assert conversion.report == command_report(test_case.sql, test_case.arguments, project)
    assert conversion.converted is test_case.expected_converted
    assert len(conversion.diagnostics) == len(conversion.report["refusals"])
    assert conversion.divergence_failures == conversion.report["divergence_failures"]
    assert conversion.setup == tuple(conversion.report["setup"])


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase(
            "validated local year",
            "WITH t AS (SELECT '2024-01-01 00:30:00 +14:00'::TIMESTAMP_TZ AS ts) "
            "SELECT YEAR(ts) FROM t",
            True,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_validated_offset_when_strict_then_read_the_local_year(
    test_case: BindCheckTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=ConvertOptions(no_config=True, strict=True)
    )
    assert conversion.converted is test_case.expected_converted
    with duckdb.connect() as connection:
        assert connection.execute(conversion.sql).fetchall() == [(2024,)]


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase(
            "ClickHouse character position", "SELECT positionUTF8('éABC', 'B') AS r", True
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_clickhouse_when_converting_then_the_cli_and_python_count_characters(
    test_case: BindCheckTestCase, tmp_path: Path
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=ConvertOptions(no_config=True, dialect="clickhouse")
    )
    assert conversion.report == command_report(
        test_case.sql, ("--no-config", "--dialect", "clickhouse"), tmp_path
    )
    assert conversion.converted is test_case.expected_converted
    with duckdb.connect() as connection:
        assert connection.execute(conversion.sql).fetchall() == [(3,)]


@pytest.mark.parametrize(
    "test_case",
    (
        ClickHouseRefusalTestCase(
            "ClickHouse normalization",
            "SELECT normalizeUTF8NFC('abc') AS r",
            "fn:NORMALIZEUTF8NFC",
            "SBL0002",
        ),
        ClickHouseRefusalTestCase(
            "missing shift", "SELECT bitRotateLeft(NULL) AS r", "fn:BITROTATELEFT", "SBL0003"
        ),
        ClickHouseRefusalTestCase(
            "extra shift", "SELECT bitRotateRight(NULL, 1, 2) AS r", "fn:BITROTATERIGHT", "SBL0003"
        ),
        ClickHouseRefusalTestCase(
            "extra bit count argument", "SELECT bitCount(NULL, 1) AS r", "fn:BITCOUNT", "SBL0003"
        ),
        ClickHouseRefusalTestCase(
            "unknown bit function", "SELECT bitFake(NULL) AS r", "fn:BITFAKE", "SBL0002"
        ),
        ClickHouseRefusalTestCase(
            "mean skips a leading NULL", "SELECT avg2(NULL, 1) AS r", "fn:AVG2", "SBL0003"
        ),
        ClickHouseRefusalTestCase(
            "midpoint skips a trailing NULL",
            "SELECT midpoint(1, NULL) AS r",
            "fn:MIDPOINT",
            "SBL0003",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_unsupported_clickhouse_call_when_converting_then_the_cli_and_python_refuse(
    test_case: ClickHouseRefusalTestCase, tmp_path: Path
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=ConvertOptions(no_config=True, dialect="clickhouse")
    )
    assert conversion.report == command_report(
        test_case.sql, ("--no-config", "--dialect", "clickhouse"), tmp_path
    )
    assert not conversion.converted
    assert conversion.sql == ""
    assert conversion.report["refusals"][0]["construct"] == test_case.expected_construct
    assert conversion.diagnostics[0].code == test_case.expected_code


@pytest.mark.parametrize(
    "test_case",
    (BindCheckTestCase("unknown input", "SELECT * FROM unknown_table", False),),
    ids=lambda case: case.description,
)
def test_given_a_reader_refusal_when_converting_then_the_writer_does_not_run(
    test_case: BindCheckTestCase,
) -> None:
    route: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=ConvertOptions(no_config=True, target="bigquery")
    )
    assert len(route.report["steps"]) == 1
    assert "snowflake -> duckdb" in route.rendered
    assert route.converted is test_case.expected_converted and not route.sql


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase(
            "exact sample covariance",
            "WITH input AS (SELECT 1 AS y, 2 AS x UNION ALL SELECT 3, 6) "
            "SELECT COVAR_SAMP(y,x) AS r FROM input",
            True,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_exact_covariance_when_allowing_differences_then_the_default_route_wins(
    test_case: BindCheckTestCase,
) -> None:
    for target in ("databricks", "bigquery", "clickhouse"):
        options: ConvertOptions = ConvertOptions(no_config=True, target=target)
        default: Conversion = sqlbabel.convert(sql=test_case.sql, options=options)
        assert default.converted is test_case.expected_converted
        for difference in ("float_sum_any_order", "all"):
            allowed: Conversion = sqlbabel.convert(
                sql=test_case.sql, options=replace(options, allow={difference: True})
            )
            assert allowed.converted is test_case.expected_converted
            assert allowed.sql == default.sql
            assert allowed.divergences == default.divergences


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("writer refusal", "SELECT HASH(1) AS h", False),
        BindCheckTestCase("rounding notices on both steps", "SELECT CBRT(8.0) AS v", True),
    ),
    ids=lambda case: case.description,
)
def test_given_two_dialects_when_converting_then_steps_match_individual_calls(
    test_case: BindCheckTestCase,
) -> None:
    options: ConvertOptions = ConvertOptions(no_config=True, allow={"all": True})
    first: Conversion = sqlbabel.convert(sql=test_case.sql, options=options)
    route: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=replace(options, target="bigquery")
    )
    assert route.converted is test_case.expected_converted
    assert route.report["steps"][0] == {"step": "snowflake -> duckdb", "report": first.report}
    assert first.converted
    second: Conversion = sqlbabel.convert(
        sql=first.sql, options=replace(options, dialect="duckdb", target="bigquery")
    )
    assert route.report["steps"][1] == {"step": "duckdb -> bigquery", "report": second.report}
    assert route.sql == second.sql
    assert len(route.report["known_differences"]) == len(first.report["known_differences"]) + len(
        second.report["known_differences"]
    )
    assert ("duckdb -> bigquery" in route.rendered) == (not test_case.expected_converted)


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("population", "SELECT VAR_POP(x) AS v FROM (VALUES (1),(4)) t(x)", True),
        BindCheckTestCase(
            "null", "SELECT VAR_SAMP(x) AS v FROM (VALUES (1),(NULL),(4)) t(x)", True
        ),
        BindCheckTestCase(
            "empty", "SELECT STDDEV(x) AS v FROM (VALUES (1),(4)) t(x) WHERE x < 0", True
        ),
        BindCheckTestCase(
            "overflow",
            "SELECT VAR_POP(x) AS v FROM (VALUES (99999999999999999999),(4)) t(x)",
            False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_exact_variance_when_converting_then_require_the_complete_quotient_program(
    test_case: BindCheckTestCase,
) -> None:
    options: ConvertOptions = ConvertOptions(no_config=True)
    first: Conversion = sqlbabel.convert(sql=test_case.sql, options=options)
    route: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=replace(options, target="databricks")
    )
    writer: ConvertOptions = replace(options, dialect="duckdb", target="databricks")
    program: str = ";\n".join([*first.macros, first.sql])
    second: Conversion = sqlbabel.convert(sql=program, options=writer)
    assert first.converted and len(first.macros) == 2
    assert route.converted is second.converted is test_case.expected_converted
    assert route.sql == second.sql
    assert route.report["known_differences"] == [
        {"step": "snowflake -> duckdb", **difference}
        for difference in first.report["known_differences"]
    ]
    assert not sqlbabel.convert(sql=first.sql, options=writer).converted
    assert not sqlbabel.convert(
        sql=program.replace("babel_shift + 1", "babel_shift + 2"), options=writer
    ).converted


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("mapped letters", "Été", True),
        BindCheckTestCase("guarded letters", "İ", False),
    ),
    ids=lambda case: case.description,
)
def test_given_dynamic_patterns_when_folding_then_require_known_mappings(
    test_case: BindCheckTestCase,
) -> None:
    sql: str = (
        f"WITH t AS (SELECT '{test_case.sql}' AS a, 'é%' AS p) SELECT a ILIKE p AS matched FROM t"
    )
    options: ConvertOptions = ConvertOptions(no_config=True, target="databricks")
    assert sqlbabel.convert(sql=sql, options=options).converted is test_case.expected_converted


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("one rounding digit", "0.000000001", True),
        BindCheckTestCase("changed multiplier", "0.00000001", False),
    ),
    ids=lambda case: case.description,
)
def test_given_guarded_ratios_when_converting_then_preserve_the_rounding_digit(
    test_case: BindCheckTestCase,
) -> None:
    sql: str = (
        "WITH t AS (SELECT CAST(1 AS NUMBER(10,2)) AS a, CAST(3 AS NUMBER(10,2)) AS b) "
        "SELECT DIV0(a,b) AS x, DIV0NULL(a,b) AS y FROM t"
    )
    reader: Conversion = sqlbabel.convert(sql=sql, options=ConvertOptions(no_config=True))
    writer: ConvertOptions = ConvertOptions(no_config=True, dialect="duckdb", target="databricks")
    assert reader.converted and "0.000000001" in reader.sql
    program: str = reader.sql.replace("0.000000001", test_case.sql)
    assert sqlbabel.convert(sql=program, options=writer).converted is test_case.expected_converted


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("signed key", "(-CAST(4 AS DECIMAL(1,0)))", True),
        BindCheckTestCase("tied key", "CAST(4 AS DECIMAL(1,0))", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_ranked_subset_when_limiting_then_require_unique_positions(
    test_case: BindCheckTestCase,
) -> None:
    sql: str = (
        "WITH seed AS (SELECT 1 AS n), t AS (SELECT s.x AS units FROM "
        f"(SELECT CAST(4 AS DECIMAL(1,0)) AS x UNION ALL SELECT {test_case.sql}) AS s(x)) "
        "SELECT t.units AS units FROM t QUALIFY (CAST(row_number() OVER "
        "(ORDER BY t.units) AS DECIMAL(18,0)) = CAST(1 AS DECIMAL(1,0))) "
        "ORDER BY t.units LIMIT 1"
    )
    options: ConvertOptions = ConvertOptions(no_config=True, dialect="duckdb", target="databricks")
    assert sqlbabel.convert(sql=sql, options=options).converted is test_case.expected_converted


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("quoted member", '$."flag"', True),
        BindCheckTestCase("array index", "$[0]", True),
        BindCheckTestCase("multiple matches", "$[*]", False),
        BindCheckTestCase("invalid index", "$[", False),
    ),
    ids=lambda case: case.description,
)
def test_given_literal_documents_when_inspecting_then_distinguish_missing_and_null(
    test_case: BindCheckTestCase,
) -> None:
    sql: str = (
        'WITH "t" AS (SELECT CAST(1 AS DECIMAL(1,0)) AS n, json(\'{"flag":null}\') AS "v" '
        "UNION ALL SELECT CAST(2 AS DECIMAL(1,0)), json('[true]')) "
        f"""SELECT list_transform([json_extract("t"."v", '{test_case.sql}')], lambda j: """
        "(CASE WHEN j IS NULL THEN NULL ELSE json_type(j) = 'BOOLEAN' END))[1] AS found "
        'FROM "t" ORDER BY n'
    )
    options: ConvertOptions = ConvertOptions(no_config=True, dialect="duckdb", target="databricks")
    result: Conversion = sqlbabel.convert(sql=sql, options=options)
    assert result.converted is test_case.expected_converted
    assert ("THEN false" in result.sql) == (test_case.sql == '$."flag"')
    assert ("THEN true" in result.sql) == (test_case.sql == "$[0]")
    assert result.sql.count(" THEN ") == 2 * int(test_case.expected_converted)


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("rank by count", "count(*)", True),
        BindCheckTestCase("distinct count", "count(DISTINCT t.n)", False),
    ),
    ids=lambda case: case.description,
)
def test_given_grouped_windows_when_filtering_then_rank_after_having(
    test_case: BindCheckTestCase,
) -> None:
    sql: str = (
        "WITH t AS (SELECT CAST(1 AS DECIMAL(1,0)) AS n, 'a' AS g "
        "UNION ALL SELECT CAST(2 AS DECIMAL(1,0)), 'a' "
        "UNION ALL SELECT CAST(3 AS DECIMAL(1,0)), 'b') "
        "SELECT t.g AS g, CAST(count(*) AS DECIMAL(18,0)) AS total FROM t GROUP BY t.g "
        "HAVING (CAST(count(*) AS DECIMAL(18,0)) >= CAST(2 AS DECIMAL(1,0))) "
        f"QUALIFY (CAST(rank() OVER (ORDER BY CAST({test_case.sql} AS DECIMAL(18,0)) DESC) "
        "AS DECIMAL(18,0)) = CAST(1 AS DECIMAL(1,0))) ORDER BY t.g"
    )
    options: ConvertOptions = ConvertOptions(no_config=True, dialect="duckdb", target="databricks")
    result: Conversion = sqlbabel.convert(sql=sql, options=options)
    assert result.converted is test_case.expected_converted
    assert (
        0 <= result.sql.find("HAVING") < result.sql.find("WHERE") < result.sql.rfind("ORDER BY")
    ) is test_case.expected_converted


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("both keys", "s.x, s.y", True),
        BindCheckTestCase("tied key", "s.x", False),
        BindCheckTestCase("hidden input", "t.x, t.y", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_limited_set_when_converting_then_require_a_total_order_on_visible_columns(
    test_case: BindCheckTestCase,
) -> None:
    sql: str = (
        "SELECT * FROM (WITH t AS (SELECT 1::DECIMAL(3,0) AS x, 'a' AS y "
        "UNION ALL SELECT 1::DECIMAL(3,0), 'b') SELECT t.x, t.y FROM t "
        "EXCEPT SELECT t.x, t.y FROM t WHERE t.y = 'c') AS s "
        f"ORDER BY {test_case.sql} LIMIT 1"
    )
    options: ConvertOptions = ConvertOptions(no_config=True, dialect="duckdb", target="databricks")
    assert sqlbabel.convert(sql=sql, options=options).converted is test_case.expected_converted


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("empty subset", "x >= ALL (SELECT x FROM t WHERE g = 'none')", True),
        BindCheckTestCase("nullable subset", "x < ANY (SELECT x FROM t WHERE g = 'a')", True),
        BindCheckTestCase(
            "correlated exists", "EXISTS (SELECT i.x FROM t i WHERE i.g = t.g)", True
        ),
        BindCheckTestCase(
            "correlated subset", "x < ANY (SELECT x FROM t i WHERE i.g = t.g)", False
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_filtered_subqueries_when_converting_then_bind_the_inner_scan(
    test_case: BindCheckTestCase,
) -> None:
    sql: str = (
        "WITH t AS (SELECT 'a' AS g, CAST(1 AS DECIMAL(5,0)) AS x "
        "UNION ALL SELECT 'a', CAST(NULL AS DECIMAL(5,0))) "
        f"SELECT {test_case.sql} AS r FROM t"
    )
    options: ConvertOptions = ConvertOptions(no_config=True, dialect="duckdb", target="databricks")
    assert sqlbabel.convert(sql=sql, options=options).converted is test_case.expected_converted


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("two lines", "LINESTRING(0 0,5 12)", True),
        BindCheckTestCase("degenerate member", "LINESTRING(0 0,0 0)", False),
        BindCheckTestCase("unclosed ring", "POLYGON((0 0,1 0,1 1,0 1))", False),
    ),
    ids=lambda case: case.description,
)
def test_given_a_collection_when_measuring_length_then_validate_every_member(
    test_case: BindCheckTestCase,
) -> None:
    sql: str = (
        f"WITH t AS (SELECT 'GEOMETRYCOLLECTION(LINESTRING(0 0,3 4),{test_case.sql})' AS v) "
        "SELECT ST_LENGTH(TO_GEOMETRY(v)) AS n FROM t"
    )
    options: ConvertOptions = ConvertOptions(no_config=True, compact=True)
    route: Conversion = sqlbabel.convert(sql=sql, options=replace(options, target="databricks"))
    assert route.converted is test_case.expected_converted
    assert ("THEN CAST('18' AS DOUBLE)" in route.sql) is test_case.expected_converted
    first: Conversion = sqlbabel.convert(sql=sql, options=options)
    changed: str = first.sql.replace("list_distance(", "list_inner_product(")
    assert changed != first.sql
    assert not sqlbabel.convert(
        sql=changed, options=replace(options, dialect="duckdb", target="databricks")
    ).converted


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase("half unit", "'999.5'", True),
        BindCheckTestCase("negative", "'-7'", True),
        BindCheckTestCase("finer grid", "'1.25'", False),
        BindCheckTestCase("outside bound", "'1000'", False),
        BindCheckTestCase("invalid number", "'bad'", False),
    ),
    ids=lambda case: case.description,
)
def test_given_text_variance_when_converting_then_require_exact_sums_and_original_divisor(
    test_case: BindCheckTestCase,
) -> None:
    sql: str = (
        f"WITH t AS (SELECT '1' AS x UNION ALL SELECT {test_case.sql}) "
        "SELECT VAR_SAMP(x) AS v FROM t"
    )
    options: ConvertOptions = ConvertOptions(no_config=True, compact=True)
    first: Conversion = sqlbabel.convert(sql=sql, options=options)
    route: Conversion = sqlbabel.convert(sql=sql, options=replace(options, target="databricks"))
    assert first.converted and route.converted is test_case.expected_converted
    assert ("CAST(COUNT(`X`) AS DOUBLE) - 1" in route.sql) is test_case.expected_converted
    changed: str = first.sql.replace("AS DOUBLE) - 1", "AS DOUBLE) - 2")
    assert changed != first.sql
    assert not sqlbabel.convert(
        sql=changed, options=replace(options, dialect="duckdb", target="databricks")
    ).converted


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase(
            description="two calls need one temporary function",
            sql="SELECT gcd(12, 18) AS r, gcd(4, 6) AS s",
            expected_converted=True,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_duckdb_call_bigquery_has_no_function_for_when_converted_then_setup_defines_it_apart(
    test_case: BindCheckTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=test_case.sql,
        options=ConvertOptions(no_config=True, dialect="duckdb", target="bigquery"),
    )
    assert conversion.converted is test_case.expected_converted
    assert len(conversion.setup) == 1
    assert conversion.setup[0].startswith("CREATE TEMP FUNCTION sqlbabel_")
    assert "LANGUAGE js" in conversion.setup[0]
    assert conversion.macros == ()
    assert "CREATE" not in conversion.sql


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase(
            description="string tuples aligned by name",
            sql="SELECT ('x', 'y') AS r UNION ALL BY NAME SELECT ('j', 'k') AS r",
            expected_converted=True,
        ),
        BindCheckTestCase(
            description="capture groups aligned by position",
            sql="SELECT REGEXP_EXTRACT_GROUPS('xy', '(x)(y)') AS r UNION ALL "
            "SELECT REGEXP_EXTRACT_GROUPS('jk', '(j)(k)') AS r",
            expected_converted=True,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_bigquery_union_of_structs_when_converted_then_duckdb_returns_public_field_names(
    test_case: BindCheckTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=ConvertOptions(no_config=True, dialect="bigquery")
    )
    assert conversion.converted is test_case.expected_converted
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    assert connection.execute(conversion.sql).fetchall() == [
        ({"_field_1": "x", "_field_2": "y"},),
        ({"_field_1": "j", "_field_2": "k"},),
    ]


@pytest.mark.parametrize(
    "test_case",
    (
        BindCheckTestCase(
            description="a converted query",
            sql="SELECT order_id, price * 2 AS doubled FROM orders",
            expected_converted=True,
        ),
        BindCheckTestCase(
            description="a query refused for an undeclared relation",
            sql="SELECT a FROM customers",
            expected_converted=False,
        ),
        BindCheckTestCase(
            description="HASH refused by the configuration",
            sql=HASHED,
            expected_converted=False,
        ),
        BindCheckTestCase(
            description="CURRENT_DATE converted with the differences it relies on",
            sql=DATED,
            expected_converted=True,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_bind_check_off_when_converting_then_the_report_is_the_same(
    test_case: BindCheckTestCase,
) -> None:
    checked: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=ConvertOptions(config=CONFIG, schema=SCHEMA)
    )

    unchecked: Conversion = sqlbabel.convert(
        sql=test_case.sql,
        options=ConvertOptions(config=CONFIG, schema=SCHEMA, bind_check=False),
    )

    assert unchecked.report == checked.report
    assert unchecked.converted is test_case.expected_converted


@pytest.mark.parametrize(
    "test_case",
    (
        TypedDiagnosticTestCase(
            description="an undeclared relation is SBL0004 at the relation's name",
            sql="SELECT a FROM orders",
            options=ConvertOptions(no_config=True),
            expected_identity=("SBL0004", "unresolved_name", "error"),
            expected_span=sqlbabel.Span(
                start=14, end=20, line=1, column=15, end_line=1, end_column=21
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_refusal_when_converting_then_the_diagnostic_is_typed(
    test_case: TypedDiagnosticTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(sql=test_case.sql, options=test_case.options)
    found: Diagnostic = conversion.diagnostics[0]
    assert (found.code, found.name, found.severity) == test_case.expected_identity
    assert found.span == test_case.expected_span
    assert found.help is not None
    assert conversion.sql == ""


@pytest.mark.parametrize(
    "test_case",
    (
        FailureTestCase(
            description="ClickHouse has no conversion through DuckDB to another target",
            sql="SELECT 1 AS one",
            options=ConvertOptions(no_config=True, dialect="clickhouse", target="bigquery"),
            expected_message="--dialect clickhouse takes only --target duckdb",
        ),
        FailureTestCase(
            description="a configuration file that does not exist, as on the command line",
            sql="SELECT 1 AS one",
            options=ConvertOptions(config="missing.toml"),
            expected_message="no configuration file at missing.toml",
        ),
        FailureTestCase(
            description="an allowance naming no known difference, near one",
            sql="SELECT 1 AS one",
            options=ConvertOptions(no_config=True, allow={"hsah": True}),
            expected_message=(
                r"the allow option names no known difference `hsah`; did you mean `hash`\?"
            ),
        ),
        FailureTestCase(
            description="an allowance's error names where the caller keeps it",
            sql="SELECT 1 AS one",
            options=ConvertOptions(
                no_config=True,
                allow={"hsah": True},
                allow_location="[testing.local] allow in project.toml",
            ),
            expected_message=(
                r"\[testing.local\] allow in project.toml names no known difference `hsah`"
            ),
        ),
        FailureTestCase(
            description="Python functions are allowed by the runtime, not an allowance",
            sql="SELECT 1 AS one",
            options=ConvertOptions(no_config=True, allow={"project_udf": True}),
            expected_message="the allow option cannot allow `project_udf`: pass python_runtime",
        ),
        FailureTestCase(
            description="input holding no statement",
            sql="-- nothing here",
            options=ConvertOptions(no_config=True),
            expected_message="the input holds no SQL statement",
        ),
        FailureTestCase(
            description="a schema option that is not a schema",
            sql="SELECT 1",
            options=ConvertOptions(no_config=True, schema={"ORDERS": "order_id"}),
            expected_message="the schema option is not a schema",
        ),
        FailureTestCase(
            description="extra positional values cannot certify a column",
            sql="SELECT 2 NOT IN (SELECT k FROM orders) AS v",
            options=ConvertOptions(
                no_config=True, schema={"ORDERS": [["K", "INTEGER", False, True]]}
            ),
            expected_message="must be .*two strings",
        ),
        FailureTestCase(
            description="a string cannot certify a non-null column",
            sql="SELECT 1",
            options=ConvertOptions(
                no_config=True,
                schema={"IDS": [{"name": "ID", "type": "INTEGER", "not_null": "true"}]},
            ),
            expected_message="the schema option is not a schema",
        ),
        FailureTestCase(
            description="a bound value with a dialect other than SQLite",
            sql="SELECT 1 AS r",
            options=ConvertOptions(no_config=True, dialect="postgres", bindings={"?1": "1"}),
            expected_message="--bind takes --dialect sqlite",
        ),
        FailureTestCase(
            description="a session parameter the Databricks dialect does not declare",
            sql="SELECT 1 AS r",
            options=ConvertOptions(
                no_config=True, dialect="databricks", session={"QUERY_TAG": "x"}
            ),
            expected_message="--dialect databricks takes no session parameter `QUERY_TAG`",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_input_the_command_line_exits_2_on_when_converting_then_sqlbabel_error_is_raised(
    test_case: FailureTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.chdir(tmp_path)
    with pytest.raises(sqlbabel.SqlBabelError, match=test_case.expected_message):
        sqlbabel.convert(sql=test_case.sql, options=test_case.options)


@pytest.mark.parametrize(
    "test_case",
    (
        DeepChainTestCase(
            description="a long chain of additions is refused, not a crash of the interpreter",
            sql="SELECT " + " + ".join(["x"] * 3_000) + " AS y FROM (SELECT 1 AS x)",
            expected_converted=False,
            expected_codes=("SBL0006",),
        ),
        DeepChainTestCase(
            description="a long chain of || is refused, not a crash of the interpreter",
            sql="SELECT " + " || ".join(["s"] * 3_000) + " AS y FROM (SELECT 'a' AS s)",
            expected_converted=False,
            expected_codes=("SBL0006",),
        ),
        DeepChainTestCase(
            description="a || chain within the depth limit converts",
            sql="SELECT " + " || ".join(["s"] * 400) + " AS y FROM (SELECT 'a' AS s)",
            expected_converted=True,
            expected_codes=(),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_long_flat_chain_when_converting_then_the_interpreter_survives(
    test_case: DeepChainTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=ConvertOptions(no_config=True)
    )
    assert conversion.converted is test_case.expected_converted
    assert tuple(found.code for found in conversion.diagnostics) == test_case.expected_codes


@pytest.mark.parametrize(
    "test_case",
    (
        ProjectTestCase(
            description="the project's sources type the query and its session applies",
            session={},
            arguments=(),
            expected_notes=1,
        ),
        ProjectTestCase(
            description="a session option replaces the project's value for the call",
            session={"TIMEZONE": "UTC"},
            arguments=("--session", "TIMEZONE=UTC"),
            expected_notes=0,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_project_folder_when_converting_then_its_sources_and_settings_apply(
    test_case: ProjectTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    project: Path = tmp_path / "project"
    (project / "sources").mkdir(parents=True)
    (project / "sqlbabel.toml").write_text(
        Path(CONFIG).read_text() + '\n[project.session]\nTIMEZONE = "America/New_York"\n'
    )
    (project / "sources" / "raw.yml").write_text(
        "sources:\n  - name: orders\n    columns:\n      - name: order_id\n"
        "        type: NUMBER(38,0)\n"
    )
    monkeypatch.chdir(tmp_path)
    sql: str = "SELECT order_id + 1 AS next_id FROM orders"
    options: ConvertOptions = ConvertOptions(project=project, session=test_case.session)
    conversion: Conversion = sqlbabel.convert(sql=sql, options=options)
    assert conversion.converted is True
    assert conversion.report == command_report(sql, test_case.arguments, project)
    assert len(conversion.notes) == test_case.expected_notes


PAIRED: str = "column1 NOT IN (SELECT id FROM ids) OR column2 NOT IN (SELECT id FROM ids)"
PROBES: str = " FROM VALUES (NULL,1),(1,1),(2,1),(1,3)"
MEMBERSHIP_OPTIONS: ConvertOptions = ConvertOptions(
    no_config=True,
    schema={
        "ORDERS": [
            {"name": "CHECKED_ID", "type": "INTEGER", "not_null": True},
            {"name": "DECLARED_ID", "type": "INTEGER", "declared_not_null": True},
            ["UNKNOWN_ID", "INTEGER"],
        ]
    },
)


@pytest.mark.parametrize(
    "test_case",
    (
        MembershipTestCase(
            description="a checked column survives a renamed projection and a paired filter",
            sql="WITH ids AS (SELECT checked_id AS id FROM orders) SELECT column1 AS v"
            + PROBES
            + f" WHERE {PAIRED} ORDER BY v",
            expected_rows=((1,), (2,)),
        ),
        MembershipTestCase(
            description="a checked input makes a paired CASE safe without a difference",
            sql="WITH ids AS (SELECT checked_id AS id FROM orders) "
            f"SELECT CASE WHEN {PAIRED} THEN 1 ELSE 0 END AS v{PROBES} ORDER BY v",
            expected_rows=((0,), (0,), (1,), (1,)),
        ),
        MembershipTestCase(
            description="a declaration still needs an explicit allowance and reports it",
            sql="SELECT 2 NOT IN (SELECT declared_id FROM orders) AS v",
            allow={"not_in_nullable": True},
            differences=("not_in_nullable",),
            expected_rows=((None,),),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_column_proofs_when_converting_not_in_then_only_checked_outputs_are_trusted(
    test_case: MembershipTestCase,
) -> None:
    options: ConvertOptions = replace(MEMBERSHIP_OPTIONS, allow=test_case.allow)
    conversion: Conversion = sqlbabel.convert(sql=test_case.sql, options=options)
    assert conversion.converted, conversion.rendered
    assert (
        tuple(use["name"] for use in conversion.report["known_differences"])
        == test_case.differences
    )
    with duckdb.connect() as connection:
        connection.execute(
            "CREATE TABLE orders(checked_id INTEGER, declared_id INTEGER, unknown_id INTEGER)"
        )
        connection.execute("INSERT INTO orders VALUES (1, 1, 1), (1, NULL, NULL)")
        assert tuple(connection.execute(conversion.sql).fetchall()) == test_case.expected_rows


@pytest.mark.parametrize(
    "test_case",
    (
        MembershipRefusalTestCase(
            description="a declaration alone needs the nullable NOT IN allowance",
            sql="SELECT 2 NOT IN (SELECT declared_id FROM orders) AS v",
            expected_refusal=(
                "a NOT NULL declaration alone does not prove the subquery excludes NULLs. "
                "Allow `not_in_nullable` only if you accept that DuckDB may return rows "
                "when Snowflake would reject the query"
            ),
        ),
        MembershipRefusalTestCase(
            description="the declaration is not proof even after filtering NULLs",
            sql="WITH ids AS (SELECT declared_id AS id FROM orders WHERE declared_id IS NOT NULL) "
            f"SELECT column1 AS v{PROBES} WHERE {PAIRED}",
            expected_refusal="2031",
        ),
        MembershipRefusalTestCase(
            description="comma joins discard the same proof as explicit cross joins",
            sql="SELECT 2 NOT IN (SELECT a.checked_id FROM orders a, orders b) AS v",
            expected_refusal="2031",
        ),
        MembershipRefusalTestCase(
            description="a correlated read cannot inherit proof from a comma join",
            sql="SELECT 2 NOT IN (SELECT a.checked_id) AS v FROM orders a, orders b",
            expected_refusal="2031",
        ),
        MembershipRefusalTestCase(
            description="an outer join can introduce NULL on the checked side",
            sql="SELECT 2 NOT IN (SELECT b.checked_id FROM orders a LEFT JOIN orders b "
            "ON a.declared_id = b.checked_id) AS v",
            expected_refusal="2031",
        ),
        MembershipRefusalTestCase(
            description="a correlated read sees the nullable side of the outer join",
            sql="SELECT 2 NOT IN (SELECT b.checked_id) AS v FROM orders a LEFT JOIN orders b "
            "ON a.declared_id = b.checked_id",
            expected_refusal="2031",
        ),
        MembershipRefusalTestCase(
            description="a later join condition sees the earlier nullable side",
            sql="SELECT a.checked_id FROM orders a LEFT JOIN orders b ON a.declared_id = b.checked_id "
            "JOIN orders c ON a.checked_id = c.checked_id AND CASE WHEN 2 NOT IN "
            "(SELECT b.checked_id) THEN TRUE ELSE FALSE END",
            expected_refusal="2031",
        ),
        MembershipRefusalTestCase(
            description="a correlated read cannot use the grouped input proof",
            sql="SELECT 2 NOT IN (SELECT o.checked_id) AS v FROM orders o GROUP BY o.checked_id",
            expected_refusal="2031",
        ),
        MembershipRefusalTestCase(
            description="grouping discards the input proof",
            sql="SELECT 2 NOT IN (SELECT checked_id FROM orders GROUP BY checked_id) AS v",
            expected_refusal="2031",
        ),
        MembershipRefusalTestCase(
            description="an expression returning NULL cannot inherit proof",
            sql="SELECT 2 NOT IN (SELECT NULLIF(checked_id, 1) FROM orders) AS v",
            expected_refusal="2031",
        ),
        MembershipRefusalTestCase(
            description="allowing nullable inputs does not allow a constant set branch",
            sql="SELECT 2 NOT IN (SELECT checked_id FROM orders UNION ALL SELECT 1) AS v",
            allow={"not_in_nullable": True},
            expected_refusal="branch without FROM",
        ),
        MembershipRefusalTestCase(
            description="even a checked column cannot make a direct paired projection safe",
            sql=f"WITH ids AS (SELECT checked_id AS id FROM orders) SELECT ({PAIRED}) AS v{PROBES}",
            allow={"all": True},
            expected_refusal="FALSE",
        ),
        MembershipRefusalTestCase(
            description="a named veto retains the nullable refusal for an unknown column",
            sql="SELECT 2 NOT IN (SELECT unknown_id FROM orders) AS v",
            allow={"all": True, "not_in_nullable": False},
            expected_refusal="2031",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_insufficient_proof_when_converting_not_in_then_the_guard_still_refuses(
    test_case: MembershipRefusalTestCase,
) -> None:
    options: ConvertOptions = replace(MEMBERSHIP_OPTIONS, allow=test_case.allow)
    conversion: Conversion = sqlbabel.convert(sql=test_case.sql, options=options)
    assert not conversion.converted
    assert test_case.expected_refusal in conversion.rendered


@pytest.mark.parametrize(
    "test_case",
    (
        AllowTestCase(
            description="all allows a difference refused by default",
            options=ConvertOptions(no_config=True, schema=SCHEMA, allow={"all": True}),
            expected_converted=True,
            expected_help=None,
            expected_allowed_by="the allow option",
        ),
        AllowTestCase(
            description="a named refusal wins over all",
            options=ConvertOptions(
                no_config=True, schema=SCHEMA, allow={"hash": False, "all": True}
            ),
            expected_converted=False,
            expected_help="hash = false under the allow option refuses it",
            expected_allowed_by=None,
        ),
        AllowTestCase(
            description="refused by default, help names the configuration's [allow]",
            options=ConvertOptions(no_config=True, schema=SCHEMA),
            expected_converted=False,
            expected_help=(
                "allow it with hash = true under [allow] in a sqlbabel.toml in the project folder; "
                "`sqlbabel explain hash` says when it is safe"
            ),
            expected_allowed_by=None,
        ),
        AllowTestCase(
            description="refused by default, help names where the caller keeps allowances",
            options=ConvertOptions(
                no_config=True,
                schema=SCHEMA,
                allow_location="[testing.local] allow in project.toml",
            ),
            expected_converted=False,
            expected_help=(
                "allow it with hash = true under [testing.local] allow in project.toml; "
                "`sqlbabel explain hash` says when it is safe"
            ),
            expected_allowed_by=None,
        ),
        AllowTestCase(
            description="the caller's allowance converts it, allowed by where it is kept",
            options=ConvertOptions(
                no_config=True,
                schema=SCHEMA,
                allow={"hash": True},
                allow_location="[testing.local] allow in project.toml",
            ),
            expected_converted=True,
            expected_help=None,
            expected_allowed_by="[testing.local] allow in project.toml",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_allowances_when_converting_then_they_apply_and_help_names_where_they_are_kept(
    test_case: AllowTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(sql=HASHED, options=test_case.options)
    helps: tuple[str | None, ...] = tuple(found.help for found in conversion.diagnostics)
    allowed_by: dict[str, object] = {
        use["name"]: use["allowed_by"] for use in conversion.report["known_differences"]
    }

    assert conversion.converted is test_case.expected_converted
    assert helps == tuple(filter(None, (test_case.expected_help,)))
    assert allowed_by.get("hash") == test_case.expected_allowed_by


@pytest.mark.parametrize(
    "test_case",
    (
        ConfiguredAllowTestCase(
            description="the caller's refusal overrides the configuration's allowance",
            config_text="[allow]\nhash = true\n",
            options=ConvertOptions(
                schema=SCHEMA,
                allow={"hash": False},
                allow_location="[testing.local] allow in project.toml",
            ),
            expected_helps=("hash = false under [testing.local] allow in project.toml refuses it",),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_configuration_when_the_caller_allows_over_it_then_the_caller_wins(
    test_case: ConfiguredAllowTestCase, tmp_path: Path
) -> None:
    config: Path = tmp_path / "sqlbabel.toml"
    config.write_text(test_case.config_text)

    conversion: Conversion = sqlbabel.convert(
        sql=HASHED, options=replace(test_case.options, config=config)
    )

    assert tuple(found.help for found in conversion.diagnostics) == test_case.expected_helps


@pytest.mark.parametrize(
    "test_case",
    (
        BoundSqliteTestCase(
            description="a ? query, its text value bound",
            statements=(("SELECT ? || 'b' AS r, typeof(?1) AS t", ("a",)),),
            bindings={"?1": "'a'"},
            expected_rows=[("ab", "text")],
        ),
        BoundSqliteTestCase(
            description="?N in an INSERT, then an UPDATE ... RETURNING, an integer and a real bound",
            statements=(
                ("CREATE TABLE t(a INTEGER, b REAL)", ()),
                ("INSERT INTO t VALUES (?1, ?2)", (7, 2.5)),
                ("UPDATE t SET a = a / 2 + ?1 WHERE b = ?2 RETURNING a, b", (7, 2.5)),
            ),
            bindings={"?1": "7", "?2": "2.5"},
            expected_rows=[(10, 2.5)],
        ),
        BoundSqliteTestCase(
            description=":name in an INSERT ... RETURNING, a negative integer and NULL bound",
            statements=(
                ("CREATE TABLE t(a INTEGER, b TEXT)", ()),
                (
                    "INSERT INTO t VALUES (:a, :b) RETURNING a * 2 AS c, b IS NULL AS n",
                    {"a": -3, "b": None},
                ),
            ),
            bindings={":a": "-3", ":b": "NULL"},
            expected_rows=[(-6, 1)],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_sqlite_with_bound_parameters_when_converted_then_duckdb_returns_sqlites_rows(
    test_case: BoundSqliteTestCase,
) -> None:
    script: str = ";\n".join(statement for statement, _ in test_case.statements)
    conversion: Conversion = sqlbabel.convert(
        sql=script,
        options=ConvertOptions(no_config=True, dialect="sqlite", bindings=test_case.bindings),
    )
    assert conversion.converted, conversion.rendered
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    assert typed(sqlite_rows(test_case.statements)) == typed(test_case.expected_rows)
    assert typed(connection.execute(conversion.sql).fetchall()) == typed(test_case.expected_rows)


#: Four relations whose joins DuckDB plans as a LEFT nested-loop join over a RIGHT hash join that
#: keeps a text dictionary, the plan of DuckDB issue 27205.
JOIN_KEY_SCHEMA: dict[str, list[list[str]]] = {
    "DIM": [["D_SK", "NUMBER(38,0)"], ["D_NAME", "VARCHAR"]],
    "INV": [
        ["INV_DATE_SK", "NUMBER(38,0)"],
        ["INV_ITEM_SK", "NUMBER(38,0)"],
        ["INV_CODE", "VARCHAR"],
    ],
    "FACT": [["ITEM_SK", "NUMBER(38,0)"], ["SOLD_DATE_SK", "NUMBER(38,0)"], ["Q", "NUMBER(38,0)"]],
    "RET": [["R_ITEM_SK", "NUMBER(38,0)"], ["R_DATE_SK", "NUMBER(38,0)"]],
}
JOIN_KEY_TABLES: str = """
CREATE TABLE dim AS SELECT CAST(range AS DECIMAL(38,0)) AS d_sk, 'day_' || range AS d_name FROM range(400);
CREATE TABLE inv AS SELECT CAST(range % 400 AS DECIMAL(38,0)) AS inv_date_sk,
  CAST(range % 1000 AS DECIMAL(38,0)) AS inv_item_sk, CAST(range % 1000 AS VARCHAR) AS inv_code FROM range(3000);
CREATE TABLE fact AS SELECT CAST(range % 1000 AS DECIMAL(38,0)) AS item_sk,
  CAST(range % 400 AS DECIMAL(38,0)) AS sold_date_sk, CAST(range % 50 AS DECIMAL(38,0)) AS q FROM range(10000);
CREATE TABLE ret AS SELECT CAST(range % 1000 AS DECIMAL(38,0)) AS r_item_sk,
  CAST((range * 7) % 400 AS DECIMAL(38,0)) AS r_date_sk FROM range(1500);
"""
JOIN_KEY_QUERY: str = (
    "SELECT d.d_name, f.q FROM inv i JOIN dim d ON i.inv_date_sk = d.d_sk "
    "LEFT JOIN fact f ON i.inv_item_sk = f.item_sk AND f.sold_date_sk = i.inv_date_sk "
    "LEFT JOIN ret r ON {condition} ORDER BY 1, 2 LIMIT 2"
)


@pytest.mark.parametrize(
    "test_case",
    (
        JoinKeyTestCase(
            description="the text key on the left",
            condition="i.inv_code = r.r_item_sk",
            expected_rows=[("day_0", Decimal(0)), ("day_0", Decimal(0))],
        ),
        JoinKeyTestCase(
            description="the text key on the right",
            condition="r.r_item_sk = i.inv_code",
            expected_rows=[("day_0", Decimal(0)), ("day_0", Decimal(0))],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_text_key_joined_to_a_number_when_converted_then_duckdb_runs_the_join(
    test_case: JoinKeyTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=JOIN_KEY_QUERY.format(condition=test_case.condition),
        options=ConvertOptions(no_config=True, schema=JOIN_KEY_SCHEMA),
    )
    assert conversion.converted, conversion.rendered
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    connection.execute(JOIN_KEY_TABLES)
    assert typed(connection.execute(conversion.sql).fetchall()) == typed(test_case.expected_rows)


#: Relations whose text and NUMBER columns meet in join conditions beside other conjuncts.
JOIN_GUARD_SCHEMA: dict[str, list[list[str]]] = {
    "A": [["S", "VARCHAR"], ["T", "VARCHAR"]],
    "B": [["N", "NUMBER(10,0)"]],
    "O": [["N", "NUMBER(10,0)"]],
    "C": [["S", "VARCHAR"]],
}


@pytest.mark.parametrize(
    "test_case",
    (
        JoinRaiseTestCase(
            description="a conjunct beside a key that may raise still raises where no key matches",
            sql="SELECT a.s FROM a JOIN b ON a.s = b.n AND a.t = 7",
            tables="CREATE TABLE a AS SELECT '2' AS s, 'abc' AS t; "
            "CREATE TABLE b AS SELECT CAST(1 AS DECIMAL(10,0)) AS n;",
            expected_error="100038",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_raising_conjunct_beside_a_join_key_when_converted_then_it_still_raises(
    test_case: JoinRaiseTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=test_case.sql,
        options=ConvertOptions(no_config=True, schema=JOIN_GUARD_SCHEMA),
    )
    assert conversion.converted, conversion.rendered
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    connection.execute(test_case.tables)
    with pytest.raises(duckdb.Error, match=test_case.expected_error):
        connection.execute(conversion.sql).fetchall()


@pytest.mark.parametrize(
    "test_case",
    (
        JoinGuardTestCase(
            description="an outer column spelled like an inner alias is no key and keeps its guard",
            sql="SELECT (SELECT COUNT(*) FROM c AS a LEFT JOIN c AS d ON d.s = n) AS k FROM o AS a",
            tables="CREATE TABLE o AS SELECT CAST(NULL AS DECIMAL(10,0)) AS n; "
            "CREATE TABLE c AS SELECT 'abc' AS s;",
            expected_rows=[(Decimal(1),)],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_outer_column_in_a_join_condition_when_converted_then_it_keeps_its_guard(
    test_case: JoinGuardTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=test_case.sql,
        options=ConvertOptions(no_config=True, schema=JOIN_GUARD_SCHEMA),
    )
    assert conversion.converted, conversion.rendered
    connection: duckdb.DuckDBPyConnection = duckdb.connect()
    connection.execute(test_case.tables)
    assert typed(connection.execute(conversion.sql).fetchall()) == typed(test_case.expected_rows)


@pytest.mark.parametrize(
    "test_case",
    (
        AverageTestCase(
            description="decimal quotient", tail="", expected_rows=[(Decimal("1.87500000"),)]
        ),
        AverageTestCase(
            description="all null", tail="WHERE column1 IS NULL", expected_rows=[(None,)]
        ),
        AverageTestCase(description="empty", tail="WHERE FALSE", expected_rows=[(None,)]),
        AverageTestCase(
            description="grouped",
            tail="GROUP BY column1 IS NULL ORDER BY a NULLS LAST",
            expected_rows=[(Decimal("1.87500000"),), (None,)],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_conditional_decimal_average_when_executed_then_bind_aggregates_before_lambdas(
    test_case: AverageTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=f"""SELECT AVG(CASE WHEN column1 IS NOT NULL THEN TO_NUMBER(column1,10,2) END) AS a
                FROM VALUES ('1.25'),('2.50'),(NULL) {test_case.tail}""",
        options=ConvertOptions(no_config=True),
    )
    assert conversion.converted, conversion.rendered
    with duckdb.connect() as connection:
        for macro in conversion.macros:
            connection.execute(macro)
        rows: list[tuple[Decimal | None]] = connection.execute(conversion.sql).fetchall()
        assert rows == test_case.expected_rows
        assert all(value is None or value.as_tuple().exponent == -8 for (value,) in rows)


@pytest.mark.parametrize(
    "test_case",
    (
        VariantTestCase(
            description="first value keeps the winning object's float",
            sql="WITH d AS (SELECT OBJECT_CONSTRUCT_KEEP_NULL('x',column1::FLOAT) AS doc, "
            "column2 AS seq FROM VALUES (1.5,1),(2.5,2) QUALIFY ROW_NUMBER() OVER "
            "(ORDER BY seq DESC)=1) SELECT TO_JSON(FIRST_VALUE(doc) IGNORE NULLS OVER "
            "(ORDER BY seq)) AS v FROM d",
            expected_rows=[('{"x":2.500000000000000e+00}',)],
        ),
        VariantTestCase(
            description="both held array branches retain float text",
            sql="SELECT TO_JSON(IFF(column1,ARRAY_CONSTRUCT(1.5::FLOAT),"
            "ARRAY_CONSTRUCT(2.5::FLOAT))) AS v FROM VALUES (TRUE),(FALSE) ORDER BY v",
            expected_rows=[("[1.500000000000000e+00]",), ("[2.500000000000000e+00]",)],
        ),
        VariantTestCase(
            description="only string leaves take the proven date type",
            sql="WITH d AS (SELECT OBJECT_CONSTRUCT('day',column1::DATE,'n',7) AS doc, "
            "column2 AS id FROM VALUES ('2025-01-02',1),('2025-01-03',2)) "
            "SELECT TYPEOF(MAX_BY(doc,id):day) AS a, TYPEOF(MIN_BY(doc,id):n) AS b, "
            "TYPEOF(MAX_BY(doc,id):missing) AS c, "
            "TYPEOF((ARRAY_AGG(doc) WITHIN GROUP (ORDER BY id))[0]:day) AS d FROM d",
            expected_rows=[("DATE", "INTEGER", None, "DATE")],
        ),
        VariantTestCase(
            description="a projected compact array can be empty",
            sql="WITH d AS (SELECT ARRAY_CONSTRUCT_COMPACT(column1,column2) AS xs "
            "FROM VALUES ('x',NULL),(NULL,NULL)) SELECT TO_JSON(NULLIF(xs,ARRAY_CONSTRUCT())) "
            "AS v FROM d ORDER BY v NULLS LAST",
            expected_rows=[('["x"]',), (None,)],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_variant_consumers_when_executed_then_leaf_types_survive(
    test_case: VariantTestCase,
) -> None:
    conversion: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=ConvertOptions(no_config=True)
    )
    assert conversion.converted, conversion.rendered
    with duckdb.connect() as connection:
        for macro in conversion.macros:
            connection.execute(macro)
        assert connection.execute(conversion.sql).fetchall() == test_case.expected_rows


@pytest.mark.parametrize(
    "test_case",
    (
        VariantTestCase(
            description="flattening a projected array skips undefined but keeps JSON null",
            sql="WITH d AS (SELECT ARRAY_CONSTRUCT(1,NULL,PARSE_JSON('null'),4) AS xs) "
            "SELECT f.index AS pos, TYPEOF(f.value) AS kind FROM d, "
            "LATERAL FLATTEN(INPUT=>d.xs) f ORDER BY pos",
            expected_rows=[(0, "INTEGER"), (2, "NULL_VALUE"), (3, "INTEGER")],
        ),
        VariantTestCase(
            description="mixed-case table and function names skip the leading hole",
            sql="SELECT f.index AS pos FROM TaBlE(fLaTtEn(input=>Array_Construct(NULL,2))) f",
            expected_rows=[(1,)],
        ),
        VariantTestCase(
            description="lowercase projected constructors preserve sparse indices",
            sql="WITH d AS (SELECT array_construct(NULL,2) AS xs) "
            "SELECT f.index AS pos FROM d, LATERAL flatten(input=>d.xs) f",
            expected_rows=[(1,)],
        ),
        VariantTestCase(
            description="standalone flatten retains paths after consecutive holes",
            sql="SELECT f.index AS pos, f.path AS p, f.key AS k, TO_JSON(f.value) AS j "
            "FROM TABLE(FLATTEN(INPUT=>ARRAY_CONSTRUCT(NULL,'undefined',NULL,NULL,'x',NULL))) f "
            "ORDER BY pos",
            expected_rows=[(1, "[1]", None, '"undefined"'), (4, "[4]", None, '"x"')],
        ),
        VariantTestCase(
            description="outer flatten yields a single placeholder when every position is undefined",
            sql="WITH d AS (SELECT ARRAY_CONSTRUCT(NULL,NULL) AS xs) "
            "SELECT f.index AS pos, f.path AS p, TYPEOF(f.value) AS kind FROM d, "
            "LATERAL FLATTEN(INPUT=>d.xs,OUTER=>TRUE) f",
            expected_rows=[(None, "", None)],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_sparse_arrays_when_flattened_then_only_defined_entries_survive(
    test_case: VariantTestCase,
) -> None:
    name = "array_undefined_as_null"
    for allow in ({}, {name: True}, {"all": True}, {"all": True, name: False}):
        conversion: Conversion = sqlbabel.convert(
            sql=test_case.sql, options=ConvertOptions(no_config=True, allow=allow)
        )
        assert conversion.converted, conversion.rendered
        assert name not in {use["name"] for use in conversion.report["known_differences"]}
        with duckdb.connect() as connection:
            for macro in conversion.macros:
                connection.execute(macro)
            assert connection.execute(conversion.sql).fetchall() == test_case.expected_rows
    strict: Conversion = sqlbabel.convert(
        sql=test_case.sql, options=ConvertOptions(no_config=True, strict=True)
    )
    assert not strict.converted
    assert "SBL0008" in strict.rendered


@pytest.mark.parametrize(
    "test_case",
    (
        VariantTestCase(
            description="reading the original array still requires permission to replace undefined",
            sql="WITH d AS (SELECT ARRAY_CONSTRUCT(1,NULL,PARSE_JSON('null'),4) AS xs) "
            "SELECT f.index AS pos, TYPEOF(f.value) AS kind FROM d, "
            "LATERAL FLATTEN(INPUT=>d.xs) f WHERE ARRAY_SIZE(f.this)=4 ORDER BY pos",
            expected_rows=[(0, "INTEGER"), (1, "NULL_VALUE"), (2, "NULL_VALUE"), (3, "INTEGER")],
            difference="array_undefined_as_null",
            guard="json_fidelity",
        ),
        VariantTestCase(
            description="a timestamp next to a label only loses digits when allowed",
            sql="WITH d AS (SELECT OBJECT_CONSTRUCT('t','2025-01-02 01:02:03.123456'::"
            "TIMESTAMP_NTZ,'label','x')::VARIANT AS v) SELECT v:label::VARCHAR AS label, "
            "TO_JSON(v:t) AS rendered FROM d",
            expected_rows=[("x", '"2025-01-02 01:02:03.123"')],
            difference="variant_timestamp_millis",
            guard="variant_typed_values",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_variant_consumers_when_executed_then_only_allowed_changes_reach_rows(
    test_case: VariantTestCase,
) -> None:
    name: str = test_case.difference
    for allow in ({name: True}, {"all": True}):
        conversion: Conversion = sqlbabel.convert(
            sql=test_case.sql, options=ConvertOptions(no_config=True, allow=allow)
        )
        assert conversion.converted, conversion.rendered
        assert name in {use["name"] for use in conversion.report["known_differences"]}
        with duckdb.connect() as connection:
            for macro in conversion.macros:
                connection.execute(macro)
            assert connection.execute(conversion.sql).fetchall() == test_case.expected_rows
    for allow in ({}, {"all": True, name: False}):
        conversion = sqlbabel.convert(
            sql=test_case.sql, options=ConvertOptions(no_config=True, allow=allow)
        )
        assert conversion.converted, conversion.rendered
        assert name not in {use["name"] for use in conversion.report["known_differences"]}
        with duckdb.connect() as connection:
            for macro in conversion.macros:
                connection.execute(macro)
            with pytest.raises(duckdb.Error, match=test_case.guard):
                connection.execute(conversion.sql).fetchall()
