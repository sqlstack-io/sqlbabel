# BigQuery translation results measure

This catalogue counts **forms over an inline fixture**. It does not measure statements over declared tables.

How much documented BigQuery syntax SQLBabel translates to DuckDB with results matching BigQuery,
measured over the syntax catalogue in `coverage/syntax-bigquery`. The files, outcomes, form states
and figures are the ones `coverage/translation/README.md` describes for Snowflake; this file lists
only what differs.

## Inputs

- Recording costs: query cases use typed constants and a zero-byte billing limit. Effect cases
  use a scratch dataset and can incur charges. The recorder caps each statement at 10 MiB for
  one table or 20 MiB for two, and each before or after probe at 20 MiB. These are per-job
  limits. Replaying the pinned cases on DuckDB does not submit jobs to BigQuery.
- Recorded statements: `convert/bigquery/cases/` holds the inputs and `convert/bigquery/results/`
  holds the recorded rows, errors and effects. The session settings are in
  `convert/bigquery/session_defaults.json`. The measure links a statement to forms using its
  own SQL, excluding the input fixture. A form can be `unmeasured` even with recordings if
  signed refusal groups set aside every linked statement.
- Result types: a result column equals a DuckDB column of the same type: INT64 and BIGINT, FLOAT64
  and DOUBLE, NUMERIC and DECIMAL(38,9), BOOL and BOOLEAN, STRING and VARCHAR, BYTES and BLOB,
  DATE and DATE, DATETIME and TIMESTAMP, TIME and TIME, TIMESTAMP and TIMESTAMPTZ, INTERVAL and
  INTERVAL, its months, days and microseconds compared one by one, and an ARRAY of these types and
  its DuckDB list, element by element in order. BigQuery returns a NULL array in a result as an
  empty one, and the converted SQL writes it so. DATE, DATETIME and TIMESTAMP ranges compare
  by their bounds. The importer rejects cells it cannot read.
- Floating-point results compare exactly by default. Only FLOAT64 columns that depend on the
  statistical aggregates listed under `float_aggregate_order` can differ by up to 16 units in
  the last place. The measure reports these matches separately from exact matches.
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
  committed file differs from its build. When a type case raises, the obligation also cites
  any recorded type cases that return rows for the same form, query and input columns.
- `retired-obligations.toml`: withdrawn obligation IDs and the reason for each withdrawal.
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
