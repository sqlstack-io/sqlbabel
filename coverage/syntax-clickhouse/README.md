# ClickHouse SQL syntax catalogue

The documented SQL syntax of ClickHouse as stable form IDs `ch.<family>.<slug>`, with the same
layout and checker as the Databricks root in `coverage/syntax-databricks`. `dialect.toml` names
the dialect for `syntax-coverage`. The parser it measures is
`crates/sqlbabel-syntax-clickhouse`, which targets ClickHouse 26.1.

## Sources

- Documentation: the SQL reference of the ClickHouse docs, pinned at `ClickHouse/clickhouse-docs`
  commit `959a114449501f755223196bd7296c0f36abe858` (the last docs commit before the 26.2 tag),
  retrieved 2026-11-29. The docs site does not hold the reference pages itself: its build copies
  `docs/en/sql-reference` from the ClickHouse repository and fills the function pages'
  generated sections from `system.functions`
  (`scripts/settings/autogenerate-settings.sh`). So the pages are read from
  `ClickHouse/ClickHouse` tag `v26.1.12.23-stable`
  (`e5aa07a1b9a49d30966e78eb92221c0e9225c50e`), `docs/en/sql-reference`: statements,
  functions, aggregate functions, table functions, operators, data types and syntax. Each page is
  rendered as the docs build renders it, with the generated sections filled from the pinned
  server's `system.functions` (1,776 rows). The pages themselves are not committed.
- Grammar and keywords, for the omission audit: the same ClickHouse tag. ClickHouse has no formal
  grammar; its parsers are hand-written C++ classes in `src/Parsers`. The audit reads the lists
  those sources spell out (below).
- Engine: the open-source server, `clickhouse/clickhouse-server:26.1.12.23`
  (`sha256:97507649d69317701a18907a9679b0bc717e66f72de63bee3f7abb6fc1d9f588`), whose
  `SELECT version()` is `26.1.12.23`. `engine_pin` in `dialect.toml` is `26.1`.

`sources.toml` lists each of the 410 pages with the sha256 of the rendered page and of its
Syntax blocks, its status (381 with forms, 26 with no syntax block, 3 out of scope) and the
reviewed decisions about it. `indexes.toml` hashes the page set, the `system.functions` rows, the
docs site's generator files and the parser sources. The build refuses a page that differs from
its pin unless `--repin` is given.

## Regenerating

```sh
python -m scripts.fetch_syntax_docs_clickhouse /tmp/ch-pin --docker 'sudo -n docker'
python -m scripts.build_syntax_catalogue_clickhouse --cache /tmp/ch-pin
python -m scripts.audit_syntax_catalogue_clickhouse --cache /tmp/ch-pin
python -m scripts.build_syntax_obligations_clickhouse --evidence "$(scripts/evidence.sh path clickhouse)/syntax/clickhouse"
```

The fetch writes into an empty directory: the pinned reference tree and parser sources (each file
checked against its git blob sha), the docs site's generator files, and the `system.functions`
rows of the pinned image, read with `clickhouse local` in a `--rm` container that runs only that
query and `SELECT version()`. With `--root`, it reports how the fetch differs from that root's
pins and exits 1 if it does. Run the modules from the repository root; under `python -I` the
root is not on `sys.path`, so add it (`runpy` with `sys.path.insert(0, "")`).

The catalogue scripts reuse the shared grammar normaliser in `scripts/syntax_catalogue`, and the
obligation builder reuses `scripts/syntax_obligations`, by import.

## Page set

Every `.md` and `.mdx` page under `docs/en/sql-reference` at the tag is in the set, index pages
included. A page's status is `forms`, `no_syntax_block` (it documents no SQL syntax of
its own: an overview, a setting list, a page whose syntax another page catalogues) or
`out_of_scope`, each of the last two by a reviewed `[[page]]` row in `hand.toml` with its reason.
The three out-of-scope pages are `data-types/data-types-binary-encoding` (the wire encoding of
type names), `formats` (the format list, named in the FORMAT clauses catalogued with their
statements) and `statements/watch` (deprecated, no syntax left).

