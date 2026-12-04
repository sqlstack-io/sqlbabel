//! The record functions in `FROM`: `json(b)_to_record(set)` under a column definition list, `json(b)_populate_record(set)` into the row type of a relation the statement defines, and `pg_options_to_table`.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::json::{fold_json, json_operator};
use crate::postgres::conversion::_helpers::expressions::literals::{
    cast_value, quoted_text, typed,
};
use crate::postgres::conversion::_helpers::expressions::texts::text_is_valid;
use crate::postgres::conversion::_helpers::support::scope::{Columns, Site};
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside_function, quoted, refused_function, understood,
};
use crate::postgres::conversion::_helpers::support::typing::{CastTarget, cast_target};
use crate::postgres::conversion::constants::{
    ARRAY_RULE, COLUMN_DEFINITIONS, CUSTOM_TYPE, FROM_RECORD_FUNCTIONS, JSON_RULE,
    NULL_ELEMENT_ERROR, OPTION_COLUMNS, OPTIONS_FUNCTION, RECORD_ELEMENT,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// A record function's rows as a DuckDB subquery, the name that qualifies its columns, and its columns.
pub(crate) type RecordSource = (String, String, Columns);

/// A `FROM` source that holds a function call: the call, its alias, its column aliases and its column definitions.
struct FromCall<'a> {
    call: &'a Value,
    alias: Option<&'a Value>,
    renamed: Vec<&'a Value>,
    definitions: Vec<&'a Value>,
}

/// The rows of a JSON record function in `FROM`, its arguments read in `site`, which holds the `FROM` items before it; `None` for any other source.
pub(crate) fn record_source(
    source: &Value,
    site: Site<'_>,
    tables: &[(String, Columns)],
) -> Option<Result<RecordSource, Refusal>> {
    let from_call = parts(source)?;
    let name = from_call
        .call
        .get("name")
        .and_then(Value::as_str)?
        .to_owned();
    if name == OPTIONS_FUNCTION {
        let _rule = site.log.rule(ARRAY_RULE);
        return Some(options(from_call, site));
    }
    if !FROM_RECORD_FUNCTIONS.contains(&name.as_str()) {
        return None;
    }
    let _rule = site.log.rule(JSON_RULE);
    Some(rows(&name, from_call, site, tables))
}

/// `pg_options_to_table(options)` in `FROM`: a row of `option_name` and `option_value` for each `name=value` element of a `text[]`, split at its first `=`, the value NULL where it has none, no rows for a NULL array, and PostgreSQL's error for a NULL element. An array of constants folds to its rows.
fn options(
    FromCall {
        call,
        alias,
        renamed,
        definitions,
    }: FromCall<'_>,
    site: Site<'_>,
) -> Result<RecordSource, Refusal> {
    use PostgresType as T;
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    let [argument] = list(call, "args") else {
        return Err(outside_function(
            OPTIONS_FUNCTION,
            format!(
                "PostgreSQL has no {OPTIONS_FUNCTION} of {} arguments",
                list(call, "args").len()
            ),
        ));
    };
    if !definitions.is_empty() {
        return Err(outside_function(
            OPTIONS_FUNCTION,
            format!(
                "PostgreSQL rejects a column definition list for {OPTIONS_FUNCTION}, whose columns are its OUT parameters"
            ),
        ));
    }
    let columns: Columns = OPTION_COLUMNS
        .iter()
        .map(|column| ((*column).to_owned(), T::Text))
        .collect();
    let output = renamed_columns(OPTIONS_FUNCTION, &columns, &renamed)?;
    let relation = match alias {
        Some(alias) => identifier(alias)?,
        None => OPTIONS_FUNCTION.to_owned(),
    };
    let names: Vec<String> = output.iter().map(|(column, _)| quoted(column)).collect();
    let target = format!("{}({})", quoted(&relation), names.join(", "));
    if let Some(rows) = folded_options(argument) {
        return Ok((format!("(VALUES {rows}) AS {target}"), relation, output));
    }
    let array = expression(argument, site)?;
    let array = match array.data_type {
        T::TextArray => array.sql,
        T::Null => "CAST(NULL AS VARCHAR[])".to_owned(),
        other => {
            return Err(outside_function(
                OPTIONS_FUNCTION,
                format!("PostgreSQL has no {OPTIONS_FUNCTION} of {}", other.name()),
            ));
        }
    };
    let o = quoted(RECORD_ELEMENT);
    let null = rejected(NULL_ELEMENT_ERROR);
    Ok((
        format!(
            "(SELECT CASE WHEN {o} IS NULL THEN error({null}) WHEN strpos({o}, '=') > 0 THEN left({o}, strpos({o}, '=') - 1) ELSE {o} END, \
             CASE WHEN strpos({o}, '=') > 0 THEN substr({o}, strpos({o}, '=') + 1) END FROM unnest({array}) AS r({o})) AS {target}"
        ),
        relation,
        output,
    ))
}

