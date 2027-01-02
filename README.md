<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/sqlstack-io/sqlbabel/main/.github/sqlbabel-logo-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="https://raw.githubusercontent.com/sqlstack-io/sqlbabel/main/.github/sqlbabel-logo-light.png">
    <img src="https://raw.githubusercontent.com/sqlstack-io/sqlbabel/main/.github/sqlbabel-logo-light.png" alt="SQLBabel" width="420">
  </picture>
  <br>
  <sub>by <a href="https://sqlstack.io">SQLStack</a></sub>
</p>

<h3 align="center">Evidence-backed SQL translation.</h3>

<p align="center">
  Convert SQL to DuckDB. Compare results on recorded fixtures or check which statements convert over your declared tables.
  <br>
  <a href="https://sqlbabel.io/">Website</a> ·
  <a href="https://sqlbabel.io/docs/">Docs</a> ·
  <a href="https://sqlbabel.io/playground/">Playground</a> ·
  <a href="https://sqlbabel.io/docs/quickstart/">Quickstart</a>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/sqlstack-io/sqlbabel/main/.github/demos/check-convert.gif" alt="SQLBabel checks SQL and converts queries to DuckDB SQL">
</p>

## Why SQLBabel?

SQL that runs on two engines doesn't always return the same answer. NULLs, decimal arithmetic and casts can behave differently.

SQLBabel compares DuckDB rows with source recordings for result checks. Other checks cover parsing, conversion or errors. When it cannot convert a query, it tells you why.

SQLBabel's original Snowflake tokenizer, parser and syntax tree started as a modified fork of [Polyglot](https://github.com/tobilg/polyglot), a Rust SQL transpiler inspired by [SQLGlot](https://github.com/tobymao/sqlglot). The other dialects' parsers, the translation to DuckDB, the typing and the recorded evidence behind them are SQLBabel's own.

- **Recorded results.** Of 13,466 recorded Snowflake statements, 11,100 matched rows on DuckDB. The 154 marked `shape_only` did not compare DuckDB rows. The checker does not separate reads of declared tables from inline values.
- **A precise no.** When a query won't translate, you get a code, the exact span and the reason.
- **Check early.** Catch invalid SQL before it reaches the warehouse.
- **See what's blocking you.** Scan a SQL project to find what converts and what needs attention.
- **Choose what to accept.** Allow or refuse each known difference in `sqlbabel.toml`.
- **Test locally.** Run converted queries on DuckDB against small fixtures, in tests and CI.

## What coverage measures

- **Forms over an inline fixture** count documented SQL features tested with inputs supplied by the case itself. For example, a matching `SUM` over `VALUES` does not show that `SELECT SUM(total) FROM orders` converts.
- **Statements over declared tables** use table and column types supplied separately from the query. Run `sqlbabel census` on a Snowflake project to check which files convert. It does not compare rows.

Syntax verification measures parsing only. The [Snowflake results catalogue](coverage/translation/README.md) has 69 translatable forms with no measured statement. BigQuery, ClickHouse, Databricks, PostgreSQL and SQLite source results cover inline fixtures only.

## Get started

```bash
pip install sqlbabel

# Convert your first query
echo "SELECT 1 AS total" | sqlbabel convert --no-config

# Check a SQL file: Snowflake (default), PostgreSQL, SQLite or SQL Server (syntax only)
sqlbabel check query.sql
sqlbabel check --dialect postgres query.sql
sqlbabel check --dialect sqlserver query.sql

# Convert a query using the tables in sources/*.yml
sqlbabel convert query.sql
```

