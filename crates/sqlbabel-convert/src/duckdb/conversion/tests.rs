//! DuckDB conversion tests.

#[path = "tests/helpers.rs"]
mod helpers;
#[path = "tests/test_aggregates.rs"]
mod test_aggregates;
#[cfg(feature = "clickhouse")]
#[path = "tests/test_clickhouse.rs"]
mod test_clickhouse;
#[cfg(any(feature = "databricks", feature = "clickhouse"))]
#[path = "tests/test_closed_queries.rs"]
mod test_closed_queries;
#[path = "tests/test_convert.rs"]
mod test_convert;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks.rs"]
mod test_databricks;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_fixtures.rs"]
mod test_databricks_fixtures;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_h3.rs"]
mod test_databricks_h3;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_ip_addresses.rs"]
mod test_databricks_ip_addresses;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_json.rs"]
mod test_databricks_json;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_json_containers.rs"]
mod test_databricks_json_containers;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_json_wrappers.rs"]
mod test_databricks_json_wrappers;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_maps.rs"]
mod test_databricks_maps;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_mutations.rs"]
mod test_databricks_mutations;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_opt_ins.rs"]
mod test_databricks_opt_ins;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_snapshots.rs"]
mod test_databricks_snapshots;
#[cfg(feature = "databricks")]
#[path = "tests/test_databricks_text_readers.rs"]
mod test_databricks_text_readers;
#[path = "tests/test_effects.rs"]
mod test_effects;
#[path = "tests/test_lists.rs"]
mod test_lists;
#[path = "tests/test_queries.rs"]
mod test_queries;
#[path = "tests/test_snowflake.rs"]
mod test_snowflake;
#[path = "tests/test_structs.rs"]
mod test_structs;
#[path = "tests/test_types.rs"]
mod test_types;
#[path = "tests/test_vectors.rs"]
mod test_vectors;
#[path = "tests/test_windows.rs"]
mod test_windows;