/// The rows of `ARRAY[...]` of string constants as a `VALUES` list, each split at its first `=`; `None` for any other argument.
fn folded_options(argument: &Value) -> Option<String> {
    let Some(("array_func", array)) = node_kind(argument) else {
        return None;
    };
    let mut rows: Vec<String> = Vec::new();
    for item in array.get("expressions").and_then(Value::as_array)? {
        let Some(("literal", literal)) = node_kind(item) else {
            return None;
        };
        if literal.get("literal_type").and_then(Value::as_str) != Some("string") {
            return None;
        }
        let text = literal.get("value").and_then(Value::as_str)?;
        rows.push(match text.split_once('=') {
            Some((name, value)) => format!("({}, {})", quoted_text(name), quoted_text(value)),
            None => format!("({}, CAST(NULL AS VARCHAR))", quoted_text(text)),
        });
    }
    match rows.is_empty() {
        true => None,
        false => Some(rows.join(", ")),
    }
}

/// A `FROM` source's function call and the names around it; `None` when it holds no function call.
fn parts(source: &Value) -> Option<FromCall<'_>> {
    fn call(node: &Value) -> Option<&Value> {
        match node_kind(node) {
            Some(("function", call)) => Some(call),
            _ => None,
        }
    }
    match node_kind(source)? {
        ("function", payload) => Some(FromCall {
            call: payload,
            alias: None,
            renamed: Vec::new(),
            definitions: Vec::new(),
        }),
        ("alias", payload) => Some(FromCall {
            call: call(payload.get("this")?)?,
            alias: payload.get("alias"),
            renamed: payload
                .get("column_aliases")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |names| names.iter().collect()),
            definitions: Vec::new(),
        }),
        ("keyword_call", payload)
            if payload.get("kind").and_then(Value::as_str) == Some(COLUMN_DEFINITIONS) =>
        {
            let operands = payload.get("operands").and_then(Value::as_array)?;
            let alias = operands
                .iter()
                .skip(1)
                .find_map(|operand| match node_kind(operand) {
                    Some(("identifier", alias)) => Some(alias),
                    _ => None,
                });
            Some(FromCall {
                call: call(operands.first()?)?,
                alias,
                renamed: Vec::new(),
                definitions: payload
                    .get("options")
                    .and_then(Value::as_array)
                    .map_or_else(Vec::new, |options| options.iter().collect()),
            })
        }
        _ => None,
    }
}