Decisions recorded per page in `sources.toml`:

- `documented for ClickHouse Cloud only` (a `<CloudOnlyBadge/>` page) and `documented as a
  private preview of ClickHouse Cloud` (a `<PrivatePreviewBadge/>` page);
- `the page marks syntax that ClickHouse Cloud does not support` (`<CloudNotSupportedBadge/>`,
  11 pages): the syntax is the open-source server's, so its forms are catalogued as usual;
- `the page marks syntax as experimental or beta` (11 pages);
- `a documented function alias catalogued as a call of its own name` (51 pages);
- `catalogued by hand from <basis>` when a page's forms come from `hand.toml`.

## Catalogue

2,172 forms: query 35, dml 12, ddl 145, transaction_session 10, security_admin 27, utility 120,
functions 1,734, expressions 89.

Statement forms come from each page's syntax blocks, read in the pages' own notation (`[ ]`
optional, `{ | }` choice, `[, ...]` a separated repetition). The pages write keywords in upper
case, user-supplied parts as lower-case or camelCase words (`db.table`, `partition_expr`),
ClickHouse names (functions, types, engines) as written, and `a|b` with no blanks around the bar
as a choice of the words it joins. The catalogue writes keywords as they are, user parts as
`<snake_case>` placeholders, and ClickHouse names in their own case, because ClickHouse function
and type names are case-sensitive (`lagInFrame`, `DateTime`). A word glued to `(` is a call name
on a functions page, and elsewhere only when it is a known function. The slip `[db].name` is read
as `[db.]name`. A block is cut into statements at blank lines where every bracket is closed and
where a line repeats the previous statement's leading keyword; `name ::= body` lines are
definitions. Top-level bars whose alternatives all start with the statement's own first word are
separate statements; any other top-level bar, and an unbalanced bracket, needs a reviewed
`[[reading]]`. Function forms come from the same blocks, one statement
per call line; a generated function section is read from the `system.functions` syntax the docs
build renders into it. A one-line fence (```` ```x``` ````) opens no block.

### hand.toml

The reviewed inputs, each bound to its page's `page_sha256` where it reads a page:

- `[[form]]` (89 rows on 29 pages): forms the pages document in prose, tables, lists, examples
  or headings rather than in a syntax block, with their basis.
- `[[page]]` (29 rows): the `no_syntax_block` and `out_of_scope` dispositions above.
- `[[reading]]` (34 rows): the reviewed reading of a syntax line the notation cannot read as
  written, with its reason.
- `[[block]]` (31 rows): a code block read as syntax although the build would not read it, or
  read as no syntax although it carries notation. A block is named
  `<page> § <heading> § <sha256 prefix of its text>`, so a changed block is a new name and its old
  row goes stale.
- `[[cloud]]` (3 rows): a form that is Cloud-only by the page's prose rather than by a badge.

The build fails on an unused or stale row.

### Cloud-only forms (cloud.toml)

The pinned engine is the open-source server. `cloud.toml` lists every form the pages scope to
ClickHouse Cloud, by a `<CloudOnlyBadge/>` on its page or section, a `<PrivatePreviewBadge/>`
page, a section heading that names Cloud, or a reviewed `[[cloud]]` row. These forms are recorded
last, on a Cloud service:

- `ch.security_admin.create.masking-policy` and `ch.security_admin.alter.masking-policy`
  (page badge);
- `ch.ddl.drop.masking-policy-on` and `ch.utility.show.create-masking-policy-on` (prose: they act
  on masking policies, which are Cloud-only);
- `ch.functions.table.s3.s3-extra-credentials` (section heading "Using S3 credentials (ClickHouse
  Cloud)").

`functions/udf` is a private-preview page with no SQL syntax of its own, so it has no forms.
SharedMergeTree and the other Cloud engines are documented outside the SQL reference, so no
pinned page catalogues them.

## Omission audit (audit.toml)

There is no formal grammar to walk, so the audit checks the catalogue against the lists the
parser sources spell out:

- keywords: the `MR_MACROS` keyword list of `src/Parsers/CommonParsers.h`, each a keyword or a
  keyword sequence (`ALTER PROFILE`);
