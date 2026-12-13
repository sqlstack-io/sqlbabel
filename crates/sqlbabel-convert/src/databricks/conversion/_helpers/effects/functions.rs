//! The SQL functions an effect case creates, drops and refreshes, and their calls in later statements: each call becomes the function's body with every parameter replaced by its argument cast to the parameter's type, and the body cast to what the function returns.

use serde_json::{Map, Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Function, Parameter, Returns, object_name, plain_name, row_site, storable,
    unqualified, value,
};
use crate::databricks::conversion::_helpers::effects::rejected::{
    class_function, exists_raise, missing_raise,
};
use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::support::scope::Scope;
use crate::databricks::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, refused, string_literal, understood,
};
use crate::databricks::conversion::_helpers::support::typing::databricks_type;
use crate::databricks::conversion::constants::{
    BOUND_COLUMN, BUILTIN_FUNCTIONS, CALL_KINDS, COLUMN_KIND, DDL_RULE, FROM_CLAUSE,
    FROM_RELATIONS, INERT_STATEMENT, LAMBDA_KIND, LITERAL_KIND, MAX_TREE_DEPTH,
    SET_OPERATION_KINDS,
};
use crate::databricks::conversion::models::DatabricksType;

/// `CREATE [OR REPLACE] [TEMPORARY] FUNCTION [IF NOT EXISTS] name (parameters) RETURNS type | TABLE (columns) [LANGUAGE SQL] [characteristics] [COMMENT text] RETURN body`, its body checked against what it returns with each parameter of its type; DuckDB is not told, as each call converts to the body.
pub(crate) fn create_function(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if payload.get("has_parens") == Some(&Value::Bool(false)) {
        return class_function(payload, (catalog, log));
    }
    let create = understood(
        payload,
        "create_function",
        &[
            "name",
            "parameters",
            "return_type",
            "returns_table_parameters",
            "is_table_function",
            "body",
            "or_replace",
            "if_not_exists",
            "temporary",
            "language",
            "deterministic",
            "sql_data_access",
            "options",
            "has_parens",
        ],
    )?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("create_function")?;
    let name = object_name(field(create, "name"))?;
    unqualified(&name, "create_function")?;
    if builtin(&name) {
        return Err(refused(
            "create_function",
            format!(
                "`{name}` is a built-in function's name, which Databricks calls before a function of the schema"
            ),
        ));
    }
    if field(create, "language")
        .as_str()
        .is_some_and(|language| !language.eq_ignore_ascii_case("SQL"))
    {
        return Err(refused(
            "create_function",
            "no rule converts a function in a language other than SQL".to_owned(),
        ));
    }
    comment_only(list(create, "options"))?;
    let temporary = flag(create, "temporary");
    let (replace, if_not_exists) = (flag(create, "or_replace"), flag(create, "if_not_exists"));
    if replace && catalog.masking(&name) {
        return Err(masking_refusal("create_function", &name));
    }
    if let Some(existing) = catalog.function(&name) {
        match (existing.temporary == temporary, replace, if_not_exists) {
            (true, false, true) => return Ok(INERT_STATEMENT.to_owned()),
            (true, true, false) => {}
            (true, false, false) if !temporary => {
                return Ok(exists_raise(&format!("the function `{name}`"), log));
            }
            _ => {
                return Err(refused(
                    "create_function",
                    format!(
                        "`{name}` exists, and Databricks raises an error DuckDB lacks or calls one of the two"
                    ),
                ));
            }
        }
    } else if replace && if_not_exists {
        return Err(refused(
            "create_function",
            "Databricks rejects OR REPLACE with IF NOT EXISTS".to_owned(),
        ));
    }
    let parameters = parameters(list(create, "parameters"), (catalog, log))?;
    let body = match node_kind(field(create, "body")) {
        Some(("Return", body)) => body.clone(),
        _ => {
            return Err(refused(
                "create_function",
                "no rule converts a function body other than RETURN".to_owned(),
            ));
        }
    };
    if !self_contained(&body) {
        return Err(refused(
            "create_function",
            "no rule converts a function body that reads a table, a subquery or a lambda, where a parameter's name may mean another thing"
                .to_owned(),
        ));
    }
    let returns = match (
        flag(create, "is_table_function"),
        field(create, "return_type"),
    ) {
        (false, Value::Null) => {
            return Err(refused(
                "create_function",
                "no rule types a function that declares no return type".to_owned(),
            ));
        }
        (false, node) => Returns::Value(value_type(node)?, node.clone()),
        (true, _) => {
            let mut columns: Vec<(String, DatabricksType, Value)> = Vec::new();
            for column in list(create, "returns_table_parameters") {
                let column = understood(column, "parameter", &["name", "data_type"])?;
                let named = plain_name(&identifier(field(column, "name"))?, "create_function")?;
                columns.push((
                    named,
                    value_type(field(column, "data_type"))?,
                    field(column, "data_type").clone(),
                ));
            }
            Returns::Table(columns)
        }
    };
    checked_body(&body, &parameters, &returns, log)?;
    catalog.functions.retain(|function| function.name != name);
    catalog.functions.push(Function {
        name,
        parameters,
        returns,
        body,
        temporary,
    });
    Ok(INERT_STATEMENT.to_owned())
}