/// The rows of `name` called as `call`: one record from an object, or one per object of an array, each field read from the member its column names as `->>` gives it, then by its type's input.
fn rows(
    name: &str,
    FromCall {
        call,
        alias,
        renamed,
        definitions,
    }: FromCall<'_>,
    site: Site<'_>,
    tables: &[(String, Columns)],
) -> Result<RecordSource, Refusal> {
    use PostgresType as T;
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    let args = list(call, "args");
    let jsonb = name.starts_with("jsonb_");
    let json_type = match jsonb {
        true => T::Jsonb,
        false => T::Json,
    };
    let populate = name.contains("_populate_");
    let (columns, from) = match (populate, args) {
        (false, [from]) if !definitions.is_empty() => (defined(name, &definitions)?, from),
        (false, [_]) => {
            return Err(outside_function(
                name,
                format!("PostgreSQL requires a column definition list for {name}"),
            ));
        }
        (true, [base, from]) if definitions.is_empty() => {
            (row_type(name, base, site, tables)?, from)
        }
        (true, [_, _]) => {
            return Err(outside_function(
                name,
                format!("PostgreSQL rejects a column definition list for {name} of a row type"),
            ));
        }
        _ => {
            return Err(outside_function(
                name,
                format!("PostgreSQL has no {name} of {} arguments", args.len()),
            ));
        }
    };
    let from = expression(from, site)?;
    let null = from.data_type == T::Null;
    let written: Option<Value> = match &from.literal {
        Some(Literal::Text(text)) => parsed_json(text),
        _ => None,
    };
    let from = match (&from.literal, from.data_type) {
        (_, T::Null) => typed("CAST(NULL AS JSON)".to_owned(), json_type),
        (_, data_type) if data_type == json_type => from,
        (Some(Literal::Text(text)), _) => fold_json(text, json_type)
            .filter(|folded| folded.data_type == json_type)
            .ok_or_else(|| {
                refused_function(
                    name,
                    format!("no rule holds this {} value as written", json_type.name()),
                )
            })?,
        (_, other) => {
            return Err(outside_function(
                name,
                format!("PostgreSQL has no {name} of {}", other.name()),
            ));
        }
    };
    if let Some((column, data_type)) = columns
        .iter()
        .find(|(_, data_type)| matches!(data_type, T::Bpchar { declared: true, .. }))
    {
        return Err(refused_function(
            name,
            format!(
                "no rule reads column {column} as {}, whose input PostgreSQL checks against its length",
                data_type.name()
            ),
        ));
    }
    let recordset = name.ends_with("_recordset");
    let relation = match alias {
        Some(alias) => identifier(alias)?,
        None => name.to_owned(),
    };
    let output = renamed_columns(name, &columns, &renamed)?;
    let names: Vec<String> = output.iter().map(|(column, _)| quoted(column)).collect();
    let target = format!("{}({})", quoted(&relation), names.join(", "));
    let objects: Option<Vec<&serde_json::Map<String, Value>>> = match &written {
        _ if null && recordset => None,
        _ if null => Some(Vec::new()),
        Some(Value::Object(object)) if !recordset => Some(vec![object]),
        Some(Value::Array(items)) if recordset && !items.is_empty() => {
            items.iter().map(Value::as_object).collect()
        }
        _ => None,
    };
    if let Some(objects) = objects
        && let Some(rows) = folded_rows(&objects, &columns, null)
    {
        return Ok((format!("(VALUES {rows}) AS {target}"), relation, output));
    }
    let element = typed(quoted(RECORD_ELEMENT), json_type);
    let mut members: Vec<String> = Vec::new();
    let mut reads: Vec<String> = Vec::new();
    for (column, data_type) in &columns {
        let key = Emitted {
            literal: Some(Literal::Text(column.clone())),
            ..typed(quoted_text(column), T::Text)
        };
        let unread = || {
            refused_function(
                name,
                format!("no rule reads a {} field from JSON", data_type.name()),
            )
        };
        let member = |operator: &str| {
            json_operator(operator, &element, &key, site).unwrap_or_else(|| Err(unread()))
        };
        let field = quoted(column);
        let (member, read) = match data_type {
            T::Jsonb if jsonb => {
                let member = member("->")?.sql;
                (
                    format!("(CASE WHEN json_type({member}) <> 'NULL' THEN {member} END)"),
                    field.clone(),
                )
            }
            T::Json | T::JsonText | T::Jsonb => return Err(unread()),
            _ => (
                member_text(&member("->")?.sql, &member("->>")?.sql, *data_type),
                cast_value(
                    &typed(field.clone(), T::Text),
                    CastTarget::Exact(*data_type),
                )
                .ok_or_else(unread)?
                .sql,
            ),
        };
        members.push(format!("{member} AS {field}"));
        reads.push(match read == field {
            true => field,
            false => format!("{read} AS {field}"),
        });
    }
    let x = &from.sql;
    let e = quoted(RECORD_ELEMENT);
    let objects = match name.ends_with("_recordset") {
        true => {
            let objects = rejected(&format!("argument of {name} must be an array of objects"));
            let array = rejected(&format!("cannot call {name} on a non-array"));
            let list = match &written {
                _ if null => "CAST([] AS JSON[])".to_owned(),
                Some(Value::Array(items)) if items.iter().all(Value::is_object) => {
                    format!("json_extract({x}, '$[*]')")
                }
                _ => format!(
                    "CASE WHEN json_type({x}) = 'ARRAY' THEN list_transform(json_extract({x}, '$[*]'), \
                     lambda o: CASE WHEN json_type(o) = 'OBJECT' THEN o ELSE CAST(error({objects}) AS JSON) END) \
                     WHEN {x} IS NOT NULL THEN CAST(error({array}) AS JSON[]) END"
                ),
            };
            format!("unnest({list}) AS r({e})")
        }
        false => {
            let checked = match &written {
                _ if null => x.clone(),
                Some(Value::Object(_)) => x.clone(),
                Some(Value::Array(_)) => format!("CAST(error({}) AS JSON)", not_object("ARRAY")),
                Some(_) => format!("CAST(error({}) AS JSON)", not_object("SCALAR")),
                None => format!(
                    "(CASE coalesce(json_type({x}), 'OBJECT') WHEN 'OBJECT' THEN {x} \
                     WHEN 'ARRAY' THEN CAST(error({}) AS JSON) ELSE CAST(error({}) AS JSON) END)",
                    not_object("ARRAY"),
                    not_object("SCALAR")
                ),
            };
            format!("(SELECT {checked} AS {e})")
        }
    };
    let texts = format!("SELECT {} FROM {objects}", members.join(", "));
    let source = match reads.iter().all(|read| !read.contains(" AS ")) {
        true => texts,
        false => format!("SELECT {} FROM ({texts})", reads.join(", ")),
    };
    Ok((format!("({source}) AS {target}"), relation, output))
}

