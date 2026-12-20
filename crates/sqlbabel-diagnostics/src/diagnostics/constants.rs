//! The diagnostic code registry, the one source of every `SBL` code; append only, see codes.lock.

use crate::diagnostics::models::{CodeEntry, DialectRuleCode, Palette};

/// The prefix of a parse refusal's reason, before the parser's own message.
pub const UNPARSED_PREFIX: &str = "the SQL does not parse: ";
/// The words of an unresolved name's reason when it matches a declared name only ignoring case.
pub const CASE_ONLY_MATCH: &str = "only without regard to case";
/// The help for such a name, replacing SBL0004's own.
pub const CASE_ONLY_MATCH_HELP: &str = "Snowflake folds unquoted names to upper case, so declare \
    the relation or column in a source file as the SQL resolves it (`ORDERS` for `FROM orders`), or \
    quote the name in the SQL to keep its case";
/// How an unresolved qualified function call's reason ends when no schema function has its name.
pub const UNKNOWN_FUNCTION_SUFFIX: &str =
    "` is not in the schema; declare it under its qualified name, such as `DATABASE.SCHEMA.NAME`";
/// How an unresolved qualified function call's reason ends when it names functions in several databases.
pub const AMBIGUOUS_FUNCTION_SUFFIX: &str =
    " in the schema; call it by its full name, or set the session's DATABASE, to pick one";
/// The help for an unresolved qualified function call, replacing SBL0004's own.
pub const FUNCTION_NAME_HELP: &str = "declare the function in the project's `functions/` folder, or \
    in the schema's functions, under the qualified name the call resolves to";
/// The words of an unresolved name's reason when two result columns share a name.
pub const REPEATED_RESULT_NAME: &str = "repeats an earlier result column's name";
/// The label of an unaliased item Snowflake names after its text.
pub const UNALIASED_TEXT_NAME: &str = "Snowflake names this column after its text";
/// The label of an unaliased literal or path, whose Snowflake name keeps its quotes or path, so no alias is suggested.
pub const UNALIASED_QUOTED_NAME: &str =
    "Snowflake names this column after its full text, quotes and path included";
/// The help for an unaliased literal or path.
pub const UNALIASED_QUOTED_NAME_HELP: &str = "add an alias, which names the column in both engines";
/// The help for such a name, replacing SBL0004's own.
pub const REPEATED_RESULT_NAME_HELP: &str =
    "give each result column its own alias, such as `SELECT 1 AS first, 1 AS second`";
/// SBL0003's help where a function's operand has a type its rule does not cover.
pub const FUNCTION_OPERAND_HELP: &str = "the label names the operand types this function covers; \
    cast the operand to one of them where that keeps the statement's meaning, such as \
    `CAST(x AS TIMESTAMP_NTZ)` for a TIMESTAMP_LTZ in a UTC session";
/// The help of a type condition in Snowflake SQL, whose project sources may declare column types.
pub const TYPE_CONDITION_HELP: &str = "declare the columns' Snowflake types in the project's sources, \
    or cast the values to a type it supports; for a function, cast them to a type the label names";
/// A NOT IN subquery whose output may contain NULLs.
pub const NOT_IN_NULLABLE_REASON: &str = "NOT IN outside WHERE or paired with another NOT IN by OR needs a subquery proven \
    to hold no NULL, because Snowflake can reject it with error 2031";
/// The opt-in for this condition does not cover other NOT IN refusals.
pub const NOT_IN_NULLABLE_HELP: &str = "a NOT NULL declaration alone does not prove the subquery excludes NULLs. \
    Allow `not_in_nullable` only if you accept that DuckDB may return rows when Snowflake would reject the query";
/// The help of a function's type condition in another source dialect, without the Snowflake cast FUNCTION_OPERAND_HELP shows.
pub const DIALECT_FUNCTION_OPERAND_HELP: &str = "the label names the operand types this function \
    covers; cast the operand to one of them where that keeps the statement's meaning";
/// BigQuery can count NULLs in the quantile population, unlike DuckDB's discrete aggregate.
pub const QUANTILE_NULLS: &str =
    "DuckDB's quantile_disc skips NULLs and cannot preserve RESPECT NULLS";
/// Changing the population is a separate decision from accepting a different estimate.
pub const QUANTILE_NULLS_HELP: &str = "even with estimate, DuckDB skips NULLs when ranking values; use IGNORE NULLS only if those rows should not count";
/// The help of a type condition in another source dialect, which reads no project sources, after "cast the values to the" and the dialect's name.
pub const DIALECT_TYPE_CONDITION_HELP: &str = "types it supports; for a function, cast them to a \
    type the label names, where that keeps the statement's meaning";
/// The words of a refusal reading a TIMESTAMP_TZ's local time, which needs the offset DuckDB drops.
pub const ZONED_LOCAL_TIME: &str =
    "which reads the local time of an offset DuckDB's TIMESTAMPTZ drops";
/// Why such a reading is refused, a note on its diagnostic.
pub const ZONED_LOCAL_TIME_NOTE: &str = "a Snowflake TIMESTAMP_TZ stores each value's own UTC \
    offset, and local dates, times, day boundaries and formats read that offset; DuckDB's \
    TIMESTAMPTZ keeps only the instant, so SQLBabel cannot reproduce them and adds no columns or \
    hidden state to keep the offset";
/// The help for such a reading, replacing SBL0003's own.
pub const ZONED_LOCAL_TIME_HELP: &str = "convert the value to a wall time first: \
    `CONVERT_TIMEZONE('UTC', col)::TIMESTAMP_NTZ` for UTC, or \
    `CONVERT_TIMEZONE(<zone column>, col)::TIMESTAMP_NTZ` for local day boundaries in a known zone";
/// The delimiters of a dbt Jinja expression or statement, which Snowflake never parses.
pub const JINJA_MARKERS: [&str; 2] = ["{{", "{%"];
/// The help for SQL that does not parse where it holds Jinja: it was pasted before dbt compiled it.
pub const JINJA_HELP: &str = "this looks like uncompiled dbt Jinja; run `dbt compile` and check \
    the SQL it writes under target/compiled";
/// The prefix of a complexity guard's message, before the rest of its `E_GUARD_*` name.
pub const GUARD_PREFIX: &str = "E_GUARD_";
/// The longest source line shown in full; longer lines show a window around the span.
pub const MAX_SHOWN_LINE: usize = 120;
/// How many columns a tab takes when a source line is shown.
pub const TAB_WIDTH: usize = 4;
/// No styling: rendered diagnostics are plain text.
pub const PLAIN_PALETTE: Palette = Palette {
    error: "",
    warning: "",
    message: "",
    gutter: "",
    note: "",
    help: "",
    success: "",
    keyword: "",
    string: "",
    number: "",
    comment: "",
    identifier: "",
    reset: "",
};
/// rustc's terminal colours for diagnostics, and SQL highlighting colours for converted output.
pub const ANSI_PALETTE: Palette = Palette {
    error: "\x1b[1;31m",
    warning: "\x1b[1;33m",
    message: "\x1b[1m",
    gutter: "\x1b[1;34m",
    note: "\x1b[1m",
    help: "\x1b[1;36m",
    success: "\x1b[1;32m",
    keyword: "\x1b[35m",
    string: "\x1b[32m",
    number: "\x1b[33m",
    comment: "\x1b[2m",
    identifier: "\x1b[36m",
    reset: "\x1b[0m",
};

