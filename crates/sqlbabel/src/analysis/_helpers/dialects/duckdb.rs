//! A DuckDB case, converted by the DuckDB rules or refused.

use std::collections::BTreeMap;

use sqlbabel_convert::duckdb::analysis::main::analyze::analyze;
use sqlbabel_convert::duckdb::analysis::main::analyze_clickhouse::analyze_clickhouse;
use sqlbabel_convert::duckdb::analysis::main::analyze_clickhouse_comments::analyze_clickhouse_comments;
use sqlbabel_convert::duckdb::analysis::main::analyze_clickhouse_effect::analyze_clickhouse_effect;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks::analyze_databricks;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_comments::analyze_databricks_comments;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_copy_schema::analyze_databricks_copy_schema;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_effect::analyze_databricks_effect;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_returning::analyze_databricks_returning;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_setup::analyze_databricks_setup;
use sqlbabel_convert::duckdb::analysis::main::analyze_effect::analyze_effect;
use sqlbabel_convert::duckdb::analysis::main::analyze_snowflake::analyze_snowflake;
use sqlbabel_convert::duckdb::conversion::models::{DuckdbOptions, DuckdbType};
use sqlbabel_evidence::cases::models::{CatalogueKind, LoadedCase};
use sqlbabel_evidence::databricks::profile::constants::{SESSION_PROBE_SQL, TIME_ZONE_SETTING};
use sqlbabel_evidence::verify::models::{Conversion, EffectConversion};
use sqlbabel_parse::duckdb::parse;
use sqlbabel_policy::policy::models::DuckdbTarget;

use crate::analysis::constants::{
    CASE_SETUP_UNREPLAYED, DUCKDB_CASE_EXTRAS, INSERT_CTE, STATEMENT_REFUSAL,
};
use crate::analysis::main::insert_cte::insert_cte;
use crate::analysis::main::refused_construct::refused_construct;

/// The case's one statement as target SQL, or why it refuses.
pub(crate) fn duckdb_conversion(case: &LoadedCase, target: DuckdbTarget) -> Conversion {
    let unsupported = match (
        case.setup.is_empty(),
        case.functions.is_empty() && case.overrides.is_empty(),
    ) {
        (false, true) if target == DuckdbTarget::Databricks => None,
        (false, _) => Some(CASE_SETUP_UNREPLAYED),
        (true, false) => Some(DUCKDB_CASE_EXTRAS),
        (true, true) => None,
    };
    if let Some(reason) = unsupported {
        return Conversion::Refused {
            reasons: vec![reason.to_owned()],
            constructs: vec![STATEMENT_REFUSAL.to_owned()],
        };
    }
    let converted = match target {
        DuckdbTarget::Bigquery => analyze(&case.source_sql, DuckdbOptions::default()),
        DuckdbTarget::Databricks if !case.setup.is_empty() => {
            analyze_databricks_setup(&case.setup.join(";\n"), &case.source_sql)
        }
        DuckdbTarget::Databricks => analyze_databricks(&case.source_sql),
        DuckdbTarget::ClickHouse => analyze_clickhouse(&case.source_sql),
        DuckdbTarget::Snowflake => analyze_snowflake(&case.source_sql),
    };
    match converted {
        Ok(converted) => Conversion::Converted {
            sql: converted.sql,
            setup: converted.setup,
            provenance: Box::new(converted.provenance),
            raises: BTreeMap::new(),
            python: None,
        },
        Err(_) if !case.setup.is_empty() => Conversion::Refused {
            reasons: vec![CASE_SETUP_UNREPLAYED.to_owned()],
            constructs: vec![STATEMENT_REFUSAL.to_owned()],
        },
        Err(refusal) => Conversion::Refused {
            reasons: vec![format!("{}: {}", refusal.category, refusal.reason)],
            constructs: vec![refused_construct(&refusal)],
        },
    }
}

/// The BLOB result columns of the case's query converted for ClickHouse, whose recording holds them in hex; none for another target or a refusal.
pub(crate) fn duckdb_binary_columns(case: &LoadedCase, target: DuckdbTarget) -> Vec<String> {
    if target != DuckdbTarget::ClickHouse || !case.setup.is_empty() {
        return Vec::new();
    }
    analyze_clickhouse(&case.source_sql)
        .map(|converted| {
            converted
                .columns
                .into_iter()
                .filter(|(_, data_type)| *data_type == DuckdbType::Blob)
                .map(|(name, _)| name)
                .collect()
        })
        .unwrap_or_default()
}

