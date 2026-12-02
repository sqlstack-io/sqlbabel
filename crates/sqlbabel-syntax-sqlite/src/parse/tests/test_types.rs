//! Test case types for the SQLite parser.

/// An input nested far past the depth limit, built from a prefix, a core and a suffix.
pub(crate) struct NestingTestCase {
    pub(crate) description: &'static str,
    pub(crate) prefix: &'static str,
    pub(crate) core: &'static str,
    pub(crate) suffix: &'static str,
    pub(crate) expected_message: &'static str,
}

/// An input with the verdict SQLite 3.53.4 gives it: its error, or the gaps of an accepted parse.
pub(crate) struct VerdictTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) expected_verdict: Result<&'static [&'static str], &'static str>,
}

/// An input nested `depth` times, parsed and serialized on a small stack.
pub(crate) struct SerializedNestingTestCase {
    pub(crate) description: &'static str,
    pub(crate) head: &'static str,
    pub(crate) prefix: &'static str,
    pub(crate) core: &'static str,
    pub(crate) suffix: &'static str,
    pub(crate) depth: usize,
    pub(crate) expected_outcome: Result<(), &'static str>,
}

/// An input whose tree holds a node of a given kind at a JSON pointer.
pub(crate) struct ShapeTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) pointer: &'static str,
    pub(crate) expected_node: &'static str,
}

/// An input whose tree holds the JSON value `expected_json` at a JSON pointer.
pub(crate) struct FieldTestCase {
    pub(crate) description: &'static str,
    pub(crate) sql: &'static str,
    pub(crate) pointer: &'static str,
    pub(crate) expected_json: &'static str,
}

/// Two spellings whose trees must be equal (`expected_same`) or differ.
pub(crate) struct FoldTestCase {
    pub(crate) description: &'static str,
    pub(crate) written: &'static str,
    pub(crate) other: &'static str,
    pub(crate) expected_same: bool,
}
