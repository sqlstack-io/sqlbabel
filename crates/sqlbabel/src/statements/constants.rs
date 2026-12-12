//! The statements file's format and how refusal reasons map to codes.

use sqlbabel_diagnostics::refusals::models::RefusalCategory;

/// The file's format name, read back by `syntax-coverage results`.
pub const STATEMENTS_FORMAT: &str = "sqlbabel-translation-statements/1";
/// The SQL sizes file's format name, read back by `scripts/check_sql_sizes.py`.
pub const SQL_SIZES_FORMAT: &str = "sqlbabel-sql-sizes/1";
/// The code of a refusal no diagnostic code names, such as a missing Python runtime.
pub const UNCODED: &str = "uncoded";
/// The prefix of a project function's refusal reason, before its name.
pub const FUNCTION_REASON_PREFIX: &str = "function ";
/// Every refusal category, matched against the start of a refusal reason.
pub const CATEGORIES: [RefusalCategory; 9] = [
    RefusalCategory::MissingRule,
    RefusalCategory::NotExpressible,
    RefusalCategory::ParseFidelity,
    RefusalCategory::TypeCondition,
    RefusalCategory::UnresolvedName,
    RefusalCategory::ConversionBudget,
    RefusalCategory::SnowflakeRejects,
    RefusalCategory::SourceRejects,
    RefusalCategory::DivergenceRefused,
];
/// The join hints Databricks's join-hint form names, each naming a relation of the join.
pub const JOIN_HINTS: [&str; 4] = ["BROADCASTJOIN", "MAPJOIN", "SHUFFLE_MERGE", "MERGEJOIN"];
/// The words before a Databricks type that make `OBJECT <` the OBJECT type: `AS` in a cast, or the `::` operator.
pub const TYPE_INTRODUCERS: [&str; 2] = ["AS", "::"];
/// The collation the Databricks ORDER BY ... COLLATE form names.
pub const LCASE_COLLATION: &str = "UTF8_LCASE";
/// The Databricks type word of the OBJECT type, which Databricks rejects as a cast's target.
pub const OBJECT_TYPE_WORD: &str = "OBJECT";
/// The Databricks functions that read a type from a constant string argument, with that argument's zero-based position: VARIANT_GET's and TRY_VARIANT_GET's third, FROM_JSON's and FROM_CSV's second.
pub const TYPE_STRING_ARGUMENTS: [(&str, usize); 4] = [
    ("VARIANT_GET", 2),
    ("TRY_VARIANT_GET", 2),
    ("FROM_JSON", 1),
    ("FROM_CSV", 1),
];
/// What opens a block comment, which the Databricks scanner leaves between tokens.
pub const BLOCK_COMMENT_OPEN: &str = "/*";
/// The type name the Databricks parser gives a `TIMESTAMP_NTZ '...'` literal, a cast of its string to the name.
pub const NTZ_LITERAL_TYPE: &str = "TIMESTAMP_NTZ";
/// The cast type key of a Databricks timestamp without a time zone, as its typed literal reads.
pub const NTZ_CAST_TYPE: &str = "TIMESTAMPNTZ";
/// The key prefix of a spelling the construct keys merge, such as `<>` beside `!=`.
pub const SPELLING: &str = "spelling:";
/// The prefix of a cast target's construct key, which an input column's type adds.
pub const CAST_PREFIX: &str = "cast:";

/// The key of a Databricks dot whose base is a MAP, as `map('a', 1).a`: it reads the value for a key, a form of its own, not a STRUCT field.
pub const MAP_DOT: &str = "node:map_dot";

/// The Databricks functions that return a MAP, whose call a dot may read a value of.
pub const MAP_FUNCTIONS: [&str; 9] = [
    "MAP",
    "MAP_CONCAT",
    "MAP_FILTER",
    "MAP_FROM_ARRAYS",
    "MAP_FROM_ENTRIES",
    "MAP_ZIP_WITH",
    "STR_TO_MAP",
    "TRANSFORM_KEYS",
    "TRANSFORM_VALUES",
];
/// The Snowflake calls whose `AS` names a cast's target type.
pub const CAST_CALLS: [&str; 2] = ["CAST", "TRY_CAST"];
/// The keyword that names a cast's target type inside its call, and an alias outside it.
pub const AS_KEYWORD: &str = "AS";
/// The Snowflake cast types whose keys the written type name gives, in place of the tree's.
pub const WRITTEN_CAST_TYPES: [&str; 6] =
    ["NUMBER", "DECIMAL", "FLOAT", "DOUBLE", "VARCHAR", "STRING"];
/// The key prefix of a plain function call.
pub const CALL: &str = "call:";
/// The key prefix of a function call over a window.
pub const CALL_OVER: &str = "call_over:";
/// The key prefix of a function call with named arguments.
pub const CALL_NAMED: &str = "call_named:";
/// The key prefix of a function called without parentheses.
pub const CALL_BARE: &str = "call_bare:";
/// The key prefix of an aggregate call followed by `WITHIN GROUP`.
pub const CALL_WITHIN_GROUP: &str = "call_within_group:";
/// The key prefix of an aggregate call with `ORDER BY` among its arguments.
pub const CALL_ORDERED: &str = "call_ordered:";
/// The key prefix of a call with `SIMILAR` between its arguments.
pub const CALL_SIMILAR: &str = "call_similar:";
/// The key prefix of a call pairing keys with values by `VALUE` or `:`.
pub const CALL_KEY_VALUE: &str = "call_key_value:";
/// The key of an alias node holding the expression it renames.
pub const ALIASED_EXPRESSION: &str = "this";
