//! `cast_type`: the type a cast produces, spelled as its dialect names it.

use sqlbabel_syntax::DataType;

use crate::dialects::main::dialect_rules::dialect_rules;
use crate::dialects::types::DialectProfile;

/// The type a cast to `data_type` produces in `profile`'s dialect, spelled as the engine reports it, such as ClickHouse's `Int64` for `BIGINT`; `None` when the dialect's typing does not know it.
pub fn cast_type(profile: &dyn DialectProfile, data_type: &DataType) -> Option<String> {
    dialect_rules(profile).cast_spelling(data_type)
}
