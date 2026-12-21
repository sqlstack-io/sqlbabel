//! Lift partition inputs out of a Python table join before the converted query runs.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::diagnostics::constants::PYTHON_TABLE_CALL;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::schemas::models::FunctionLanguage;
use sqlbabel_semantics::snowflake::typing::types::{ColumnSpec, FunctionReturns, ScopeRelation};

use crate::snowflake::conversion::_helpers::expressions::project_functions::{
    allowed_crossing, held_type, rely_on_python, typed_arguments,
};
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Scope};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, function_construct, identifier_name, list, require_understood,
};
use crate::snowflake::conversion::constants::{PROJECT_TABLE_FUNCTION, TABLE_WRAPPER};
use crate::snowflake::conversion::main::_qualified_call_key::qualified_call_key;
use crate::snowflake::conversion::models::PythonTableCall;

pub(super) fn unsupported(reason: &str) -> Refusal {
    missing(
        Construct::new(ConstructFamily::Syntax, PYTHON_TABLE_CALL),
        reason.to_owned(),
    )
}

pub(super) struct Partitioned<'a> {
    name: String,
    join: &'a Payload,
    alias: &'a Value,
    over: Option<&'a Payload>,
    call: &'a Payload,
}

pub(super) fn partitioned<'a>(join: &'a Value, context: &Context<'_>) -> Option<Partitioned<'a>> {
    let join = join.as_object()?;
    let source = join.get("this")?;
    let alias = source.get("alias").unwrap_or(source);
    let wrapper = alias.get("this").unwrap_or(source).get("function")?;
    if !wrapper
        .get("name")?
        .as_str()?
        .eq_ignore_ascii_case(TABLE_WRAPPER)
    {
        return None;
    }
    let [inner] = wrapper.get("args")?.as_array()?.as_slice() else {
        return None;
    };
    let window = inner.get("window_function");
    let body = window.and_then(|w| w.get("this")).unwrap_or(inner);
    let (name, call) = if let Some(call) = body.get("method_call") {
        let call = call.as_object()?;
        let (_, key) = qualified_call_key(
            call,
            (context.schema, context.options.current_database.as_ref()),
        )?;
        let Ok(key) = key else { return None };
        (key, call)
    } else {
        let call = body.get("function")?.as_object()?;
        (call.get("name")?.as_str()?.to_ascii_uppercase(), call)
    };
    let spec = context.schema.functions.get(&name)?;
    if spec.language != FunctionLanguage::Python
        || !matches!(spec.returns, FunctionReturns::Table(_))
    {
        return None;
    }
    Some(Partitioned {
        name,
        join,
        alias,
        over: window
            .and_then(|w| w.get("over"))
            .and_then(Value::as_object),
        call,
    })
}

