//! A writer's named mutations of its lowering of a typed step, which a step proof must show give other results.

use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

/// `writer`'s mutations of its lowering of typed step `id` over operands of `types`, each by name, or none when the writer names none for them.
pub fn step_mutations(writer: &str, id: &str, types: &[SnowflakeType]) -> Vec<(String, String)> {
    let named: Vec<(&str, String)> = match writer {
        "bigquery" => {
            crate::duckdb::conversion::_helpers::expressions::step_numbers::number_mutations(
                id, types,
            )
        }
        #[cfg(feature = "clickhouse")]
        "clickhouse" => {
            crate::duckdb::conversion::_helpers::queries::clickhouse_step_numbers::number_mutations(
                id, types,
            )
        }
        #[cfg(feature = "databricks")]
        "databricks" => {
            crate::duckdb::conversion::_helpers::databricks::step_numbers::number_mutations(
                id, types,
            )
        }
        _ => Vec::new(),
    };
    named
        .into_iter()
        .map(|(name, lowering)| (name.to_owned(), lowering))
        .collect()
}
