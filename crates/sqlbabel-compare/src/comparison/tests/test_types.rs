use arrow::array::ArrayRef;

use crate::comparison::models::{MismatchKind, RowOrder};

/// One result column for a test: name, declared or exported type, and values.
pub(crate) struct TestColumn {
    pub(crate) name: &'static str,
    pub(crate) snowflake_type: &'static str,
    pub(crate) values: ArrayRef,
}

pub(crate) struct ReplayTestCase {
    pub(crate) description: &'static str,
    pub(crate) recorded: Vec<TestColumn>,
    pub(crate) replayed: Vec<TestColumn>,
    pub(crate) order: RowOrder,
    pub(crate) float64_ulps: u32,
    pub(crate) expected_mismatch: Option<MismatchKind>,
}

pub(crate) struct ColumnToleranceTestCase {
    pub(crate) description: &'static str,
    /// Result column positions with a wider 64-bit float limit, and the limit.
    pub(crate) tolerated: &'static [(usize, u64)],
    /// How many units in the last place each of the two replayed columns is above its recording.
    pub(crate) offsets: [u64; 2],
    pub(crate) expected_mismatch: Option<MismatchKind>,
}

/// A recording and replay against the members query's result, which lists each group's values in column 1.
pub(crate) struct MembersTestCase {
    pub(crate) description: &'static str,
    pub(crate) recorded: Vec<TestColumn>,
    pub(crate) replayed: Vec<TestColumn>,
    pub(crate) members: Vec<TestColumn>,
    pub(crate) order: RowOrder,
    pub(crate) expected_mismatch: Option<MismatchKind>,
}

pub(crate) struct RecordingsTestCase {
    pub(crate) description: &'static str,
    pub(crate) stored: Vec<TestColumn>,
    pub(crate) fresh: Vec<TestColumn>,
    pub(crate) expected_mismatch: Option<MismatchKind>,
}

/// Array text recorded and replayed in two columns, the first compared as its elements in any order when `unordered`.
pub(crate) struct UnorderedTestCase {
    pub(crate) description: &'static str,
    pub(crate) recorded: [Option<&'static str>; 2],
    pub(crate) replayed: [Option<&'static str>; 2],
    pub(crate) unordered: &'static [usize],
    pub(crate) expected_mismatch: Option<MismatchKind>,
}