/// `DROP FUNCTION [IF EXISTS] name` of a function the case created, not a temporary one.
pub(crate) fn drop_function(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let drop = understood(payload, "drop_function", &["name", "if_exists"])?;
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("drop_function")?;
    let name = object_name(field(drop, "name"))?;
    unqualified(&name, "drop_function")?;
    if catalog.masking(&name) {
        return Err(masking_refusal("drop_function", &name));
    }
    let if_exists = flag(drop, "if_exists");
    if !if_exists && catalog.function(&name).is_none() && !builtin(&name) {
        return Ok(missing_raise(&format!("the function `{name}`"), log));
    }
    catalog.functions = dropped(&name, (if_exists, false), catalog)?;
    Ok(INERT_STATEMENT.to_owned())
}

/// `DROP TEMPORARY FUNCTION [IF EXISTS] name`, read from a utility statement's operands.
pub(crate) fn drop_temporary_function(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction("utility_statement")?;
    let (if_exists, name) = guarded_name(operands)?;
    catalog.functions = dropped(&name, (if_exists, true), catalog)?;
    Ok(INERT_STATEMENT.to_owned())
}

/// `[IF EXISTS] name` of a utility statement's operands: whether IF EXISTS is written, and the plain name.
fn guarded_name(operands: &[Value]) -> Result<(bool, String), Refusal> {
    let (if_exists, name) = match operands {
        [name] => (false, name),
        [guard, name]
            if guard
                .pointer("/property/this/var/this")
                .and_then(Value::as_str)
                == Some("IF EXISTS") =>
        {
            (true, name)
        }
        _ => {
            return Err(refused(
                "utility_statement",
                "no rule reads the function this statement names".to_owned(),
            ));
        }
    };
    let name = object_name(name)?;
    unqualified(&name, "utility_statement")?;
    Ok((if_exists, name))
}

/// The functions left once the function `name`, temporary or not as `temporary` says, is dropped, or all of them where IF EXISTS allows it to be missing; one of the other kind is refused.
fn dropped(
    name: &str,
    (if_exists, temporary): (bool, bool),
    catalog: &Catalog,
) -> Result<Vec<Function>, Refusal> {
    match catalog.function(name) {
        None if if_exists => Ok(catalog.functions.clone()),
        Some(function) if function.temporary == temporary => Ok(catalog
            .functions
            .iter()
            .filter(|function| !function.name.eq_ignore_ascii_case(name))
            .cloned()
            .collect()),
        _ => Err(refused(
            "drop_function",
            format!(
                "`{name}` is no function of that kind the script created, and Databricks raises an error DuckDB lacks"
            ),
        )),
    }
}

/// Whether `name` is a built-in function's, compared without case.
fn builtin(name: &str) -> bool {
    BUILTIN_FUNCTIONS
        .lines()
        .any(|builtin| builtin.eq_ignore_ascii_case(name))
}

