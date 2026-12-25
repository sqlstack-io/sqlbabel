//! `convert_statement`: DuckDB SQL for one canonical Snowflake query, or the first refusal.

use std::collections::BTreeSet;

use crate::snowflake::conversion::_helpers::support::typed_leaves::checked;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_blocks::checking::main::check_printed::check_printed;
use sqlbabel_blocks::checking::main::check_unbound::check_unbound;
use sqlbabel_blocks::held::main::variant_written::variant_written;
use sqlbabel_blocks::semi_structured::constants::VARIANT_CHAIN_TYPE;
use sqlbabel_blocks::semi_structured::main::json_output::json_output;
use sqlbabel_blocks::steps::main::marked::marked;
use sqlbabel_blocks::steps::main::site_step::site_step;
use sqlbabel_blocks::steps::main::sites::sites;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::tokens::models::SourceLines;

use crate::snowflake::conversion::_helpers::queries::function_body::{
    column_types, function_stub, override_stub,
};
use crate::snowflake::conversion::_helpers::queries::output_names::private_alias;
use crate::snowflake::conversion::_helpers::queries::query::convert_query;
use crate::snowflake::conversion::_helpers::support::depth::positioned;
use crate::snowflake::conversion::_helpers::support::locations::Locator;
use crate::snowflake::conversion::_helpers::support::scope::{Context, StatementTracks};
use crate::snowflake::conversion::_helpers::support::tree::{node_construct, session_tree};
use crate::snowflake::conversion::constants::{NULL_BRANCHES, OUTPUT_ALIAS, XML_TEXT};
use crate::snowflake::conversion::models::{ConversionOptions, Converted, Finished};
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_semantics::schemas::models::Holding;
use sqlbabel_semantics::snowflake::types::models::TypedLeaves;
use sqlbabel_semantics::snowflake::typing::types::{ColumnSpec, Schema};

/// Converts a statement over the schema's relations, placing refusals in `lines`; DuckDB must bind it.
pub fn convert_statement(
    statement: &Expression,
    (schema, options, lines): (&Schema, &ConversionOptions, &SourceLines),
    log: ProvenanceLog,
) -> Result<Converted, Refusal> {
    let positioned = positioned(statement)?;
    let tree = session_tree(&positioned, options.quoted_identifiers_ignore_case)
        .map_err(|reason| outside_conditions(node_construct("statement"), reason))?;
    let (tree, restore) = private_alias(tree);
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
        result_order: true,
    };
    let (sql, mut columns) = checked(&typed, convert_query(&tree, None, &context, true))
        .map_err(|refusal| locator.placed(refusal, &tree))?;
    let mut sql = output_variants(sql, &columns, &context)?;
    if let Some((index, name)) = restore {
        let private = quoted_identifier(&columns[index].name, &log);
        let public = quoted_identifier(&name, &log);
        sql = format!("SELECT * RENAME ({private} AS {public}) FROM ({sql}) AS {OUTPUT_ALIAS}");
        columns[index].name = name;
    }
    let Finished {
        sql,
        raises,
        step_sites,
        steps,
    } = finished(&sql, (&locator, &tree), &log)?;
    for column in &mut columns {
        if column.data_type == SnowflakeType::Null {
            column.data_type = SnowflakeType::Varchar;
        }
    }
    let python_table_functions = tracks.table_calls.into_inner();
    let relation = |name: &str| -> Option<Vec<(String, SnowflakeType)>> {
        if let Some(call) = python_table_functions
            .iter()
            .find(|call| call.relation == name)
        {
            return Some(column_types(&call.columns));
        }
        let columns = schema.relations.get(name)?;
        Some(column_types(columns))
    };
    let function =
        |name: &str| function_stub(schema, name).or_else(|| override_stub(options, name));
    match options.skip_bind_check {
        true => check_unbound(&sql).map(drop),
        false => check_printed(&sql, (&relation, &function)),
    }
    .map_err(|failure| {
        let refusal = missing(
            node_construct("statement"),
            format!("the emitted DuckDB SQL fails DuckDB's check: {failure}"),
        );
        locator.placed(refusal, &tree)
    })?;
    Ok(Converted {
        raises,
        sql,
        python_table_functions,
        columns,
        divergence_uses: log.divergence_uses(),
        steps,
        step_sites,
        provenance: log.finish(),
    })
}