- SYSTEM sequences: the query types of `src/Parsers/ASTSystemQuery.h` (underscores read as
  spaces, after `SYSTEM`) and their aliases in `src/Parsers/ParserSystemQuery.cpp`;
- operators: the operator tables of `src/Parsers/ExpressionListParsers.cpp`;
- privileges: the access types of `src/Access/Common/AccessType.h`, with their aliases, checked
  against the words of the GRANT page;
- type names: the `register*` names in `src/DataTypes`;
- notation blocks: code blocks the build read as no syntax that still carry syntax notation.

A keyword, sequence, operator or type name is written when some catalogue line reads its words
in order through the line's paths: an optional part may be taken or left out and a choice gives
each alternative, so `SYSTEM DROP INDEX CACHE` is read in
`SYSTEM { CLEAR | DROP } [ TEXT ] INDEX CACHE`. Placeholders, literals and punctuation spell
nothing. Every listed spelling the catalogue does not write needs a reviewed row whose reason
starts with a category: undocumented (no pinned page spells it), prose, example, privilege, not
syntax, notation, unsupported. The audit fails on an unreviewed finding, a row that names nothing
current, a reason without a category, and a source whose sha256 differs from the one
`audit.toml` pins.

What it cannot check: it walks no grammar, so it cannot find a clause a parser accepts that no
list names (most clause structure lives in parser code, not in lists), a documented keyword order
the parser rejects, or which statements a keyword may appear in. It checks spelling, not
placement.

At the pin: 598 keywords (158 not catalogued), 135 SYSTEM sequences (53), 41 operators (2: `DIV`
and `IS DISTINCT FROM`), 225 privileges (27 not on the GRANT page), 132 type names (20), 3
notation blocks, over 2,378 catalogue lines and 1,782 other blocks; 0 problems. The reasons are
undocumented 204, privilege 27, not syntax 15, prose 10, example 6, unsupported 1.

## Obligations and cases

`obligations/` is generated from the catalogue grammars by the shared builder and committed.
Cases are written under the evidence directory given by `--evidence`, not committed, as for
Databricks. `--check` compares both with a rebuild.

`limits.toml` holds the hand-written inputs:

- `[[reading]]` (85 rows) replaces a form's grammar for derivation only, bound to the
  catalogue grammar's sha256, with a reason. Ten are lexical forms (literals, comments) and the
  escaped `\[ \]` of array literals and subscripts. The others read notation the renderer would
  take literally where the page's own examples and text say otherwise: grouping parentheses
  around `ON`/`USING`, `host:port` as one string argument, the `*` the EXCEPT, REPLACE and
  APPLY modifiers follow, `{name:Type}` query parameters, a pattern that belongs to every LIKE
  alternative, PART taking a part name, statistics column lists written as prose, a combinator
  joined to its function's name, two statements a transcription joined, and table-function
  argument lists whose commas shifted. The catalogue keeps the page's text; only derivation
  reads the reading.
- `[[limit]]` (24 rows) adds a hand-written obligation with its SQL.
- `[[suppress]]` (263 rows) withdraws a derived negative that ClickHouse's grammar reads
  another way, each with the reason and the text: a trailing comma in a list (`f(a, )`,
  `SELECT a, FROM t`), an empty argument list for a function or type (checked when it is built,
  not parsed), an expression operand where the derived negative put a literal (`LIMIT 'x'`,
  `IN 1`, type arguments), an implicit alias, or an optional keyword.

`retired.toml` lists the 2,699 ids withdrawn before any review when the generator was
corrected against the first receipts, grouped by cause; the builder never issues them again.

23,635 obligations and 16,357 cases (reject 9,608, accept 6,749): query 817/522, dml 337/238, ddl 4,087/2,959, transaction_session 37/24, security_admin 1,944/1,238, utility 2,051/1,530, functions 13,626/9,335, expressions 736/511.

### Fills and contexts

`scripts/syntax_obligations_clickhouse/constants.py` holds the builder's fills, contexts and
class rules.

