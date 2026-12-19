//! The functions a case defines: their schema, DuckDB macros and provenance.

use crate::analysis::constants::MAX_VARIABLE_LENGTH;
use sqlbabel_convert::snowflake::analysis::main::analyze::analyze;
use sqlbabel_convert::snowflake::catalogue::main::builtin_catalogue::builtin_catalogue;
use sqlbabel_convert::snowflake::conversion::models::ConversionOptions;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::cases::models::{CaseFunction, FunctionBodyLanguage, InputColumn};
use sqlbabel_evidence::constants::INPUT_RELATION;
use sqlbabel_evidence::replay::models::PythonFunction;
use sqlbabel_semantics::schemas::models::{FunctionLanguage, FunctionTraits};
use sqlbabel_semantics::snowflake::typing::main::cast_target::cast_target;
use sqlbabel_semantics::snowflake::typing::types::{
    ColumnSpec, FunctionReturns, FunctionSpec, Schema,
};
use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::_helpers::python_signature::python_signature;
use crate::analysis::errors::CasePreparationError;
use crate::analysis::models::CaseFunctions;
use sqlbabel_convert::snowflake::analysis::main::analyze_function::analyze_function;

/// Every function typed into the schema, then each body converted to a macro in file order.
pub(crate) fn case_functions(
    functions: &[CaseFunction],
    options: &ConversionOptions,
) -> Result<CaseFunctions, CasePreparationError> {
    let log = ProvenanceLog::default();
    let mut schema = Schema::default();
    for function in functions {
        let spec = typed(function, &log).map_err(CasePreparationError::Invalid)?;
        schema
            .functions
            .insert(function.name.to_ascii_uppercase(), spec);
    }
    let mut converted = CaseFunctions {
        provenance: Vec::with_capacity(functions.len()),
        setup: Vec::with_capacity(functions.len()),
        schema: Schema::default(),
        python: Vec::new(),
    };
    for function in functions {
        let name = function.name.to_ascii_uppercase();
        let spec = &schema.functions[&name];
        if function.language == FunctionBodyLanguage::Python {
            converted.python.push(
                python_function((&name, function), spec).map_err(CasePreparationError::Invalid)?,
            );
            continue;
        }
        let body = analyze_function(
            (&function.body, spec),
            &builtin_catalogue(),
            (&schema, options),
        )
        .map_err(|refusals| CasePreparationError::Body(function.name.clone(), refusals))?;
        converted.setup.push(format!(
            "CREATE MACRO \"{name}\"({}) AS {}",
            body.parameters.join(", "),
            body.body
        ));
        converted.provenance.push(body.provenance);
    }
    converted.schema = schema;
    Ok(converted)
}

fn typed(function: &CaseFunction, log: &ProvenanceLog) -> Result<FunctionSpec, String> {
    let returns = match (&function.returns, &function.returns_table) {
        (_, Some(columns)) => FunctionReturns::Table(typed_columns(function, columns, log)?),
        (Some(data_type), None) => FunctionReturns::Scalar(
            cast_target(data_type, log)
                .map_err(|reason| format!("function {}: {reason}", function.name))?
                .data_type,
        ),
        (None, None) => return Err(format!("function {} returns nothing", function.name)),
    };
    Ok(FunctionSpec {
        language: match function.language {
            FunctionBodyLanguage::Sql => FunctionLanguage::Sql,
            FunctionBodyLanguage::Python => FunctionLanguage::Python,
        },
        arguments: typed_columns(function, &function.arguments, log)?,
        returns,
        traits: FunctionTraits::default(),
    })
}

fn typed_columns(
    function: &CaseFunction,
    columns: &[InputColumn],
    log: &ProvenanceLog,
) -> Result<Vec<ColumnSpec>, String> {
    columns
        .iter()
        .map(|column| {
            Ok(ColumnSpec::new(
                column.name.to_ascii_uppercase(),
                cast_target(&column.data_type, log)
                    .map_err(|reason| format!("function {}: {reason}", function.name))?
                    .data_type,
            ))
        })
        .collect()
}

/// A Python function as the replay registers it, with its handler and source.
fn python_function(
    (name, function): (&str, &CaseFunction),
    spec: &FunctionSpec,
) -> Result<PythonFunction, String> {
    let signature = python_signature(name, spec)?;
    Ok(PythonFunction {
        name: signature.name,
        abi: signature.abi,
        arguments: signature.arguments,
        returns: signature.returns,
        volatility: signature.volatility,
        null_input: signature.null_input,
        handler: function.handler.clone().unwrap_or_default(),
        source: function.body.clone(),
    })
}

