//! The rules of DuckDB conversion: their names, the messages their guards raise and the limits they keep.

/// The deepest tree conversion walks.
pub const MAX_TREE_DEPTH: usize = 128;
/// The rule writing the input fixture: a `UNION ALL` of one-row `SELECT`s of typed constants.
pub const FIXTURE_RULE: &str = "duckdb.fixture";
/// The rule writing a query block over the fixture: its select list, `WHERE` and `ORDER BY`.
pub const QUERY_RULE: &str = "duckdb.query";
/// The rule writing a literal.
pub const LITERAL_RULE: &str = "duckdb.literal";
/// The rule writing `CAST`, `TRY_CAST` and `::`.
pub const CAST_RULE: &str = "duckdb.cast";
/// The rule writing `+`, `-`, `*`, `/`, `//`, `%` and unary minus, raising where DuckDB raises.
pub const ARITHMETIC_RULE: &str = "duckdb.arithmetic";
/// The rule writing the bitwise operators.
pub const BITWISE_RULE: &str = "duckdb.bitwise";
/// The rule writing comparisons, `BETWEEN` and the `IS` tests.
pub const COMPARISON_RULE: &str = "duckdb.comparison";
/// The rule writing `AND`, `OR` and `NOT`.
pub const LOGIC_RULE: &str = "duckdb.logic";
/// The rule writing `CASE`, `IF`, `COALESCE`, `IFNULL`, `NULLIF`, `GREATEST` and `LEAST`.
pub const CONDITIONAL_RULE: &str = "duckdb.conditional";
/// The rule writing a mathematical function call.
pub const MATH_RULE: &str = "duckdb.math";
/// The node kind of a function call.
pub const FUNCTION_KIND: &str = "function";
/// The name of the fixture's ordering column.
pub const ORDINAL_NAME: &str = "ordinal";
/// How a guard's message starts when DuckDB raises an integer overflow, which BigQuery's kinds read as an overflow.
pub const INTEGER_OVERFLOW_ERROR: &str = "Integer Overflow";
/// A guard's message for text DuckDB rejects but BigQuery reads, worded as BigQuery's own rejection.
pub const DOUBLE_TEXT_ERROR: &str = "Bad double value";
/// The divergence of BigQuery raising on a FLOAT64 overflow or an argument outside a function's domain, where DuckDB returns an infinity or NaN.
pub const FLOAT_RAISE_DIVERGENCE: &str = "float_raise";
/// The divergence of BigQuery's CAST rejecting text DuckDB reads, such as `'1.5'` as an integer.
pub const TEXT_RAISE_DIVERGENCE: &str = "text_raise";
/// The divergence of BigQuery raising beyond INT64 where a HUGEINT or UBIGINT holds the value.
pub const INT64_RAISE_DIVERGENCE: &str = "int64_raise";
/// The node kind of `TRY_CAST`, which returns NULL where `CAST` raises.
pub const TRY_CAST_KIND: &str = "try_cast";
/// The most digits a DuckDB DECIMAL holds.
pub const MAX_DECIMAL_PRECISION: u8 = 38;
/// Zero as a DOUBLE, which equals -0.
pub const DOUBLE_ZERO: f64 = 0.0;
/// The fractional digits BigQuery's NUMERIC holds.
pub const NUMERIC_SCALE: u8 = 9;
/// The integer digits BigQuery's NUMERIC holds.
pub const NUMERIC_INTEGER_DIGITS: u8 = 29;
/// The magnitude below which a DOUBLE rounds to an integer an i128 holds, so a cast of it folds.
pub const INTEGER_CAST_LIMIT: f64 = 1e19;
/// The most digits of integer text a cast folds; longer text is past every integer type.
pub const MAX_INTEGER_TEXT_DIGITS: usize = 30;
/// GoogleSQL's reserved keywords, which an identifier quotes.
pub const RESERVED_WORDS: &[&str] = &[
    "ALL",
    "AND",
    "ANY",
    "ARRAY",
    "AS",
    "ASC",
    "ASSERT_ROWS_MODIFIED",
    "AT",
    "BETWEEN",
    "BY",
    "CASE",
    "CAST",
    "COLLATE",
    "CONTAINS",
    "CREATE",
    "CROSS",
    "CUBE",
    "CURRENT",
    "DEFAULT",
    "DEFINE",
    "DESC",
    "DISTINCT",
    "ELSE",
    "END",
    "ENUM",
    "ESCAPE",
    "EXCEPT",
    "EXCLUDE",
    "EXISTS",
    "EXTRACT",
    "FALSE",
    "FETCH",
    "FOLLOWING",
    "FOR",
    "FROM",
    "FULL",
    "GROUP",
    "GROUPING",
    "GROUPS",
    "HASH",
    "HAVING",
    "IF",
    "IGNORE",
    "IN",
    "INNER",
    "INTERSECT",
    "INTERVAL",
    "INTO",
    "IS",
    "JOIN",
    "LATERAL",
    "LEFT",
    "LIKE",
    "LIMIT",
    "LOOKUP",
    "MERGE",
    "NATURAL",
    "NEW",
    "NO",
    "NOT",
    "NULL",
    "NULLS",
    "OF",
    "ON",
    "OR",
    "ORDER",
    "OUTER",
    "OVER",
    "PARTITION",
    "PRECEDING",
    "PROTO",
    "QUALIFY",
    "RANGE",
    "RECURSIVE",
    "RESPECT",
    "RIGHT",
    "ROLLUP",
    "ROWS",
    "SELECT",
    "SET",
    "SOME",
    "STRUCT",
    "TABLESAMPLE",
    "THEN",
    "TO",
    "TREAT",
    "TRUE",
    "UNBOUNDED",
    "UNION",
    "UNNEST",
    "USING",
    "WHEN",
    "WHERE",
    "WINDOW",
    "WITH",
    "WITHIN",
];
