//! The types Databricks's JSON schema inference reads text into.

/// A JSON value's inferred type, before a null type is named STRING.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::databricks) enum Inferred {
    /// A JSON null, or an array holding nothing else.
    Null,
    /// A whole number within 64 bits.
    Bigint,
    /// A number with a fraction or an exponent.
    Double,
    /// A whole number beyond 64 bits, of up to 38 digits: its digit count.
    Decimal(usize),
    /// A string.
    String,
    /// `true` or `false`.
    Boolean,
    /// An array, of its elements' merged type.
    Array(Box<Inferred>),
    /// An object, its fields sorted by name.
    Struct(Vec<(String, Inferred)>),
}

/// A reader of one JSON value from `text`, whose `bytes` it reads from `at`.
#[derive(Debug)]
pub(in crate::databricks) struct Reader<'a> {
    /// The JSON text.
    pub(in crate::databricks) text: &'a str,
    /// The text's bytes.
    pub(in crate::databricks) bytes: &'a [u8],
    /// The offset of the next byte to read.
    pub(in crate::databricks) at: usize,
}
