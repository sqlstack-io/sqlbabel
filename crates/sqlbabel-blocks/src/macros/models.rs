//! One helper macro, and how a read check counts brackets.

/// A helper macro: its versioned name, parameters, body and what `sqlbabel explain` says of it.
#[derive(Clone, Copy, Debug)]
pub struct HelperMacro {
    /// The name in the `sqlbabel` schema, ending in its version, such as `variant_text_v1`.
    pub name: &'static str,
    /// The parameter names, in order; a raising macro takes its raise site first, as `site`.
    pub parameters: &'static [&'static str],
    /// The body; a version's body never changes once released.
    pub body: fn() -> String,
    /// What it computes, for `sqlbabel explain`.
    pub explain: &'static str,
}

/// Whose JSON reader a read check stands in for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonReader {
    /// Snowflake's: zero fractions read as whole numbers, and any exponent or -0.0 raises.
    Snowflake,
    /// Databricks's Jackson: exponents and zero fractions read as DuckDB reads them, -0.0 keeping its sign.
    Databricks,
    /// Databricks's Jackson read into a top-level MAP or ARRAY, which keeps the last value of a key the top-level object repeats, or reads that object as NULL.
    DatabricksMap,
}

impl JsonReader {
    /// The engine named in the read check's errors.
    pub fn engine(self) -> &'static str {
        match self {
            Self::Snowflake => "Snowflake",
            Self::Databricks | Self::DatabricksMap => "Databricks",
        }
    }
}

/// How the read check counts the brackets of text that may be unfinished JSON.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BracketCount {
    /// From the first bracket, which raises on text with none where DuckDB evaluates the count: `json_read_v1`.
    FirstBracket,
    /// From an initial value, so text without brackets counts none: `json_read_v2`.
    InitialValue,
}
