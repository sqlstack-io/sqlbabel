//! Pieces of a SQL function body's conversion: type checks, the parameters join and DuckDB's check.

use crate::snowflake::conversion::_helpers::support::typed_leaves::checked;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_blocks::checking::main::check_printed::check_printed;
use sqlbabel_blocks::checking::main::check_unbound::check_unbound;
use sqlbabel_blocks::checking::models::{FunctionStub, StubReturns};
use sqlbabel_blocks::steps::main::sites::sites;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::project_functions::held_type;
use crate::snowflake::conversion::_helpers::queries::query::convert_query;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Scope};
use crate::snowflake::conversion::_helpers::support::tree::node_construct;
use crate::snowflake::conversion::constants::{
    BODY_ALIAS, DIGEST_SIGNATURE, NO_PARAMETERS_COLUMN, PARAMETERS_RELATION, VARIANT_HELD_UNREAD,
    XML_SIGNATURES,
};
use crate::snowflake::conversion::main::override_macro_name::override_macro_name;
use crate::snowflake::conversion::models::ConversionOptions;
use sqlbabel_semantics::snowflake::typing::types::ScopeRelation;
use sqlbabel_semantics::snowflake::typing::types::{
    ColumnSpec, FunctionReturns, FunctionSpec, Schema,
};

/// The body `tree` over the function's parameters, checked for typed leaves compared by text, without step markers, since a macro body is DuckDB SQL alone.
pub(crate) fn converted_body(
    tree: &serde_json::Value,
    spec: &FunctionSpec,
    context: &Context<'_>,
) -> Result<(String, Vec<ColumnSpec>), Refusal> {
    let parameters = Scope::new(
        vec![ScopeRelation {
            alias: PARAMETERS_RELATION.to_owned(),
            columns: spec.arguments.clone(),
            merged: Vec::new(),
            flatten: false,
        }],
        None,
    );
    let (marked, columns) = checked(
        context.typed,
        convert_query(tree, Some(&parameters), context, true),
    )?;
    let (sql, _) = sites(&marked, context.log).map_err(|reason| refused(&reason))?;
    Ok((sql, columns))
}

/// The names calls read the body's columns by (a table's declared ones, by position), refusing other types or VARIANT-held ones.
pub(crate) fn declared_outputs(
    columns: &[ColumnSpec],
    returns: &FunctionReturns,
) -> Result<Vec<String>, Refusal> {
    let (expected, named): (Vec<SnowflakeType>, &[ColumnSpec]) = match returns {
        FunctionReturns::Scalar(data_type) => (vec![*data_type], columns),
        FunctionReturns::Table(declared) => (
            declared.iter().map(|column| column.data_type).collect(),
            declared,
        ),
    };
    if columns.iter().any(|column| !column.holding.is_json()) {
        return Err(refused(VARIANT_HELD_UNREAD));
    }
    let found: Vec<SnowflakeType> = columns.iter().map(|column| column.data_type).collect();
    match found == expected {
        true => Ok(named.iter().map(|column| column.name.clone()).collect()),
        false => Err(refused("the body's columns are not of the declared types")),
    }
}

/// The parameters' values, cast to their types, joined LATERAL to the converted body, whose columns are named `outputs` by position.
pub(crate) fn parameters_joined(
    values: &[String],
    (parameters, held): (&[ColumnSpec], &[String]),
    (sql, outputs): (&str, &[String]),
    log: &ProvenanceLog,
) -> String {
    let mut projected: Vec<String> = values
        .iter()
        .zip(parameters.iter().zip(held))
        .map(|(value, (parameter, held))| {
            format!(
                "CAST({value} AS {held}) AS {}",
                quoted_identifier(&parameter.name, log)
            )
        })
        .collect();
    if projected.is_empty() {
        projected.push(format!("NULL AS {NO_PARAMETERS_COLUMN}"));
    }
    format!(
        "(SELECT {}) AS {} CROSS JOIN LATERAL ({sql}) AS {BODY_ALIAS}({})",
        projected.join(", "),
        quoted_identifier(PARAMETERS_RELATION, log),
        quoted_names(outputs, log).join(", ")
    )
}

/// DuckDB parses and binds the body over NULL parameters and the schema's relations, unless `skip_bind`.
pub(crate) fn check_body(
    checked: &str,
    (schema, options): (&Schema, &ConversionOptions),
) -> Result<(), Refusal> {
    let relation = |name: &str| -> Option<Vec<(String, SnowflakeType)>> {
        Some(
            schema
                .relations
                .get(name)?
                .iter()
                .map(|column| (column.name.clone(), column.data_type))
                .collect(),
        )
    };
    let function =
        |name: &str| function_stub(schema, name).or_else(|| override_stub(options, name));
    match options.skip_bind_check {
        true => check_unbound(checked).map(drop),
        false => check_printed(checked, (&relation, &function)),
    }
    .map_err(|failure| {
        missing(
            node_construct("function_body"),
            format!("the emitted DuckDB SQL fails DuckDB's check: {failure}"),
        )
    })
}

/// The stub DuckDB's check binds a call to the project function `name` with, matched ignoring case.
pub(crate) fn function_stub(schema: &Schema, name: &str) -> Option<FunctionStub> {
    if let Some((_, args)) = XML_SIGNATURES
        .iter()
        .chain([&DIGEST_SIGNATURE])
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        && !schema.functions.contains_key(name)
    {
        return Some(FunctionStub {
            arguments: args.len(),
            returns: StubReturns::Scalar(SnowflakeType::Varchar),
        });
    }
    let (_, spec) = schema
        .functions
        .iter()
        .find(|(declared, _)| declared.eq_ignore_ascii_case(name))?;
    Some(FunctionStub {
        arguments: spec.arguments.len(),
        returns: match &spec.returns {
            FunctionReturns::Scalar(data_type) => StubReturns::Scalar(*data_type),
            FunctionReturns::Table(columns) => StubReturns::Table(column_types(columns)),
        },
    })
}

/// The stub DuckDB's check binds a call to the macro of a user override in `options` with.
pub(crate) fn override_stub(options: &ConversionOptions, name: &str) -> Option<FunctionStub> {
    let replacement = options
        .overrides
        .values()
        .find(|replacement| override_macro_name(&replacement.name).eq_ignore_ascii_case(name))?;
    Some(FunctionStub {
        arguments: replacement.arguments.len(),
        returns: StubReturns::Scalar(replacement.returns),
    })
}

/// Each column's name and type.
pub(crate) fn column_types(columns: &[ColumnSpec]) -> Vec<(String, SnowflakeType)> {
    columns
        .iter()
        .map(|column| (column.name.clone(), column.data_type))
        .collect()
}

pub(crate) fn selected_columns(outputs: &[String], log: &ProvenanceLog) -> String {
    quoted_names(outputs, log)
        .iter()
        .map(|name| format!("{BODY_ALIAS}.{name}"))
        .collect::<Vec<String>>()
        .join(", ")
}

fn quoted_names(names: &[String], log: &ProvenanceLog) -> Vec<String> {
    names
        .iter()
        .map(|name| quoted_identifier(name, log))
        .collect()
}

pub(crate) fn held_types(
    parameters: &[ColumnSpec],
    log: &ProvenanceLog,
) -> Result<Vec<String>, Refusal> {
    parameters
        .iter()
        .map(|parameter| held_type(parameter.data_type, log).map_err(|reason| refused(&reason)))
        .collect()
}

pub(crate) fn refused(reason: &str) -> Refusal {
    outside_conditions(node_construct("function_body"), reason.to_owned())
}
