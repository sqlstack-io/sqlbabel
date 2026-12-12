//! Creating and dropping an effect case's SQL functions, each a DuckDB macro: a scalar or aggregate function of an expression, a table function of a query.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::effects::catalog::Catalog;
use crate::bigquery::conversion::_helpers::effects::statements::{
    assigned, names_read, names_unqualified, storable,
};
use crate::bigquery::conversion::_helpers::expressions::casts::target_type;
use crate::bigquery::conversion::_helpers::expressions::dispatch::expression;
use crate::bigquery::conversion::_helpers::queries::query::query_over;
use crate::bigquery::conversion::_helpers::support::scope::{
    Scope, Site, UserFunction, macro_name,
};
use crate::bigquery::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::bigquery::conversion::constants::{DEFAULT_DATASET, DROP_OBJECT_KIND};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// A function's kind as `CREATE` names it.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Scalar,
    Aggregate,
    Table,
}

/// The parts of `CREATE ... FUNCTION`: parameters, the return type, and the body.
struct Parts<'a> {
    parameters: Vec<(String, BigqueryType)>,
    returns: Option<BigqueryType>,
    body: &'a Value,
}

/// `CREATE [OR REPLACE] [TEMP] [AGGREGATE | TABLE] FUNCTION [IF NOT EXISTS] [dataset.]name(parameters) [RETURNS type] AS body` as `CREATE [OR REPLACE] [TEMP] MACRO`; DuckDB reads a TEMP macro before one in `main`, even when the call names `main`.
pub(crate) fn create_function(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let create = understood(
        payload,
        "create_object",
        &[
            "kind",
            "modifier",
            "or_replace",
            "if_not_exists",
            "name",
            "operands",
        ],
    )?;
    let kind = match field(create, "kind").as_str() {
        Some("FUNCTION") => Kind::Scalar,
        Some("AGGREGATE FUNCTION") => Kind::Aggregate,
        Some("TABLE FUNCTION") => Kind::Table,
        _ => {
            return Err(refused(
                "create_object",
                "no rule converts this CREATE statement".to_owned(),
            ));
        }
    };
    let temporary = match field(create, "modifier").as_str() {
        None => false,
        Some("TEMP" | "TEMPORARY") if kind != Kind::Table => true,
        Some(_) => {
            return Err(refused(
                "create_function",
                "no rule converts this function modifier".to_owned(),
            ));
        }
    };
    let (or_replace, if_not_exists) = (flag(create, "or_replace"), flag(create, "if_not_exists"));
    if or_replace && if_not_exists {
        return Err(outside(
            "create_function",
            "BigQuery rejects OR REPLACE with IF NOT EXISTS".to_owned(),
        ));
    }
    let (dataset, name) = function_name(field(create, "name"), temporary, catalog)?;
    let parts = parts(list(create, "operands"))?;
    let reads = names_read(parts.body, catalog)?;
    let counterpart = match dataset.as_deref() {
        None => Some(Some(DEFAULT_DATASET)),
        Some(DEFAULT_DATASET) => Some(None),
        Some(_) => None,
    };
    if let Some(other) = counterpart
        && existing(catalog, other, &name)?.is_some()
    {
        return Err(refused(
            "create_function",
            format!(
                "a TEMP function and a function of the default dataset would both be called `{name}`, which DuckDB holds as one"
            ),
        ));
    }
    let existing = existing(catalog, dataset.as_deref(), &name)?;
    match (existing, or_replace, if_not_exists) {
        (Some(_), false, false) => {
            return Err(outside(
                "create_function",
                format!("`{name}` exists, which BigQuery rejects"),
            ));
        }
        (Some(_), false, true) => {
            return Err(refused(
                "create_function",
                format!(
                    "`{name}` exists, and DuckDB's IF NOT EXISTS would change the macro BigQuery keeps"
                ),
            ));
        }
        (Some(_), true, _) => replaceable(catalog, &name)?,
        (None, _, _) => {}
    }
    let visible: Vec<UserFunction> = catalog
        .functions
        .iter()
        .filter(|function| temporary || function.dataset.is_some())
        .cloned()
        .collect();
    let variables: Vec<(String, Emitted)> = parts
        .parameters
        .iter()
        .map(|(parameter, data_type)| {
            (
                parameter.clone(),
                Emitted {
                    sql: quoted(parameter),
                    data_type: *data_type,
                    constant: None,
                },
            )
        })
        .collect();
    shadowing(&parts.parameters, catalog, parts.body)?;
    let (sql, returns, columns) = match kind {
        Kind::Table => {
            if parts.returns.is_some() {
                return Err(refused(
                    "create_function",
                    "no rule converts RETURNS TABLE".to_owned(),
                ));
            }
            let (sql, columns) =
                query_over(parts.body, (&catalog.readable(), &visible, &variables), log)?;
            (format!("TABLE {sql}"), BigqueryType::Null, Some(columns))
        }
        Kind::Scalar | Kind::Aggregate => {
            let scope = Scope {
                variables,
                functions: visible,
                relations: catalog.readable(),
                ..Scope::default()
            };
            let value = expression(
                parts.body,
                Site {
                    log,
                    scope: &scope,
                    outputs: false,
                },
            )?;
            let value = match parts.returns {
                Some(returns) => assigned(&value, returns, "create_function")?,
                None if value.data_type == BigqueryType::Null => {
                    return Err(refused(
                        "create_function",
                        "no rule types a function returning NULL without RETURNS".to_owned(),
                    ));
                }
                None => value,
            };
            (format!("({})", value.sql), value.data_type, None)
        }
    };
    let function = UserFunction {
        dataset,
        name,
        parameters: parts.parameters,
        returns,
        columns,
        aggregate: kind == Kind::Aggregate,
        reads,
        unqualified: !temporary && names_unqualified(parts.body),
    };
    let head = format!(
        "CREATE {}{}MACRO {}{}",
        ["", "OR REPLACE "][usize::from(or_replace)],
        ["", "TEMP "][usize::from(temporary)],
        ["", "IF NOT EXISTS "][usize::from(if_not_exists)],
        function.sql()
    );
    let names: Vec<String> = function
        .parameters
        .iter()
        .map(|(parameter, _)| quoted(parameter))
        .collect();
    catalog.functions.retain(|other| {
        !(other.dataset == function.dataset && other.name.eq_ignore_ascii_case(&function.name))
    });
    catalog.functions.push(function);
    Ok(format!("{head}({}) AS {sql}", names.join(", ")))
}

