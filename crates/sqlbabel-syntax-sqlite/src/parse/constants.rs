//! The grammar's fixed words, limits and messages (`parse.y`, `sqliteLimit.h`).

/// Recursion and chained operators past this fail as a limit, near `SQLITE_MAX_EXPR_DEPTH`.
pub(crate) const MAX_DEPTH: usize = 1000;

/// The deepest tree a statement may build, the cap the shared tree's stack-safe walks are tested to.
pub(crate) const MAX_TREE_DEPTH: usize = 8000;

/// Stack the recursion keeps free before it grows its stack, and how much it adds each time.
pub(crate) const STACK_RED_ZONE: usize = 256 * 1024;
pub(crate) const STACK_SEGMENT: usize = 4 * 1024 * 1024;

/// The most `.`-separated parts a column reference has: schema, table and column.
pub(crate) const MAX_COLUMN_PARTS: usize = 3;

/// The most numbers a type name takes in parentheses.
pub(crate) const MAX_TYPE_MODIFIERS: usize = 2;

/// The most join words before `JOIN`.
pub(crate) const MAX_JOIN_WORDS: usize = 3;

/// The message past the depth limit.
pub(crate) const TOO_DEEP: &str = "the statement nests too deeply";

/// The message for a statement that ends too soon.
pub(crate) const INCOMPLETE_INPUT: &str = "incomplete input";

/// The gap that holds the rest of the input once SQLite stops at an error it does not class as syntax.
pub(crate) const HALTED_GAP: &str = "after_check_error";

/// How the tree spells a temporary table or view written `TEMP` rather than `TEMPORARY`.
pub(crate) const TEMP_SPELLING: &str = "TEMP";

/// The statements a `WITH` clause may introduce besides a query.
pub(crate) const WITH_STATEMENTS: [&str; 4] = ["INSERT", "REPLACE", "UPDATE", "DELETE"];

/// The keywords that start a table constraint (`tcons`) rather than a column.
pub(crate) const TABLE_CONSTRAINT_STARTS: [&str; 5] =
    ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"];

/// `resolvetype`: what an `ON CONFLICT` or an `OR` resolves a conflict with.
pub(crate) const RESOLVE_TYPES: [&str; 5] = ["ROLLBACK", "ABORT", "FAIL", "IGNORE", "REPLACE"];

/// `transtype`: the kinds of transaction `BEGIN` starts.
pub(crate) const TRANSACTION_KINDS: [&str; 3] = ["DEFERRED", "IMMEDIATE", "EXCLUSIVE"];

/// `sqlite3StdType`: the column types SQLite recognises, the only ones a STRICT table allows.
pub(crate) const STANDARD_TYPES: [&str; 6] = ["ANY", "BLOB", "INT", "INTEGER", "REAL", "TEXT"];

/// The standard type that makes a single-column PRIMARY KEY the rowid.
pub(crate) const INTEGER_TYPE: &str = "INTEGER";

/// The collations every connection has.
pub(crate) const BUILT_IN_COLLATIONS: [&str; 3] = ["BINARY", "NOCASE", "RTRIM"];

/// `sqlite3IsRowid`: the names of a table's rowid.
pub(crate) const ROWID_NAMES: [&str; 3] = ["_ROWID_", "ROWID", "OID"];

/// The schemas every connection has, which `sqlite3FindDb` finds by name.
pub(crate) const MAIN_SCHEMA: &str = "main";
pub(crate) const TEMP_SCHEMA: &str = "temp";

/// The prefix `sqlite3CheckObjectName` reserves for SQLite's own objects.
pub(crate) const RESERVED_PREFIX: &str = "sqlite_";

/// The table options `table_option` knows, and the property each becomes.
pub(crate) const WITHOUT_ROWID_OPTION: &str = "rowid";
pub(crate) const STRICT_OPTION: &str = "strict";
pub(crate) const WITHOUT_ROWID: &str = "WITHOUT ROWID";
pub(crate) const STRICT: &str = "STRICT";

/// The trailing words `sqlite3AddColumn` strips from a type, as the parser can read them into it.
pub(crate) const ALWAYS_WORD: &str = "always";
pub(crate) const GENERATED_WORD: &str = "generated";

/// The words of a trailing `GENERATED ALWAYS` read into a column's type.
pub(crate) const GENERATED_ALWAYS_WORDS: usize = 2;

/// `sqlite3AddColumn` reads a type as a standard one only when it is at least this long.
pub(crate) const STANDARD_TYPE_LENGTH: usize = 3;

/// `sqlite3AddColumn` strips the trailing words only from a type at least this long.
pub(crate) const GENERATED_TYPE_LENGTH: usize = 16;

/// The words `sqlite3AddGenerated` takes after a generated column's expression.
pub(crate) const VIRTUAL_KIND: &str = "VIRTUAL";
pub(crate) const STORED_KIND: &str = "STORED";

