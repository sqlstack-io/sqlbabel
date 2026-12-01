# sqlbabel-syntax-databricks

A Databricks SQL scanner and parser that builds the shared `sqlbabel-syntax` tree. It follows
Apache Spark 4.2.0's ANTLR grammar (`SqlBaseLexer.g4` and `SqlBaseParser.g4`) with Spark's default,
non-ANSI keyword behaviour: no word is reserved, but the `strictNonReserved` words (`ANTI`, `CROSS`,
`EXCEPT`, `FULL`, `INNER`, `INTERSECT`, `JOIN`, `LATERAL`, `LEFT`, `MINUS`, `NATURAL`, `ON`,
`RIGHT`, `SEMI`, `UNION`, `USING`) cannot be bare identifiers such as table aliases.

`parse(sql)` returns every statement, or the error Databricks' parser reports. `ParseError` carries
the message, the byte position and whether it is a syntax refusal (`PARSE_SYNTAX_ERROR`, SQLSTATE
42601). Other parser checks, such as an unknown data type or typed literal, or the nesting limit,
have `syntax = false`; a typed literal whose text cannot be its value (`DATE 'm'`, `X'zz'`,
`INTERVAL 'm'`, a time or timestamp not starting as one) is `INVALID_TYPED_LITERAL`, a syntax
refusal. `parse_strict(sql)` returns `Result<Parsed, StrictFailure>` and also refuses
an input with a byte that no token, blank or comment covers. `parse_strict_reviewed(sql)` returns
the same verdict but keeps each form listed under Treed forms or Held forms as a gap; the formatter
and lint read Databricks SQL through it.

Beyond the Spark grammar, the scanner takes Databricks' `?::` (try cast) operator, and the parser
takes Databricks' own additions and checks: `REPLACE TEMPORARY TABLE`, session temporary
metric views, a view's `COPY *` and `NOCOPY *`, `COPY INTO`, `OPTIMIZE`, `VACUUM`, `RESTORE`,
`UNDROP`, tags, masks, row filters and predictive optimization on `ALTER`, a primary key's
`TIMESERIES` column, `ENABLE` and `NOVALIDATE` after a key, column masks and row filters on
`CREATE TABLE`, and the refusals of `OR REPLACE` with `IF NOT EXISTS`, of `IF NOT EXISTS` and of
`TBLPROPERTIES` on a temporary view, of more than one `TIMESERIES` column, of `TBLPROPERTIES` or
`OPTIONS` keys without values, of `CLUSTER BY NONE` on `CREATE TABLE`, of a quoted (not `$$`) body
or of `HANDLER` without a language other than SQL after a function's parameter list, of `DROP INDEX`
(`INVALID_STATEMENT_OR_CLAUSE`), of an empty or blank-holding unquoted `REFRESH` path
(`INVALID_SQL_SYNTAX`), and of `SYSTEM SEQUENCE BY` without `STORED AS BITEMPORAL` in an `AUTO CDC`
flow, or the reverse.

Databricks' own statements the shared tree has no node for, such as those of catalogs, shares,
recipients, connections, credentials, external locations, volumes, governed tags, policies,
procedures, materialized views and streaming tables, `SET TAG` and `UNSET TAG`, are checked against
their documented syntax (`parse/_helpers/commands/documented.rs`, in the notation that
`parse/_helpers/tree/forms.rs` reads) and kept as a gap named for the statement.

## Covered

