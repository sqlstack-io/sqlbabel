/// A query after the shared fixture and a part of the DuckDB SQL it must convert to.
pub(crate) struct ConvertTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_select: &'static str,
}

/// A query after the shared fixture and whether its conversion relies on the divergence `zone_rules`.
pub(crate) struct ZoneRulesTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_relies: bool,
}

/// A query after the shared fixture that conversion refuses, the construct its refusal names, and a part of its reason.
pub(crate) struct RefuseTestCase {
    pub(crate) description: &'static str,
    pub(crate) query: &'static str,
    pub(crate) expected_construct: &'static str,
    pub(crate) expected_reason: &'static str,
}
