//! `parse_type`: one standalone data type, read in a dialect's grammar.

use sqlbabel_syntax::guard::models::ParseOptions;
use sqlbabel_syntax::tokens::models::Dialect;
use sqlbabel_syntax::tokens::types::Result;
use sqlbabel_syntax::DataType;

use crate::parser::_helpers::support::dialects::dialect_type;

/// The data type `text` names in `dialect`, such as `DECIMAL(10, 2)` or `STRUCT<a INT64>`, within `options`' limits; anything after the type but one semicolon is an error.
pub fn parse_type(text: &str, dialect: Dialect, options: &ParseOptions) -> Result<DataType> {
    crate::parser::models::Dialect::get(dialect_type(dialect)?)
        .parse_data_type_with_options(text, options)
}