/// `columns` with the first renamed by `renamed`, as a column alias list renames them; more aliases than columns are outside PostgreSQL.
fn renamed_columns(name: &str, columns: &Columns, renamed: &[&Value]) -> Result<Columns, Refusal> {
    if renamed.len() > columns.len() {
        return Err(outside_function(
            name,
            format!(
                "PostgreSQL rejects {} column aliases for {} columns",
                renamed.len(),
                columns.len()
            ),
        ));
    }
    columns
        .iter()
        .enumerate()
        .map(|(index, (column, data_type))| renamed_column(renamed.get(index), column, *data_type))
        .collect()
}

/// The rows of literal `objects` as a DuckDB `VALUES` list, each field read at convert time from its member's text, or one row of NULLs for a NULL argument; `None` when a member is an object, an array or a number with a fraction, or a column is jsonb, which the run-time reading handles.
fn folded_rows(
    objects: &[&serde_json::Map<String, Value>],
    columns: &Columns,
    null: bool,
) -> Option<String> {
    use PostgresType as T;
    let none: serde_json::Map<String, Value> = serde_json::Map::new();
    let objects: Vec<&serde_json::Map<String, Value>> = match null {
        true => vec![&none],
        false => objects.to_vec(),
    };
    let mut rows: Vec<String> = Vec::new();
    for object in objects {
        let mut values: Vec<String> = Vec::new();
        for (column, data_type) in columns {
            if matches!(data_type, T::Json | T::JsonText | T::Jsonb) {
                return None;
            }
            let text = match object.get(column) {
                None | Some(Value::Null) => None,
                Some(Value::String(text)) => Some(text.clone()),
                Some(Value::Bool(flag)) => Some(flag.to_string()),
                Some(Value::Number(number)) if number.is_i64() || number.is_u64() => {
                    Some(number.to_string())
                }
                Some(_) => return None,
            };
            let source = match text {
                None => typed("NULL".to_owned(), T::Null),
                Some(text) => Emitted {
                    literal: Some(Literal::Text(text.clone())),
                    ..typed(quoted_text(&text), T::Text)
                },
            };
            let target = CastTarget::Exact(*data_type);
            let read = cast_value(&source, target).or_else(|| {
                cast_value(
                    &Emitted {
                        literal: None,
                        ..source.clone()
                    },
                    target,
                )
            })?;
            values.push(read.sql);
        }
        rows.push(format!("({})", values.join(", ")));
    }
    Some(rows.join(", "))
}

