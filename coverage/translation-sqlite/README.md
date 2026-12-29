# SQLite translation results measure

This catalogue counts **forms over an inline fixture**. It does not measure statements over declared tables.

How much documented SQLite syntax SQLBabel translates to DuckDB with results matching SQLite,
measured over the syntax catalogue in `coverage/syntax-sqlite`. The files, outcomes, form states
and figures are the ones `coverage/translation/README.md` describes for Snowflake; this file lists
only what differs.

## Inputs

- Recorded statements: every case under the pinned evidence's `convert/sqlite/cases/`, with the
  rows SQLite 3.54.1 returned for it, run in-process over the C API in a fresh in-memory database
  (`sqlite-default-v1` in `crates/sqlbabel-policy/policy-sqlite.toml`). The engine is built from
  the release tag with `-DSQLITE_ENABLE_MATH_FUNCTIONS -DSQLITE_ENABLE_PERCENTILE`; its source id,
  the encoding (UTF-8) and the time zone (UTC) are in `convert/sqlite/session_defaults.json`. Each
  statement was recorded twice in shuffled orders; the second pass is under `convert/sqlite/repeats/`
  and agrees with the first. `sqlbabel verify --evidence crates/sqlbabel-policy/policy-sqlite.toml
  --translation-statements FILE` replays them on DuckDB. A statement's constructs come from the
  case's own query, not from the input fixture every case shares (`WITH input(ordinal, …) AS
  (VALUES …)`). A statement the SQLite parser cannot read links to no form.
- Result types: a SQLite value has a storage class of its own, not its column's. A recorded result
  column has the one class its non-NULL cells have (INTEGER, REAL, TEXT or BLOB), and a column whose
  cells have several classes is MIXED, which no DuckDB type equals, so conversion refuses it.
  Integer `+`, `-`, `*` and `/` that leave 64 bits give a REAL in SQLite and an error in DuckDB;
  operands conversion knows on every row, all leaving 64 bits, compute in doubles as SQLite does;
  otherwise the plain operator relies on the `integer_overflow_real` divergence, and DuckDB raises
  rather than return a value. `expr.binary-operators` t075 shows it: one row of `x1 + x2` leaves
  64 bits and SQLite returns a REAL, while DuckDB raises. `declared-refusals.toml` sets that raise
  aside once a reviewer signs its group, so the form counts as matching with declared refusals.
- Bound parameters: a case binding its markers (`binding = [...]`, see `docs/architecture.md`)
  records SQLite's rows with each value bound through `sqlite3_bind_*`; verify replays the
  conversion as a prepared statement executed with the same values.
- `form-links.toml`: how operators, clauses, casts, lexical spellings and the query shell link to
  forms. Function calls link by name. Spelling keys follow SQLite's own tokenizer: `==` and `!=`,
  `ISNULL`, `NOTNULL` and postfix `NOT NULL`, the three ways to quote a name, and each kind of
  numeric literal.
- `not-translatable.toml`: five groups, signed off in `reviews/results.toml`. The catalogue's
  `absent_from_source` forms, which the pinned source no longer documents, are in no group and
  count in no figure.
- `obligations/<family>.toml`: one obligation per generated storage-class combination and
  NULL-argument case of a live catalogue form, written from the cases' tags by
  `scripts/build_translation_obligations_sqlite.py`; `make translation-files` fails when a committed
  file differs from its build. Boundary and overflow cases are not cited; the report lists them as
  uncited. An obligation keeps the id its committed file gives it, matched by its one case; a new
  one takes its form's next number after every committed and retired id, so adding a case never
  renumbers another (`scripts/obligation_ids`, shared with Databricks).
- `retired-obligations.toml`: withdrawn obligation ids, each `[[retired]]` with `id`, `form`,
  `reason` and `replaced_by`; empty so far. The build never issues a listed id again.
- `unsigned-signoffs.toml` (optional): the link indexes left unsigned for now, as in
  `coverage/translation/README.md`; the list may only shrink.
- `results-baseline.json`: every statement's outcome and every form's state, as the checker last
  measured them.

## Commands

```sh
make translation-files
uv run python -m scripts.build_translation_obligations_sqlite --cases <pinned>/convert/sqlite/cases
sqlbabel verify --evidence crates/sqlbabel-policy/policy-sqlite.toml --cases <pinned>/convert/sqlite/cases \
  --results <pinned>/convert/sqlite/results --translation-statements target/translation-statements-sqlite.json
syntax-coverage results target/translation-statements-sqlite.json --root coverage/syntax-sqlite \
  --evidence <pinned>/syntax/sqlite --cases <pinned>/convert/sqlite/cases --write-baseline
```