- Queries: `SELECT [DISTINCT | ALL]`, aliases, `*` and `t.*` with `EXCEPT`, multi-part names,
  aliases with column lists, every join kind including `LEFT SEMI`/`LEFT ANTI`, `NATURAL`, `USING`
  and `LATERAL`, `LATERAL VIEW [OUTER]`, table-valued functions, `VALUES`, subqueries, `GROUP BY`
  with `ALL`, `ROLLUP`, `CUBE` and `GROUPING SETS`, `HAVING`, `QUALIFY`, `WINDOW`, `ORDER`, `SORT`,
  `DISTRIBUTE` and `CLUSTER BY`, `LIMIT [ALL]`, `OFFSET`, set operations, `WITH [RECURSIVE]`,
  `PIVOT`, `UNPIVOT`, `MATCH_RECOGNIZE` (`PARTITION BY`, `ORDER BY`, `MEASURES`, `ONE ROW` /
  `ALL ROWS PER MATCH [SHOW EMPTY MATCHES]`, `AFTER MATCH SKIP PAST LAST ROW`, `PATTERN` with
  anchors, groups, alternation, `PERMUTE` and quantifiers, and `DEFINE`), `TABLESAMPLE`, hints and
  the `|>` pipe operators. The alias after `PIVOT`, `UNPIVOT` and `MATCH_RECOGNIZE` is an
  `identifier`, as in a select item or pipe `AS`, so it may be a strict-non-reserved word such as
  `ANTI` unless a join begins there; a table alias may not.
- Expressions: literals, including typed and suffixed ones and `INTERVAL`, `CASE`, `CAST`,
  `TRY_CAST`, `::`, calls with `DISTINCT`, `FILTER`, `IGNORE`/`RESPECT NULLS` and `OVER` with frames,
  lambdas, field, subscript and semi-structured `:path` access (a JSON path of keys and
  subscripts), the predicates, `EXISTS`, scalar subqueries, and the complex data types.
- `INSERT INTO`/`OVERWRITE`, `MERGE INTO`, `UPDATE`, `DELETE`, `COPY INTO` (`Copy`) and
  `LOAD DATA` (`LoadData`).
- `CREATE [OR REPLACE] TABLE`, `REPLACE TABLE`, `CREATE TABLE … LIKE` (a `Like` constraint),
  `CREATE TABLE … [SHALLOW | DEEP] CLONE` (`clone_source`, with a temporal clause),
  `CREATE [OR REPLACE] [TEMPORARY] VIEW`, `CREATE SCHEMA`, `CREATE [OR REPLACE] [TEMPORARY]
  FUNCTION` (SQL bodies, `AS $$…$$` bodies, `AS 'class' USING …`), `DROP TABLE`, `DROP VIEW`,
  `DROP SCHEMA`, `DROP FUNCTION`, `UNDROP TABLE | MATERIALIZED VIEW | VOLUME`.
