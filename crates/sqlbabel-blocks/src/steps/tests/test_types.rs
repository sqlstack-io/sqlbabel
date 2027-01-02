use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::steps::models::ScalarOperand;

pub(crate) struct ConstructorSignatureTestCase {
    pub(crate) description: &'static str,
    pub(crate) operands: Vec<(&'static str, ScalarOperand)>,
    pub(crate) expected_accepted: bool,
}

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
    pub(crate) expected_text: &'static str,
}

pub(crate) struct ClassMembersTestCase {
    pub(crate) description: &'static str,
    pub(crate) tuples: Vec<(u8, u8)>,
    pub(crate) widths: crate::steps::models::WidthThresholds,
    pub(crate) expected_members: Vec<(u8, u8)>,
}

pub(crate) struct NumberTiesTestCase {
    pub(crate) description: &'static str,
    pub(crate) step: &'static str,
    pub(crate) types: [(u8, u8); 2],
    pub(crate) result_scale: u8,
    pub(crate) expected_rows: Vec<[&'static str; 2]>,
}

pub(crate) struct StepClassesTestCase {
    pub(crate) description: &'static str,
    pub(crate) writer:
        fn(&[sqlbabel_semantics::snowflake::typing::models::SnowflakeType]) -> Option<String>,
    pub(crate) expected_classes: usize,
    pub(crate) expected_greatest_left_scale: u8,
    pub(crate) expected_widths_split: bool,
}

/// A NUMBER step's left operand and type, and text its unmarked lowering must hold.
pub(crate) struct MarkedOperandTestCase {
    pub(crate) description: &'static str,
    pub(crate) left: &'static str,
    pub(crate) left_type: sqlbabel_semantics::snowflake::typing::models::SnowflakeType,
    pub(crate) expected_widened: &'static str,
}
