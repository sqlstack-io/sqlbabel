use sqlbabel_syntax::Expression;

use crate::dialects::types::DialectProfile;

pub(crate) struct TypeComparisonTestCase {
    pub(crate) description: &'static str,
    pub(crate) compared: (&'static str, &'static str),
    pub(crate) expected_same: bool,
}

pub(crate) struct IdentifierTestCase {
    pub(crate) description: &'static str,
    pub(crate) profile: &'static dyn DialectProfile,
    pub(crate) written: (&'static str, bool),
    pub(crate) compared_with: &'static str,
    pub(crate) expected_resolved: &'static str,
    pub(crate) expected_same: bool,
}

/// A query and the name findings every dialect but `skipped` reports.
pub(crate) struct NameFindingsTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_findings: &'static [(&'static str, &'static str)],
    pub(crate) skipped: &'static [&'static dyn DialectProfile],
}

/// A dialect's native parser, reduced to the first statement it reads from some SQL.
pub(crate) type FirstStatement = fn(&str) -> Expression;

/// A profile and the bare keywords it reads as values.
pub(crate) struct ValueKeywordsTestCase {
    pub(crate) description: &'static str,
    pub(crate) profile: &'static dyn DialectProfile,
    pub(crate) expected_keywords: &'static [&'static str],
}

pub(crate) struct CastTypeTestCase {
    pub(crate) description: &'static str,
    pub(crate) profile: &'static dyn crate::dialects::types::DialectProfile,
    pub(crate) text: &'static str,
    /// The cast's type as the dialect spells it, or `None` when its typing does not know it.
    pub(crate) expected_type: Option<&'static str>,
}