- `ALTER TABLE` (`AlterTable`): `ADD COLUMN[S]`, `DROP COLUMN[S]`, `RENAME [COLUMN]`,
  `ALTER | CHANGE [COLUMN]` with `TYPE`, `COMMENT`, `SET | DROP NOT NULL`, `SET DEFAULT`,
  `DROP DEFAULT`, Hive's `CHANGE old new type [NOT NULL]`, `ADD | DROP PARTITION`, `PARTITION (…) SET
  LOCATION`, `ADD CONSTRAINT`, `DROP CONSTRAINT` (with `CASCADE`), `DROP PARTITION` (with
  `PURGE`), `SET | UNSET TBLPROPERTIES` (with `IF EXISTS`), `SET | UNSET TAGS`, `SET LOCATION`,
  `CLUSTER BY`. `ALTER VIEW` (`AlterView`): `AS query`, `RENAME TO`, `SET | UNSET TBLPROPERTIES`,
  `[SET] OWNER TO`; its tags, `SET MANAGED`, `WITH SCHEMA …` and relationship constraints are an
  `AlterObject` of kind `VIEW`, its action naming the clause. `ALTER SCHEMA` (`AlterObject` of kind `SCHEMA`,
  its action naming the clause): properties, tags (named by identifiers, not strings), locations,
  collation, owner, `RETAIN DROPPED TO` and predictive optimization.
- `DESCRIBE` (`Describe`) of tables (`EXTENDED`, `FORMATTED`, `PARTITION`, `AS JSON`), queries,
  functions, procedures, schemas, `HISTORY`, `DETAIL` and the catalog objects; `EXPLAIN` (a
  `Describe` whose style is `EXPLAIN [mode]`, holding the statement). A parenthesized `DESCRIBE`
  in `FROM`, such as `FROM (DESCRIBE HISTORY t)`, is a `Subquery` holding the `Describe`.
- `SHOW` (`Show`) of tables, dropped tables, `TABLE EXTENDED`, views, schemas, catalogs,
  collations, functions, procedures, columns, `TBLPROPERTIES`, partitions, `CREATE TABLE`, the
  current schema, and `GRANTS` (the principal in `for_target`, the clause in `scope_kind` as the
  shared tree holds Snowflake's, such as `ON TABLE` or `TO RECIPIENT`, and the name in `scope`).
- `RESET [key]` (`ResetStatement`): the key as its name, such as `STATEMENT_TIMEOUT` or
  `spark.sql.ansi.enabled`, or no name for a bare `RESET`; text Spark's pattern does not read is
  refused. `EXPLAIN RESET` holds the same node.
- `FROM STREAM t`, `FROM STREAM(t)` and `FROM STREAM(f(…))` are a `Stream` holding the relation
  or table function call read; the parentheses hold no alias and no query.
- `CREATE VIEW … WITH METRICS` (`CreateView`): the YAML body is the view's query, a dollar-quoted
  literal, and `WITH METRICS` and `LANGUAGE` are its options. `CLUSTER BY ('text', …)` on
  `CREATE TABLE` is a `CLUSTER BY` property of the expressions.
- `@name.method(args)`, a templating macro call left in the text (such as `@py.f(a)`), is a
  `MethodCall` on the column `@name` (a dotted `@name.a.f()` qualifies the column), the shape
  Polyglot gives it; its arguments are expressions.
- `SET` (`SetStatement`) of a configuration (matched as Spark matches the text after `SET`), the
  time zone, the path, the catalog, variables and query tags (each `QUERY_TAGS['key']` a
  `Subscript` set to a string, `NULL` or the keyword `UNSET`); `USE [CATALOG | SCHEMA | DATABASE]`;
  `COMMENT ON`; `TRUNCATE TABLE`; `GRANT` and `REVOKE`; `DECLARE [OR REPLACE] [VARIABLE]`;
  `CACHE [LAZY] TABLE` and `UNCACHE TABLE`.

## Treed forms

`parse` and `parse_strict` keep these forms in the tree when the shape below reads every token the
parser checked. Otherwise, or when a kept value would take the tree past the nesting limit, the
form stays the gap named in the first column, and the verdict is the same either way.
`parse_strict_reviewed` keeps every one of them as that gap, so the formatter and lint refuse them
as they refuse any gap.

| Form | Construct | Tree |
| --- | --- | --- |
| `add`, `list` | `ADD` and `LIST` of a file, jar or archive (another resource type is refused) | a `UtilityStatement` of the keywords and each resource, split where a space falls, as Spark splits them: a resource written wholly as a string literal as a string, any other as its text as written |
| `restore`, `deny`, `refresh` | `RESTORE … {TIMESTAMP \| VERSION} AS OF`, `DENY privileges ON securable TO principal` (read as `GRANT`), `REFRESH path` (checked as Spark checks the resource path) | a `UtilityStatement` of the keywords and parts; `REFRESH` keeps a quoted path as a string and an unquoted one as its text as written |
| `cache_select` | `CACHE SELECT expr, … FROM name [WHERE expr]`, as documented | a `UtilityStatement` of its clauses; text the service reads as a query with `FROM` or `WHERE` as a name, as in `CACHE SELECT c1 FROM`, has an alias in their place; any other text it accepts stays the gap, unchecked but for a string after `FROM` |
| `describe_column`, `show_partition` | `DESCRIBE t column`, `PARTITION (…)` on `SHOW PARTITIONS` and `SHOW TABLE EXTENDED` | the `Describe` or `Show` holding the column or partition |
| `row_format`, `stored_as` | `ROW FORMAT DELIMITED \| SERDE` and `STORED AS \| BY` on `CREATE TABLE [… LIKE]` | properties of the table; `STORED AS` is marked as the Hive spelling, unlike `USING`. A storage handler's `SERDEPROPERTIES` stays the gap |
| `copy_columns` | `COPY INTO t (columns)` | the target as a `Schema` of the table and its columns |
| `constraint_validation` | `ENABLE \| DISABLE` then `VALIDATE \| NOVALIDATE` after a key in `CREATE TABLE` or a constraint in `ALTER TABLE ADD` | the constraint's modifiers; words repeated or out of that order stay the gap |
| `column_mask`, `row_filter` | `MASK` on a created or added column, `WITH ROW FILTER` on `CREATE TABLE` | a masking policy among the column's options; a property of the table |
| `owner`, `managed`, `serde`, `table_collation`, `recover_partitions`, `replace_partitioning`, `predictive_optimization`, `rename_partition`, `drop_primary_key`, `drop_foreign_key`, `drop_feature`, `row_filter`, `alter_column_position`, `column_mask`, `identity_sync`, `column_tags` | those `ALTER TABLE` actions: `[SET] OWNER TO`, `SET \| UNSET MANAGED`, `SET EXTERNAL`, `SET SERDE` and `SERDEPROPERTIES`, `DEFAULT COLLATION`, `RECOVER PARTITIONS`, `REPLACE PARTITIONED BY WITH CLUSTER BY`, predictive optimization, partition renames, dropped keys and features, `SET \| DROP ROW FILTER`, and a column's position, mask, `SYNC IDENTITY` and tags | a `SetProperty` under a fixed upper-case key from a closed list (`KEYED_ACTIONS`), such as `OWNER TO` or `COLUMN POSITION`, never the text as written |
| `owner` | `ALTER name [SET] OWNER TO principal`, a securable named without its kind | a `UtilityStatement` of kind `ALTER` holding the name and the `[SET] OWNER TO` principal |
| `relation_options` | `WITH (options)` after a table name in `FROM` | the table's `options`, each `key [=] value` marked when written without `=` |
| `identifier_clause_call` | `IDENTIFIER(name)(arguments)`, a function named by an `IDENTIFIER` clause in an expression | a `Function` named `IDENTIFIER` whose `name_clause` holds the clause's argument |
| `schema_binding`, `view_collation`, `view_partitioned_on`, `view_nocopy` | `WITH SCHEMA …`, `DEFAULT COLLATION`, `PARTITIONED ON` and `NOCOPY *` on `CREATE VIEW` | options of the view |
| `temporary_view_using`, `drop_temporary_table`, `drop_table_force`, `drop_temporary_function`, `undrop_with_id` | `CREATE TEMPORARY VIEW … USING`, `DROP TEMPORARY TABLE`, `DROP TABLE … FORCE`, `DROP TEMPORARY FUNCTION`, `UNDROP … WITH ID` | a `UtilityStatement` of the documented form |
| `compound`, `compound_cursor` | `BEGIN [[NOT] ATOMIC] … END` blocks, checked against Spark's `compoundBody` (a whole block takes no label), and the `DECLARE … CURSOR FOR query` they hold | a `ScriptingBlock`: nested blocks, `LOOP`, `WHILE`, `REPEAT` and `FOR [name AS] query` keep their begin and end labels, a begin label written as an `IDENTIFIER` clause as the clause's argument; `IF`, `CASE`, `LEAVE`, `ITERATE`, `GET DIAGNOSTICS`, handlers, conditions, cursors, `OPEN`, `FETCH`, `CLOSE`, `SIGNAL` and `RESIGNAL` are scripting statements; `SET name = value` assigns variables as `SET VAR` does; any other statement is an SQL member. A cursor declared `ASENSITIVE`, `INSENSITIVE` or `FOR READ ONLY` stays the gap `declare_cursor` |

## Held forms

These forms are read as trees by `parse` and `parse_strict`, but their layout review asks for
changes. `parse_strict_reviewed` keeps each one as the gap named in the first column. Unlike a
treed form, a held form counts as no earlier gap, so it changes no verdict.

| Form | Construct | Tree |
| --- | --- | --- |
| `alter_column` | `ALTER TABLE … {ALTER \| CHANGE} [COLUMN]` with `TYPE`, `COMMENT`, `{SET \| DROP} NOT NULL` or a default, and Hive's `CHANGE [COLUMN] name newName type` | an `AlterColumn` or `ChangeColumn` action |
| `alter_connection` | `ALTER CONNECTION` | a `UtilityStatement` of the documented form |
| `create_function`, `create_sql_function` | `CREATE FUNCTION … AS class [USING …]` and the SQL or foreign-language function | a `CreateFunction` |
| `insert_overwrite_directory_hive` | `INSERT OVERWRITE [LOCAL] DIRECTORY path` in Hive's form | an `Insert` whose directory holds the path, a delimited row format and a bare format name. `ESCAPED BY`, a SerDe, a quoted format name, input and output formats and `STORED BY` stay a gap |
| `query_tags` | `SET QUERY_TAGS ['key'] = value, …` | a `Set` of `QUERY_TAGS['key']` items |

## Gaps

A statement holding a construct the shared tree cannot hold becomes a `Command` with the
statement's text, and `Parsed.gaps` names each construct with its byte range. A gap statement is
accepted as opaque, never as parsed. For a statement gap (its first keyword), the text up to the
next top-level `;` is not checked further; every other gap's text is checked.

| Gap | Construct |
| --- | --- |
| a statement's first keyword, such as `analyze`, `reorg` or `call` | every statement not listed under Covered or below, such as `ANALYZE`, `REORG`, `CALL`, cursors and transactions |
| the statement's name, such as `create_catalog`, `alter_share`, `drop_policy`, `create_streaming_table`, `refresh_table` or `set_tag` | a Databricks statement with no shared-tree node, checked against its documented syntax: the documented `ALTER`, `CREATE` and `DROP` statements of catalogs (and foreign catalogs), connections, servers, credentials, external locations, governed tags, materialized views, streaming tables, policies, procedures, providers, recipients, shares and volumes; `DROP BLOOMFILTER INDEX`, `CONVERT TO DELTA`, `REFRESH FOREIGN`, `REFRESH MATERIALIZED VIEW`, `REFRESH [STREAMING] TABLE`, `REFRESH FUNCTION`, `SET TAG` and `UNSET TAG` |
| `analyze`, `fsck`, `generate`, `sync`, `reorg`, `call`, `clear_cache`, `list`, `execute_immediate`, `drop_variable` | `ANALYZE`, `FSCK REPAIR TABLE`, `GENERATE`, `SYNC` (a `SYNC TABLE` whose source is named other than its target is refused), `REORG`, `CALL`, `CLEAR CACHE`, `LIST path`, `EXECUTE IMMEDIATE`, `DROP TEMPORARY VARIABLE`: checked against their documented syntax, no shared node |
| `describe_policy`, `describe_credential`, `describe_location`, `describe_governed_tag` | `DESCRIBE POLICY`, `DESCRIBE {SERVICE \| STORAGE} CREDENTIAL`, `DESCRIBE EXTERNAL LOCATION`, `DESCRIBE GOVERNED TAG`: checked, no shared node |
| `show_policies`, `show_shares`, `show_all_in_share`, `show_groups`, `show_principals`, `show_volumes`, `show_statistics`, `show_governed_tags`, `show_securables` | the documented `SHOW` statements the shared `Show` does not hold: policies, shares, `ALL IN SHARE`, groups, users, providers, recipients, volumes, statistics, governed tags, connections, credentials and external locations; checked. Any other `SHOW` is refused, as Spark refuses it |
| `compound` | a `BEGIN … END` block whose tree would pass the depth limit, checked as the treed form `compound` is |
| `signal`, `open_cursor`, `fetch_cursor`, `close_cursor` | `SIGNAL`, `RESIGNAL` and the cursor statements outside a compound block: checked against their documented syntax |
| `optimize`, `vacuum`, `repair`, `msck` | `OPTIMIZE`, `VACUUM`, `[MSCK] REPAIR TABLE`: checked, but the shared tree has no node |
| `alter`, `create`, `drop`, `describe` | those statements of any other object kind with no documented form above, such as a group |
| `set` | `SET ROLE`, `SET RECIPIENT name` and `SET COLLATION name`; any other `SET` text Spark's patterns do not read is refused (`INVALID_SET_SYNTAX`), as are `SET QUERY_TAGS` without a key, `SET PATH` with a one-part schema and `SET TIME ZONE` with no zone |
| `bucket_spec`, `skew_spec` | the Hive `CLUSTERED BY … INTO … BUCKETS` and `SKEWED BY` table clauses |
| `insert_options`, `insert_replace_on`, `insert_replace_using`, `schema_evolution` | `INSERT … WITH (options)`, `REPLACE ON`/`REPLACE USING`, `WITH SCHEMA EVOLUTION` |
| `copy_by_position`, `copy_target_credential` | `COPY INTO t BY POSITION`, a credential on `COPY INTO`'s target |
| `multi_select_from` | `FROM … INSERT …` / `FROM … SELECT …` with more than one body |
| `changes`, `watermark`, `identified_by`, `nearest_by`, `subquery_sample`, `parenthesized_relation_sample` | `CHANGES`, `WATERMARK … DELAY OF INTERVAL …` (checked), `IDENTIFIED BY`, `NEAREST BY`, a sample or later relation clause after a parenthesized subquery or relation |
| `table_argument_partitioning` | `TABLE t PARTITION BY … ORDER BY …` as a function argument |
| `pivot_after_lateral_view`, `identifier_clause_function` | `PIVOT` after `LATERAL VIEW`, `IDENTIFIER(…)(…)` table functions in `FROM`, such calls with `DISTINCT`, `IGNORE NULLS` or `RESPECT NULLS` or wrapped by `WITHIN GROUP`, `FILTER` or a window, and clauses holding several arguments, a quantifier, or a named or `TABLE` argument |
| `change_column_position`, `replace_columns`, `partition_change_column`, `view_partition`, `alter_column_without_action` | column moves with `CHANGE`, `REPLACE COLUMNS`, Hive column changes in a partition, partitions of a view, a column named with no action after an action kept as a tree |
| `show_create_table_serde` | `SHOW CREATE TABLE … AS SERDE` |
| `declare_cursor`, `function_credentials`, `function_secrets`, `function_parameter_not_null` | `DECLARE … CURSOR`, a function's `CREDENTIALS` and `SECRETS`, a second `NOT NULL` on a SQL function's parameter |

## Lossy mappings

These parse without a gap, but the shared tree keeps less than the source said:

- Suffixed numbers (`1L`, `2BD`) become a `Cast` of the number to the suffix's type.
- `IS [NOT] DISTINCT FROM` becomes `NullSafeEq` (negated for `DISTINCT`), `RLIKE` and `REGEXP`
  become the `rlike` call, and `?::` becomes `TryCast`. (`DIV`, `>>>`, `POSITION … IN` and
  `OVERLAY … PLACING` become the `div`, `shiftrightunsigned`, `position` and `overlay` calls marked
  with what was written, so they keep their spelling.)
- `ROLLUP`, `CUBE` and `GROUPING SETS` become calls of those names; `WITH ROLLUP` and `WITH CUBE`
  become the same calls.
- `MINUS` becomes `EXCEPT`.
- A set operation or pipe operator that its body cannot hold, followed by `ORDER BY` or `LIMIT`,
  becomes `SELECT * FROM (body)`.
- Pipe `SET` and `DROP` become a `Star` with `replace` and `except`.
- `TIMESTAMP_LTZ` and `TIMESTAMP_NTZ` literals become a `Cast` to a custom type; collations on
  string types are dropped.
- `COPY *` on a view becomes `copy_grants`.
- A function's `COMMENT`, `SPECIFIC` and `DEFAULT COLLATION` become `options` properties.
- `SHOW TBLPROPERTIES t (key)` holds the key as the `scope` of `scope_kind` `PROPERTY`, a key
  written as a string literal as a string and any other as its dotted identifier: the shared `Show` has no field for
  a property key.
- `GRANT`, `REVOKE`, `CACHE` and `UNCACHE` keep their object's name as one dotted identifier.
- A `SET` configuration value, and a time zone that is neither a string nor `LOCAL`, become `Var`
  text.
- A `MATCH_RECOGNIZE` pattern is kept as its source text, after it is checked.

## Implementation notes

- Form patterns (`parse/_helpers/tree/forms.rs`) are space-separated sequences of: an upper-case
  word, matched without case; a punctuation token such as `(` or `=`; a lower-case slot naming a
  grammar rule (see `slot`); `[ … ]` for an optional part, `{ … }` for a group, `|` between
  alternatives, and a `...` or `,...` after an item for one or more of it, bare or
  comma-separated. Matching follows every reading at once, as a set of token positions, so an
  optional part never hides a later one. When no pattern reads a statement, the furthest failure
  is reported. A matched statement's tree is its keyword clauses in order, each a property of its
  keywords and values. `IF [NOT] EXISTS`, `IGNORE NULL UPDATES`, `ON METASTORE` and `FOR TABLES`
  end their clause unless an optional part opened right after them goes on with it, as
  `IGNORE NULL UPDATES ON columns` and `FOR TABLES WHEN expr` do. `* EXCEPT (columns)` is a star
  with those columns excepted.
- The scanner has no `>>` or `>>>` operator: `>` is always one token, as Spark's lexer makes it
  inside `ARRAY<…>`, `MAP<…>` and `STRUCT<…>`, and the grammar joins adjacent `>`s into a shift.
  `REGEXP` is the same token as `RLIKE`. A doubled quote stands for one quote; where backslash
  escapes apply, a backslash escapes the byte after it.
- `MINUS` among the `strictNonReserved` words is the lexer's `SETMINUS`.
- `queryTerm` precedences, all left-associative: pipe operators (1), `UNION`, `EXCEPT` and `MINUS`
  (2), and `INTERSECT` (3). A pipe operator extends its input itself only when the input is a plain
  star select (for some operators, also one without `WHERE`).
- In `OPTIONS (…)` on `CREATE TABLE`, adjacent strings are the key and its value unless `=`
  follows them. A column's reference may also be written `FOREIGN KEY REFERENCES`.
- A view's `COPY *` means a replaced view keeps its grants, comments and tags.
- In `WATERMARK`, the `namedExpression`'s alias cannot be the `DELAY` that begins `DELAY OF`.
- `functionTableArgument` tries `TABLE ( multipartIdentifier )` first, so `TABLE (SELECT)` names a
  table.
- A `MATCH_RECOGNIZE` `PATTERN` term is a variable, `^`, `$`, a group or `PERMUTE (…)`, each with an
  optional quantifier.
- A function's characteristics may come before or after its body. After a parameter list, the body
  is a `$$` string, and `HANDLER` names a function of a language other than SQL.
- `BEGIN TRANSACTION` and `BEGIN WORK` start a transaction rather than a compound block.
- `DESCRIBE HISTORY` and `DESCRIBE DETAIL` of a quoted path name a table by its location.
  `USE CATALOG 'name'` names the catalog by a string.
- `SET PATH = …` text that the path elements do not read to its end is a configuration, as in
  Spark.
- In `GRANT … ON VIEW TO u`, a kind word followed by `TO` or `FROM` and then a principal is the
  securable's name, except a bare `CATALOG` or `METASTORE`, which is that securable left unnamed:
  the service answers `ON CATALOG TO u` by asking for the catalog's name.
