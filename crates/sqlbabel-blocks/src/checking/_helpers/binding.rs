//! Binding printed SQL in DuckDB, when the crate is built with the engine.

#[cfg(feature = "engine")]
use crate::checking::_helpers::engine::with_engine;
#[cfg(feature = "engine")]
use crate::checking::_helpers::tables::{function_definitions, table_definitions};
#[cfg(not(feature = "engine"))]
use crate::checking::constants::ENGINE_ABSENT;
#[cfg(feature = "engine")]
use crate::checking::constants::PARSER_ERROR;
use crate::checking::errors::CheckStage;
use crate::checking::errors::PrintedSqlFailure;
use crate::checking::types::{FunctionLookup, RelationLookup};

/// DuckDB parses `sql` and binds it over the relations and functions `names` reads.
#[cfg(feature = "engine")]
pub(crate) fn bound(
    sql: &str,
    names: &[String],
    (lookup, functions): (RelationLookup<'_>, FunctionLookup<'_>),
) -> Result<(), PrintedSqlFailure> {
    with_engine(|engine| {
        if sql.contains("h3_") && super::lexing::lexed(sql).h3 {
            engine
                .connection
                .execute_batch(crate::checking::constants::LOAD_H3)
                .map_err(|error| PrintedSqlFailure {
                    stage: CheckStage::Engine,
                    message: format!(
                        "H3 requires the signed h3 extension installed from community: {error}"
                    ),
                })?;
        }
        let mut definitions = table_definitions(names, lookup);
        definitions.extend(function_definitions(names, functions));
        engine.keep_only(&definitions.iter().map(|(name, _)| name.as_str()).collect())?;
        for (name, statement) in &definitions {
            engine.define_table(name, statement)?;
        }
        engine.connection.prepare(sql).map(drop).map_err(|error| {
            let message = error.to_string();
            let stage = match message.starts_with(PARSER_ERROR) {
                true => CheckStage::Parse,
                false => CheckStage::Bind,
            };
            PrintedSqlFailure { stage, message }
        })
    })
}

/// Without the engine nothing can bind the SQL, so a requested bind fails instead of passing.
#[cfg(not(feature = "engine"))]
pub(crate) fn bound(
    _sql: &str,
    _names: &[String],
    _lookups: (RelationLookup<'_>, FunctionLookup<'_>),
) -> Result<(), PrintedSqlFailure> {
    Err(PrintedSqlFailure {
        stage: CheckStage::Engine,
        message: ENGINE_ABSENT.to_owned(),
    })
}