/// SQL that does not parse.
pub const PARSE_FIDELITY: &str = "SBL0001";
/// No verified rule converts the construct.
pub const MISSING_RULE: &str = "SBL0002";
/// The construct's operand types fall outside every rule's proven conditions.
pub const TYPE_CONDITION: &str = "SBL0003";
/// A relation or column name does not resolve.
pub const UNRESOLVED_NAME: &str = "SBL0004";
/// DuckDB cannot express the construct's meaning.
pub const NOT_EXPRESSIBLE: &str = "SBL0005";
/// Conversion took longer, or emitted more SQL, than its budget.
pub const CONVERSION_BUDGET: &str = "SBL0006";
/// The session parameters match no recorded session profile.
pub const SESSION_PARAMETERS: &str = "SBL0007";
/// The conversion needs a known difference that isn't allowed in this mode.
pub const DIVERGENCE_REFUSED: &str = "SBL0008";
/// An unaliased select item's Snowflake-generated column name is not verified.
pub const UNALIASED_OUTPUT_NAME: &str = "SBL0009";
/// The construct name of that refusal, which its code is registered under.
pub const UNALIASED_OUTPUT_NAME_CONSTRUCT: &str = "unaliased_output_name";
/// A Python table call whose input cannot be evaluated separately per partition.
pub const PYTHON_TABLE_CALL: &str = "python_table_call";
/// The longest unaliased item text whose upper-cased name SBL0009's help suggests as the alias.
pub const SUGGESTED_NAME_MAX_CHARS: usize = 80;

