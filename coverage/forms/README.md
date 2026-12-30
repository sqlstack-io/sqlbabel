# The form list

Every kind of SQL SQLBabel is to read and write on Snowflake, Databricks, BigQuery, Postgres,
ClickHouse and DuckDB. A **form** is one thing SQL can do, such as "Round, halves away from zero" or
"Left join", however each warehouse spells it. Being on the list says what to cover. It does not say
a translation exists or is right.

## Files

- `forms.toml`: the forms, their groups in the order they are built, the reasons a feature can be
  refused for, and the approved totals.
- `features/<warehouse>.toml`: where every feature in that warehouse's syntax catalogue belongs.
  - `[listed]`: the forms a feature is part of. Column types and literals belong to `types_entry`,
    which is not a form: every form uses them.
  - `[refused]`: the reason, a key of `[refusals]` in `forms.toml`.
  - `[tested_on]`: how a listed feature is tested. Only Snowflake's file has it.
  - `[pages]`: documented Snowflake features `coverage/syntax` does not catalogue, with the page each
    was read from. Their ids start with `page.`. Once the catalogue holds one, use its id instead.
  - `[notes]`: what a feature does not cover, or when it applies.
- `spellings.toml`: a first spelling of a form on each warehouse. **None is proof.**

## Form fields

- `origin`: `snowflake`, `other_warehouses` (shared by two or more of the other five, or split from a
  form that was) or `one_warehouse` (built into one of the other five).
- `tested_on`:
  - `duckdb`: DuckDB can check it, and at least one saved Snowflake query passes today.
  - `duckdb_not_yet`: DuckDB should be able to check it, but nothing passes today.
  - `real`: only real warehouses can check it.
  - `match`: another warehouse has something similar that has not been shown to behave the same.
  - `undecided`: nobody has worked this out yet.

## Spelling fields

Each warehouse holds an `expression` over the table `t`, a whole `query`, or a `script` whose last
statement is the query. `rewritten` names the warehouses that needed different SQL to get the same
answer, `missing` those with no spelling yet, and `documented` those whose documentation has the form
but which have no example. `leaves_out` says what the example does not show.

Spellings ran on one small table at most, and Snowflake's have not run on Snowflake. In the first 350
forms `t` has whole numbers `i` and `j`, decimals `n` and `m`, floats `f` and `g`, texts `s`, `z`
(always NULL) and `k`, dates `d` and `e`, a timestamp `ts`, a boolean `b`, JSON `v` and an array `a`.
In the others it has `x` and `y`.

## Changing the list

`make form-list` fails when a catalogued feature has no place, a form has no feature or spelling
behind it, or the counts differ from `[totals]`. When a catalogue gains a feature, list or refuse it
here and change the totals in the same pull request. Every file here is protected
([Protected changes](../../docs/coverage.md#protected-changes)), so the change needs a reviewer's
approval.
