# Databricks translation results measure

This catalogue counts **forms over an inline fixture**. It does not measure statements over declared tables.

How much documented Databricks SQL syntax SQLBabel translates to DuckDB with results matching
Databricks, measured over the syntax catalogue in `coverage/syntax-databricks`. The files, outcomes,
form states and figures are the ones `coverage/translation/README.md` describes for Snowflake; this
file lists only what differs.

## Inputs

- Recorded statements: every case under the pinned evidence's `convert/databricks/cases/`, with the
  rows Databricks SQL returned for it. `sqlbabel verify --evidence crates/sqlbabel-policy/policy-databricks.toml
  --translation-statements FILE` replays them on DuckDB. A statement's constructs come from the
  case's own query, not from the input fixture every case shares (`WITH input AS (SELECT * FROM
  VALUES …)`). A statement the Databricks parser cannot read links to no form.
- Effect cases (category `effect`): DDL, DML and session statements, each case run in a schema of
  its own, which every statement, setup and probe stays inside; a case may also create and drop
  schemas and catalogs it names as its own, `s<n>` and `c<n>`. Their result is a receipt with each
  statement's outcome and the rows of each probe before and after the statements. A case setting
  `returning = true` in its `effect` table also records the rows its statements return, such as
  those of `SHOW TABLES` or `DESCRIBE TABLE`, compared as a bag unless the case sets
  `order = "ordered"`. In the columns naming schemas and catalogs, the receipt writes the schema
  the case ran in as `<case_schema>`, its catalog as `<home_catalog>` and the ones it created by
  their own names, and verify reads DuckDB's `main` and `memory` the same way.
- `SHOW CREATE TABLE` on a simple single-column view compares the returned definition, including
  the original `SELECT` text. SQLBabel refuses the table case because Databricks adds 14 Delta
  properties that the script does not specify.
- `SHOW TABLE EXTENDED LIKE 'name'` can return an empty listing. SQLBabel refuses a matching
  object because its listing includes generated identifiers and physical storage sizes. The
  recorded no-match case checks success and unchanged table contents only, not the returned rows.
- Recording effect cases: pending files mark each schema or catalog a case names as its own,
  `{{s1}}` or `{{c1}}`, in every effect case. The recorder runs each mark as the case's schema
  followed by `_s1` or `_c1`. When a case runs `USE` of a schema it creates, its probes name the
  case's schema as `{{case_schema}}`, which the recorder replaces with that schema's own name, not
  followed by anything. The journal names the schema, the home catalog and every created
  name. A case recording returned rows needs those names; for any other case they are optional.
  A failed statement's error carries the SQLSTATE the server returned for it, when it returned
  one: import uses it when the message names none, and leaves the case pending when neither does.
  Import writes the names back as the case's own in error messages and returned rows, masks URLs and
  storage paths, addresses, principals and workspace, cluster, warehouse, pipeline and request ids
  in error messages, and leaves a case pending when a returned cell holds any of them, when its
  rows hold an owner, creator or compute id column, or when a message names another run's schema.
- `form-links.toml`: how operators, clauses, casts and the query shell every case runs in link to
  forms. Function calls link by name; a `[[within]]` entry links its function forms only in a
  statement using its constructs, so a plain FIRST never credits MATCH_RECOGNIZE's FIRST.
- `not-translatable.toml`: forms with no meaningful DuckDB translation, in groups, each with its
  reason. A group leaves the denominator only once `reviews/results.toml` signs off its reason and
  forms by SHA-256.
- `raising-forms.toml`: forms whose page documents that they always raise, each with its catalogue
  source and the page's sentence. A type-combination obligation of a listed form is met by a
  matching error; any other form's is met only when a cited case returns rows, unless every cited
  case's error is Databricks refusing to compile the query.
- `declared-refusals.toml`: the statements a loud divergence makes DuckDB raise on where Databricks
  returned rows, one group per divergence. A group sets its statements aside from its forms' state
  only once `reviews/results.toml` signs it off as `declared-refusal:<id>`; until then those forms
  stay `refused`.
- `obligations/functions.toml`: one obligation per generated type-combination, NULL-argument and
  error-parity case of a live catalogue form, written from the cases' tags by
  `scripts/build_translation_obligations_databricks.py`; `make translation-files` fails when the
  committed file differs from its build. A generated error-parity case whose Databricks receipt
  returned rows becomes a type-combination obligation, since Databricks accepted its value; a
  hand-written one keeps error parity. Boundary cases are not cited, because the case generator
  records no boundary subkind; the report lists them as uncited. A type-combination case that a
  signed-off declared-refusal group sets aside cites instead the form's other type-combination cases
  running the same query over the same argument types that no group sets aside, when its divergence
  is loud; when it is
  silent, the obligation keeps its own case, stays unmet, and its note names the met ones. An
  obligation keeps the id its committed file gives it, matched by its own case (a loud set-aside
  one, which cites its stand-ins, by its note, in case order; a grammar obligation by its kind and
  target); a new one takes its form's next number after every committed
  and retired id, so adding a case never renumbers another.
- `grammar-obligations.toml`: obligations of the query forms every case's shell uses (`select`,
  `select-table-reference`, `select-orderby`), one per documented alternative of the form's own
  grammar, each quoting its pinned page. They are written before any case and reviewed
  independently; the build merges them into `obligations/query.toml` only while
  `reviews/results.toml` signs the file's SHA-256 (subject `grammar-obligations`), and cites the
  cases tagged `grammar:<key>`. A required one no case is tagged for is held.
- `retired-obligations.toml`: withdrawn obligation ids, each `[[retired]]` with `id`, `form`,
  `reason` and `replaced_by`; empty so far. The build never issues a listed id again.
- `unsigned-signoffs.toml` (optional): the link indexes left unsigned for now, as in
  `coverage/translation/README.md`; the list may only shrink.
- `results-baseline.json`: every statement's outcome and every form's state, as the checker last
  measured them.

## Commands

```sh
make translation-files
sqlbabel pending --evidence crates/sqlbabel-policy/policy-databricks.toml --cases <pinned>/convert/databricks/cases \
  --results <pinned>/convert/databricks/results --out target/obligation-hashes/databricks \
  --hashes target/obligation-hashes/databricks.json
uv run python -m scripts.build_translation_obligations_databricks --cases <pinned>/convert/databricks/cases \
  --hashes target/obligation-hashes/databricks.json --receipts <pinned>/convert/databricks/results
syntax-coverage results target/translation-statements-databricks.json --root coverage/syntax-databricks \
  --evidence <pinned>/syntax/databricks --cases <pinned>/convert/databricks/cases --write-baseline
```
