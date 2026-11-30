//! SQLite conversion results and the storage classes conversion tracks.

use serde::Serialize;
use sqlbabel_diagnostics::provenance::models::Provenance;

/// The storage class every non-NULL value of a converted expression has; any of them may also be NULL.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageClass {
    /// A signed 64-bit integer, as DuckDB's BIGINT.
    Integer,
    /// A 64-bit IEEE 754 double, never NaN, as DuckDB's DOUBLE.
    Real,
    /// UTF-8 text, compared bytewise, as DuckDB's VARCHAR.
    Text,
    /// A byte string, as DuckDB's BLOB.
    Blob,
    /// Always NULL, which has no storage class.
    Null,
}

impl StorageClass {
    /// The name a recording's column type has when its non-NULL cells have this class.
    pub fn name(self) -> &'static str {
        match self {
            Self::Integer => "INTEGER",
            Self::Real => "REAL",
            Self::Text => "TEXT",
            Self::Blob => "BLOB",
            Self::Null => "NULL",
        }
    }

    /// The DuckDB type holding the class's values.
    pub fn duckdb_name(self) -> &'static str {
        match self {
            Self::Integer | Self::Null => "BIGINT",
            Self::Real => "DOUBLE",
            Self::Text => "VARCHAR",
            Self::Blob => "BLOB",
        }
    }

    /// Whether the class is a number SQLite computes with: an integer or a real.
    pub fn is_number(self) -> bool {
        matches!(self, Self::Integer | Self::Real)
    }
}

/// One SQLite statement converted.
#[derive(Clone, Debug)]
pub struct Converted {
    /// The DuckDB SQL.
    pub sql: String,
    /// The result columns: the name and the storage class of every non-NULL value.
    pub columns: Vec<(String, StorageClass)>,
    /// What the conversion relied on.
    pub provenance: Provenance,
    /// The typed DuckDB literal of the value bound to each `$n`, in order; empty when the statement names no parameter.
    pub parameters: Vec<String>,
}

/// How a text value compares: the collating sequence SQLite applies to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Collation {
    /// Bytewise, SQLite's default.
    #[default]
    Binary,
    /// Bytewise after folding the 26 ASCII capital letters to lower case.
    NoCase,
    /// Bytewise, ignoring trailing spaces.
    Rtrim,
}

/// A non-NULL value known at convert time.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Literal {
    /// An integer.
    Integer(i64),
    /// A real, never NaN.
    Real(f64),
    /// Text.
    Text(String),
    /// A byte string.
    Blob(Vec<u8>),
}

impl Literal {
    /// The value's storage class.
    pub(crate) fn class(&self) -> StorageClass {
        match self {
            Self::Integer(_) => StorageClass::Integer,
            Self::Real(_) => StorageClass::Real,
            Self::Text(_) => StorageClass::Text,
            Self::Blob(_) => StorageClass::Blob,
        }
    }
}

/// Text SQLite marks with its JSON subtype, as a JSON function returns it, so another JSON function reads it as JSON rather than as a string.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct JsonText {
    /// Whether its text is plain JSON, which DuckDB reads and writes back as SQLite writes it.
    pub(crate) plain: bool,
    /// Its texts when conversion knows them, `None` for NULL; kept apart from `values`, so no rule that does not read the subtype folds them.
    pub(crate) texts: Option<Vec<Option<String>>>,
}

/// An expression as DuckDB SQL, with what conversion knows of its values.
#[derive(Clone, Debug)]
pub(crate) struct Emitted {
    /// The DuckDB SQL.
    pub(crate) sql: String,
    /// The storage class of its non-NULL values.
    pub(crate) class: StorageClass,
    /// Whether `sql` is a DuckDB BOOLEAN holding SQLite's integer 1 or 0, as a comparison gives.
    pub(crate) boolean: bool,
    /// Whether the DuckDB type of an integer may be narrower than BIGINT, as a literal's or a function's is.
    pub(crate) narrow: bool,
    /// The collating sequence a `COLLATE` gives it, which a comparison applies.
    pub(crate) collation: Option<Collation>,
    /// The collating sequence its column declares, which a comparison applies when neither operand names one by `COLLATE`.
    pub(crate) declared: Option<Collation>,
    /// Every value it takes, when conversion knows them: a literal's one value, a fixture column's cells.
    pub(crate) values: Option<Vec<Option<Literal>>>,
    /// The largest magnitude an integer value may have, when conversion knows a bound.
    pub(crate) bound: Option<u64>,
    /// Whether SQLite gives it a type affinity, as a `CAST` does, which a comparison applies to the other operand.
    pub(crate) affinity: bool,
    /// Whether it is a constant, a literal or folded from literals, which conversion may fold further; a fixture column is never one.
    pub(crate) constant: bool,
    /// The JSON subtype SQLite gives it, when a JSON function returned it.
    pub(crate) json: Option<JsonText>,
}

impl Emitted {
    /// An expression of `class` whose DuckDB SQL is `sql`, with nothing else known of it.
    pub(crate) fn of(sql: String, class: StorageClass) -> Self {
        Self {
            sql,
            class,
            boolean: false,
            narrow: false,
            collation: None,
            declared: None,
            values: None,
            bound: None,
            affinity: false,
            constant: false,
            json: None,
        }
    }

    /// The expression, a constant when `source` is: `source` read another way.
    pub(crate) fn derived(self, source: &Emitted) -> Self {
        Self {
            constant: source.constant,
            ..self
        }
    }

    /// The expression with its known values, and the integer bound they give.
    pub(crate) fn with_values(self, values: Vec<Option<Literal>>) -> Self {
        let bound = values
            .iter()
            .map(|value| match value {
                None => Some(0),
                Some(Literal::Integer(integer)) => Some(integer.unsigned_abs()),
                Some(_) => None,
            })
            .try_fold(0, |largest, magnitude| Some(largest.max(magnitude?)));
        Self {
            values: Some(values),
            bound,
            ..self
        }
    }

    /// The expression with `bound` as the largest magnitude its integers may have.
    pub(crate) fn bounded(self, bound: u64) -> Self {
        Self {
            bound: Some(bound),
            ..self
        }
    }

    /// The known values that are not NULL.
    pub(crate) fn known(&self) -> Option<Vec<&Literal>> {
        self.values
            .as_ref()
            .map(|values| values.iter().flatten().collect())
    }
}

/// One state probe of an effect case, as the case file writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectProbe {
    /// The catalogue facts read, `tables` or `indexes`; absent to read the rows of `table`.
    pub catalogue: Option<String>,
    /// The table read, or whose indexes are read.
    pub table: Option<String>,
    /// The indexes read.
    pub names: Vec<String>,
}

/// An effect case converted: its setup, its statements and its probes as DuckDB SQL, and the rules used.
#[derive(Clone, Debug)]
pub struct ConvertedEffect {
    /// The setup, one per source statement.
    pub setup: Vec<String>,
    /// The statements under test, one per source statement.
    pub statements: Vec<String>,
    /// The probes, one per source probe.
    pub probes: Vec<String>,
    /// The rules used.
    pub provenance: Provenance,
}