- `SETUP` creates two MergeTree tables `t1` and `t2` (`c1`, `c2` Int32, ordered by `c1`), one
  row in `t1` and a view `v1`. Every case runs in a throwaway database of its own
  (`execute_autocommit_in_throwaway_database`).
- A placeholder the catalogue writes is filled from `FILLS`; a repeated one takes another value
  (`CH_REPEAT_FILLS`), and `FORM_FILLS` gives a statement its own names (a new table, view or
  database for CREATE, `t2` for DROP and RENAME) and the values a form's page gives its
  operands (a privilege, a partition expression, a UUID, an interval unit, a part name).
- A function runs as `SELECT <call>`, an expression as `SELECT ( <expression> )`, a table
  function as `SELECT * FROM <call>`, and a data type inside
  `CAST ( NULL AS Nullable ( ... ) )`, or as a column type of `CREATE TABLE t3` for Dynamic,
  FixedString, JSON and QBit. A clause page's form runs in the statement that hosts it
  (`FORM_CONTEXTS`), and a bare `...` after a keyword stands for one item (`ELISIONS`,
  `FORM_ELISIONS`: `SELECT ...` is `SELECT 1`).
- The catalogue writes every user part as a placeholder, so a bare word is a keyword or a
  case-sensitive ClickHouse name (`avg`, `lagInFrame`, `DateTime`), never an operand:
  `CH_CASED_KEYWORD` keeps lower-case and mixed-case names as written.
- Keywords are not reserved: the syntax page says a keyword is one only in its context. The
  identifier-class obligation therefore expects `SELECT` in place of a name to be accepted both
  unquoted and double-quoted (`KEYWORD_NOTE`).
- ClickHouse's parser reads a string literal as a name in many places (a cluster, an access
  entity, a storage, a part, a dictionary, a table in FROM), so a string is not lexically wrong
  for a name. The wrong-name negative puts a numeric literal there instead (`NAME_WRONG`), which
  no reading takes as a name.
- `FORM_CLASSES` gives a form's operand the class its page gives it where the name would
  mislead: the condition of KILL is an expression, the argument of `formatQuery` a string, the
  quota's `KEYED BY` and interval units keywords, a column argument of an aggregate an
  expression.

## Receipts

`receipts/` holds one run of the referee, `scripts/run_clickhouse_receipts.py`, against the
pinned open-source server (receipt format `sqlquack-syntax-receipt/2`), the run the checker
reads; `repeats/` holds a second run of the same cases in a shuffled order, which the checker
does not read. Compare them with
`python -m scripts.run_clickhouse_receipts compare <receipts> <repeats>`.

The referee starts `clickhouse/clickhouse-server:26.1.12.23` in a container with no network,
checks that `SELECT version()` is `26.1.12.23` and records the image digest in every receipt
(`engine_image_sha256`). Each case runs over HTTP in a database of its own, created for it with
the case's setup and dropped after, so no case sees another's objects. A case has 30 s; a reply
that outlasts it is reported as timed out. `CLICKHOUSE_REFEREE_DOCKER` names the docker command
(default `docker`). The server's config gives HTTP and S3 sources one try: with no network the
default retries only wait, often past the deadline, before the same refused connection. It lets
the default user manage access and named collections, which the access-control cases need.

How a phase is decided, from what the engine reports, never from the message alone:

1. `SELECT formatQuery({sql:String})` parses the text without running it. On every statement
   of the cases that ran, it accepts and refuses exactly the texts execution does.
2. The text is executed, and its `system.query_log` row is read after `SYSTEM FLUSH LOGS`.
3. `syntax_error` needs all three to agree: formatQuery refused the text, execution raised the
   same code, and query_log shows no `query_kind`, so no AST existed. Codes 62
   (`SYNTAX_ERROR`), 376 (`CANNOT_PARSE_UUID`), 628 (`OFFSET_FETCH_WITHOUT_ORDER_BY`) and 1000
   (a parser-side `HOST IP` refusal) are raised this way, so `syntax_codes` in `dialect.toml` is
   `["00062", "00376", "00628", "01000"]`; `engine_code` is the error code in five digits.