impl Partitioned<'_> {
    pub(super) fn materialize(
        self,
        (source, from): (&Value, &str),
        mut relations: Vec<ScopeRelation>,
        context: &Context<'_>,
    ) -> Result<(String, Vec<ScopeRelation>), Refusal> {
        let name = self.name;
        let construct = function_construct(&name);
        let log = context.log;
        let _rule = log.rule(PROJECT_TABLE_FUNCTION);
        let quote = |s: &str| quoted_identifier(s, log);
        let spec = &context.schema.functions[&name];
        let FunctionReturns::Table(outputs) = &spec.returns else {
            return Err(unsupported("expected table columns"));
        };
        let over = self
            .over
            .ok_or_else(|| unsupported("missing OVER (PARTITION BY ...)"))?;
        let keys = list(over, "partition_by");
        if !matches!(self.join.get("kind").and_then(Value::as_str), Some("Cross"))
            || self
                .alias
                .get("column_aliases")
                .and_then(Value::as_array)
                .is_some_and(|names| !names.is_empty())
            || keys.is_empty()
            || require_understood(over, &["partition_by"], &construct).is_err()
            || require_understood(self.join, &["kind", "this"], &construct).is_err()
        {
            return Err(unsupported(
                "expected CROSS JOIN with a simple PARTITION BY",
            ));
        }
        let alias = self
            .alias
            .get("alias")
            .and_then(identifier_name)
            .ok_or_else(|| unsupported("expected a table alias"))?;
        if alias.eq_ignore_ascii_case(&relations[0].alias) {
            return Err(unsupported("expected distinct table aliases"));
        }
        let args = list(self.call, "args");
        if keys
            .iter()
            .chain(args)
            .any(|item| item.get("column").is_none())
        {
            return Err(unsupported(
                "partition keys and arguments must be input columns",
            ));
        }
        let scope = Scope::new(relations.clone(), None);
        let site = Site {
            scope: &scope,
            context,
            placement: Placement::ROW,
        };
        let mut partition_keys: Vec<String> = Vec::new();
        let mut columns: Vec<ColumnSpec> = Vec::new();
        let mut selected: Vec<String> = Vec::new();
        for (index, key) in keys.iter().enumerate() {
            let emitted = convert_expression(key, site).map_err(|e| unsupported(&e.reason))?;
            let column = identifier_name(&key["column"]["name"])
                .ok_or_else(|| unsupported("expected named keys"))?;
            partition_keys.push(column);
            columns.push(ColumnSpec::new(format!("__key_{index}"), emitted.data_type));
            selected.push(emitted.sql);
        }
        selected.extend(
            typed_arguments(spec, args, &construct, site).map_err(|e| unsupported(&e.reason))?,
        );
        let signature = |fields: &[ColumnSpec]| {
            fields
                .iter()
                .map(|field| {
                    allowed_crossing(spec.language, field.data_type)
                        .map_err(|e| unsupported(&e))?;
                    Ok((
                        field.name.clone(),
                        held_type(field.data_type, log).map_err(|e| unsupported(&e))?,
                    ))
                })
                .collect::<Result<Vec<_>, Refusal>>()
        };
        let arguments = signature(&spec.arguments)?;
        let returns = signature(outputs)?;
        rely_on_python(&name, &construct, context)?;
        let input = source
            .get("table")
            .ok_or_else(|| unsupported("expected a table or CTE"))?;
        let input_name = identifier_name(&input["name"]);
        let last = context
            .ctes
            .iter()
            .rposition(|(cte, _)| Some(cte) == input_name.as_ref());
        let prefix = match last {
            Some(i) if input["schema"].is_null() && input["catalog"].is_null() => {
                format!("WITH {} ", context.cte_sql[..=i].join(", "))
            }
            _ => String::new(),
        };
        let argument_query = format!("{prefix}SELECT {}{from}", selected.join(", "));
        let mut calls = context.table_calls.borrow_mut();
        let relation = if let Some(existing) = calls
            .iter()
            .find(|c| c.name == name && c.argument_query == argument_query)
        {
            existing.relation.clone()
        } else {
            let relation = format!("__SQLBABEL_PARTITIONS_{}", calls.len());
            columns.extend_from_slice(outputs);
            calls.push(PythonTableCall {
                name,
                relation: relation.clone(),
                argument_query,
                partition_keys: partition_keys.clone(),
                arguments,
                returns,
                columns,
            });
            relation
        };
        let input = &mut relations[0];
        let mut projected: Vec<String> = Vec::new();
        for col in &mut input.columns {
            let value = if let Some(index) = partition_keys.iter().position(|key| key == &col.name)
            {
                format!("{}.\"__key_{index}\"", quote(&alias))
            } else {
                col.not_null = false;
                format!(
                    "CAST(NULL AS {})",
                    held_type(col.data_type, log).map_err(|e| unsupported(&e))?
                )
            };
            projected.push(format!("{value} AS {}", quote(&col.name)));
        }
        let sql = format!(
            " FROM {} AS {} CROSS JOIN LATERAL (SELECT {}) AS {}",
            quote(&relation),
            quote(&alias),
            projected.join(", "),
            quote(&input.alias)
        );
        relations.push(ScopeRelation {
            alias,
            columns: outputs
                .iter()
                .map(|c| ColumnSpec::new(c.name.to_ascii_uppercase(), c.data_type))
                .collect(),
            merged: Vec::new(),
            flatten: false,
        });
        Ok((sql, relations))
    }
}
