use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::models::Converted;
use crate::sqlite::conversion::models::StorageClass;

/// A query after its `WITH` fixture, the DuckDB SQL it must convert to, and the result columns' classes.
pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) fixture: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_select: &'static str,
    pub(crate) expected_classes: &'static [StorageClass],
}

/// A query over the fixture and the divergences its conversion relies on, each with its constructs.
pub(crate) struct DivergenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_divergences: &'static [(&'static str, &'static [&'static str])],
}

/// A statement conversion refuses, written after its `WITH` fixture, and the construct its refusal names.
pub(crate) struct RefuseTestCase {
    pub(crate) description: &'static str,
    pub(crate) fixture: &'static str,
    pub(crate) statement: &'static str,
    pub(crate) expected_construct: &'static str,
}

/// An effect case's SQLite setup and statements, and the DuckDB statements they convert to, or the refusal text that stops them.
pub(crate) struct EffectTestCase {
    pub(crate) description: &'static str,
    pub(crate) setup: &'static [&'static str],
    pub(crate) statements: &'static [&'static str],
    pub(crate) expected_statements: &'static [&'static str],
    /// Empty when the case converts.
    pub(crate) expected_refusal: &'static str,
}

/// A statement and the values bound to its markers, the DuckDB SQL and typed values it converts to, and its result columns' classes; or, when `expected_refusal` is set, the refusal text that stops it.
pub(crate) struct ParameterTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) bindings: &'static [(&'static str, &'static str)],
    /// The conversion, or the reason it is refused.
    pub(crate) expected_conversion: Result<BoundConversion, &'static str>,
}

/// A statement converted with its parameters bound: its DuckDB SQL, each `$n`'s literal, and the result columns' classes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct BoundConversion {
    pub(crate) sql: &'static str,
    pub(crate) values: &'static [&'static str],
    pub(crate) classes: &'static [StorageClass],
}

impl BoundConversion {
    /// The conversion as [`bound_conversion`](crate::sqlite::conversion::tests::helpers::bound_conversion) returns it.
    pub(crate) fn owned(self) -> (String, Vec<String>, Vec<StorageClass>) {
        (
            self.sql.to_owned(),
            self.values
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            self.classes.to_vec(),
        )
    }
}

/// A script's SQLite statements and the values bound to their markers, and the DuckDB statements they convert to, or the refusal's reason.
pub(crate) struct ScriptBindingTestCase {
    pub(crate) description: &'static str,
    pub(crate) statements: &'static [&'static str],
    pub(crate) bindings: &'static [(&'static str, &'static str)],
    pub(crate) expected_statements: &'static [&'static str],
    /// Empty when the script converts.
    pub(crate) expected_refusal: &'static str,
}

/// A SQLite analysis entry point: SQL and its bindings to a conversion or a refusal.
pub(crate) type Analysis = fn(&str, &[(String, String)]) -> Result<Converted, Refusal>;

/// A statement converted with its markers bound, in place or as prepared parameters, and the divergences its conversion relies on.
pub(crate) struct InlineDivergenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) bindings: &'static [(&'static str, &'static str)],
    /// The analysis under test: `analyze_inline` writes each value in place, `analyze_bound` binds it.
    pub(crate) analyze: Analysis,
    pub(crate) expected_divergences: &'static [(&'static str, &'static [&'static str])],
}