4. Any later phase needs formatQuery to have parsed the text. An error query_log marks
   `ExceptionBeforeStart` is a `semantic_error`, one marked `ExceptionWhileProcessing` a
   `runtime_error`, and `NOT_IMPLEMENTED`, `SUPPORT_IS_DISABLED`, `UNSUPPORTED_METHOD` and
   `UNSUPPORTED_PARAMETER` an `unsupported_feature`. A text with several statements is split
   where formatQuery reports each one's end, and the first that fails decides.
5. Anything else is undecided: the run reports it and writes no receipt.

`phase_basis` in each receipt says which of these decided it. `engine_version` is `26.1`, which
the checker compares with `engine_pin`.

The Cloud-only forms of `cloud.toml` are not recorded on the open-source server:
`--skip-cloud coverage/syntax-clickhouse/cloud.toml` leaves out their 137 cases, which are
recorded later on a Cloud service, so those forms stay `MissingReceipt` until then.

To record again, from the repository root, with Docker reachable as `sudo -n docker`:

```sh
E="$(scripts/evidence.sh path clickhouse)/syntax/clickhouse"
python -m scripts.build_syntax_obligations_clickhouse --evidence "$E"
CLICKHOUSE_REFEREE_DOCKER="sudo -n docker" python -m scripts.run_clickhouse_receipts run \
  --cases "$E"/cases/*.jsonl --out "$E/receipts" --private <private dir> \
  --skip-cloud coverage/syntax-clickhouse/cloud.toml
CLICKHOUSE_REFEREE_DOCKER="sudo -n docker" python -m scripts.run_clickhouse_receipts run \
  --cases "$E"/cases/*.jsonl --out "$E/repeats" --private <private dir> --shuffle <seed> \
  --skip-cloud coverage/syntax-clickhouse/cloud.toml
python -m scripts.run_clickhouse_receipts compare "$E/receipts" "$E/repeats"
python -m scripts.build_syntax_obligations_clickhouse --evidence "$E"
```

`--only` and `--select` restrict a run to some forms or cases. The last rebuild reads the
receipts: an `observe` case takes the outcome its agreeing receipts settle, as in the other
roots.

At the pin, one session recorded both runs at once (`receipts/` in case order, `repeats/` shuffled
with seed 20261129), each against its own container. Of the 16,357 cases, 137 are Cloud-only and
skipped (ddl 28, functions 8, security_admin 81, utility 20). `receipts/` holds 16,219 receipts:
syntax_error 9,830, semantic_error 4,596, accepted 1,690, unsupported_feature 72, runtime_error 31.
One case is undecided in both runs, `ch.utility.system.kill.k564c0a9016d4` (`SYSTEM KILL`), which
stops the server itself, so the connection closes before any reply; it has no receipt. The two
runs differ in one case: `ch.functions.table.fuzzquery.k4d9c51ef00c3` (`SELECT * FROM fuzzQuery (
'SELECT 1' )`, an endless table function) is a 30 s runtime_error in `receipts/` and undecided in
`repeats/`, where the query outlived its deadline and could not be killed. That receipt is
unstable, so `withdrawn.jsonl` withdraws it and the case counts as agreeing with nothing. No other
receipt's phase, code or outcome differs between the runs.

## Checking

The root is checked with the coverage checker, which reads `dialect.toml` and parses every case
with `crates/sqlbabel-syntax-clickhouse` (`local_parser = "clickhouse"`):

```sh
cargo build -p sqlbabel-coverage-check --bin syntax-coverage
target/debug/syntax-coverage validate --root coverage/syntax-clickhouse --evidence "$E"
target/debug/syntax-coverage summary --root coverage/syntax-clickhouse --evidence "$E"
```

`validate` prints `valid, 2172 forms, 16218 receipts (1 superseded or withdrawn)` and `summary`
prints `0 of 2172 forms verified (0%), 0 excluded, 0 retired (absent from the pinned pages);
obligations 16118/23635`, with 263 suppressed obligations outside every count. No form verifies,
because no family review of the catalogue exists yet (`Unreviewed: 2172 forms`). By reason:
Disagreement 359 forms (the parser contradicts a receipt), OpaqueFallback 268, UnexpectedOutcome
90, MissingReceipt 7 (the five Cloud-only forms, `SYSTEM KILL` and the withdrawn fuzzQuery case).