/// `DROP FUNCTION [IF EXISTS] [dataset.]name` or `DROP TABLE FUNCTION [IF EXISTS] [dataset.]name` as `DROP MACRO [TABLE]`. A table function named without its dataset is the default dataset's, as BigQuery drops it; a scalar one so named is a TEMP function's.
pub(crate) fn drop_function(
    kind: &str,
    payload: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let table = kind == DROP_OBJECT_KIND;
    let drop = match table {
        true => understood(payload, kind, &["kind", "name", "if_exists"])?,
        false => understood(payload, kind, &["name", "if_exists"])?,
    };
    if table && field(drop, "kind").as_str() != Some("TABLE FUNCTION") {
        return Err(refused(
            kind,
            "no rule converts this DROP statement".to_owned(),
        ));
    }
    let if_exists = flag(drop, "if_exists");
    let name = understood(field(drop, "name"), kind, &["name", "schema"])?;
    let own = identifier(field(name, "name"))?;
    let dataset = match field(name, "schema") {
        Value::Null => None,
        dataset => Some(identifier(dataset)?),
    };
    let dataset = match (dataset, table) {
        (None, true) => Some(DEFAULT_DATASET.to_owned()),
        (dataset, _) => dataset,
    };
    let found = match &dataset {
        Some(dataset) => existing(catalog, Some(dataset), &own)?,
        None => match existing(catalog, None, &own)? {
            Some(found) => Some(found),
            None if existing(catalog, Some(DEFAULT_DATASET), &own)?.is_some() => {
                return Err(refused(
                    kind,
                    format!(
                        "no rule drops the persistent function `{own}` named without its dataset"
                    ),
                ));
            }
            None => None,
        },
    };
    let written = macro_name(dataset.as_deref(), &own);
    let sql = format!(
        "DROP MACRO {}{}{written}",
        ["", "TABLE "][usize::from(table)],
        ["", "IF EXISTS "][usize::from(if_exists)],
    );
    match found {
        Some(function) if function.columns.is_some() == table => {
            replaceable(catalog, &own)?;
            let dropped = (function.dataset.clone(), function.name.clone());
            catalog
                .functions
                .retain(|other| (other.dataset.clone(), other.name.clone()) != dropped);
            Ok(sql)
        }
        None if if_exists => Ok(sql),
        _ => Err(outside(
            kind,
            format!("`{own}` is no function of that kind the case made, which BigQuery rejects"),
        )),
    }
}