/// What PostgreSQL raises for a record read from a JSON value that is no object.
fn not_object(kind: &str) -> String {
    rejected(match kind {
        "ARRAY" => "cannot call populate_composite on an array",
        _ => "cannot call populate_composite on a scalar",
    })
}

/// The columns a column definition list names, each with its type; a type no rule maps is refused.
fn defined(name: &str, definitions: &[&Value]) -> Result<Columns, Refusal> {
    let mut columns: Columns = Vec::new();
    for definition in definitions {
        let parts = match node_kind(definition) {
            Some(("tuple", tuple)) => tuple
                .get("expressions")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice),
            _ => &[],
        };
        let [column, data_type] = parts else {
            return Err(refused_function(
                name,
                "no rule reads a column definition with a collation".to_owned(),
            ));
        };
        let column = match node_kind(column) {
            Some(("identifier", column)) => identifier(column)?,
            _ => identifier(column)?,
        };
        let data_type = match node_kind(data_type) {
            Some(("data_type", data_type)) => data_type,
            _ => data_type,
        };
        let CastTarget::Exact(data_type) = cast_target(data_type)? else {
            return Err(refused_function(
                name,
                format!("no rule reads the type of column {column} from JSON"),
            ));
        };
        if columns.iter().any(|(defined, _)| *defined == column) {
            return Err(outside_function(
                name,
                format!("PostgreSQL rejects the column name {column} given twice"),
            ));
        }
        columns.push((column, data_type));
    }
    Ok(columns)
}

/// The columns of the row type `base` names: `NULL` cast to a relation the statement defines. A base of a type that is no row type is outside PostgreSQL; any other base is refused.
fn row_type(
    name: &str,
    base: &Value,
    site: Site<'_>,
    tables: &[(String, Columns)],
) -> Result<Columns, Refusal> {
    if let Some(columns) = table_row_type(base, tables) {
        return Ok(columns);
    }
    let base = expression(base, site)?;
    Err(match base.data_type {
        PostgresType::Record | PostgresType::Null => refused_function(
            name,
            "no rule reads a base record other than NULL of a relation's row type".to_owned(),
        ),
        other => outside_function(
            name,
            format!(
                "PostgreSQL requires a row type as the first argument of {name}, not {}",
                other.name()
            ),
        ),
    })
}

/// The columns of the relation `base` casts `NULL` to, when `tables` defines it; `None` for any other base.
fn table_row_type(base: &Value, tables: &[(String, Columns)]) -> Option<Columns> {
    let Some(("cast", cast)) = node_kind(base) else {
        return None;
    };
    let cast = match understood(cast, "cast", &["this", "to"]) {
        Ok(cast) => cast,
        Err(_) => return None,
    };
    if !matches!(node_kind(field(cast, "this")), Some(("null", _)))
        || field(cast, "to").get("data_type").and_then(Value::as_str) != Some(CUSTOM_TYPE)
    {
        return None;
    }
    let type_name = field(cast, "to").get("name").and_then(Value::as_str)?;
    tables
        .iter()
        .find(|(table, _)| table == type_name)
        .map(|(_, columns)| columns.clone())
}