### Unexpected outcomes left

The 90 forms whose receipt contradicts a case's expectation are all expected accepted and refused
as syntax. Each has one of three reasons.

Documentation errors, 17 forms (57 cases): the page documents a spelling or order the server
refuses, and the corrected spelling parses.

- `ch.ddl.alter.database-comment` (4): the synopsis qualifies the database name, `[db.]name`; a database has no qualifier.
- `ch.ddl.attach.database` (1): the synopsis puts ON CLUSTER after ENGINE; the parser takes it only before.
- `ch.ddl.create.view.alter-table-modify-sql` (5): the synopsis has no table name: `ALTER TABLE MODIFY SQL SECURITY`.
- `ch.ddl.drop.policy-on` (1): `<name> [,...] ON <table> [,...]`: the parser reads a name after each comma that follows a table.
- `ch.ddl.drop.profile` (1): the synopsis puts FROM <storage> after ON CLUSTER; the parser refuses that order.
- `ch.ddl.drop.quota` (1): the synopsis puts FROM <storage> after ON CLUSTER; the parser refuses that order.
- `ch.ddl.drop.role` (1): the synopsis puts FROM <storage> after ON CLUSTER; the parser refuses that order.
- `ch.ddl.drop.user` (1): the synopsis puts FROM <storage> after ON CLUSTER; the parser refuses that order.
- `ch.expressions.type.string` (1): the page lists NATIONAL CHAR LARGE OBJECT as an alias; the parser does not read it.
- `ch.query.select.except.except-from` (17): the page writes `SELECT col EXCEPT (cols)`; the parser reads EXCEPT after a column as the set operator, and the modifier only after `*` or COLUMNS(...).
- `ch.query.select.into-outfile` (1): the synopsis puts APPEND after AND STDOUT; the parser refuses that order.
- `ch.security_admin.move` (1): the synopsis gives ROW POLICY no `ON <table>`; the parser requires it.
- `ch.utility.system.restore-database-replica` (4): the synopsis allows ON CLUSTER after the database; the parser refuses it there.
- `ch.utility.system.start-listen` (4): the synopsis makes the protocol optional; the parser requires one.
- `ch.utility.system.start-merges` (5): `ON VOLUME <volume_name>`: the parser requires `policy.volume`.
- `ch.utility.system.stop-listen` (4): the synopsis makes the protocol optional; the parser requires one.
- `ch.utility.system.stop-merges` (5): `ON VOLUME <volume_name>`: the parser requires `policy.volume`.

Parser-side rules, 14 forms (45 cases): the page gives the parts independently, and the
parser refuses some combinations or values of them, which the generator's every-option cases
combine.

- `ch.ddl.alter.column.modify-column-alter-column` (10): the parser refuses MODIFY COLUMN with nothing to modify, and AFTER/FIRST without a type, though every part is optional on the page.
- `ch.ddl.create.table.create-temporary-table` (1): OR REPLACE and IF NOT EXISTS together, both optional on the page, are refused by the parser.
- `ch.ddl.create.view.create-materialized-view-as` (1): TO and ENGINE together: the parser refuses both ("you can't declare both", code 62).
- `ch.ddl.create.view.create-materialized-view-refresh` (1): the parser checks REFRESH values: OFFSET must be less than the period (code 36, raised while parsing); one fill gives both the same interval.
- `ch.ddl.create.view.create-view-as-select` (1): OR REPLACE and IF NOT EXISTS together are refused by the parser.
- `ch.ddl.create.view.create-view-as-select.parameterized-view` (4): a query parameter's name cannot be quoted (`{"c Q":T}`: expected substitution name).
- `ch.ddl.create.view.create-window-view-as` (1): TO with INNER ENGINE and ENGINE together is refused by the parser.
- `ch.query.select.join` (2): CROSS JOIN with ON, and GLOBAL INNER OUTER together, are refused by the parser.
- `ch.query.select.offset.subscript.syntax` (1): the parser refuses OFFSET after `LIMIT n, m`.
- `ch.query.select.order-by` (2): INTERPOLATE without WITH FILL is refused by the parser; one case also renders a list without commas.
- `ch.query.select.select-join-on-using` (9): CROSS JOIN with ON, and a column alias list after a subquery without AS, are refused by the parser.
- `ch.security_admin.alter.row-policy` (8): RENAME TO with more than one policy is refused by the parser.
- `ch.utility.explain.explain` (3): TABLE OVERRIDE takes only a table function and the other kinds only a statement; the page brackets them independently.
- `ch.utility.optimize.table` (1): DEDUPLICATE BY takes column names or matchers, not an expression.