/// Refuses a function option other than `COMMENT 'text'`, which nothing reads.
fn comment_only(options: &[Value]) -> Result<(), Refusal> {
    for option in options {
        let comment = option
            .pointer("/property/this/var/this")
            .and_then(Value::as_str)
            == Some("COMMENT")
            && option
                .pointer("/property/value")
                .and_then(string_literal)
                .is_some();
        if !comment {
            return Err(refused(
                "create_function",
                "no rule converts this function option".to_owned(),
            ));
        }
    }
    Ok(())
}

/// The parameters, each a plain name of a type a column stores, with a default only of a literal it stores and only after those without one, as Databricks requires.
fn parameters(
    nodes: &[Value],
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<Vec<Parameter>, Refusal> {
    let mut parameters: Vec<Parameter> = Vec::new();
    for node in nodes {
        let parameter = understood(node, "parameter", &["name", "data_type", "default"])?;
        let name = plain_name(&identifier(field(parameter, "name"))?, "create_function")?;
        if parameters
            .iter()
            .any(|known| known.name.eq_ignore_ascii_case(&name))
        {
            return Err(refused(
                "create_function",
                format!("`{name}` names two parameters, which Databricks rejects"),
            ));
        }
        let type_node = field(parameter, "data_type").clone();
        let data_type = value_type(&type_node)?;
        let default = match field(parameter, "default") {
            Value::Null if parameters.iter().any(|known| known.default.is_some()) => {
                return Err(refused(
                    "create_function",
                    "a parameter without a default after one with a default, which Databricks rejects"
                        .to_owned(),
                ));
            }
            Value::Null => None,
            node => Some(argument(node, data_type, (catalog, log))?.clone()),
        };
        parameters.push(Parameter {
            name,
            data_type,
            type_node,
            default,
        });
    }
    Ok(parameters)
}

/// A parameter's or result's type: one whose values both engines store alike.
fn value_type(node: &Value) -> Result<DatabricksType, Refusal> {
    use DatabricksType as T;
    match databricks_type(node)? {
        data_type @ (T::Boolean
        | T::TinyInt
        | T::SmallInt
        | T::Int
        | T::BigInt
        | T::Double
        | T::Decimal { .. }
        | T::String
        | T::Date) => Ok(data_type),
        other => Err(refused(
            "create_function",
            format!(
                "no rule passes a {} to or from a SQL function",
                other.name()
            ),
        )),
    }
}

/// `node`, checked to be a literal a parameter of `data_type` stores as Databricks passes it: an argument of any other kind could read a name the body shadows, or be evaluated more than once.
fn argument<'a>(
    node: &'a Value,
    data_type: DatabricksType,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<&'a Value, Refusal> {
    let literal = match node_kind(node) {
        Some(("literal" | "null", _)) => true,
        Some(("neg", negated)) => {
            matches!(
                node_kind(field_of(negated, "this")),
                Some((LITERAL_KIND, _))
            )
        }
        _ => false,
    };
    let muted = log.muted();
    let stored = literal && storable(&value(node, (catalog, log))?, data_type);
    drop(muted);
    match stored {
        true => Ok(node),
        false => Err(refused(
            "create_function",
            format!(
                "no rule passes a SQL function's {} parameter an argument other than a literal it stores",
                data_type.name()
            ),
        )),
    }
}

/// Whether a body reads nothing but its parameters and literals: no table, FROM, subquery or lambda, where a parameter's name could mean another thing.
fn self_contained(node: &Value) -> bool {
    match node {
        Value::Object(fields) => fields.iter().all(|(key, value)| {
            let read = match key.as_str() {
                "table" | "subquery" | "exists" | "in_subquery" | "from" | "joins" | "with" => {
                    !value.is_null() && value != &json!([])
                }
                kind => kind == LAMBDA_KIND,
            };
            !read && self_contained(value)
        }),
        Value::Array(items) => items.iter().all(self_contained),
        _ => true,
    }
}