/// The function's dataset, `None` for a TEMP function, and its name: a TEMP function's has no dataset, a persistent one's is in the default dataset unless named in one the case made.
fn function_name(
    node: &Value,
    temporary: bool,
    catalog: &Catalog,
) -> Result<(Option<String>, String), Refusal> {
    let node = understood(node, "create_function", &["name", "schema"])?;
    let name = identifier(field(node, "name"))?;
    let dataset = match (field(node, "schema"), temporary) {
        (Value::Null, true) => return Ok((None, name)),
        (_, true) => {
            return Err(outside(
                "create_function",
                "BigQuery rejects a TEMP function named with a dataset".to_owned(),
            ));
        }
        (Value::Null, false) => DEFAULT_DATASET.to_owned(),
        (dataset, false) => identifier(dataset)?,
    };
    match catalog.has_dataset(&dataset) {
        true => Ok((Some(dataset), name)),
        false => Err(outside(
            "create_function",
            format!("`{dataset}` is no dataset the case made"),
        )),
    }
}

/// The function of `name` in `dataset`, or the TEMP one for `None`; a persistent one matching another only without case is refused.
fn existing<'a>(
    catalog: &'a Catalog,
    dataset: Option<&str>,
    name: &str,
) -> Result<Option<&'a UserFunction>, Refusal> {
    let mut found = None;
    for function in catalog
        .functions
        .iter()
        .filter(|other| other.name.eq_ignore_ascii_case(name))
    {
        if function.dataset.as_deref() == dataset {
            if dataset.is_some() && function.name != name {
                return Err(outside(
                    "function",
                    format!(
                        "`{}` and `{name}` are two functions in BigQuery and one in DuckDB",
                        function.name
                    ),
                ));
            }
            found = Some(function);
        }
    }
    Ok(found)
}

/// Refuses replacing or dropping a function while a view or another function exists, whose converted SQL may call it as it was.
fn replaceable(catalog: &Catalog, name: &str) -> Result<(), Refusal> {
    let others = catalog.relations.iter().any(|relation| relation.view)
        || catalog
            .functions
            .iter()
            .any(|function| !function.name.eq_ignore_ascii_case(name));
    match others {
        true => Err(refused(
            "function",
            format!(
                "no rule replaces or drops `{name}` while views or other functions may call it"
            ),
        )),
        false => Ok(()),
    }
}

/// Columns a query reads under names it need not write: an UNNEST's `WITH OFFSET` and RANGE_SESSIONIZE's session.
const IMPLICIT_COLUMNS: [&str; 2] = ["offset", "session_range"];

/// Refuses a parameter named as a column of a table or of a table function's result, as a column a query reads without naming it, or as any name the body gives a column, an alias or a field: BigQuery reads such a name in the body as the column, and the DuckDB macro would read it as the parameter.
fn shadowing(
    parameters: &[(String, BigqueryType)],
    catalog: &Catalog,
    body: &Value,
) -> Result<(), Refusal> {
    for (parameter, _) in parameters {
        if let Some(relation) = catalog
            .relations
            .iter()
            .find(|relation| relation.column(parameter).is_some())
        {
            return Err(refused(
                "create_function",
                format!(
                    "the parameter `{parameter}` is also a column of `{}`",
                    relation.name
                ),
            ));
        }
        let implicit = IMPLICIT_COLUMNS
            .iter()
            .any(|column| column.eq_ignore_ascii_case(parameter));
        let returned = catalog.functions.iter().any(|function| {
            function.columns.as_ref().is_some_and(|columns| {
                columns
                    .iter()
                    .any(|(column, _)| column.eq_ignore_ascii_case(parameter))
            })
        });
        if implicit || returned {
            return Err(refused(
                "create_function",
                format!(
                    "the parameter `{parameter}` is also the name of a column a table function or the body may return without naming it"
                ),
            ));
        }
        if names_besides_columns(body, parameter) {
            return Err(refused(
                "create_function",
                format!(
                    "the body names something `{parameter}` other than by reading it, which may be a column BigQuery reads before the parameter"
                ),
            ));
        }
    }
    Ok(())
}

