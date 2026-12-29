# ClickHouse translation results measure

This catalogue counts **forms over an inline fixture**. It does not measure statements over declared tables.

How much documented ClickHouse syntax SQLBabel translates to DuckDB with results matching
ClickHouse, measured over the syntax catalogue in `coverage/syntax-clickhouse`. The files, outcomes,
form states and figures are the ones `coverage/translation/README.md` describes for Snowflake; this
file lists only what differs.

## Inputs

- Recorded statements: every case under the pinned evidence's `convert/clickhouse/cases/`, with the
  rows ClickHouse 26.1.12.23 returned for it, each statement sent alone over HTTP to a server with
  its default settings in UTC (`clickhouse-default-v1` in
  `crates/sqlbabel-policy/policy-clickhouse.toml`). Only output settings go with a statement:
  `JSONCompactEachRowWithNamesAndTypes` with 64-bit integers, floats, decimals and denormals quoted,
  and date times in ISO form (`YYYY-MM-DDThh:mm:ss[.f]Z`, the instant in UTC), so every cell is the
  server's own text. The settings a result depends on are read from a fresh
  session into `convert/clickhouse/session_defaults.json` and must equal the profile's pins. Each
  statement was recorded twice in shuffled orders; the second pass is under
  `convert/clickhouse/repeats/` and agrees with the first. `sqlbabel verify --evidence
  crates/sqlbabel-policy/policy-clickhouse.toml --translation-statements FILE` replays them on
  DuckDB. A statement's constructs come from the case's own query, not from the input fixture every
  case shares (`WITH input AS (SELECT * FROM values('ordinal UInt32, …', …))`).
- Result types: a column's type is stored as the profile reads it, `Nullable(...)` and
  `LowCardinality(...)` dropped, upper case without spaces, a `'UTC'` zone dropped, so
  `Nullable(Decimal(9, 2))` is `DECIMAL(9,2)`. A DateTime or DateTime64 in another zone keeps its
  zone, `DATETIME('ASIA/KOLKATA')`, and is stored as its instant; the policy equates only
  Asia/Kolkata's with DuckDB's TIMESTAMPTZ. A result whose type the profile cannot read (Int256,
  BFloat16, Time, Interval, arrays, tuples, maps and variants), whose value its type's decoding does
  not hold (a UInt128 beyond 38 digits) or whose text is not UTF-8 is not imported, and its case stays pending; every such case is refused by the conversion. The
  journal lines of the ones recorded are under the evidence's `convert/clickhouse/unimported/`.
- A refused input fixture names no construct of the measured query, so it counts against every
  form its statement links to, the SELECT shell and ORDER BY included.
- `form-links.toml`: how operators, clauses, casts, lexical spellings and the query shell link to
  forms. Function calls link by name. Spelling keys come from ClickHouse's own lexer: `=` and `==`,
  `!=` and `<>`, `<=>` and IS NOT DISTINCT FROM, `[GLOBAL] [NOT] IN`, `[NOT] LIKE`, `ILIKE` and
  `[NOT] BETWEEN`, ALL and ANY before a subquery, `tuple(...)` and `(..., ...)`, and each kind of
  literal. A cast links to each type form that documents its type's name as a whole spelling.
- `not-translatable.toml`: four groups, each waiting for its sign-off in `reviews/results.toml`.
  Local file, SQLite and lake readers, plain CREATE TABLE and views, SHOW TABLES, COLUMNS and
  DATABASES, TTL and data-changing ALTERs are in no group and count.
- `obligations/<family>.toml`: one obligation per generated type combination and NULL-argument
  case of a live catalogue form, written from the cases' tags by
  `scripts/build_translation_obligations_clickhouse.py`; `make translation-files` fails when a
  committed file differs from its build. Boundary cases are not cited; the report lists them as
  uncited.
- `retired-obligations.toml`: empty.
- `results-baseline.json`: every statement's outcome and every form's state, as the checker last
  measured them.

## Commands

```sh
make translation-files
uv run python -m scripts.build_translation_obligations_clickhouse --cases <pinned>/convert/clickhouse/cases
sqlbabel verify --evidence crates/sqlbabel-policy/policy-clickhouse.toml --cases <pinned>/convert/clickhouse/cases \
  --results <pinned>/convert/clickhouse/results --translation-statements target/translation-statements-clickhouse.json
syntax-coverage results target/translation-statements-clickhouse.json --root coverage/syntax-clickhouse \
  --evidence <pinned>/syntax/clickhouse --cases <pinned>/convert/clickhouse/cases --write-baseline
```
