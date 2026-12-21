//! The functions a case defines: their schema, DuckDB macros and provenance.

use crate::analysis::constants::{MAX_VARIABLE_LENGTH, SCALAR_ABI, VARIANT_ABI, VARIANT_TEXT_TYPE};
use crate::analysis::models::PythonSignature;
use sqlbabel_blocks::blocks::main::column_type::column_type;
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
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::{
    ColumnSpec, FunctionReturns, FunctionSpec, Schema,
};
use std::collections::{BTreeMap, BTreeSet};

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

/// Inline a local decimal alias only for a plain numeric string cast.
fn decimal_read(create: &str, query: &str) -> Option<String> {
    let create = create.trim().to_ascii_uppercase();
    let (name, base) = create.strip_prefix("CREATE TYPE ")?.split_once(" AS ")?;
    let (precision, scale) = base
        .strip_prefix("NUMBER(")?
        .strip_suffix(')')?
        .split_once(',')?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(precision) || !digits(scale) {
        return None;
    }
    let (number, rest) = query.strip_prefix("SELECT CAST('")?.split_once("' AS ")?;
    let alias = identifier(
        rest.strip_prefix(identifier(name)?)?
            .strip_prefix(") AS ")?,
    )?;
    let unsigned = number.strip_prefix('-').unwrap_or(number);
    let (whole, fraction) = unsigned.split_once('.').unzip();
    if !digits(whole.unwrap_or(unsigned)) || !fraction.is_none_or(digits) {
        return None;
    }
    Some(format!("SELECT CAST('{number}' AS {base}) AS {alias}"))
}

/// Resolve a case-local declaration into one Snowflake query. No recorded DDL reaches DuckDB.
pub(crate) fn isolated_read(case: &LoadedCase) -> Option<String> {
    let query = case.query_sql.trim().to_ascii_uppercase();
    match case.setup.as_slice() {
        [create] => decimal_read(create, &query),
        [create, insert] => {
            let create = create.trim().to_ascii_uppercase();
            let insert = insert.trim().to_ascii_uppercase();
            let (table, definitions) = create.strip_prefix("CREATE TABLE ")?.split_once(" (")?;
            if identifier(table)?.eq_ignore_ascii_case(INPUT_RELATION) {
                return None;
            }
            let mut names: Vec<&str> = Vec::new();
            let mut typed: Vec<String> = Vec::new();
            for definition in definitions.strip_suffix(')')?.split(',') {
                let name = identifier(definition.trim().strip_suffix(" INT")?)?;
                if names.contains(&name) {
                    return None;
                }
                names.push(name);
                typed.push(format!("COLUMN{}::INT AS {name}", names.len()));
            }
            let rows = insert
                .strip_prefix("INSERT INTO ")?
                .strip_prefix(table)?
                .strip_prefix(" VALUES (")?
                .strip_suffix(')')?;
            for row in rows.split("), (") {
                let mut fields = row.split(',').map(str::trim);
                if fields.clone().count() != names.len()
                    || fields
                        .any(|v| v != crate::analysis::constants::SQL_NULL && integer(v).is_none())
                {
                    return None;
                }
            }
            let (fields, source) = query.strip_prefix("SELECT ")?.split_once(" FROM ")?;
            let key = source.strip_prefix(table)?.strip_prefix(" ORDER BY ")?;
            if !names.contains(&key) || !fields.split(',').all(|f| names.contains(&f.trim())) {
                return None;
            }
            Some(format!(
                "WITH {table} AS (SELECT {} FROM VALUES ({rows})) {query}",
                typed.join(", ")
            ))
        }
        _ => None,
    }
}