/// Refuses a body whose values Databricks would not store as the function returns them: a value body is typed with each parameter as a column of its type, and each SELECT of a table body without FROM likewise, column by column.
fn checked_body(
    body: &Value,
    parameters: &[Parameter],
    returns: &Returns,
    log: &ProvenanceLog,
) -> Result<(), Refusal> {
    let scope = Scope::reading(
        None,
        parameters
            .iter()
            .map(|parameter| (parameter.name.clone(), parameter.data_type))
            .collect(),
    );
    let muted = log.muted();
    let checked = |node: &Value, data_type: DatabricksType| -> Result<(), Refusal> {
        let item = match node_kind(node) {
            Some(("alias", alias)) => field_of(alias, "this"),
            _ => node,
        };
        let emitted = expression(item, row_site(&scope, log))?;
        match storable(&emitted, data_type) {
            true => Ok(()),
            false => Err(refused(
                "create_function",
                format!(
                    "no rule returns a {} from a SQL function declared to return {}",
                    emitted.data_type.name(),
                    data_type.name()
                ),
            )),
        }
    };
    let result = match returns {
        Returns::Value(data_type, _) => checked(body, *data_type),
        Returns::Table(columns) => {
            for select in selects(body)? {
                let items = list(select, "expressions");
                if items.len() != columns.len() {
                    return Err(refused(
                        "create_function",
                        "the body selects another number of columns than the function returns, which Databricks rejects"
                            .to_owned(),
                    ));
                }
                for (item, (_, data_type, _)) in items.iter().zip(columns) {
                    checked(item, *data_type)?;
                }
            }
            Ok(())
        }
    };
    drop(muted);
    result
}

/// The SELECT blocks of a table function's body, through UNION, INTERSECT and EXCEPT; any other query is refused.
fn selects(node: &Value) -> Result<Vec<&Map<String, Value>>, Refusal> {
    match node_kind(node) {
        Some(("select", select)) => Ok(vec![understood(select, "select", &["expressions"])?]),
        Some((kind, operation)) if SET_OPERATION_KINDS.contains(&kind) => {
            let mut leaves = selects(field_of(operation, "left"))?;
            leaves.extend(selects(field_of(operation, "right"))?);
            Ok(leaves)
        }
        _ => Err(refused(
            "create_function",
            "no rule converts a table function's body other than SELECT blocks without FROM, joined by set operations"
                .to_owned(),
        )),
    }
}

/// The SQL functions the case created that `node` calls by name, in the order called.
pub(crate) fn case_calls<'a>(node: &Value, catalog: &'a Catalog) -> Vec<&'a Function> {
    let mut called: Vec<&'a Function> = Vec::new();
    let mut pending: Vec<&Value> = vec![node];
    while let Some(node) = pending.pop() {
        match node {
            Value::Object(fields) => {
                if let Some((kind, call)) = node_kind(node)
                    && CALL_KINDS.contains(&kind)
                    && let Some(function) = field_of(call, "name")
                        .as_str()
                        .and_then(|name| catalog.function(name))
                {
                    called.push(function);
                }
                pending.extend(fields.values().rev());
            }
            Value::Array(items) => pending.extend(items.iter().rev()),
            _ => {}
        }
    }
    called
}