/// `jsonb_populate_record_valid(NULL::t, x)` for `t` a relation the statement defines: whether each member of the object `x` reads as its column's type, as PostgreSQL's soft input errors tell, false for a value that is no object and NULL for NULL; `None` for any other first argument.
pub(crate) fn record_valid(nodes: &[Value], site: Site<'_>) -> Option<Result<Emitted, Refusal>> {
    use PostgresType as T;
    let name = "jsonb_populate_record_valid";
    let [base, from] = nodes else {
        return None;
    };
    let columns = table_row_type(base, &site.scope.tables)?;
    let _rule = site.log.rule(JSON_RULE);
    let valid = || -> Result<Emitted, Refusal> {
        let from = expression(from, site)?;
        let written: Option<serde_json::Map<String, Value>> = match &from.literal {
            Some(Literal::Text(text)) => match serde_json::from_str(text) {
                Ok(Value::Object(object)) => Some(object),
                Ok(_)
                    if fold_json(text, T::Jsonb)
                        .is_some_and(|folded| folded.data_type == T::Jsonb) =>
                {
                    return Ok(typed("FALSE".to_owned(), T::Boolean));
                }
                _ => None,
            },
            _ => None,
        };
        let from = match (&from.literal, from.data_type) {
            (_, T::Null) => return Ok(typed("CAST(NULL AS BOOLEAN)".to_owned(), T::Boolean)),
            (_, T::Jsonb) => from,
            (Some(Literal::Text(text)), _) => fold_json(text, T::Jsonb)
                .filter(|folded| folded.data_type == T::Jsonb)
                .ok_or_else(|| {
                    refused_function(name, "no rule holds this jsonb value as written".to_owned())
                })?,
            (_, other) => {
                return Err(outside_function(
                    name,
                    format!("PostgreSQL has no {name} of {}", other.name()),
                ));
            }
        };
        let mut checks: Vec<String> = Vec::new();
        for (column, data_type) in &columns {
            if *data_type == T::Jsonb {
                continue;
            }
            let key = Emitted {
                literal: Some(Literal::Text(column.clone())),
                ..typed(quoted_text(column), T::Text)
            };
            let unread = || {
                refused_function(
                    name,
                    format!("no rule tells whether JSON reads as {}", data_type.name()),
                )
            };
            let member = |operator: &str| {
                json_operator(operator, &from, &key, site).unwrap_or_else(|| Err(unread()))
            };
            let written_text = match written.as_ref().map(|object| object.get(column)) {
                Some(None | Some(Value::Null)) => continue,
                Some(Some(Value::String(text))) => Some(text.clone()),
                Some(Some(Value::Bool(flag))) => Some(flag.to_string()),
                Some(Some(Value::Number(number))) => Some(number.to_string()),
                _ => None,
            };
            let text = match written_text {
                Some(text) => {
                    let literal = Emitted {
                        literal: Some(Literal::Text(text.clone())),
                        ..typed(quoted_text(&text), T::Text)
                    };
                    if cast_value(&literal, CastTarget::Exact(*data_type)).is_some() {
                        continue;
                    }
                    literal.sql
                }
                None => member_text(&member("->")?.sql, &member("->>")?.sql, *data_type),
            };
            let check = text_is_valid(&text, CastTarget::Exact(*data_type)).ok_or_else(unread)?;
            match (check.as_str(), &written) {
                ("TRUE", _) => {}
                (_, Some(_)) => checks.push(check),
                (_, None) => checks.push(format!("({text} IS NULL OR {check})")),
            }
        }
        let x = &from.sql;
        let checks = match checks.is_empty() {
            true => "TRUE".to_owned(),
            false => checks.join(" AND "),
        };
        if written.is_some() {
            return Ok(typed(
                match checks.as_str() {
                    "TRUE" => checks,
                    _ => format!("({checks})"),
                },
                T::Boolean,
            ));
        }
        Ok(typed(
            format!(
                "(CASE WHEN json_type({x}) = 'OBJECT' THEN {checks} WHEN {x} IS NOT NULL THEN FALSE END)"
            ),
            T::Boolean,
        ))
    };
    Some(valid())
}

/// The text a member gives a field of `data_type`: its `->>` text, `text`, for a text column; otherwise DuckDB's text of it, `member` being its JSON, which differs from PostgreSQL's only in the spacing of an object or array, text the type's input rejects either way.
fn member_text(member: &str, text: &str, data_type: PostgresType) -> String {
    match data_type {
        PostgresType::Text
        | PostgresType::Varchar
        | PostgresType::Bpchar { .. }
        | PostgresType::Name => text.to_owned(),
        _ => format!("json_extract_string({member}, '$')"),
    }
}

/// A record column under its column alias, when one is written, or its own name.
fn renamed_column(
    alias: Option<&&Value>,
    column: &str,
    data_type: PostgresType,
) -> Result<(String, PostgresType), Refusal> {
    match alias {
        Some(alias) => Ok((identifier(alias)?, data_type)),
        None => Ok((column.to_owned(), data_type)),
    }
}

/// The JSON value a literal's text holds, or `None` for text that is no JSON, which the run-time reading rejects.
fn parsed_json(text: &str) -> Option<Value> {
    let Ok(value) = serde_json::from_str(text) else {
        return None;
    };
    Some(value)
}
