use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::models::Warehouse;

use crate::writers::models::{Differences, KnownDifference};

pub(crate) struct MissingRecipeTestCase {
    pub(crate) description: &'static str,
    pub(crate) warehouse: Warehouse,
    pub(crate) expected_refusal: Refusal,
}

pub(crate) struct DifferenceTestCase {
    pub(crate) description: &'static str,
    pub(crate) node: Node,
    pub(crate) warehouse: Warehouse,
    pub(crate) allowed: Differences,
    pub(crate) expected_differences: Result<Vec<KnownDifference>, Refusal>,
}

pub(crate) struct HiddenErrorTestCase {
    pub(crate) description: &'static str,
    pub(crate) node: Node,
    pub(crate) warehouse: Warehouse,
    pub(crate) expected_sql: &'static str,
}