/// `node` with every call of a SQL function the case created replaced by its body, the arguments in place: a value function anywhere a value goes, a table function only as a relation of FROM.
pub(crate) fn inlined(
    node: &Value,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<Value, Refusal> {
    if catalog.functions.is_empty() {
        return Ok(node.clone());
    }
    inline_node(node, false, 0, (catalog, log))
}

fn inline_node(
    node: &Value,
    relation: bool,
    depth: usize,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<Value, Refusal> {
    if depth > MAX_TREE_DEPTH {
        return Err(refused(
            "statement",
            format!("the statement nests beyond the {MAX_TREE_DEPTH} levels conversion accepts"),
        ));
    }
    match node {
        Value::Object(fields) => {
            if let Some((kind, call)) = node_kind(node)
                && CALL_KINDS.contains(&kind)
                && let Some(function) = field_of(call, "name")
                    .as_str()
                    .and_then(|name| catalog.function(name))
            {
                return call_body(function, call, relation, (catalog, log));
            }
            let mut inlined = Map::new();
            for (key, value) in fields {
                let value = match (key.as_str(), value) {
                    (FROM_CLAUSE, Value::Object(from)) => {
                        let mut relations = Map::new();
                        for (inner, items) in from {
                            let listed = inner.as_str() == FROM_RELATIONS;
                            let items = inline_node(items, listed, depth + 1, (catalog, log))?;
                            relations.insert(inner.clone(), items);
                        }
                        Value::Object(relations)
                    }
                    _ => inline_node(value, false, depth + 1, (catalog, log))?,
                };
                inlined.insert(key.clone(), value);
            }
            Ok(Value::Object(inlined))
        }
        Value::Array(items) => Ok(Value::Array(
            items
                .iter()
                .map(|item| inline_node(item, relation, depth + 1, (catalog, log)))
                .collect::<Result<_, _>>()?,
        )),
        other => Ok(other.clone()),
    }
}

/// The body of `function` for one call: each parameter replaced by its argument, or its default, cast to its type; a value body cast to the return type, a table body as an aliased subquery whose SELECT blocks cast each column to its declared type and name.
fn call_body(
    function: &Function,
    call: &Value,
    relation: bool,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<Value, Refusal> {
    let name = &function.name;
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Err(refused_call(
            name,
            "DISTINCT or ALL in a call of a SQL function",
        ));
    }
    let mut bound: Vec<Option<&Value>> = vec![None; function.parameters.len()];
    let mut named = false;
    for (position, arg) in list(call, "args").iter().enumerate() {
        let (at, node) = match node_kind(arg) {
            Some(("named_argument", argument)) => {
                named = true;
                let argument =
                    understood(argument, "named_argument", &["name", "value", "separator"])?;
                let written = identifier(field(argument, "name"))?;
                let at = function
                    .parameters
                    .iter()
                    .position(|parameter| parameter.name.eq_ignore_ascii_case(&written));
                (at, field(argument, "value"))
            }
            _ if named => {
                return Err(refused_call(
                    name,
                    "a positional argument after a named one, which Databricks rejects",
                ));
            }
            _ => (Some(position).filter(|at| *at < bound.len()), arg),
        };
        match at {
            Some(at) if bound[at].is_none() => bound[at] = Some(node),
            _ => {
                return Err(refused_call(
                    name,
                    "an argument no parameter takes, or one given twice, which Databricks rejects",
                ));
            }
        }
    }
    let mut replacements: Vec<(String, Value)> = Vec::new();
    for (parameter, given) in function.parameters.iter().zip(bound) {
        let replacement = match (given, &parameter.default) {
            (Some(node), _)
                if !relation && node_kind(node).is_some_and(|(kind, _)| kind == COLUMN_KIND) =>
            {
                bound_column(node, &parameter.type_node)
            }
            (Some(node), _) => cast(
                argument(node, parameter.data_type, (catalog, log))?,
                &parameter.type_node,
            ),
            (None, Some(default)) => cast(default, &parameter.type_node),
            (None, None) => {
                return Err(refused_call(
                    name,
                    "a call without a parameter that has no default, which Databricks rejects",
                ));
            }
        };
        replacements.push((parameter.name.clone(), replacement));
    }
    let body = replaced(&function.body, &replacements);
    match (&function.returns, relation) {
        (Returns::Value(_, type_node), false) => Ok(cast(&body, type_node)),
        (Returns::Table(columns), true) => Ok(json!({
            "subquery": {
                "this": named_columns(&body, columns),
                "alias": { "name": name, "quoted": false },
            }
        })),
        (Returns::Value(..), true) => Err(refused_call(
            name,
            "a value function read as a relation, which Databricks rejects",
        )),
        (Returns::Table(_), false) => Err(refused_call(
            name,
            "a table function called where a value goes, which Databricks rejects",
        )),
    }
}

/// The value of `function`, a one-parameter value function, for `argument`, an expression every read evaluates alike, such as a column: the body with the parameter replaced by the argument cast to its type, cast to the return type. A body reads nothing but its parameters, so the argument cannot name another thing in it.
pub(crate) fn applied(function: &Function, argument: &Value) -> Option<Value> {
    match (function.parameters.as_slice(), &function.returns) {
        ([parameter], Returns::Value(_, type_node)) => {
            let replacements = [(parameter.name.clone(), cast(argument, &parameter.type_node))];
            Some(cast(&replaced(&function.body, &replacements), type_node))
        }
        _ => None,
    }
}

/// `{"paren": CAST(node AS type)}`, which the converter reads as Databricks reads the cast.
fn cast(node: &Value, type_node: &Value) -> Value {
    json!({ "paren": { "this": { "cast": { "this": node, "to": type_node } } } })
}

/// The column `node` a value function's call passes, cast to the parameter's type and marked so the cast converts only when the column already has that type: Databricks coerces any other type by its own rules. A body reads nothing but its parameters, so the column cannot mean another thing inside it, and reading a column twice reads one value.
fn bound_column(node: &Value, type_node: &Value) -> Value {
    json!({ "paren": { "this": { "cast": { "this": node, "to": type_node, BOUND_COLUMN: true } } } })
}

/// `node` with each unqualified column naming a parameter replaced, compared without case.
fn replaced(node: &Value, replacements: &[(String, Value)]) -> Value {
    if let Some(("column", column)) = node_kind(node)
        && field_of(column, "table").is_null()
        && let Some(name) = field_of(column, "name").get("name").and_then(Value::as_str)
        && let Some((_, value)) = replacements
            .iter()
            .find(|(parameter, _)| parameter.eq_ignore_ascii_case(name))
    {
        return value.clone();
    }
    match node {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| (key.clone(), replaced(value, replacements)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| replaced(item, replacements))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// A table body with each SELECT block's columns cast to the declared types and named as declared.
fn named_columns(node: &Value, columns: &[(String, DatabricksType, Value)]) -> Value {
    match node_kind(node) {
        Some(("select", select)) => {
            let mut select = select.as_object().cloned().unwrap_or_default();
            let items: Vec<Value> = list(&select, "expressions")
                .iter()
                .zip(columns)
                .map(|(item, (name, _, type_node))| {
                    let item = match node_kind(item) {
                        Some(("alias", alias)) => field_of(alias, "this"),
                        _ => item,
                    };
                    json!({ "alias": { "this": cast(item, type_node), "alias": { "name": name, "quoted": false } } })
                })
                .collect();
            select.insert("expressions".to_owned(), Value::Array(items));
            node_of("select", Value::Object(select))
        }
        Some((kind, operation)) if SET_OPERATION_KINDS.contains(&kind) => {
            let mut operation = operation.as_object().cloned().unwrap_or_default();
            for side in ["left", "right"] {
                let named = named_columns(operation.get(side).unwrap_or(&Value::Null), columns);
                operation.insert(side.to_owned(), named);
            }
            node_of(kind, Value::Object(operation))
        }
        _ => node.clone(),
    }
}

/// The one-key node `{kind: payload}`.
fn node_of(kind: &str, payload: Value) -> Value {
    let mut node = Map::new();
    node.insert(kind.to_owned(), payload);
    Value::Object(node)
}

/// The refusal of replacing or dropping `name` while a column mask names it, which no recording shows.
fn masking_refusal(kind: &str, name: &str) -> Refusal {
    refused(
        kind,
        format!("`{name}` masks a column, and no recording shows what Databricks does to the mask"),
    )
}

/// A missing-rule refusal of a call of the SQL function `name`.
fn refused_call(name: &str, reason: &str) -> Refusal {
    refused(
        "function",
        format!("no rule converts this call of `{name}`: {reason}"),
    )
}

/// The field `name` of a node's payload, or null.
fn field_of<'a>(payload: &'a Value, name: &str) -> &'a Value {
    payload.get(name).unwrap_or(&Value::Null)
}
