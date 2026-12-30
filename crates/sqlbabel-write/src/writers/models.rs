//! What a writer is asked for, and what it gives back.

/// Whether SQL may differ from the source in an approved way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Differences {
    /// Only exact SQL. Anything else is refused. An answer too large for its type, or for the warehouse, is still named.
    Refused,
    /// An approved known difference, where the warehouse has no exact SQL.
    Allowed,
}

/// An approved way a translation may differ from the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnownDifference {
    /// What it is called.
    pub name: &'static str,
    /// What differs, and why.
    pub reason: &'static str,
    /// The most a number can be off by.
    pub largest_gap: &'static str,
}

/// SQL, and every known difference in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    /// The SQL.
    pub sql: String,
    /// The known differences, each once. Empty when the SQL is exact for every value.
    pub differences: Vec<KnownDifference>,
}