Readings and fills still wrong in the generator, 59 forms (190 cases): these need a generator
fix and another recording session.

- `ch.ddl.alter.projection.add-projection-select` (1): `GROUP BY ...` elided to nothing.
- `ch.ddl.create.table.create-table-constraint-check` (1): the reading's `[ , ... ]` repeats an expression, not a column.
- `ch.ddl.dictionaries.create-dictionary-array-array` (7): <key> filled with the string 'a' in a column position.
- `ch.ddl.dictionaries.create-dictionary-id-uint64.numeric-key` (1): the page's fragment has no dictionary name.
- `ch.ddl.dictionaries.create-dictionary-layout-layout-type` (1): the page's fragment has no dictionary name.
- `ch.ddl.dictionaries.create-dictionary-lifetime` (1): the page's fragment has no dictionary name.
- `ch.ddl.dictionaries.create-dictionary-primary-key` (4): `( ... )` elided to an empty list.
- `ch.ddl.dictionaries.create-dictionary-source-source-type` (4): `( ... )` elided to an empty list.
- `ch.ddl.dictionaries.create-dictionary-string-uint32` (1): the page's fragment has no dictionary name.
- `ch.ddl.dictionaries.layout-complex-key-hashed` (1): CH_TOKEN splits the decimal 0.5 into `0 . 5`.
- `ch.ddl.dictionaries.layout-complex-key-sparse-hashed` (1): CH_TOKEN splits the decimal 0.5 into `0 . 5`.
- `ch.ddl.dictionaries.layout-hashed.hashed` (1): CH_TOKEN splits the decimal 0.5 into `0 . 5`.
- `ch.ddl.dictionaries.layout-sparse-hashed` (1): CH_TOKEN splits the decimal 0.5 into `0 . 5`.
- `ch.ddl.dictionaries.source-file` (1): the source's parameter names (path, format) read as placeholders.
- `ch.ddl.dictionaries.source-file-settings` (1): the source's parameter names (path, format) read as placeholders.
- `ch.ddl.dictionaries.source-odbc` (3): the parameter name invalidate_query read as a query placeholder.
- `ch.ddl.rename.database-to` (1): `[ , ... ]` repeats the last name, not the `a TO b` pair.
- `ch.ddl.rename.dictionary-to` (1): `[ , ... ]` repeats the last name, not the `a TO b` pair.
- `ch.ddl.rename.table-to` (1): `[ , ... ]` repeats the last name, not the `a TO b` pair.
- `ch.ddl.rename.to` (1): `[ , ... ]` repeats the last name, not the `a TO b` pair.
- `ch.dml.insert-into.except-values` (1): the excepted column filled with a number.
- `ch.dml.insert-into.function` (2): the table function filled as a bare name, without its arguments.
- `ch.expressions.operator.arrow` (1): the lambda's parameter filled with a number.
- `ch.expressions.operator.case-when-then-end` (1): the repeated `WHEN ... THEN ...` elided to nothing.
- `ch.expressions.operator.extract-from` (1): the date part filled v1, not a unit.
- `ch.expressions.type.map.map-subscript` (1): an expression form run in the type context.
- `ch.expressions.type.newjson.json-typename-skip-skip` (4): the JSON path parts filled with strings.
- `ch.expressions.type.newjson.select-from` (1): a SELECT form run in the column-type context.
- `ch.functions.aggregate.categoricalinformationvalue` (1): the argument list's elision rendered without a comma.
- `ch.functions.aggregate.grouparrayinsertat` (1): the argument list rendered empty.
- `ch.functions.aggregate.parametric.windowfunnel` (1): an elided list item left a trailing comma.
- `ch.functions.array.arrayfold` (1): `<arr2> , ... <arr_n>` rendered without a comma.
- `ch.functions.array.reverse` (2): the call's name and parentheses dropped by the transcription.
- `ch.functions.geo.coordinates.pointinellipses` (1): the page's Unicode subscripts (x₀, xₙ) kept as tokens.
- `ch.functions.geo.coordinates.pointinpolygon` (1): an elided list item left a trailing comma.
- `ch.functions.table.executable` (1): the input query filled without its parentheses.
- `ch.functions.table.file` (1): `path::path_in_archive`, one string, read as a cast.
- `ch.functions.tuple.tupleconcat` (1): an elided list item left a trailing comma.
- `ch.functions.type-conversion.cast-cast-as` (1): three alternative spellings joined into one line.
- `ch.functions.uuid.generatesnowflakeid` (1): an elided list item left a trailing comma.
- `ch.query.select.limit.select-top-from-numbers.syntax` (1): CH_TOKEN splits the decimal 0.1 into `0 . 1`.
- `ch.security_admin.alter.role` (5): `[ ADD | MODIFY SETTINGS ... ]` read with ADD alone.
- `ch.security_admin.alter.settings-profile` (12): `[ ADD | MODIFY SETTINGS ... ]` read with ADD alone, and `{ role1 | user1 [, role2 | user2 ...] }` misread.
- `ch.security_admin.alter.user` (39): `[ HOST {...} | ANY | NONE ]` read with ANY and NONE alone, the authentication list misread, and an ALTER USER with no clause, which the parser refuses.
- `ch.security_admin.check-grant` (3): the wildcard suffix `table*` rendered with a blank, `t1 *`.
- `ch.security_admin.create.role` (5): SETTINGS <variable> rendered without `= <value>`, which the parser requires there.
- `ch.security_admin.create.row-policy` (7): `{ <table1> | <db1> } . *` and the second policy's list misread.
- `ch.security_admin.create.settings-profile` (12): `{ role1 | user1 [, role2 | user2 ...] }` misread, and SETTINGS without a value.
- `ch.security_admin.create.user` (28): `[ HOST {...} | ANY | NONE ]` read with ANY and NONE alone, and the authentication list misread.
- `ch.security_admin.grant.on-to-current-user` (3): the wildcard suffix rendered with a blank, and the repeated privilege copied the cluster name.
- `ch.security_admin.grant.read-on-to` (1): the source kind (S3, URL...) filled v1.
- `ch.security_admin.grant.to-current-user` (1): the repeated role copied the cluster name.
- `ch.security_admin.revoke.on-from-current-user-all` (2): the repeated privilege copied the cluster name.
- `ch.utility.check-table` (5): `( 0 | 1 )` read as parentheses, not a choice.
- `ch.utility.explain.explain-syntax-select-from` (1): the example's table aliases filled with numbers.
- `ch.utility.system.clear-drop-format-schema` (1): `Protobuf/Files` read as a division.
- `ch.utility.system.flush-logs` (2): the repeated log name copied the cluster name.
- `ch.utility.system.instrument-add-function-handler` (2): the handler's arguments elided to nothing.
- `ch.utility.system.instrument-remove` (1): the instrumentation id filled as a name, not a number.

`receipt-disagreements.toml` lists every receipted case the parser contradicts, by form; it only
shrinks, as a parser fix deletes its own entries. `baseline.json` is the `snapshot` of these
claims, bound to the commit that last changed `catalogue/`; `make check-syntax DIALECT=clickhouse`
diffs against it. Re-record it with
`syntax-coverage snapshot --root coverage/syntax-clickhouse --evidence "$E" --catalogue-commit <commit>`.