Or **[try the playground](https://sqlbabel.io/playground/)** - no installation needed.

See the [supported dialects and coverage](https://sqlbabel.io/docs/coverage/), [project guide](https://sqlbabel.io/docs/project/) and [defaults for known differences](https://sqlbabel.io/docs/policy/) for the details.

## Use it from Python

```python
import sqlbabel

result = sqlbabel.convert(
    sql="SELECT 1 AS total",
    options=sqlbabel.ConvertOptions(no_config=True),
)
```

[Python API](https://sqlbabel.io/docs/python/)

## Run Snowflake H3 queries

For grid and spatial operations, install the signed `h3` extension once in DuckDB 2.0.1 as the user who runs SQLBabel. Run `INSTALL h3 FROM community;` in DuckDB before going offline. SQLBabel disables automatic installation and issues `LOAD h3` when a query needs it. Cell validation and parent and child index reads need no extension.

Use `ARRAY_SIZE` or `ARRAY_CONTAINS` for sets of cells. DuckDB can return the cells in a different order, so SQLBabel guards reads that depend on that order.

## Running the suites

SQLBabel's parsers and conversion rules are checked against evidence recorded on the real engines. Rerunning it needs no account:

```bash
git clone https://github.com/sqlstack-io/sqlbabel && cd sqlbabel
uv sync
uv run python -c "import duckdb; duckdb.sql('SET autoinstall_known_extensions=false; INSTALL h3 FROM community; LOAD h3')"
make check-syntax DIALECT=snowflake    # rerun the parser against recorded syntax evidence
make check-convert DIALECT=snowflake   # replay recorded translations on DuckDB
```

| Command | What it does |
|---|---|
| `make pending DIALECT=snowflake` | What isn't recorded yet, in both suites |
| `make check-syntax DIALECT=snowflake` | Rerun the parser against recorded evidence (offline) |
| `make record-syntax DIALECT=duckdb` | Record evidence for new syntax cases |
| `make check-convert DIALECT=snowflake [CASES=temporal]` | Replay recorded translations on DuckDB (offline) |
| `make record-convert DIALECT=snowflake` | Record new translation cases on Snowflake |
| `make verify-changed` | Replay only the cases whose conversion or recording changed since its last run |
| `make check-merge` | The static checks and the Rust tests every change must pass |
| `make test-crate CRATE=sqlbabel-evidence` | One crate's tests |
| `make python-api` | Build the Python module and run its API tests |

A pull request runs what its changed files need. Documentation and website changes build and check the site. Other changes run `make check-merge`, the Python tests and the replay. The replay reuses main's judgement for every case whose conversion and recording are unchanged, and replays only the rest. A change under one of the full-replay paths in `scripts/replay_scope/constants.py` replays every case: the DuckDB pin, the lock files, the replay, comparison and policy crates, the error kinds, CI's toolchain. Moving one dialect's evidence pin replays that dialect's cases in full and reuses the other dialects' judgements. A change outside every crate the `sqlbabel` binary is built from and the replay's inputs, such as each dialect's translation results baseline, replays nothing.

Recording needs the dialect's engine: DuckDB and SQLite record locally, while Snowflake, BigQuery and Databricks need a connection. Recording Snowflake syntax evidence isn't public yet. `make help` lists every target.

## Credits

SQLBabel wouldn't exist without two projects:

- **[Polyglot](https://github.com/tobilg/polyglot)** by Tobias ([@tobilg](https://github.com/tobilg)). SQLBabel's original Snowflake tokenizer, parser and syntax tree started as a modified fork of Polyglot's, and much of that code is still his. The other dialects' parsers are SQLBabel's own. Tobias also fixed many issues I reported while building SQLBuild on Polyglot.
- **[SQLGlot](https://github.com/tobymao/sqlglot)** by Toby Mao and contributors, for years of work on SQL transpilation that this space builds on.

Both are MIT licensed. Their licence texts are in [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) and ship with every release.

SQLBabel goes a different way from both on translation. It doesn't rewrite the tree and print it out. It checks each rule against recorded warehouse results and refuses what it can't prove.

---

Built in Rust. Free and open source. [Apache 2.0](https://github.com/sqlstack-io/sqlbabel/blob/main/LICENSE).

Questions and feedback are welcome on [Discord](https://discord.com/invite/gATNYuBK6).

Part of [SQLStack](https://sqlstack.io/).