/// Whether a node of the tree other than a column reference has the name `name`.
fn names_besides_columns(tree: &Value, name: &str) -> bool {
    match tree {
        Value::Object(object) => object
            .iter()
            .any(|(key, child)| match (key.as_str(), child) {
                ("column", _) => false,
                ("name", Value::String(text)) => text.eq_ignore_ascii_case(name),
                _ => names_besides_columns(child, name),
            }),
        Value::Array(items) => items.iter().any(|child| names_besides_columns(child, name)),
        _ => false,
    }
}

/// The parameters, the return type and the body; any other part, such as LANGUAGE or OPTIONS, is refused.
fn parts(operands: &[Value]) -> Result<Parts<'_>, Refusal> {
    let mut parameters = None;
    let mut returns = None;
    let mut body = None;
    for operand in operands {
        let Some(("tuple", tuple)) = node_kind(operand) else {
            return Err(refused(
                "create_function",
                "a part of the function is no list".to_owned(),
            ));
        };
        let [head, rest @ ..] = list(understood(tuple, "tuple", &["expressions"])?, "expressions")
        else {
            return Err(refused(
                "create_function",
                "a part of the function is empty".to_owned(),
            ));
        };
        match (head.pointer("/var/this").and_then(Value::as_str), rest) {
            (Some("PARAMETERS"), _) if parameters.is_none() => {
                parameters = Some(rest.iter().map(parameter).collect::<Result<Vec<_>, _>>()?);
            }
            (Some("RETURNS"), [data_type]) if returns.is_none() => {
                returns = Some(stored_type(data_type)?);
            }
            (Some("AS"), [node]) if body.is_none() => body = Some(node),
            _ => {
                return Err(refused(
                    "create_function",
                    "no rule converts this part of a function, such as LANGUAGE or OPTIONS"
                        .to_owned(),
                ));
            }
        }
    }
    let Some(body) = body else {
        return Err(refused(
            "create_function",
            "no rule converts a function without AS".to_owned(),
        ));
    };
    let parameters = parameters.unwrap_or_default();
    for (index, (name, _)) in parameters.iter().enumerate() {
        if parameters[..index]
            .iter()
            .any(|(other, _)| other.eq_ignore_ascii_case(name))
        {
            return Err(outside(
                "create_function",
                format!("two parameters are called `{name}`, which BigQuery rejects"),
            ));
        }
    }
    Ok(Parts {
        parameters,
        returns,
        body,
    })
}

/// One parameter: its name and a type a column stores.
fn parameter(node: &Value) -> Result<(String, BigqueryType), Refusal> {
    let Some(("tuple", tuple)) = node_kind(node) else {
        return Err(refused(
            "create_function",
            "a parameter is no name and type".to_owned(),
        ));
    };
    let [name, data_type] = list(understood(tuple, "tuple", &["expressions"])?, "expressions")
    else {
        return Err(refused(
            "create_function",
            "no rule converts a parameter other than a name and a type".to_owned(),
        ));
    };
    let name = match node_kind(name) {
        Some(("identifier", name)) => identifier(name)?,
        _ => {
            return Err(refused(
                "create_function",
                "a parameter is named by no identifier".to_owned(),
            ));
        }
    };
    Ok((name, stored_type(data_type)?))
}

/// A parameter's or result's type, one a column stores.
fn stored_type(node: &Value) -> Result<BigqueryType, Refusal> {
    let Some(("data_type", node)) = node_kind(node) else {
        return Err(refused(
            "create_function",
            "a parameter or result has no type".to_owned(),
        ));
    };
    let data_type = target_type(node)?;
    match storable(data_type) {
        true => Ok(data_type),
        false => Err(refused(
            "create_function",
            format!(
                "no rule passes a {} to or from a function",
                data_type.name()
            ),
        )),
    }
}
