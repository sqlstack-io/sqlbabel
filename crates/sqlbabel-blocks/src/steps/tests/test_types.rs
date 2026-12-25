use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

/// A site's step id, the text of each lowering and of each operand's occurrences.
pub(crate) type SpannedSite = (String, Vec<String>, Vec<Vec<String>>);

pub(crate) struct SitesTestCase {
    pub(crate) description: &'static str,
    pub(crate) marked: fn(&ProvenanceLog) -> String,
    pub(crate) expected_sql: String,
    pub(crate) expected_sites: Vec<SpannedSite>,
}

pub(crate) struct RefusalTestCase {
    pub(crate) description: &'static str,
    pub(crate) marked: fn(&ProvenanceLog) -> String,
    pub(crate) expected_reason: &'static str,
}

pub(crate) struct RewrittenTestCase {
    pub(crate) description: &'static str,
    pub(crate) marked: fn(&ProvenanceLog) -> String,
    pub(crate) lowers: bool,
    pub(crate) expected_sql: String,
}

pub(crate) struct ClassTextTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected: &'static str,
}

pub(crate) struct ClassMembersTestCase {
    pub(crate) description: &'static str,
    pub(crate) tuples: Vec<(u8, u8)>,
    pub(crate) widths: crate::steps::models::WidthThresholds,
    pub(crate) expected: Vec<(u8, u8)>,
}

pub(crate) struct NumberTiesTestCase {
    pub(crate) description: &'static str,
    pub(crate) step: &'static str,
    pub(crate) types: [(u8, u8); 2],
    pub(crate) result_scale: u8,
    pub(crate) expected_first: Option<[&'static str; 2]>,
}