/// Materialize only a copy of the generated typed input. Never execute recorded DDL.
pub(crate) fn physical_input(
    case: &LoadedCase,
    options: &ConversionOptions,
    mut functions: CaseFunctions,
) -> Option<CaseFunctions> {
    let [setup] = case.setup.as_slice() else {
        return None;
    };
    let (table, body) = setup.strip_prefix("CREATE TABLE ")?.split_once(" AS ")?;
    let fixture = case
        .source_sql
        .strip_prefix("WITH input AS (\n  ")?
        .split_once("\n)\n")?
        .0;
    if !table.starts_with(|c: char| c.is_ascii_alphabetic())
        || !table
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_')
        || table.eq_ignore_ascii_case(INPUT_RELATION)
        || body != fixture.replace("\n  ", " ")
    {
        return None;
    }
    let analysis = analyze(body, &builtin_catalogue(), (&Schema::default(), options));
    let [converted] = analysis.conversions.as_slice() else {
        return None;
    };
    if !analysis.refusals.is_empty() || !converted.provenance.divergences.is_empty() {
        return None;
    }
    let name = table.to_ascii_uppercase();
    functions.setup.push(format!(
        "CREATE TEMPORARY TABLE \"{name}\" AS {}",
        converted.sql
    ));
    functions
        .schema
        .relations
        .insert(name, converted.columns.clone());
    Some(functions)
}

fn identifier(name: &str) -> Option<&str> {
    (name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.len() <= MAX_VARIABLE_LENGTH
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
    .then_some(name)
}

fn integer(text: &str) -> Option<&str> {
    match text.parse::<i32>() {
        Ok(value) if value.to_string() == text => Some(text),
        _ => None,
    }
}

fn items(text: &str) -> Option<Vec<&str>> {
    if let Some(body) = text.strip_prefix('(') {
        Some(body.strip_suffix(')')?.split(',').map(str::trim).collect())
    } else {
        Some(vec![text])
    }
}

/// Preserve session writes and resolve reads only from literals assigned by this script.
pub(crate) fn assigned_projection(setup: &[&str], query: &str) -> Option<(Vec<String>, String)> {
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    let mut writes: Vec<String> = Vec::new();
    for statement in setup {
        let upper = statement.trim().to_ascii_uppercase();
        let (names, numbers) = upper.strip_prefix("SET ")?.split_once('=')?;
        let names = items(names.trim())?;
        let numbers = items(numbers.trim())?;
        if names.len() != numbers.len() {
            return None;
        }
        let mut assigned: BTreeSet<&str> = BTreeSet::new();
        for (name, number) in names.into_iter().zip(numbers) {
            if !assigned.insert(identifier(name)?) {
                return None;
            }
            let digits = integer(number)?.trim_start_matches('-').len();
            values.insert(name.to_owned(), number.to_owned());
            writes.push(format!(
                "SET VARIABLE \"{name}\" = CAST({number} AS DECIMAL({digits},0))"
            ));
        }
    }
    let upper = query.trim().to_ascii_uppercase();
    let mut outputs: Vec<String> = Vec::new();
    for field in upper.strip_prefix("SELECT ")?.split(',') {
        let words = field.split_ascii_whitespace().collect::<Vec<_>>();
        let (variable, alias, add) = match words.as_slice() {
            [variable, "AS", alias] => (*variable, *alias, String::new()),
            [variable, "+", n, "AS", alias] => (*variable, *alias, format!(" + {}", integer(n)?)),
            _ => return None,
        };
        let number = values.get(variable.strip_prefix('$')?)?;
        outputs.push(format!("{number}{add} AS {}", identifier(alias)?));
    }
    Some((writes, format!("SELECT {}", outputs.join(", "))))
}

/// Convert assignments only when their complete consumer is in the same script.
pub(crate) fn variable_script(sql: &str, count: usize) -> Option<Vec<String>> {
    let parts: Vec<_> = sql.trim_end().trim_end_matches(';').split(';').collect();
    if parts.len() != count {
        return None;
    }
    let (query, setup) = parts.split_last()?;
    let (mut writes, projection) = assigned_projection(setup, query)?;
    let analysis = analyze(
        &projection,
        &builtin_catalogue(),
        (&Schema::default(), &ConversionOptions::default()),
    );
    let [converted] = analysis.conversions.as_slice() else {
        return None;
    };
    writes.push(converted.sql.clone());
    Some(writes)
}