/// Every diagnostic code, in the order issued.
pub const CODES: &[CodeEntry] = &[
    CodeEntry {
        code: PARSE_FIDELITY,
        name: "parse_fidelity",
        alias: None,
        title: "the SQL does not parse",
        help: None,
        explanation: "SQLBabel's Snowflake parser could not read the SQL, so nothing in it was \
            converted. The span points where the parser stopped and the label carries the \
            parser's message. Check the SQL at that point against Snowflake's grammar; if \
            Snowflake accepts the statement, SQLBabel's parser is missing the syntax and the \
            statement should be reported with the label. Where the line holds dbt Jinja, the help says \
            to compile the model with dbt first, since Snowflake does not parse Jinja either.",
        example: r#"echo "SELECT a, FROM orders WHERE (b = 1" | sqlbabel check"#,
    },
    CodeEntry {
        code: MISSING_RULE,
        name: "missing_rule",
        alias: None,
        title: "SQLBabel can't convert this yet",
        help: None,
        explanation: "SQLBabel converts only what it has checked against results recorded in \
            Snowflake. Nothing checked converts the construct at the span yet, so the statement \
            is refused rather than turned into SQL that might mean something else in DuckDB. \
            Rewrite the statement without it; `sqlbabel census` shows which constructs a body of \
            SQL needs.",
        example: r#"echo "SELECT LAST_QUERY_ID() AS id" | sqlbabel convert --no-config"#,
    },
    CodeEntry {
        code: TYPE_CONDITION,
        name: "type_condition",
        alias: None,
        title: "SQLBabel can't convert this for these types",
        help: Some(TYPE_CONDITION_HELP),
        explanation: "SQLBabel converts the construct at the span only for the types checked \
            against Snowflake, and the values here have other types, or types SQLBabel could not \
            work out. Declaring the relation's columns and types in the project's sources often \
            settles the types; an explicit cast to a supported type also works when it keeps the \
            statement's meaning.",
        example: r#"echo "SELECT FLOOR('abc') AS f" | sqlbabel convert --no-config"#,
    },
    CodeEntry {
        code: UNRESOLVED_NAME,
        name: "unresolved_name",
        alias: None,
        title: "SQLBabel doesn't know this name",
        help: Some(
            "declare the relation and its columns in a source file of the project (`sources/*.yml`)",
        ),
        explanation: "Converting a statement needs to know what each relation and column name \
            refers to and what type it has. The name at the span is unknown, or matches more \
            than one column. Add the relation and its columns to a source file in the project's \
            `sources/` folder, or qualify an ambiguous column with its relation.",
        example: r#"echo "SELECT a FROM orders" | sqlbabel convert --no-config"#,
    },
    CodeEntry {
        code: NOT_EXPRESSIBLE,
        name: "not_expressible",
        alias: None,
        title: "DuckDB can't do what Snowflake does here",
        help: None,
        explanation: "The construct at the span does something in Snowflake that DuckDB has no \
            way to reproduce, for the reason in the label, so no later version will convert it \
            as written. Rewrite the statement so it does not depend on that behaviour.",
        example: "no construct is declared inexpressible yet; one would be refused with the reason as its label",
    },
    CodeEntry {
        code: CONVERSION_BUDGET,
        name: "conversion_budget",
        alias: None,
        title: "Converting this took too long or produced too much SQL",
        help: Some("split the statement into smaller statements"),
        explanation: "Converting the statement took longer, or produced more DuckDB SQL, than \
            SQLBabel allows for one statement, which keeps one unusual input from stalling a \
            run. Splitting the statement, for example into common table expressions or separate \
            statements, usually brings it under the limit.",
        example: "a statement whose conversion runs past the time budget or emits more DuckDB SQL than it allows",
    },
    CodeEntry {
        code: SESSION_PARAMETERS,
        name: "session_parameters",
        alias: None,
        title: "SQLBabel can't convert for these session settings",
        help: Some("run the SQL in a session whose settings SQLBabel has checked"),
        explanation: "Converted SQL is checked against Snowflake under particular session \
            settings. The settings given differ from every checked set, so nothing is known to \
            convert correctly for that session. The label names the settings; settings left \
            unset take Snowflake's documented defaults.",
        example: r#"echo "SELECT 1 AS one" | sqlbabel convert --no-config --session WEEK_START=1"#,
    },
    CodeEntry {
        code: DIVERGENCE_REFUSED,
        name: "divergence_refused",
        alias: None,
        title: "This needs a known difference that isn't allowed",
        help: Some(
            "the help gives the one fix that works here, such as allowing the known difference in \
             sqlbabel.toml; `sqlbabel explain <name>` describes it",
        ),
        explanation: "The construct at the span converts only with a known difference between \
            Snowflake and DuckDB, where DuckDB may raise an error or give a different value. The \
            message names it, the label says what differs, and the note says when that is fine \
            and when it is wrong. sqlbabel.toml, or the defaults without one, does not allow it \
            here, so the statement is refused. Allow it if your use is one where it is fine, or \
            rewrite the statement without the construct; `sqlbabel explain --differences` lists \
            every known difference and whether it is allowed.",
        example: r#"echo "SELECT HASH(1) AS h" | sqlbabel convert --no-config"#,
    },
    CodeEntry {
        code: UNALIASED_OUTPUT_NAME,
        name: UNALIASED_OUTPUT_NAME_CONSTRUCT,
        alias: None,
        title: "This column needs an alias, because SQLBabel can't be sure of the name Snowflake gives it",
        help: Some("add an alias, such as `AS total`, which names the column in both engines"),
        explanation: "Snowflake names an unaliased select item after its written text, \
            upper-cased in full with spacing, comments and quotes kept and cut at 255 \
            characters, and a converted query must return the same column names. SQLBabel \
            writes that name as an alias for the shapes checked against Snowflake: literals in \
            any spelling, columns, arithmetic, ||, comparisons, AND, OR, NOT, IS NULL, \
            parentheses, casts, CASE, IFF, the clock functions and a list of functions and \
            aggregates, nested freely. Other items, such as paths, window functions, non-ASCII \
            text, line comments or unlisted functions, are refused rather than converted under a \
            name that might differ. The help suggests the exact alias; an alias fixes the name in \
            both engines.",
        example: r#"echo "SELECT 'café' || 'b'" | sqlbabel convert --no-config"#,
    },
    CodeEntry {
        code: "SBL0010",
        name: PYTHON_TABLE_CALL,
        alias: None,
        title: "SQLBabel can't isolate this Python table function's partitions",
        help: Some("use a CROSS JOIN with OVER (PARTITION BY ...) on one input relation"),
        explanation: "The Python runtime reads the arguments before executing the converted SQL. \
            Each partition must be available from the input alone, without references to outer rows.",
        example: "SELECT t.total FROM lines l CROSS JOIN TABLE(totals(l.qty)) t",
    },
    CodeEntry {
        code: "SBL0101",
        name: "input_too_large",
        alias: Some("E_GUARD_INPUT_TOO_LARGE"),
        title: "the input is larger than the parser accepts",
        help: Some("split the input into smaller files"),
        explanation: "The parser refuses inputs beyond a fixed size so that one input cannot \
            exhaust memory. Split the SQL into several inputs and convert each.",
        example: r#"python3 -c "print('SELECT 1;' * 2000000)" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0102",
        name: "token_budget_exceeded",
        alias: Some("E_GUARD_TOKEN_BUDGET_EXCEEDED"),
        title: "the input has more tokens than the parser accepts",
        help: Some("split the input into smaller statements or files"),
        explanation: "The parser refuses inputs with more tokens than its budget so that \
            parsing time stays bounded. Split the SQL into several statements or inputs.",
        example: r#"python3 -c "print('SELECT 1;' * 400000)" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0103",
        name: "nesting_depth_exceeded",
        alias: Some("E_GUARD_NESTING_DEPTH_EXCEEDED"),
        title: "brackets nest deeper than the parser accepts",
        help: Some(
            "remove redundant parentheses, or move nested parts into common table expressions; \
             the limit of 512 is fixed, and --max-call-depth can't raise it",
        ),
        explanation: "Parentheses, brackets and braces nest deeper at the span than the \
            parser's limit of 512. The limit keeps parsing from exhausting the stack, and no \
            setting raises it. Redundant parentheses can be removed; deeply nested subqueries \
            can usually become common table expressions.",
        example: r#"python3 -c "print('SELECT ' + '(' * 600 + '1' + ')' * 600)" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0104",
        name: "parser_depth_exceeded",
        alias: Some("E_GUARD_PARSER_DEPTH_EXCEEDED"),
        title: "the statement nests deeper than the parser accepts",
        help: Some("move nested parts into common table expressions"),
        explanation: "The parser's recursion reached its depth limit at the span. The limit \
            keeps parsing from exhausting the stack. Restructure the deepest part of the \
            statement, for example with common table expressions.",
        example: r#"python3 -c "print('SELECT ' + 'NOT ' * 2000 + 'TRUE')" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0105",
        name: "ast_depth_exceeded",
        alias: Some("E_GUARD_AST_DEPTH_EXCEEDED"),
        title: "the parsed statement nests deeper than SQLBabel accepts",
        help: Some(
            "move nested parts into common table expressions; the limit of 512 is fixed, and \
             --max-call-depth can't raise it",
        ),
        explanation: "The statement parsed, but its tree nests deeper than the limit of 512 \
            SQLBabel places on later analysis, which keeps conversion from exhausting the stack. \
            No setting raises it. Restructure the deepest part of the statement.",
        example: r#"python3 -c "print('SELECT ' + 'CASE WHEN TRUE THEN ' * 600 + '1' + ' END' * 600)" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0106",
        name: "ast_budget_exceeded",
        alias: Some("E_GUARD_AST_BUDGET_EXCEEDED"),
        title: "the parsed statement is larger than SQLBabel accepts",
        help: Some("split the statement into smaller statements"),
        explanation: "The statement parsed into more tree nodes than SQLBabel's budget, which \
            keeps conversion time and memory bounded. Split it into smaller statements.",
        example: "a statement that parses into more than a million tree nodes",
    },
    CodeEntry {
        code: "SBL0107",
        name: "function_nesting_depth_exceeded",
        alias: Some("E_GUARD_FUNCTION_NESTING_DEPTH_EXCEEDED"),
        title: "function calls nest deeper than SQLBabel accepts",
        help: Some(
            "compute inner calls in a common table expression first, or raise the limit, up to \
             512, with --max-call-depth (command line) or max_call_depth= (Python)",
        ),
        explanation: "Function calls nest inside each other deeper than SQLBabel's limit at \
            the span, 256 by default. Compute the innermost calls in a common table expression \
            or a subquery and refer to their results, or raise the limit with \
            `--max-call-depth` on the command line or `max_call_depth=` in Python. The limit \
            goes up to 512, the parser's fixed nesting limit.",
        example: r#"python3 -c "print('SELECT ' + 'ABS(' * 300 + '1' + ')' * 300)" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0201",
        name: "set_operation_all",
        alias: None,
        title: "Snowflake does not support INTERSECT, EXCEPT or MINUS with ALL",
        help: Some("drop ALL to compare distinct rows; only UNION accepts ALL in Snowflake"),
        explanation: "Snowflake accepts ALL only after UNION. INTERSECT ALL, EXCEPT ALL and \
            MINUS ALL parse, but Snowflake rejects them as an unsupported feature, so there is \
            no Snowflake meaning to convert. Without ALL the \
            operators compare distinct rows; keeping duplicates needs a rewrite, for example \
            numbering each row with ROW_NUMBER() over all columns and comparing those pairs.",
        example: r#"echo "SELECT id FROM orders INTERSECT ALL SELECT id FROM returns" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0202",
        name: "lock_wait",
        alias: None,
        title: "Snowflake does not support WAIT in FOR UPDATE",
        help: Some("remove the WAIT clause"),
        explanation: "FOR UPDATE WAIT n parses, but Snowflake rejects it as an unsupported \
            feature, so the statement never runs there. Remove the WAIT clause; Snowflake's \
            lock timeout comes from the LOCK_TIMEOUT session parameter instead.",
        example: r#"echo "SELECT order_id FROM orders FOR UPDATE WAIT 7" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0203",
        name: "qualify_without_window",
        alias: None,
        title: "QUALIFY needs a window function",
        help: Some(
            "move the condition to WHERE or HAVING, or filter on a window function's result",
        ),
        explanation: "Snowflake evaluates QUALIFY after window functions, and rejects a \
            QUALIFY clause when neither the SELECT list nor QUALIFY itself calls a window \
            function (Snowflake error 992). A window function the QUALIFY condition reaches \
            through a SELECT-list alias counts. A condition on plain columns belongs in WHERE, \
            and one on aggregates in HAVING.",
        example: r#"echo "SELECT 1 QUALIFY TRUE" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0204",
        name: "star_filter_drops_named_column",
        alias: None,
        title: "REPLACE or RENAME names a column the star's ILIKE pattern removed",
        help: Some("name a column the ILIKE pattern keeps, or widen the pattern"),
        explanation: "In `* ILIKE 'pattern' REPLACE (...)` or `RENAME (...)`, Snowflake applies \
            the pattern first, ignoring case, and rejects a REPLACE or RENAME of a column the \
            pattern did not keep (Snowflake error 1431). A name that fails the pattern ignoring \
            case fails it whatever the table holds, so no schema is needed to see it.",
        example: r#"echo "SELECT * ILIKE '%_id' REPLACE (price * 2 AS price) FROM orders" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0205",
        name: "window_without_over",
        alias: None,
        title: "A window function needs an OVER clause",
        help: Some("add an OVER clause, such as `OVER (ORDER BY ...)`"),
        explanation: "CUME_DIST, PERCENT_RANK and NTH_VALUE are window functions only: \
            Snowflake rejects a call to one without an OVER clause when compiling the query \
            (Snowflake error 2064, missing window specification), so the statement never runs \
            there. Add the OVER clause that says which rows the function ranks or reads.",
        example: r#"echo "SELECT CUME_DIST() AS d FROM orders" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0206",
        name: "double_equals",
        alias: None,
        title: "Unknown function ==",
        help: Some("compare with `=`"),
        explanation: "Snowflake has no `==` operator. The statement parses, but Snowflake reads \
            `==` as a call to a function of that name and rejects the query when compiling it \
            (Snowflake error 2139, unknown function), so the statement never runs there. Other \
            dialects read `==` as `=`; SQLBabel does not, because that would convert SQL \
            Snowflake rejects. Write `=` instead.",
        example: r#"echo "SELECT order_id FROM orders WHERE status == 'shipped'" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0211",
        name: "unsupported_type_literal",
        alias: None,
        title: "Snowflake has no literal of this date-time type",
        help: Some("cast the string instead, e.g. `'2026-01-02'::TIMESTAMP_NTZ(3)`"),
        explanation: "Only DATE, TIME and TIMESTAMP take a string as a typed literal in \
            Snowflake, and only without a precision. A date-time type with a precision before \
            a string, such as TIMESTAMP_NTZ(3), DATETIME(3), TIMESTAMP(3) or TIME(3), parses, \
            but Snowflake rejects it as an unsupported data type literal (Snowflake error \
            2121). Without a precision, TIMESTAMP_NTZ, TIMESTAMP_LTZ, TIMESTAMP_TZ or DATETIME \
            before a string is a syntax error. Cast the string with `::` or CAST, or call \
            TO_TIMESTAMP_NTZ, TO_TIMESTAMP_LTZ, TO_TIMESTAMP_TZ, TO_TIMESTAMP or TO_TIME.",
        example: r#"echo "SELECT TIMESTAMP_NTZ(3) '2026-01-02 03:04:05' AS v" | sqlbabel check"#,
    },
    CodeEntry {
        code: "SBL0301",
        name: "postgres_function_without_language",
        alias: None,
        title: "No language specified",
        help: Some("add LANGUAGE and the body's language, such as `LANGUAGE sql`"),
        explanation: "PostgreSQL rejects CREATE FUNCTION or CREATE PROCEDURE with a quoted body \
            and no LANGUAGE clause (SQLSTATE 42P13); only a SQL-standard body, RETURN or BEGIN \
            ATOMIC, implies SQL.",
        example: r#"echo "CREATE FUNCTION total() RETURNS int AS 'SELECT 1'" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0302",
        name: "postgres_function_without_result_type",
        alias: None,
        title: "Function result type must be specified",
        help: Some("add RETURNS and the result type, or OUT parameters"),
        explanation: "PostgreSQL rejects CREATE FUNCTION with neither RETURNS nor OUT parameters \
            (SQLSTATE 42P13), since nothing says what the function returns.",
        example: r#"echo "CREATE FUNCTION total() LANGUAGE sql AS 'SELECT 1'" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0303",
        name: "postgres_repeated_with_name",
        alias: None,
        title: "WITH query name is specified more than once",
        help: Some("give each common table expression its own name"),
        explanation: "PostgreSQL rejects a WITH clause that names two common table expressions \
            alike (SQLSTATE 42712), since a reference could not say which one it reads.",
        example: r#"echo "WITH w AS (SELECT 1), w AS (SELECT 2) DELETE FROM orders" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0304",
        name: "postgres_routine_without_body",
        alias: None,
        title: "No function body specified",
        help: Some("add the body, with AS '...' or a SQL-standard body"),
        explanation: "PostgreSQL rejects CREATE FUNCTION or CREATE PROCEDURE with no AS clause \
            and no SQL-standard body (SQLSTATE 42P13).",
        example: r#"echo "CREATE PROCEDURE refresh() LANGUAGE plpgsql" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0305",
        name: "postgres_row_subquery_width",
        alias: None,
        title: "Row compared with a sub-select of another width",
        help: Some("select as many columns in the sub-select as the row has values"),
        explanation: "PostgreSQL rejects a row compared with a sub-select that returns more or \
            fewer columns than the row has values (SQLSTATE 42601).",
        example: r#"echo "SELECT ROW(1, 2) = (SELECT 1)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0306",
        name: "postgres_repeated_parameter_name",
        alias: None,
        title: "Parameter name is used more than once",
        help: Some("give each parameter its own name"),
        explanation: "PostgreSQL rejects a function or procedure whose parameters repeat a name \
            (SQLSTATE 42P13).",
        example: r#"echo "CREATE FUNCTION total(a int, a int) RETURNS int LANGUAGE sql RETURN 1" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0307",
        name: "postgres_order_by_position_out_of_range",
        alias: None,
        title: "ORDER BY position is not in the select list",
        help: Some(
            "order by a position from 1 to the number of result columns, or by an expression",
        ),
        explanation: "PostgreSQL reads a number in ORDER BY as a result column's position and \
            rejects one below 1 or past the last result column (SQLSTATE 42P10).",
        example: r#"echo "SELECT id FROM orders ORDER BY 2 USING <" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0308",
        name: "postgres_missing_from_entry",
        alias: None,
        title: "Missing FROM-clause entry for table",
        help: Some("qualify the column with a table or alias the FROM clause names"),
        explanation: "PostgreSQL rejects a column qualified by a table or alias no FROM clause in \
            scope names (SQLSTATE 42P01), whatever tables exist.",
        example: r#"echo "SELECT shop.orders.id" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0309",
        name: "postgres_star_without_from",
        alias: None,
        title: "SELECT * with no tables specified is not valid",
        help: Some("add a FROM clause, or name the values to select"),
        explanation: "PostgreSQL rejects `*` in a SELECT with no FROM clause (SQLSTATE 42601), \
            since there are no columns for it to stand for.",
        example: r#"echo "SELECT *" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0310",
        name: "postgres_on_commit_permanent_table",
        alias: None,
        title: "ON COMMIT can only be used on temporary tables",
        help: Some("create the table as TEMPORARY, or drop the ON COMMIT clause"),
        explanation: "PostgreSQL rejects ON COMMIT on a table that is not temporary (SQLSTATE \
            42P16), since only a temporary table ends with the transaction.",
        example: r#"echo "CREATE TABLE totals (id int) ON COMMIT DROP" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0311",
        name: "postgres_locked_relation_not_in_from",
        alias: None,
        title: "Relation in FOR UPDATE is not in the FROM clause",
        help: Some("name in FOR UPDATE OF only tables or aliases the FROM clause reads"),
        explanation: "PostgreSQL rejects a locking clause that names a relation the query's FROM \
            clause does not read (SQLSTATE 42P01).",
        example: r#"echo "SELECT id FROM orders FOR UPDATE OF returns" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0312",
        name: "postgres_cast_to_same_type",
        alias: None,
        title: "Source data type and target data type are the same",
        help: Some("cast between two different types"),
        explanation: "PostgreSQL rejects CREATE CAST from a type to itself (SQLSTATE 42P17).",
        example: r#"echo "CREATE CAST (int AS int) WITH INOUT" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0313",
        name: "postgres_operator_without_argument_types",
        alias: None,
        title: "Operator argument types must be specified, the right one at least",
        help: Some("add RIGHTARG, and LEFTARG for a binary operator"),
        explanation: "PostgreSQL rejects CREATE OPERATOR with no RIGHTARG (SQLSTATE 42P13), since \
            a prefix or binary operator needs its right argument's type.",
        example: r#"echo "CREATE OPERATOR === (FUNCTION = int4eq)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0314",
        name: "postgres_any_all_without_array",
        alias: None,
        title: "ANY and ALL over a value need an array on the right",
        help: Some("compare with an array, such as `ANY (ARRAY[1, 2])`, or with a sub-select"),
        explanation: "PostgreSQL rejects ANY, SOME or ALL with a parenthesised value that is no \
            array and no sub-select (SQLSTATE 42809).",
        example: r#"echo "SELECT 1 = ANY (1)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0315",
        name: "postgres_repeated_argument_name",
        alias: None,
        title: "Argument name is used more than once",
        help: Some("pass each named argument once"),
        explanation: "PostgreSQL rejects a call that passes two arguments under one name \
            (SQLSTATE 42601).",
        example: r#"echo "SELECT concat_ws(sep => ',', sep => ';')" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0316",
        name: "postgres_unique_keys_non_string",
        alias: None,
        title: "WITH UNIQUE KEYS reads only a string argument",
        help: Some("pass the JSON as text, or drop WITH UNIQUE KEYS"),
        explanation: "PostgreSQL checks keys for uniqueness only while it parses JSON text, so \
            JSON() WITH UNIQUE KEYS rejects an argument that is no string (SQLSTATE 42804).",
        example: r#"echo "SELECT JSON(1 WITH UNIQUE KEYS)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0317",
        name: "postgres_format_json_input",
        alias: None,
        title: "FORMAT JSON or JSON ENCODING on an input of another type",
        help: Some(
            "drop FORMAT JSON from a value that is no string, and JSON ENCODING from one that is no bytea",
        ),
        explanation: "PostgreSQL rejects FORMAT JSON on a value that is neither a string nor \
            bytea, and JSON ENCODING on one that is no bytea (SQLSTATE 42804).",
        example: r#"echo "SELECT JSON_OBJECT('a' VALUE 1 FORMAT JSON)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0318",
        name: "postgres_too_many_column_names",
        alias: None,
        title: "More column names are specified than the query has columns",
        help: Some("name at most as many columns as the query returns"),
        explanation: "PostgreSQL rejects a view or table definition whose column list names more \
            columns than its query returns (SQLSTATE 42601).",
        example: r#"echo "CREATE VIEW totals (id, price) AS SELECT id FROM orders" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0319",
        name: "postgres_is_json_input_type",
        alias: None,
        title: "IS JSON reads only text, bytea, json and jsonb",
        help: Some("test a string, bytea, json or jsonb value"),
        explanation: "PostgreSQL rejects the IS JSON predicate on a value of another type, such \
            as a number or a boolean (SQLSTATE 42804).",
        example: r#"echo "SELECT 1 IS JSON" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0320",
        name: "postgres_collate_non_collatable",
        alias: None,
        title: "COLLATE applies only to a collatable type",
        help: Some("apply COLLATE to a string value"),
        explanation: "PostgreSQL rejects COLLATE on a value whose type has no collation, such as \
            a number or a boolean (SQLSTATE 42804).",
        example: r#"echo "SELECT 1 COLLATE ucs_basic" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0321",
        name: "postgres_unrecognized_option",
        alias: None,
        title: "Unrecognized option",
        help: Some("use an option the statement documents"),
        explanation: "PostgreSQL rejects an option a statement such as VACUUM, EXPLAIN or ALTER \
            SUBSCRIPTION does not know (SQLSTATE 42601), whatever value it is given.",
        example: r#"echo "VACUUM (fast) orders" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0322",
        name: "postgres_invalid_partition_key",
        alias: None,
        title: "Invalid partition key",
        help: Some("partition by a column, or by an expression that reads one"),
        explanation: "PostgreSQL rejects a partition key that is a constant expression, or whose \
            type is the pseudo-type unknown, such as an uncast string (SQLSTATE 42P17).",
        example: r#"echo "CREATE TABLE totals (id int) PARTITION BY RANGE ((1))" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0323",
        name: "postgres_repeated_column_name",
        alias: None,
        title: "Column is specified more than once",
        help: Some("give each column its own name"),
        explanation: "PostgreSQL rejects a composite type or table definition that names a column \
            twice (SQLSTATE 42701).",
        example: r#"echo "CREATE TYPE pair AS (a int, a int)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0324",
        name: "postgres_values_lengths_differ",
        alias: None,
        title: "VALUES lists must all be the same length",
        help: Some("give every row of VALUES as many values as the first"),
        explanation: "PostgreSQL rejects a VALUES list whose rows hold different numbers of \
            values (SQLSTATE 42601).",
        example: r#"echo "VALUES (1, 2), (3)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0325",
        name: "postgres_repeated_window_name",
        alias: None,
        title: "Window is already defined",
        help: Some("give each window in the WINDOW clause its own name"),
        explanation: "PostgreSQL rejects a WINDOW clause that defines two windows under one name \
            (SQLSTATE 42P20).",
        example: r#"echo "SELECT 1 WINDOW w AS (), w AS ()" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0326",
        name: "postgres_repeated_json_table_name",
        alias: None,
        title: "Duplicate JSON_TABLE column or path name",
        help: Some("give each JSON_TABLE column and path its own name"),
        explanation: "PostgreSQL rejects JSON_TABLE when two of its columns or path names are \
            alike (SQLSTATE 42712).",
        example: r#"echo "SELECT * FROM JSON_TABLE('[1]'::jsonb, '\$[*]' COLUMNS (v int PATH '\$', v int PATH '\$'))" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0327",
        name: "postgres_untyped_empty_array",
        alias: None,
        title: "ARRAY[] with no elements needs a cast to an array type",
        help: Some("cast the empty array, such as `ARRAY[]::int[]`"),
        explanation: "PostgreSQL cannot tell the element type of an empty ARRAY[] with no cast, \
            and rejects it (SQLSTATE 42P18).",
        example: r#"echo "SELECT ARRAY[]" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0328",
        name: "postgres_merge_action_outside_merge",
        alias: None,
        title: "MERGE_ACTION() can only be used in the RETURNING list of a MERGE",
        help: Some("call MERGE_ACTION() only in a MERGE statement's RETURNING list"),
        explanation: "PostgreSQL rejects MERGE_ACTION() anywhere but the RETURNING list of MERGE, \
            the only place it has an action to report (SQLSTATE 42601).",
        example: r#"echo "SELECT MERGE_ACTION()" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0329",
        name: "postgres_invalid_xml_attribute",
        alias: None,
        title: "Invalid XML attribute",
        help: Some("name each attribute with AS, and give each its own name"),
        explanation: "PostgreSQL rejects an XMLATTRIBUTES value with no AS name unless it is a \
            column reference, which names it, and an element whose attributes repeat a name \
            (SQLSTATE 42601).",
        example: r#"echo "SELECT XMLELEMENT(NAME e, XMLATTRIBUTES(1))" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0330",
        name: "postgres_group_by_position_out_of_range",
        alias: None,
        title: "GROUP BY position is not in the select list",
        help: Some(
            "group by a position from 1 to the number of result columns, or by an expression",
        ),
        explanation: "PostgreSQL reads a number in GROUP BY, also inside ROLLUP, CUBE and \
            GROUPING SETS, as a result column's position and rejects one below 1 or past the last \
            result column (SQLSTATE 42P10).",
        example: r#"echo "SELECT id FROM orders GROUP BY 2" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0331",
        name: "postgres_pseudo_type_misuse",
        alias: None,
        title: "A polymorphic pseudo-type is used where it has no actual type",
        help: Some("cast to a real type, such as `NULL::int`"),
        explanation: "PostgreSQL rejects a cast of an untyped value to a polymorphic pseudo-type \
            such as anyenum (SQLSTATE 42846), and a SQL function with an unquoted body and \
            polymorphic arguments, since nothing fixes the actual type.",
        example: r#"echo "SELECT NULL::anyenum" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0332",
        name: "postgres_multiple_column_update_source",
        alias: None,
        title: "The source of a multiple-column UPDATE item must be a sub-select or ROW()",
        help: Some("assign the columns from ROW(...) or a sub-select"),
        explanation: "PostgreSQL rejects `SET (a, b) = ...` when the right side is neither ROW() \
            nor a sub-select (SQLSTATE 0A000).",
        example: r#"echo "UPDATE orders SET (id, price) = (1)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0333",
        name: "postgres_invalid_aggregate_definition",
        alias: None,
        title: "Invalid aggregate definition",
        help: Some("give the moving-aggregate and serialization options the options they need"),
        explanation: "PostgreSQL rejects CREATE AGGREGATE with MSTYPE and no MSFUNC, and with \
            serialization functions on a transition type other than internal (SQLSTATE 42P13).",
        example: r#"echo "CREATE AGGREGATE total (int) (SFUNC = int4pl, STYPE = int, MSTYPE = int)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0334",
        name: "postgres_non_boolean_merges",
        alias: None,
        title: "Only boolean operators can merge join or hash",
        help: Some("drop MERGES or HASHES from an operator that does not return boolean"),
        explanation: "PostgreSQL rejects MERGES or HASHES on an operator whose result is not \
            boolean, such as `+` (SQLSTATE 42P13).",
        example: r#"echo "ALTER OPERATOR + (int, int) SET (MERGES)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0335",
        name: "postgres_invalid_collation_definition",
        alias: None,
        title: "Invalid collation definition",
        help: Some(
            "give the collation a provider PostgreSQL knows and the locale that provider needs",
        ),
        explanation: "PostgreSQL rejects CREATE COLLATION with repeated, conflicting or unknown \
            parameters, an unknown provider, or no locale where the provider needs one (SQLSTATE \
            42P17).",
        example: r#"echo "CREATE COLLATION german (provider = icu)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0336",
        name: "postgres_option_not_boolean",
        alias: None,
        title: "Option requires a Boolean value",
        help: Some("set the option to true, false, on, off, 1 or 0"),
        explanation: "PostgreSQL rejects a Boolean option, such as CREATE DATABASE's IS_TEMPLATE \
            or ALLOW_CONNECTIONS, set to a value no Boolean spells (SQLSTATE 42601).",
        example: r#"echo "CREATE DATABASE shop IS_TEMPLATE = sometimes" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0349",
        name: "postgres_bytea_trim_without_bytes",
        alias: None,
        title: "Trim of bytea without the bytes to trim",
        help: Some(
            "pass the bytes to trim as the second argument, or write TRIM(BOTH bytes FROM value)",
        ),
        explanation: "PostgreSQL has btrim, ltrim and rtrim of bytea, which TRIM of bytea calls, \
            only with the bytes to trim, and rejects one argument as an unknown function \
            (SQLSTATE 42883).",
        example: r#"echo "SELECT btrim(BYTEA 'ab')" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0337",
        name: "postgres_order_by_or_using_column",
        alias: None,
        title: "Column, ORDER BY position or USING column does not exist",
        help: Some(
            "name a column the FROM items offer, order by a position within the select list or an output column, and join USING a column both sides have",
        ),
        explanation: "PostgreSQL rejects a column that no FROM item in reach offers when the \
            columns of each are known without a schema, such as a sub-select's (SQLSTATE 42703), \
            an ORDER BY position past the select list (42P10), a set operation's ORDER BY naming \
            no output column (42703), and a JOIN USING column missing from either side (42703). A \
            bare name that matches a FROM item reads as that item's whole row, and a column of a \
            table is left to a schema.",
        example: r#"echo "SELECT 1 AS a ORDER BY 2" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0338",
        name: "postgres_non_boolean_condition",
        alias: None,
        title: "Condition must be boolean",
        help: Some("compare the value, such as `WHERE n <> 0`"),
        explanation: "PostgreSQL rejects a WHERE, HAVING or JOIN ON condition whose type is not \
            boolean (SQLSTATE 42804); it does not read a number as true or false.",
        example: r#"echo "SELECT 1 WHERE 1" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0339",
        name: "postgres_operator_type_mismatch",
        alias: None,
        title: "Operator does not exist for these types",
        help: Some("cast an operand to a type the operator takes"),
        explanation: "PostgreSQL rejects an arithmetic or unary operator applied to types it has \
            no operator for, such as text + integer or - boolean (SQLSTATE 42883).",
        example: r#"echo "SELECT - true" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0340",
        name: "postgres_set_operation_types",
        alias: None,
        title: "Set operation column types cannot be matched",
        help: Some("cast the column to one type in every branch"),
        explanation: "PostgreSQL rejects a UNION, INTERSECT or EXCEPT whose branches give one \
            column types it cannot match, such as integer and text (SQLSTATE 42804).",
        example: r#"echo "SELECT 1 UNION SELECT 'a'::text" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0341",
        name: "postgres_column_count_mismatch",
        alias: None,
        title: "Column counts do not match",
        help: Some("give each side the same number of columns"),
        explanation: "PostgreSQL rejects set operation branches with different numbers of \
            columns, a scalar or IN sub-select returning more than one column, and row values of \
            different widths compared with each other (SQLSTATE 42601).",
        example: r#"echo "SELECT 1 UNION SELECT 1, 2" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0342",
        name: "postgres_comparison_type_mismatch",
        alias: None,
        title: "Comparison operator does not exist for these types",
        help: Some("cast one side to the other's type"),
        explanation: "PostgreSQL rejects a comparison, LIKE or BETWEEN between types it has no \
            operator for, such as integer = text (SQLSTATE 42883).",
        example: r#"echo "SELECT 1 = 'a'::text" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0343",
        name: "postgres_invalid_cast",
        alias: None,
        title: "Value cannot be cast to this type",
        help: Some("cast through a type both sides accept, or write a literal of the target type"),
        explanation: "PostgreSQL rejects a cast between types with no cast, such as boolean to \
            timestamp (SQLSTATE 42846), and a string literal compared with a typed value that the \
            type cannot read, such as 1 = 'abc' (22P02), when it plans the statement.",
        example: r#"echo "SELECT CAST(true AS timestamp)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0344",
        name: "postgres_ambiguous_column",
        alias: None,
        title: "Column reference is ambiguous",
        help: Some("qualify the column with its table or alias"),
        explanation: "PostgreSQL rejects an unqualified column that more than one FROM item gives \
            (SQLSTATE 42702).",
        example: r#"echo "SELECT a FROM (SELECT 1 AS a) AS t, (SELECT 2 AS a) AS u" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0345",
        name: "postgres_cte_alias_count",
        alias: None,
        title: "More column names than the WITH query gives",
        help: Some("name at most as many columns as the WITH query returns"),
        explanation: "PostgreSQL rejects a WITH query whose column list names more columns than \
            its query returns (SQLSTATE 42P10); fewer names are allowed.",
        example: r#"echo "WITH w (a, b) AS (SELECT 1) SELECT * FROM w" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0346",
        name: "postgres_window_misuse",
        alias: None,
        title: "Window function or window is misused",
        help: Some(
            "define the named window in WINDOW, add OVER, or order a RANGE offset frame by a number or date",
        ),
        explanation: "PostgreSQL rejects a named window no WINDOW clause defines (SQLSTATE \
            42704), a window function without OVER (42809), a window function in WHERE or GROUP \
            BY (42P20) or inside an aggregate (42803), and a RANGE offset frame ordered by a type \
            with no distance, such as text (0A000).",
        example: r#"echo "SELECT sum(1) OVER w" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0347",
        name: "postgres_repeated_cte_name",
        alias: None,
        title: "WITH query name is specified more than once",
        help: Some("give each WITH query its own name"),
        explanation: "PostgreSQL rejects two WITH queries with one name in the same WITH clause \
            of a query (SQLSTATE 42712). Two FROM items of one name are left to a schema, since \
            tables of one name in different schemas may share it.",
        example: r#"echo "WITH w AS (SELECT 1), w AS (SELECT 2) SELECT 1" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0348",
        name: "postgres_missing_from_item",
        alias: None,
        title: "Missing FROM-clause entry",
        help: Some("qualify the column with a FROM item's name, or its alias when it has one"),
        explanation: "PostgreSQL rejects a column qualified by a name that no FROM item in scope \
            carries, its own query's or an enclosing one's (SQLSTATE 42P01). A qualifier names a \
            FROM item, by its alias when it has one, never a column.",
        example: r#"echo "SELECT o.id FROM (VALUES (1)) AS t(id)" | sqlbabel check --dialect postgres"#,
    },
    CodeEntry {
        code: "SBL0401",
        name: "sqlite_wrong_argument_count",
        alias: None,
        title: "Wrong number of arguments to a function",
        help: Some("pass the number of arguments the function takes"),
        explanation: "SQLite rejects a call to a built-in function with a number of arguments it \
            does not take, when it prepares the statement.",
        example: r#"echo "SELECT abs(1, 2)" | sqlbabel check --dialect sqlite"#,
    },
    CodeEntry {
        code: "SBL0402",
        name: "sqlite_star_without_from",
        alias: None,
        title: "SELECT * reads no table without a FROM clause",
        help: Some("add a FROM clause, or name the values to select"),
        explanation: "SQLite rejects `*` in a SELECT with no FROM clause (no tables specified), \
            since there are no columns for it to stand for.",
        example: r#"echo "SELECT *" | sqlbabel check --dialect sqlite"#,
    },
    CodeEntry {
        code: "SBL0403",
        name: "sqlite_values_for_columns",
        alias: None,
        title: "Values do not match the columns",
        help: Some("give each row as many values as the INSERT names columns"),
        explanation: "SQLite rejects an INSERT whose rows hold more or fewer values than its \
            column list names.",
        example: r#"echo "INSERT INTO orders (id, price) SELECT 1" | sqlbabel check --dialect sqlite"#,
    },
    CodeEntry {
        code: "SBL0404",
        name: "sqlite_sub_select_width",
        alias: None,
        title: "Sub-select returns the wrong number of columns",
        help: Some("select as many columns as the comparison or expression reads"),
        explanation: "SQLite rejects a sub-select used as a value, or on the right of IN, whose \
            number of columns differs from what the left side or the expression reads.",
        example: r#"echo "SELECT 1 IN (SELECT 1, 2)" | sqlbabel check --dialect sqlite"#,
    },
    CodeEntry {
        code: "SBL0405",
        name: "sqlite_update_target_in_from",
        alias: None,
        title: "The UPDATE target cannot be named again in FROM",
        help: Some("read the target's other rows through an alias of its own, or a sub-select"),
        explanation: "SQLite rejects UPDATE ... FROM when the FROM clause names the target table \
            or its alias again (target object/alias may not appear in FROM clause).",
        example: r#"echo "UPDATE orders SET price = 1 FROM orders" | sqlbabel check --dialect sqlite"#,
    },
    CodeEntry {
        code: "SBL0406",
        name: "sqlite_columns_assigned_values",
        alias: None,
        title: "Columns assigned a different number of values",
        help: Some("assign as many values as the column list names"),
        explanation: "SQLite rejects `SET (a, b) = ...` when the right side gives more or fewer \
            values than the column list names.",
        example: r#"echo "UPDATE orders SET (id, price) = (SELECT 1)" | sqlbabel check --dialect sqlite"#,
    },
    CodeEntry {
        code: "SBL0407",
        name: "sqlite_likelihood_argument",
        alias: None,
        title: "LIKELIHOOD's second argument must be a floating-point literal from 0.0 to 1.0",
        help: Some("pass a constant probability, such as `likelihood(x, 0.5)`"),
        explanation: "SQLite rejects LIKELIHOOD() whose second argument is not a floating-point \
            constant from 0.0 to 1.0.",
        example: r#"echo "SELECT likelihood(1, 2)" | sqlbabel check --dialect sqlite"#,
    },
    CodeEntry {
        code: "SBL0408",
        name: "sqlite_scalar_function_over",
        alias: None,
        title: "A scalar function may not be used as a window function",
        help: Some("remove the OVER clause, or call an aggregate or window function"),
        explanation: "SQLite rejects OVER after a scalar function, which has no rows to \
            aggregate, and after the one-argument-or-more scalar forms of min and max.",
        example: r#"echo "SELECT abs(1) OVER ()" | sqlbabel check --dialect sqlite"#,
    },
    CodeEntry {
        code: "SBL0409",
        name: "sqlite_row_value_misused",
        alias: None,
        title: "A row value cannot be a result column",
        help: Some("select each value in its own column"),
        explanation: "SQLite rejects a row value, such as `(1, 2)`, anywhere but a comparison, IN \
            or an UPDATE assignment (row value misused).",
        example: r#"echo "SELECT (1, 2)" | sqlbabel check --dialect sqlite"#,
    },
    CodeEntry {
        code: "SBL0410",
        name: "sqlite_unknown_column",
        alias: None,
        title: "No such column",
        help: Some("name a column the FROM items offer, or write text in single quotes"),
        explanation: "SQLite rejects a column that no FROM item in reach offers when the columns \
            of each are known without a schema, such as a sub-select's, when it compiles the \
            statement (no such column). A double-quoted name that matches no column reads as \
            text, and a query SQLite never compiles, beside AND 0 or in a CTE nothing reads, is \
            not checked.",
        example: r#"echo "SELECT c2 FROM (SELECT 1 AS c1)" | sqlbabel check --dialect sqlite"#,
    },
];

