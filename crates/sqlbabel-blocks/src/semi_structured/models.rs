//! The steps of a VARIANT path, the keys OBJECT_PICK keeps, and recursive FLATTEN modes.

/// A path checked during conversion or read from a text expression per row.
pub enum JsonPath<'a> {
    /// Parsed literal path.
    Steps(&'a [PathStep]),
    /// SQL for a path to check at execution.
    Computed(&'a str),
}

/// One step of a path: an object key or an array index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathStep {
    /// A key, matched with regard to case.
    Key(String),
    /// A zero-based array index.
    Index(u64),
}

/// Whose JSON reader `json_guarded` checks DuckDB's reading against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonCheck<'a> {
    /// Snowflake's; only the given paths, when there are any, are checked for repeated keys.
    Snowflake(Option<&'a [Vec<PathStep>]>),
    /// Databricks's Jackson, which reads exponents and zero fractions as DuckDB does; only the given paths, when there are any, are checked for repeated keys.
    Jackson(Option<&'a [Vec<PathStep>]>),
    /// Jackson reading into a top-level ARRAY, which reads an object that repeats a top-level key as NULL; a key repeated below the top level is checked.
    JacksonArray,
}

/// A read of JSON text through a read check macro.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CheckedRead<'a> {
    /// The read check macro's name.
    pub(crate) checked: &'a str,
    /// The SQL of the text.
    pub(crate) sql: &'a str,
    /// Whether text that is no JSON reads as NULL, as TRY_PARSE_JSON reads it, instead of raising.
    pub(crate) trying: bool,
}

/// The keys OBJECT_PICK keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickedKeys {
    /// Converted text key expressions.
    Text(Vec<String>),
    /// A typed ARRAY supplies one key per string.
    Array(String),
    /// A VARIANT array is one key, whose rendering may vary.
    Variant(String),
}

/// A typed SQL value put in a VARIANT, by how DuckDB holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypedSource {
    /// A DATE.
    Date,
    /// A TIMESTAMP_NTZ of up to six digits, held as TIMESTAMP.
    Timestamp,
    /// A TIMESTAMP_NTZ of seven to nine digits, held as TIMESTAMP_NS.
    TimestampNanos,
    /// A TIMESTAMP_NTZ whose sub-millisecond digits the caller accepts losing.
    Millis,
    /// A TIMESTAMP_LTZ, held as TIMESTAMPTZ.
    TimestampLocal,
}

/// Which containers a recursive FLATTEN descends into, as its MODE argument names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlattenMode {
    /// Objects and arrays.
    Both,
    /// Objects only.
    Object,
    /// Arrays only.
    Array,
}