/// An effect case's setup, statements and table probes in the selected target dialect.
pub(crate) fn duckdb_effect_conversion(
    case: &LoadedCase,
    target: DuckdbTarget,
) -> EffectConversion {
    let refused = |construct: String, reason: String| EffectConversion::Refused {
        reasons: vec![reason],
        constructs: vec![construct],
    };
    let Some(effect) = &case.effect else {
        return refused(
            STATEMENT_REFUSAL.to_owned(),
            "the case runs no effect".to_owned(),
        );
    };
    if !(case.functions.is_empty() && case.overrides.is_empty()) {
        return refused(STATEMENT_REFUSAL.to_owned(), DUCKDB_CASE_EXTRAS.to_owned());
    }
    let mut probes: Vec<String> = Vec::new();
    let mut comments = None;
    let mut copied = None;
    for probe in &effect.state {
        match (probe.catalogue, &probe.table) {
            (None, Some(table)) => probes.push(table.clone()),
            (Some(CatalogueKind::Columns), Some(table))
                if target == DuckdbTarget::Databricks
                    && !effect.returning
                    && matches!(effect.state.as_slice(), [_, _])
                    && probes.first() == Some(table) =>
            {
                copied = Some(table)
            }
            (Some(CatalogueKind::Session), None)
                if target == DuckdbTarget::Databricks
                    && effect.state.len() == 1
                    && probe.names == [TIME_ZONE_SETTING]
                    && !effect.returning =>
            {
                let mut sql: Vec<String> = Vec::new();
                for command in case.setup.iter().chain(&effect.statements) {
                    match analyze_databricks(command) {
                        Ok(converted)
                            if converted.sql.starts_with("SET TIME ZONE ")
                                || matches!(converted.sql.as_str(), "RESET TIMEZONE") =>
                        {
                            sql.push(converted.sql)
                        }
                        _ => {
                            return refused(
                                STATEMENT_REFUSAL.to_owned(),
                                "the time zone probe requires only session time zone commands"
                                    .to_owned(),
                            );
                        }
                    }
                }
                return EffectConversion::Converted {
                    statements: sql.split_off(case.setup.len()),
                    setup: sql,
                    probes: vec![SESSION_PROBE_SQL.to_owned()],
                    provenance: Box::default(),
                };
            }
            (Some(CatalogueKind::Comments), Some(table))
                if matches!(target, DuckdbTarget::Databricks | DuckdbTarget::ClickHouse)
                    && effect.state.len() == 1 =>
            {
                comments = Some(table)
            }
            _ => {
                return refused(
                    STATEMENT_REFUSAL.to_owned(),
                    "unsupported catalogue observation for this target".to_owned(),
                );
            }
        }
    }
    let script = (case.setup.as_slice(), effect.statements.as_slice());
    let result = match target {
        DuckdbTarget::Databricks if effect.returning && comments.is_none() => {
            analyze_databricks_returning(script, &probes)
        }
        _ if effect.returning => {
            if let [sql] = effect.statements.as_slice()
                && parse(sql).is_ok_and(|parsed| matches!(parsed.statements.as_slice(), [statement] if insert_cte(statement)))
            {
                return refused(
                    INSERT_CTE.to_owned(),
                    "this target cannot record rows returned by an INSERT in a CTE".to_owned(),
                );
            }
            return refused(
                STATEMENT_REFUSAL.to_owned(),
                "this target and probe cannot record returned rows".to_owned(),
            );
        }
        DuckdbTarget::ClickHouse => match comments {
            Some(table) => analyze_clickhouse_comments(script, table),
            None => analyze_clickhouse_effect(script, &probes),
        },
        DuckdbTarget::Snowflake => {
            return refused(
                STATEMENT_REFUSAL.to_owned(),
                "Snowflake conversion accepts queries only".to_owned(),
            );
        }
        DuckdbTarget::Bigquery => analyze_effect(script, &probes, DuckdbOptions::default()),
        DuckdbTarget::Databricks => match (comments, copied) {
            (Some(table), _) => analyze_databricks_comments(script, table),
            (_, Some(table)) => analyze_databricks_copy_schema(script, table),
            _ => analyze_databricks_effect(script, &probes),
        },
    };
    match result {
        Ok(converted) => EffectConversion::Converted {
            setup: converted.setup,
            statements: converted.statements,
            probes: converted.probes,
            provenance: Box::new(converted.provenance),
        },
        Err(refusal) => refused(
            refused_construct(&refusal),
            format!("{}: {}", refusal.category, refusal.reason),
        ),
    }
}
