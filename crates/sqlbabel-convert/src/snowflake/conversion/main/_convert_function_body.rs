//! `convert_function_body`: DuckDB macro bodies for a SQL project function, converted like models.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::tokens::models::SourceLines;

use crate::snowflake::conversion::_helpers::queries::function_body::{
    check_body, converted_body, declared_outputs, held_types, parameters_joined, refused,
    selected_columns,
};
use crate::snowflake::conversion::_helpers::support::depth::positioned;
use crate::snowflake::conversion::_helpers::support::locations::Locator;
use crate::snowflake::conversion::_helpers::support::scope::{Context, StatementTracks};
use crate::snowflake::conversion::_helpers::support::tree::session_tree;
use crate::snowflake::conversion::models::{ConversionOptions, ConvertedFunction};
use sqlbabel_semantics::schemas::models::FunctionLanguage;
use sqlbabel_semantics::snowflake::types::models::TypedLeaves;
use sqlbabel_semantics::snowflake::typing::types::{FunctionReturns, FunctionSpec, Schema};

/// The macro body of a SQL function; `query` is its body, a scalar's wrapped as one CAST column.
pub(in crate::snowflake) fn convert_function_body(
    query: &Expression,
    spec: &FunctionSpec,
    (schema, options, lines): (&Schema, &ConversionOptions, &SourceLines),
    log: ProvenanceLog,
) -> Result<ConvertedFunction, Refusal> {
    if spec.language != FunctionLanguage::Sql {
        return Err(refused("only SQL function bodies convert"));
    }
    let positioned = positioned(query)?;
    let tree = session_tree(&positioned, options.quoted_identifiers_ignore_case)
        .map_err(|reason| refused(&reason))?;
    let locator = Locator::new(&tree, &positioned, lines);
    let typed = TypedLeaves::default();
    let tracks = StatementTracks::default();
    let context = Context {
        log: &log,
        schema,
        options,
        ctes: Vec::new(),
        cte_sql: Vec::new(),
        clock_columns: Vec::new(),
        table_calls: &tracks.table_calls,
        locator: &locator,
        typed: &typed,
        order: &tracks.order,
        subqueries: &tracks.subqueries,
        qualifiers: &tracks.qualifiers,
        free_projections: false,
        fixture_body: false,
        sequence_input: None,
        result_order: false,
    };
    let (sql, columns) =
        converted_body(&tree, spec, &context).map_err(|refusal| locator.placed(refusal, &tree))?;
    let outputs = declared_outputs(&columns, &spec.returns)?;
    let names: Vec<String> = (1..=spec.arguments.len())
        .map(|index| format!("p{index}"))
        .collect();
    let held = held_types(&spec.arguments, &log)?;
    let joined = |values: &[String]| {
        parameters_joined(values, (&spec.arguments, &held), (&sql, &outputs), &log)
    };
    let selected = selected_columns(&outputs, &log);
    check_body(
        &format!(
            "SELECT {selected} FROM {}",
            joined(&vec!["NULL".to_owned(); held.len()])
        ),
        (schema, options.skip_bind_check),
    )?;
    let body = match &spec.returns {
        FunctionReturns::Scalar(_) => format!("(SELECT {selected} FROM {})", joined(&names)),
        FunctionReturns::Table(_) => format!("TABLE SELECT {selected} FROM {}", joined(&names)),
    };
    let (body, raises) = locator.finished(&body, &tree);
    Ok(ConvertedFunction {
        raises,
        parameters: names,
        body,
        provenance: log.finish(),
    })
}