/// The marker a `BEGIN`, `COMMIT` or `ROLLBACK` keeps for a written `TRANSACTION`.
pub(crate) const TRANSACTION_MARKER: &str = "TRANSACTION";

/// The action an upsert's `DO NOTHING` takes.
pub(crate) const DO_NOTHING: &str = "NOTHING";

/// The messages of the build.c checks the grammar's actions run.
pub(crate) const UNQUALIFIED_TEMPORARY: &str = "temporary table name must be unqualified";
pub(crate) const TEMP_TRIGGER_QUALIFIED: &str = "temporary trigger may not have qualified name";
/// The checks of a trigger program's statements, by `trnm`, `tridxby` and `sqlite3AddReturning`.
pub(crate) const QUALIFIED_IN_TRIGGER: &str = "qualified table names are not allowed on INSERT, UPDATE, and DELETE statements within triggers";
pub(crate) const INDEXED_IN_TRIGGER: &str =
    "the INDEXED BY clause is not allowed on UPDATE or DELETE statements within triggers";
pub(crate) const NOT_INDEXED_IN_TRIGGER: &str =
    "the NOT INDEXED clause is not allowed on UPDATE or DELETE statements within triggers";
pub(crate) const RETURNING_IN_TRIGGER: &str = "cannot use RETURNING in a trigger";
/// The name a `RAISE` expression has as a call.
pub(crate) const RAISE_NAME: &str = "RAISE";
pub(crate) const UNKNOWN_TABLE_OPTION: &str = "unknown table option";
pub(crate) const TOO_MANY_COLUMNS: &str = "too many columns on";
pub(crate) const DUPLICATE_COLUMN: &str = "duplicate column name";
pub(crate) const NOT_CONSTANT_DEFAULT: &str = "is not constant";
pub(crate) const GENERATED_PRIMARY_KEY: &str =
    "generated columns cannot be part of the PRIMARY KEY";
pub(crate) const AUTOINCREMENT_TYPE: &str =
    "AUTOINCREMENT is only allowed on an INTEGER PRIMARY KEY";
pub(crate) const AUTOINCREMENT_WITHOUT_ROWID: &str =
    "AUTOINCREMENT not allowed on WITHOUT ROWID tables";
pub(crate) const PRIMARY_KEY_MISSING: &str = "PRIMARY KEY missing on table";
pub(crate) const EXPRESSION_KEY: &str =
    "expressions prohibited in PRIMARY KEY and UNIQUE constraints";
pub(crate) const FOREIGN_KEY_COUNT: &str =
    "number of columns in foreign key does not match the number of columns in the referenced table";
pub(crate) const NO_NON_GENERATED: &str = "must have at least one non-generated column";
pub(crate) const MISSING_DATATYPE: &str = "missing datatype for";
pub(crate) const NO_SUCH_COLUMN: &str = "no such column";

/// `SQLITE_MAX_COMPOUND_SELECT`: the most terms a compound query may have.
pub(crate) const MAX_COMPOUND_SELECT: usize = 500;

/// `SQLITE_MAX_FUNCTION_ARG`: the most arguments a call may have.
pub(crate) const MAX_FUNCTION_ARG: usize = 1000;

/// `SQLITE_MAX_COLUMN`: the most terms an aggregate's `ORDER BY`, a table or a `SET` list may have.
pub(crate) const MAX_COLUMN: usize = 2000;

/// The join keywords `sqlite3JoinType` reads, with the join-type bits each sets.
pub(crate) const JOIN_WORDS: [(&str, u8); 7] = [
    ("NATURAL", JT_NATURAL),
    ("LEFT", JT_LEFT | JT_OUTER),
    ("OUTER", JT_OUTER),
    ("RIGHT", JT_RIGHT | JT_OUTER),
    ("FULL", JT_LEFT | JT_RIGHT | JT_OUTER),
    ("INNER", JT_INNER),
    ("CROSS", JT_INNER | JT_CROSS),
];

pub(crate) const JT_INNER: u8 = 0x01;
pub(crate) const JT_CROSS: u8 = 0x02;
pub(crate) const JT_NATURAL: u8 = 0x04;
pub(crate) const JT_LEFT: u8 = 0x08;
pub(crate) const JT_RIGHT: u8 = 0x10;
pub(crate) const JT_OUTER: u8 = 0x20;

/// The grammar actions' messages.
pub(crate) const COMPOUND_TERMS: &str = "too many terms in compound SELECT";
pub(crate) const UNSUPPORTED_FRAME: &str = "unsupported frame specification";
pub(crate) const DISTINCT_WINDOW: &str = "DISTINCT is not supported for window functions";
pub(crate) const ORDER_BY_TERMS: &str = "too many terms in ORDER BY clause";

/// `SQLITE_MAX_VARIABLE_NUMBER`: the highest `?NNN`.
pub(crate) const MAX_VARIABLE_NUMBER: u32 = 32766;
/// The message for a `?NNN` out of range.
pub(crate) const VARIABLE_RANGE: &str = "variable number must be between ?1 and ?32766";
