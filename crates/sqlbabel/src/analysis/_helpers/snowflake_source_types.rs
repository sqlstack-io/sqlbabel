//! The Snowflake connector's names of a converted case's result column types.

use sqlbabel_convert::snowflake::analysis::models::Analysis;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

/// The connector's names of the result column types of the one statement `analysis` converted, `None` when it refused or a column is semi-structured, whose VARIANT, OBJECT or ARRAY the type leaves open.
pub(crate) fn snowflake_source_types(analysis: &Analysis) -> Option<Vec<String>> {
    let [converted] = analysis.conversions.as_slice() else {
        return None;
    };
    if !analysis.refusals.is_empty() {
        return None;
    }
    converted
        .columns
        .iter()
        .map(|column| connector_name(column.data_type).map(str::to_owned))
        .collect()
}

/// The name the Snowflake connector reports for `data_type`, `None` for a semi-structured or untyped one.
fn connector_name(data_type: SnowflakeType) -> Option<&'static str> {
    Some(match data_type {
        SnowflakeType::Number { .. } => "FIXED",
        SnowflakeType::Float => "REAL",
        SnowflakeType::Varchar => "TEXT",
        SnowflakeType::Binary => "BINARY",
        SnowflakeType::Boolean => "BOOLEAN",
        SnowflakeType::Date => "DATE",
        SnowflakeType::Time { .. } => "TIME",
        SnowflakeType::TimestampNtz { .. } => "TIMESTAMP_NTZ",
        SnowflakeType::TimestampTz { .. } => "TIMESTAMP_TZ",
        SnowflakeType::TimestampLtz { .. } => "TIMESTAMP_LTZ",
        SnowflakeType::SemiStructured | SnowflakeType::Null => return None,
    })
}
