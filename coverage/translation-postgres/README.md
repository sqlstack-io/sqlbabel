# PostgreSQL translation results measure

This catalogue counts **forms over an inline fixture**. It does not measure statements over declared tables.

How much documented PostgreSQL syntax SQLBabel translates to DuckDB with results matching
PostgreSQL, measured over the syntax catalogue in `coverage/syntax-postgres`. The files, outcomes,
form states and figures are the ones `coverage/translation/README.md` describes for Snowflake; this
file lists only what differs.

## Inputs

- Recorded statements: every case under the pinned evidence's `convert/postgres/cases/`, with the
  rows PostgreSQL 18.6 returned for it in a database created with the C collation, the session in
  UTC (`pg-default-v1` in `crates/sqlbabel-policy/policy-postgres.toml`). Each statement was recorded
  twice in shuffled orders; the second pass is under `convert/postgres/repeats/` and agrees with the
  first, except in the clock columns of the 11 cases `nondeterministic.toml` names, which the audit
  reports as exempt once the rest of their results compare exactly. `sqlbabel verify --evidence crates/sqlbabel-policy/policy-postgres.toml
  --translation-statements FILE` replays them on DuckDB. A statement's constructs come from the
  case's own query, not from the input fixture every case shares (`WITH input AS (SELECT * FROM
  (VALUES …) AS input(ordinal, …))`). A statement the PostgreSQL parser cannot read links to no form.
- `form-links.toml`: how operators, clauses, casts, lexical spellings and the query shell link to
  forms. Function calls link by name, and `argument-types.toml` sends a converted call to the
  overload its first argument's type picks, such as `length` of `text` to the string form and not
  the bytea, bit, geometry or tsvector ones; a call the converter refused links by name. Spelling keys are read with PostgreSQL's own scanner, because
  the shared tree reads several spellings as one: `E'…'`, `U&'…'` and `'…'` strings, `SOME` and `ANY`,
  `float(p)` and `real`, and every operator PostgreSQL names itself, such as `&` and `#`. An operator
  written the same way for integers and bit strings links to both forms. The scanner also keys the
  shapes the aggregate and window expression forms tell apart (a plain aggregate call, `ALL`,
  `DISTINCT` or `*`, and `OVER` a window definition or a window name), a cast's date and time type
  with or without a zone, and a typed string: one typed by a date or time type is a typed datetime
  literal, one typed by `interval` the interval literal form. It tells apart `IN`, `ANY`, `SOME`
  and `ALL` over a list from the same words over a subquery, a row on their left from a single value,
  a row comparison and `IS [NOT] DISTINCT FROM` between rows from their scalar forms, and a scalar
  subquery from a set one. The `json` and `jsonb` types and the SQL/JSON keyword calls (`JSON`,
  `JSON_SCALAR`, `JSON_SERIALIZE`, `JSON_ARRAY`, `JSON_OBJECT`) each key their own form. An
  operator whose datetime, JSON, array or geometric operand the case's input types show links to
  that type's operator form, so a refused `interval * double precision` counts against the interval
  `*`, not the `*` of numbers. Other operators link by how they are written.
  A call to a variadic function written with `VARIADIC` links to that function's form.
- Effect cases (category `effect`, tagged `effect`): DDL, DML, transaction, session and prepared
  statements, each case's statements run after its setup in a fresh database owned by an
  unprivileged role. Their result is a receipt, `<hash>.effect.json`, with each statement's outcome
  (its command tag and affected rows, or its error) and the rows of each probe before and after the
  statements, in `<hash>.p<i>.<before|after>.arrow`. Verify replays them on DuckDB with external
  access off and compares every outcome, count and probe; a case whose state does not change proves
  nothing unless it declares `unchanged`. A form in an effect family counts only an effect statement
  with a fresh receipt. Their constructs come from the statements alone, and the scanner keys which
  documented statement form each one is (`spelling:stmt_*`), its serial column types and its
  schema-qualified names, since one statement node covers several forms.
  `uncounted_statements` in the policy names `TRUNCATE TABLE`, whose command tag carries no count.
- `not-translatable.toml`: groups of forms DuckDB has no counterpart for, each leaving the
  denominator once `reviews/results.toml` signs it off. A form whose values the documentation fully
  defines without server, catalogue or storage state is emulated instead of declared. The geometric,
  network and range types are not in a group: each is a fixed algorithm DuckDB can compute, so
  their forms count as translatable.
- `obligations/<family>.toml`: one obligation per generated type-combination, NULL-argument and
  error-parity case, and per effect case, of a live catalogue form, written from the cases' tags by
  `scripts/build_translation_obligations_postgres.py`; `make translation-files` fails when a
  committed file differs from its build. A generated error-parity case whose PostgreSQL receipt
  returned rows becomes a type-combination obligation, since PostgreSQL accepted its value; a
  hand-written one keeps error parity. A rows case, in a `<form>.rows.hand.toml` file, is a
  type-combination case on values PostgreSQL accepts: a type obligation whose own case returned no
  rows cites it beside that case, for the same form and argument types and the type case's own
  query, its spacing compared only outside quoted literals and identifiers, and is then met when
  the rows case returns rows. A rows case no such obligation takes, or one a committed file cites
  alone, is its own obligation. Boundary cases are not cited; the report lists them as
  uncited. An obligation keeps the id its committed file gives it, matched by its own case; a new
  one takes its form's next number after every committed and retired id, so adding a case never
  renumbers another (`scripts/obligation_ids`, shared with Databricks).
- `retired-obligations.toml`: withdrawn obligation ids, each `[[retired]]` with `id`, `form`,
  `reason` and, where obligations replace it, `replaced_by`. The build never issues a listed id
  again.
- `unsigned-signoffs.toml` (optional): the link indexes left unsigned for now, as in
  `coverage/translation/README.md`; the list may only shrink.
- `results-baseline.json`: every statement's outcome and every form's state, as the checker last
  measured them.

A refusal that names a construct of the input fixture, such as a `numeric` input holding `NaN`,
links to no form of the case's own query, so it counts against every form the statement links to.

## Commands

```sh
make translation-files
sqlbabel pending --evidence crates/sqlbabel-policy/policy-postgres.toml --cases <pinned>/convert/postgres/cases \
  --results <pinned>/convert/postgres/results --out target/obligation-hashes/postgres \
  --hashes target/obligation-hashes/postgres.json
uv run python -m scripts.build_translation_obligations_postgres --cases <pinned>/convert/postgres/cases \
  --hashes target/obligation-hashes/postgres.json --receipts <pinned>/convert/postgres/results
sqlbabel verify --evidence crates/sqlbabel-policy/policy-postgres.toml --cases <pinned>/convert/postgres/cases \
  --results <pinned>/convert/postgres/results --translation-statements target/translation-statements-postgres.json
syntax-coverage results target/translation-statements-postgres.json --root coverage/syntax-postgres \
  --evidence <pinned>/syntax/postgres --cases <pinned>/convert/postgres/cases --write-baseline
```
