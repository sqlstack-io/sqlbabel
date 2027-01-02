# DuckDB translation results measure

This catalogue counts **forms over an inline fixture**. It does not measure statements over declared tables.

Measure DuckDB queries separately for BigQuery and Databricks against `coverage/syntax-duckdb`.
Both targets use the same source cases, links and obligations. Each has its own recordings,
limits and baseline. See `coverage/translation/README.md` for the form states.

## Databricks

Run `make verify-duckdb-databricks` offline with the pinned evidence. The report in
`target/translation-results-duckdb-databricks.json` counts each case reference once, checks
its repeat separately and compares floats exactly. No BigQuery exclusions or allowances apply.
The policy uses ANSI mode, UTC and binary collation. The recordings are under
`convert/duckdb/databricks` and the baseline is in `databricks/results-baseline.json`.

When a form has no direct result, `databricks/reviews/results.toml` cites refused translation
cases or a DuckDB syntax example. The check reproduces each first refusal. These forms remain
unmeasured and in the denominator. A refusal on a syntax example proves no result equivalence.

## BigQuery inputs

- Recorded statements: every case under the pinned evidence's `convert/duckdb/cases/`. This
  measure runs the other way from the others: the case is DuckDB SQL, which DuckDB runs for the
  expected rows, and the recording is BigQuery's answer to the case's conversion to BigQuery SQL.
  A recording is named by the SHA-256 of `sqlbabel-reverse/1`, the case reference and the
  converted SQL, so a changed conversion has no recording until it is recorded again. BigQuery
  ran each statement through the jobs API in the US location with GoogleSQL, the time zone UTC
  and `maximumBytesBilled` 0 (`bigquery-default-v1` in `crates/sqlbabel-policy/policy-duckdb.toml`).
  Every case reads its input from a `UNION ALL` of one-row `SELECT`s of typed constants
  (`WITH input AS (…)`), which scans no table. An effect case (DDL and DML) runs alone in a scratch
  dataset `main`, DuckDB's default schema, which the recorder creates for the case and drops after
  it; a case whose dataset, or a schema it creates, already exists is not run. Each statement may
  bill 10 MB for each table BigQuery's dry run says it reads, and each probe 10 MB, within 2 GB a
  session. The session's settings are in
  `convert/duckdb/session_defaults.json`; a shuffled sample ran again under
  `convert/duckdb/repeats/` and agrees with the first pass. `sqlbabel verify --evidence
  crates/sqlbabel-policy/policy-duckdb.toml --translation-statements FILE` runs the DuckDB side
  and compares.
- Result types: a BigQuery column equals a DuckDB column of the same type: INT64 and any DuckDB
  integer up to UBIGINT, INT64 and DECIMAL(38,0) (how DuckDB returns HUGEINT; BigQuery raises
  beyond INT64's range, so equal results stay exact), FLOAT64 and DOUBLE, NUMERIC and a DECIMAL
  with at most 9 fractional and 29 integer digits, BOOL and BOOLEAN, STRING and VARCHAR, BYTES
  and BLOB, DATE and DATE, DATETIME and TIMESTAMP, TIME and TIME, TIMESTAMP and TIMESTAMPTZ,
  INTERVAL and INTERVAL. A DuckDB NULL with no type equals BigQuery's INT64 NULL. Any other
  DuckDB result type, such as LIST or STRUCT, equals no BigQuery column, so a statement returning one cannot match.
  Floats compare exactly (`float_ulps` 0); conversion
  refuses `cbrt`, whose BigQuery counterpart is not within 1 ulp on every platform, and `ROUND`
  of a DOUBLE to negative digits, where DuckDB returns -0.0 for a negative value that rounds to
  zero and BigQuery returns 0.0 for some, such as `ROUND(-0.4, -1)`.
- `form-links.toml`: how operators, clauses, casts, lexical spellings and the query shell link to
  forms. Function calls link by name.
- `not-translatable.toml`: groups of forms with no BigQuery equivalent, each form with its own
  reason, signed off in `reviews/results.toml`.
- `declared-refusals.toml`: statements whose converted SQL raises on BigQuery where DuckDB
  returned rows, grouped by divergence (`[[declared]]`): a FLOAT64 overflow or domain error, text
  BigQuery's CAST does not read, and an integer past INT64. BigQuery's error must match the
  divergence's `native_errors` in the policy. A signed-off group sets its statements aside, and an
  obligation citing only its statements is a declared refusal, so its form never reads as strict.
- `obligations/<family>.toml`: one obligation per generated type combination and NULL-argument case
  of a live catalogue form, written from the cases' tags by
  `scripts/build_translation_obligations_duckdb.py`; `make translation-files` fails when a
  committed file differs from its build.
- `retired-obligations.toml`: withdrawn obligation ids; empty so far.
- `results-baseline.json`: every statement's outcome and every form's state, as the checker last
  measured them.

## Commands

```sh
make translation-files
uv run python -m scripts.build_translation_obligations_duckdb --cases <pinned>/convert/duckdb/cases
sqlbabel verify --evidence crates/sqlbabel-policy/policy-duckdb.toml --cases <pinned>/convert/duckdb/cases \
  --results <pinned>/convert/duckdb/results --translation-statements target/translation-statements-duckdb.json
syntax-coverage results target/translation-statements-duckdb.json --root coverage/syntax-duckdb \
  --evidence <pinned>/syntax/duckdb --cases <pinned>/convert/duckdb/cases \
  --policy crates/sqlbabel-policy/policy-duckdb.toml --write-baseline
```
