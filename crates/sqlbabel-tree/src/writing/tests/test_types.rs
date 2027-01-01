use crate::operations::models::Operation;
use crate::tree::models::Node;
use crate::writing::errors::Refusal;
use crate::writing::models::{Piece, Warehouse};
use crate::writing::types::BothSides;

pub(crate) struct LimitTestCase {
    pub(crate) description: &'static str,
    pub(crate) recipe: fn(Operation) -> Option<Vec<Piece>>,
    pub(crate) both_sides: Option<BothSides>,
    pub(crate) node: Node,
    pub(crate) expected_length: Result<usize, Refusal>,
}

pub(crate) struct SpellingTestCase {
    pub(crate) description: &'static str,
    pub(crate) warehouse: Warehouse,
    pub(crate) expected_name: &'static str,
    pub(crate) expected_text: &'static str,
}

pub(crate) struct DecimalTestCase {
    pub(crate) description: &'static str,
    pub(crate) warehouse: Warehouse,
    pub(crate) unscaled: i128,
    pub(crate) scale: u8,
    pub(crate) expected_sql: &'static str,
}

pub(crate) struct UnwritableTestCase {
    pub(crate) description: &'static str,
    pub(crate) node: Node,
    pub(crate) expected_refusal: Refusal,
}

pub(crate) struct BothSidesTestCase {
    pub(crate) description: &'static str,
    pub(crate) node: Node,
    pub(crate) expected_sql: Result<&'static str, Refusal>,
}

pub(crate) struct HoldTestCase {
    pub(crate) description: &'static str,
    pub(crate) node: Node,
    pub(crate) expected_sql: &'static str,
}
