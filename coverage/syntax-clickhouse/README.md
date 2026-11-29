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
python -m scripts.build_syntax_obligations_clickhouse --evidence "$(scripts/evidence.sh path)/syntax/clickhouse"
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

`limits.toml` holds the hand-written inputs: 10 `[[reading]]` rows that replace a grammar for
derivation only (lexical forms such as literals and comments, and the escaped `\[ \]` of array
literals and subscripts, which are SQL brackets, not optional parts), bound to the grammar's
sha256 with a reason, and 25 `[[limit]]` rows that add a hand-written obligation with its SQL.

23,956 obligations and 16,591 cases (reject 10,749, accept 5,799, observe 43): query 890/596,
dml 357/258, ddl 4,047/2,959, transaction_session 37/24, security_admin 1,901/1,150, utility
2,079/1,565, functions 13,822/9,447, expressions 823/592.

### Fills and contexts

`scripts/syntax_obligations_clickhouse/constants.py` holds the builder's fills, contexts and
class rules.

- `SETUP` creates two MergeTree tables `t1` and `t2` (`c1`, `c2` Int32, ordered by `c1`), one
  row in `t1` and a view `v1`. Every case runs in a throwaway database of its own
  (`execute_autocommit_in_throwaway_database`).
- A placeholder the catalogue writes is filled from `FILLS`; a repeated one takes another value
  (`CH_REPEAT_FILLS`), and `FORM_FILLS` gives a statement its own names (a new table, view or
  database for CREATE, `t2` for DROP and RENAME).
- A function runs as `SELECT <call>`, an expression as `SELECT ( <expression> )`, a table
  function as `SELECT * FROM <call>`, and a data type inside
  `CAST ( NULL AS Nullable ( ... ) )`, or as a column type of `CREATE TABLE t3` for Dynamic,
  FixedString, JSON and QBit. A clause page's
  form runs in the statement that hosts it (`FORM_CONTEXTS`).
- The catalogue writes every user part as a placeholder, so a bare word is a keyword or a
  case-sensitive ClickHouse name (`avg`, `lagInFrame`, `DateTime`), never an operand:
  `CH_CASED_KEYWORD` keeps lower-case and mixed-case names as written.

An obligation keeps its id across rebuilds; there is no `retired.toml` yet, since no id has left
the root.

## Receipts

Not recorded yet. `receipts/` will hold the referee runs on the pinned open-source image; the
forms of `cloud.toml` are recorded last, on a Cloud service. `syntax_codes` in `dialect.toml` is
`00062`, ClickHouse's `SYNTAX_ERROR` code, to be confirmed by the first receipts.
`local_parser` is `none` until the checker has a ClickHouse local parser.