/// The registered code of each rule a dialect reports, from dialect_rules.toml.
pub const DIALECT_RULE_CODES: &[DialectRuleCode] = &[
    DialectRuleCode {
        dialect: "postgres",
        rule: "E250",
        messages: &[],
        code: "SBL0301",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E251",
        messages: &[],
        code: "SBL0302",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E252",
        messages: &[],
        code: "SBL0303",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E253",
        messages: &[],
        code: "SBL0304",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E254",
        messages: &[],
        code: "SBL0305",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E255",
        messages: &[],
        code: "SBL0306",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E256",
        messages: &[],
        code: "SBL0307",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E257",
        messages: &[],
        code: "SBL0308",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E258",
        messages: &[],
        code: "SBL0309",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E259",
        messages: &[],
        code: "SBL0310",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E260",
        messages: &[],
        code: "SBL0311",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E261",
        messages: &[],
        code: "SBL0312",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E262",
        messages: &[],
        code: "SBL0313",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E263",
        messages: &[],
        code: "SBL0314",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E264",
        messages: &[],
        code: "SBL0315",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E265",
        messages: &[],
        code: "SBL0316",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E266",
        messages: &[],
        code: "SBL0317",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E268",
        messages: &[],
        code: "SBL0318",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E269",
        messages: &[],
        code: "SBL0319",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E270",
        messages: &[],
        code: "SBL0320",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E271",
        messages: &[],
        code: "SBL0321",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E272",
        messages: &[],
        code: "SBL0322",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E273",
        messages: &[],
        code: "SBL0323",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E275",
        messages: &[],
        code: "SBL0324",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E276",
        messages: &[],
        code: "SBL0325",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E277",
        messages: &[],
        code: "SBL0326",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E278",
        messages: &[],
        code: "SBL0327",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E279",
        messages: &[],
        code: "SBL0328",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E280",
        messages: &[],
        code: "SBL0329",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E281",
        messages: &[],
        code: "SBL0330",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E282",
        messages: &[],
        code: "SBL0331",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E283",
        messages: &[],
        code: "SBL0332",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E284",
        messages: &[],
        code: "SBL0333",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E285",
        messages: &[],
        code: "SBL0334",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E286",
        messages: &[],
        code: "SBL0335",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E287",
        messages: &[],
        code: "SBL0336",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E288",
        messages: &[],
        code: "SBL0349",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E201",
        messages: &[
            "Unknown column '",
            "ORDER BY position is outside the output column range",
            "Set-operation ORDER BY references a non-output column",
            "must exist on both sides",
        ],
        code: "SBL0337",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E211",
        messages: &[],
        code: "SBL0338",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E212",
        messages: &[],
        code: "SBL0339",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E215",
        messages: &[],
        code: "SBL0340",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E216",
        messages: &[],
        code: "SBL0341",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E217",
        messages: &[],
        code: "SBL0342",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E218",
        messages: &[],
        code: "SBL0343",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E221",
        messages: &[],
        code: "SBL0344",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E223",
        messages: &[],
        code: "SBL0345",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E232",
        messages: &[],
        code: "SBL0346",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E233",
        messages: &["Duplicate CTE name"],
        code: "SBL0347",
    },
    DialectRuleCode {
        dialect: "postgres",
        rule: "E222",
        messages: &[],
        code: "SBL0348",
    },
    DialectRuleCode {
        dialect: "sqlite",
        rule: "E240",
        messages: &[],
        code: "SBL0401",
    },
    DialectRuleCode {
        dialect: "sqlite",
        rule: "E241",
        messages: &[],
        code: "SBL0402",
    },
    DialectRuleCode {
        dialect: "sqlite",
        rule: "E242",
        messages: &[],
        code: "SBL0403",
    },
    DialectRuleCode {
        dialect: "sqlite",
        rule: "E243",
        messages: &[],
        code: "SBL0404",
    },
    DialectRuleCode {
        dialect: "sqlite",
        rule: "E244",
        messages: &[],
        code: "SBL0405",
    },
    DialectRuleCode {
        dialect: "sqlite",
        rule: "E245",
        messages: &[],
        code: "SBL0406",
    },
    DialectRuleCode {
        dialect: "sqlite",
        rule: "E246",
        messages: &[],
        code: "SBL0407",
    },
    DialectRuleCode {
        dialect: "sqlite",
        rule: "E247",
        messages: &[],
        code: "SBL0408",
    },
    DialectRuleCode {
        dialect: "sqlite",
        rule: "E248",
        messages: &[],
        code: "SBL0409",
    },
    DialectRuleCode {
        dialect: "sqlite",
        rule: "E201",
        messages: &["Unknown column '"],
        code: "SBL0410",
    },
];