/// Preserve session writes and resolve reads only from literals assigned by this script.
pub(crate) fn assigned_projection(setup: &[&str], query: &str) -> Option<(Vec<String>, String)> {
    let mut values: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut writes: Vec<String> = Vec::new();
    for statement in setup {
        let upper = statement.trim().to_ascii_uppercase();
        if let Some(unset) = upper.strip_prefix("UNSET ") {
            for name in items(unset.trim())? {
                values.get_mut(name)?.take()?;
                writes.push(format!("RESET VARIABLE \"{name}\""));
            }
            continue;
        }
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
            values.insert(name.to_owned(), Some(number.to_owned()));
            writes.push(format!(
                "SET VARIABLE \"{name}\" = CAST({number} AS DECIMAL({digits},0))"
            ));
        }
    }
    let query = query.trim();
    if !query.get(..7)?.eq_ignore_ascii_case("SELECT ") {
        return None;
    }
    let mut outputs: Vec<String> = Vec::new();
    for raw in query[7..].split(',').map(str::trim) {
        let field = raw.to_ascii_uppercase();
        if let Some(call) = field.strip_prefix("GETVARIABLE(") {
            let (argument, suffix) = call.split_once(')')?;
            let alias = if suffix.is_empty() {
                format!("\"GETVARIABLE{}\"", &raw[11..])
            } else {
                identifier(suffix.strip_prefix(" AS ")?)?.to_owned()
            };
            let value = if argument == crate::analysis::constants::SQL_NULL {
                "NULL".to_owned()
            } else {
                let key = identifier(argument.strip_prefix('\'')?.strip_suffix('\'')?)?;
                let assigned = values.get(key)?;
                match assigned {
                    Some(number) if raw.contains(argument) => format!("'{number}'"),
                    _ => "NULL".to_owned(),
                }
            };
            outputs.push(format!("CAST({value} AS VARCHAR) AS {alias}"));
            continue;
        }
        let words = field.split_ascii_whitespace().collect::<Vec<_>>();
        if let [variable] = words.as_slice() {
            let number = values.get(variable.strip_prefix('$')?)?.as_ref()?;
            outputs.push(format!("{number} AS \"{variable}\""));
            continue;
        }
        let (variable, alias, add) = match words.as_slice() {
            [variable, "AS", alias] => (*variable, *alias, String::new()),
            [variable, "+", n, "AS", alias] => (*variable, *alias, format!(" + {}", integer(n)?)),
            _ => return None,
        };
        let number = values.get(variable.strip_prefix('$')?)?.as_ref()?;
        outputs.push(format!("{number}{add} AS {}", identifier(alias)?));
    }
    Some((writes, format!("SELECT {}", outputs.join(", "))))
}

/// Retain the assigned text but convert the closed query through the literal execution rule.
pub(crate) fn assigned_query(setup: &[&str], query: &str) -> Option<(Vec<String>, String)> {
    let [assignment] = setup else { return None };
    let (target, value) = assignment.split_once('=')?;
    let target = target.to_ascii_uppercase();
    let name = identifier(target.trim().strip_prefix("SET ")?.trim())?;
    let consumer = query.trim().to_ascii_uppercase();
    if consumer.strip_prefix("EXECUTE IMMEDIATE $")? != name {
        return None;
    }
    let literal = value.trim();
    let text = literal.strip_prefix('\'')?.strip_suffix('\'')?;
    if text.len() > MAX_VARIABLE_LENGTH || text.contains(['\'', '\\']) {
        return None;
    }
    Some((
        vec![format!("SET VARIABLE \"{name}\" = {literal}")],
        format!("EXECUTE IMMEDIATE {literal}"),
    ))
}

/// Convert assignments only when their complete consumer is in the same script.
pub(crate) fn variable_script(sql: &str, count: usize) -> Option<Vec<String>> {
    let parts: Vec<_> = sql.trim_end().trim_end_matches(';').split(';').collect();
    if parts.len() != count {
        return None;
    }
    let (query, setup) = parts.split_last()?;
    let (mut writes, projection) =
        assigned_projection(setup, query).or_else(|| assigned_query(setup, query))?;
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

/// `name`'s DuckDB signature and ABI, or why it has none.
pub(crate) fn python_signature(name: &str, spec: &FunctionSpec) -> Result<PythonSignature, String> {
    let log = ProvenanceLog::default();
    let FunctionReturns::Scalar(returns) = spec.returns else {
        return Err(format!("function {name}: a Python table function"));
    };
    let (abi, returns) = match returns {
        SnowflakeType::SemiStructured => (VARIANT_ABI, VARIANT_TEXT_TYPE.to_owned()),
        other => (SCALAR_ABI, column_type(other, &log)?),
    };
    Ok(PythonSignature {
        name: name.to_owned(),
        abi: abi.to_owned(),
        arguments: spec
            .arguments
            .iter()
            .map(|argument| column_type(argument.data_type, &log))
            .collect::<Result<Vec<String>, String>>()?,
        returns,
        volatility: spec.traits.volatility.name().to_owned(),
        null_input: spec.traits.null_input.name().to_owned(),
    })
}