/// The SQL with its raise IDs placed and its step markers stripped, where each raise comes from, and its step sites and steps.
fn finished(
    sql: &str,
    (locator, tree): (&Locator<'_>, &serde_json::Value),
    log: &ProvenanceLog,
) -> Result<Finished, Refusal> {
    let (sql, raises) = locator.finished(sql, tree);
    let (sql, step_sites) = sites(&sql, log).map_err(|reason| {
        locator.placed(
            outside_conditions(node_construct("statement"), reason),
            tree,
        )
    })?;
    let steps: BTreeSet<String> = step_sites.iter().map(site_step).collect();
    Ok(Finished {
        sql,
        raises,
        step_sites,
        steps: steps.into_iter().collect(),
    })
}

/// The query with VARIANT result columns written as Snowflake returns them, NULL-only ones VARCHAR; a column is a step site only when the statement read no chained VARIANT, whose upstream spelling the step does not prove.
fn output_variants(
    sql: String,
    columns: &[ColumnSpec],
    context: &Context<'_>,
) -> Result<String, Refusal> {
    let log = context.log;
    if columns.iter().any(|column| column.holding == Holding::Xml) {
        crate::snowflake::conversion::_helpers::expressions::xml::xml_handler(
            XML_TEXT,
            &node_construct("select"),
            context,
        )?;
    }
    if columns
        .iter()
        .any(|column| column.data_type == SnowflakeType::Null)
    {
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        if columns.iter().any(|column| !seen.insert(&column.name)) {
            let _rule = log.rule(NULL_BRANCHES);
            let mut aliases: Vec<String> = Vec::new();
            let mut items: Vec<String> = Vec::new();
            for (index, column) in columns.iter().enumerate() {
                let source = format!("c{index}");
                let name = quoted_identifier(&column.name, log);
                items.push(match column.data_type {
                    SnowflakeType::Null => format!("CAST({source} AS VARCHAR) AS {name}"),
                    _ => format!("{source} AS {name}"),
                });
                aliases.push(source);
            }
            return Ok(format!(
                "SELECT {} FROM ({sql}) AS {OUTPUT_ALIAS}({})",
                items.join(", "),
                aliases.join(", ")
            ));
        }
    }
    let chained = log
        .divergence_uses()
        .iter()
        .any(|used| used.id == VARIANT_CHAIN_TYPE);
    let replaced: Vec<String> = columns
        .iter()
        .map(|column| {
            let name = quoted_identifier(&column.name, log);
            Ok(match (column.data_type, column.holding) {
                (SnowflakeType::SemiStructured, Holding::Variant) => Some(format!(
                    "CAST({} AS JSON) AS {name}",
                    variant_written(&name, log)
                )),
                (SnowflakeType::SemiStructured, Holding::Xml) => Some(format!(
                    "CASE WHEN json_type({name}) = 'OBJECT' THEN \"{XML_TEXT}\"(CAST({name} AS VARCHAR)) ELSE CAST({} AS VARCHAR) END AS {name}",
                    json_output(&name, log)
                )),
                (SnowflakeType::SemiStructured, Holding::Json) if !chained => Some(format!(
                    "{} AS {name}",
                    marked("snowflake.json_output", &[&name], &[], log)
                        .map_err(|reason| missing(node_construct("select"), reason))?
                )),
                (SnowflakeType::SemiStructured, Holding::Json | Holding::Chained) => {
                    Some(format!("{} AS {name}", json_output(&name, log)))
                }
                (SnowflakeType::Null, _) => {
                    let _rule = log.rule(NULL_BRANCHES);
                    Some(format!("CAST({name} AS VARCHAR) AS {name}"))
                }
                _ => None,
            })
        })
        .collect::<Result<Vec<Option<String>>, Refusal>>()?
        .into_iter()
        .flatten()
        .collect();
    Ok(match replaced.is_empty() {
        true => sql,
        false => format!(
            "SELECT * REPLACE ({}) FROM ({sql}) AS {OUTPUT_ALIAS}",
            replaced.join(", ")
        ),
    })
}
