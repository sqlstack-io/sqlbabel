# BigQuery translation results measure

How much documented BigQuery syntax SQLBabel translates to DuckDB with results matching BigQuery,
measured over the syntax catalogue in `coverage/syntax-bigquery`. The files, outcomes, form states
and figures are the ones `coverage/translation/README.md` describes for Snowflake; this file lists
only what differs.

## Inputs

- Recorded statements: every case under the pinned evidence's `convert/bigquery/cases/`, with the
  rows BigQuery returned for it, run through the jobs API in the US location with GoogleSQL, the
  time zone UTC and `maximumBytesBilled` 0, so no recorded statement billed a byte
  (`bigquery-default-v1` in `crates/sqlbabel-policy/policy-bigquery.toml`). Every case reads its
  input from a `UNION ALL` of one-row `SELECT`s of typed constants (`WITH input AS (…)`), which
  scans no table. The session's settings are in `convert/bigquery/session_defaults.json`. The
  statements ran in a shuffled order; a shuffled sample ran again under `convert/bigquery/repeats/`
  and agrees with the first pass. `sqlbabel verify --evidence crates/sqlbabel-policy/policy-bigquery.toml
  --translation-statements FILE` replays them on DuckDB. A statement's constructs come from the
  case's own query, not from the input fixture every case shares. A statement the BigQuery parser
  cannot read links to no form.
- Result types: a result column equals a DuckDB column of the same type: INT64 and BIGINT, FLOAT64
  and DOUBLE, NUMERIC and DECIMAL(38,9), BOOL and BOOLEAN, STRING and VARCHAR, BYTES and BLOB,
  DATE and DATE, DATETIME and TIMESTAMP, TIME and TIME, TIMESTAMP and TIMESTAMPTZ, INTERVAL and
  INTERVAL, its months, days and microseconds compared one by one, and an ARRAY of these types and
  its DuckDB list, element by element in order. BigQuery returns a NULL array in a result as an
  empty one, and the converted SQL writes it so. Conversion refuses BIGNUMERIC, STRUCT, RANGE and
  any other result type, and the importer fails closed on a cell it cannot read. Floats compare
  exactly (`float_ulps` 0).
- Hand-written cases: a `*.hand.toml` case shows a difference no generated case reaches, such as a
  NUMERIC whose DuckDB result rounds differently, a character whose full case mapping DuckDB
  lacks, or an output past BigQuery's 1 MB string limit. A case tagged `error-parity` is one where
  BigQuery raises, and DuckDB must raise the same kind of error. A case with
  `expected_divergence` is the receipt for a group in `declared-refusals.toml`.
- `form-links.toml`: how operators, query clauses, joins, set operations, pipe operators,
  subqueries, casts, lexical spellings and the query shell link to forms. Function calls link by
  name, and `SAFE.` calls link to the function they qualify. A call reaches a differential privacy
  aggregate only inside `SELECT WITH DIFFERENTIAL_PRIVACY`.
- `not-translatable.toml`: groups of forms with no DuckDB equivalent, each form with its own
  reason, signed off in `reviews/results.toml`. A group whose reason is that DuckDB lacks a
  function names it in `duckdb_absent`, and the checker fails once the pinned DuckDB catalogue has
  it. The catalogue's `absent_from_source` forms are in no group and count in no figure.
- `declared-refusals.toml`: statements conversion refuses where BigQuery returned rows, grouped by
  refusal code and construct, each group with its reason and recorded receipts (`[[refused]]`),
  and statements whose converted SQL raises a declared divergence where BigQuery returned rows,
  grouped by divergence (`[[declared]]`). A signed-off group sets its statements aside, so a form
  whose other statements match counts as matching with declared refusals.
- `obligations/<family>.toml`: one obligation per generated type combination and NULL-argument case
  of a live catalogue form, written from the cases' tags by
  `scripts/build_translation_obligations_bigquery.py`; `make translation-files` fails when a
  committed file differs from its build. When a type case raises, the obligation keeps that
  case and also requires matching rows for the same form, query and input columns.
- `retired-obligations.toml`: withdrawn obligation ids; empty so far.
- `results-baseline.json`: every statement's outcome and every form's state, as the checker last
  measured them.

## Commands

```sh
make translation-files
sqlbabel pending --evidence crates/sqlbabel-policy/policy-bigquery.toml --cases <pinned>/convert/bigquery/cases \
  --results <pinned>/convert/bigquery/results --out target/pending-bigquery --hashes target/bigquery.json
uv run python -m scripts.build_translation_obligations_bigquery --cases <pinned>/convert/bigquery/cases \
  --hashes target/bigquery.json --receipts <pinned>/convert/bigquery/results
sqlbabel verify --evidence crates/sqlbabel-policy/policy-bigquery.toml --cases <pinned>/convert/bigquery/cases \
  --results <pinned>/convert/bigquery/results --translation-statements target/translation-statements-bigquery.json
syntax-coverage results target/translation-statements-bigquery.json --root coverage/syntax-bigquery \
  --evidence <pinned>/syntax/bigquery --cases <pinned>/convert/bigquery/cases --write-baseline
```
