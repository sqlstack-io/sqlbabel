//! DuckDB's unnamed structs built by `row(...)` as ClickHouse tuples, and the searches of their fields.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, column_of, literal, quoted, rendered, scalar, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_maps::text_key;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, understood,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// Whether `node` builds an unnamed struct: `row(...)`, or a cast of one to `TUPLE(...)`.
pub(crate) fn is_row(node: &Value) -> bool {
    match node_kind(node) {
        Some(("paren", payload)) => is_row(&payload["this"]),
        Some(("cast", payload)) => is_row(&payload["this"]),
        Some(("function", payload)) => payload["name"]
            .as_str()
            .is_some_and(|name| name.eq_ignore_ascii_case("row")),
        _ => false,
    }
}

/// The members of an unnamed struct `node` builds and their types, each member typed as DuckDB types it.
pub(crate) fn members(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Vec<(String, DuckdbType)>, Refusal> {
    match node_kind(node) {
        Some(("paren", payload)) => members(&payload["this"], input, log),
        Some(("cast", payload)) => {
            let cast = understood(payload, "cast", &["this", "to"])?;
            let built = members(field(cast, "this"), input, log)?;
            if field_types(field(cast, "to"))?
                != built.iter().map(|(_, ty)| *ty).collect::<Vec<_>>()
            {
                return Err(unsupported("struct cast"));
            }
            Ok(built)
        }
        Some(("function", payload)) => {
            let call = understood(payload, "function", &["name", "args", "set_quantifier"])?;
            if field(call, "set_quantifier").as_str() != Some("none") {
                return Err(unsupported("row"));
            }
            list(call, "args")
                .iter()
                .map(|arg| {
                    let (sql, ty) = scalar(arg, input, log)?;
                    match ty {
                        DuckdbType::Signed { .. }
                        | DuckdbType::Unsigned { .. }
                        | DuckdbType::Double
                        | DuckdbType::Varchar
                        | DuckdbType::Boolean
                        | DuckdbType::Date
                        | DuckdbType::Timestamp => Ok((typed(&sql, ty)?, ty)),
                        _ => Err(unsupported("row member")),
                    }
                })
                .collect()
        }
        _ => Err(unsupported("row")),
    }
}

/// The member types of the unnamed `TUPLE(...)` type `to`; a named struct type refuses.
fn field_types(to: &Value) -> Result<Vec<DuckdbType>, Refusal> {
    if to.get("data_type").and_then(Value::as_str) != Some("struct") {
        return Err(unsupported("struct cast"));
    }
    to["fields"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|member| {
            let unnamed = member
                .get("name")
                .is_none_or(|name| name.is_null() || name.as_str() == Some(""));
            match unnamed {
                true => target_type(member.get("data_type").unwrap_or(member)),
                false => Err(unsupported("struct cast")),
            }
        })
        .collect()
}

/// `row(...)` as a ClickHouse tuple, never NULL as DuckDB's row never is.
pub(crate) fn row_tuple(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let built = members(node, input, log)?;
    if built.is_empty() {
        return Err(unsupported("row"));
    }
    let sql: Vec<String> = built.into_iter().map(|(sql, _)| sql).collect();
    Ok((format!("tuple({})", sql.join(", ")), DuckdbType::Struct))
}

/// struct_contains and struct_position of a text literal over `row(...)`: DuckDB compares a text needle with the VARCHAR members alone, a NULL member never matches, and the position of no match is NULL.
pub(crate) fn struct_search(
    name: &str,
    args: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Option<Result<(String, DuckdbType), Refusal>> {
    let ("struct_contains" | "struct_position", [record, needle]) = (name, args) else {
        return None;
    };
    if !is_row(record) {
        return Some(Err(unsupported(name)));
    }
    Some(search(name, (record, needle), input, log))
}

fn search(
    name: &str,
    (record, needle): (&Value, &Value),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let needle = text_key(needle, log).map_err(|_| unsupported("struct search needle"))?;
    let matches: Vec<(usize, String)> = members(record, input, log)?
        .into_iter()
        .enumerate()
        .filter(|(_, (_, ty))| *ty == DuckdbType::Varchar)
        .map(|(index, (sql, _))| (index + 1, format!("ifNull({sql} = {needle}, 0)")))
        .collect();
    if matches!(name, "struct_contains") {
        let any = match matches.is_empty() {
            true => "false".to_owned(),
            false => matches
                .iter()
                .map(|(_, test)| test.as_str())
                .collect::<Vec<_>>()
                .join(" OR "),
        };
        return Ok((
            typed(&format!("({any})"), DuckdbType::Boolean)?,
            DuckdbType::Boolean,
        ));
    }
    let position = DuckdbType::Signed { bits: 32 };
    let branches: Vec<String> = matches
        .iter()
        .map(|(index, test)| format!("{test}, {index}"))
        .collect();
    let sql = match branches.is_empty() {
        true => "NULL".to_owned(),
        false => format!("multiIf({}, NULL)", branches.join(", ")),
    };
    Ok((typed(&sql, position)?, position))
}

/// Whether a qualified column reads a field of a STRUCT input rather than naming a relation.
pub(crate) fn struct_read(node: &Value, input: &Input) -> bool {
    let qualifier = &node["column"]["table"];
    if qualifier.is_null() {
        return false;
    }
    match identifier(qualifier) {
        Ok(record) => input
            .records
            .iter()
            .any(|(c, _)| c.eq_ignore_ascii_case(&record)),
        Err(_) => false,
    }
}

/// A STRUCT input cell and its schema; ClickHouse has no nullable tuple, so NULL refuses.
pub(crate) fn struct_cell(
    value: &Emitted,
    column: &str,
) -> Result<(String, Vec<(String, DuckdbType)>), Refusal> {
    let Some(Constant::Struct(known)) = &value.constant else {
        return Err(unsupported("NULL struct"));
    };
    let fields: Vec<(String, DuckdbType)> = known.iter().map(|(n, t, _)| (n.clone(), *t)).collect();
    Ok((format!("{} AS {}", value.sql, quoted(column)?), fields))
}

/// Field `index` (from 1) of `row(...)` over bare columns is that column; DuckDB binds the index, so it must be a literal in range.
pub(crate) fn row_field(
    record: &Value,
    index: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(("function", call)) = node_kind(record) else {
        return Ok(None);
    };
    if !call["name"]
        .as_str()
        .is_some_and(|n| n.eq_ignore_ascii_case("row"))
    {
        return Ok(None);
    }
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    let args = list(call, "args");
    if field(call, "set_quantifier").as_str() != Some("none")
        || args.iter().any(|arg| arg.get("column").is_none())
    {
        return Err(unsupported("row"));
    }
    let Some(Constant::Int(n)) = literal(index, log)?.constant else {
        return Err(unsupported("row field"));
    };
    let position = usize::try_from(n).map_err(|_| unsupported("row field"))?;
    let arg = position
        .checked_sub(1)
        .and_then(|i| args.get(i))
        .ok_or_else(|| unsupported("row field"))?;
    let (sql, ty) = scalar(arg, input, log)?;
    if matches!(ty, DuckdbType::List(_) | DuckdbType::Struct) {
        return Err(unsupported("row field"));
    }
    Ok(Some((sql, ty)))
}

/// A STRUCT column's field, named as DuckDB matches names: ignoring case.
pub(crate) fn member(
    input: &Input,
    column: &str,
    name: &str,
) -> Result<(String, DuckdbType), Refusal> {
    let (_, fields) = input
        .records
        .iter()
        .find(|(c, _)| c == column)
        .ok_or_else(|| unsupported("struct"))?;
    let (field, ty) = fields
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .ok_or_else(|| unsupported("struct field"))?;
    if field.contains(['\\', '\'']) {
        return Err(unsupported("struct field"));
    }
    let read = format!("tupleElement({}, '{field}')", input.column_sql(column)?);
    Ok((typed(&read, *ty)?, *ty))
}

/// Whether every struct column of a plain SELECT is built by `row(...)`, an unnamed tuple ClickHouse reads back; a named struct's tuple does not.
pub(crate) fn row_results(node: &Value, columns: &Columns) -> bool {
    let items: &[Value] = node["select"]["expressions"]
        .as_array()
        .map_or(&[], Vec::as_slice);
    items.len() == columns.len()
        && columns.iter().zip(items).all(|((_, ty), item)| {
            *ty != DuckdbType::Struct
                || is_row(item.get("alias").map_or(item, |alias| &alias["this"]))
        })
}

/// DuckDB's `struct_extract` of `row(...)` by a literal index, or of a STRUCT column by a literal field name; `None` for any other call.
pub(crate) fn struct_extract(
    name: &str,
    args: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let ("struct_extract", [record, key]) = (name, args) else {
        return Ok(None);
    };
    if let Some(read) = row_field(record, key, input, log)? {
        return Ok(Some(read));
    }
    if record.get("column").is_none() {
        return Ok(None);
    }
    let Some(Constant::Text(key)) = literal(key, log)?.constant else {
        return Ok(None);
    };
    let (column, ty) = column_of(record, &input.scope, unsupported)?;
    if *ty != DuckdbType::Struct {
        return Err(unsupported("struct_extract"));
    }
    member(input, column, &key).map(Some)
}

/// A STRUCT constant as a named, typed tuple; field names must be distinct ignoring case.
pub(crate) fn tuple(known: &[(String, DuckdbType, Constant)]) -> Result<String, Refusal> {
    let mut parts: Vec<String> = Vec::new();
    let mut schema: Vec<String> = Vec::new();
    for (name, t, c) in known {
        if name.is_empty()
            || known
                .iter()
                .filter(|(n, _, _)| n.eq_ignore_ascii_case(name))
                .count()
                > 1
        {
            return Err(unsupported("struct field"));
        }
        let cast = typed("x", *t)?;
        let inner = cast
            .strip_prefix("CAST(x AS ")
            .and_then(|s| s.strip_suffix(')'))
            .ok_or_else(|| unsupported("struct field"))?;
        parts.push(typed(&rendered(Some(c), *t)?, *t)?);
        schema.push(format!("{} {inner}", quoted(name)?));
    }
    Ok(format!(
        "CAST(tuple({}) AS Tuple({}))",
        parts.join(", "),
        schema.join(", ")
    ))
}

impl Input {
    /// Each row's value of the STRUCT field `x.a` names, matched ignoring case as DuckDB does.
    pub(crate) fn fields(&self, node: &Value) -> Result<Vec<Constant>, Refusal> {
        let record = identifier(&node["column"]["table"])?;
        let name = identifier(&node["column"]["name"])?;
        let i = self
            .scope
            .columns
            .iter()
            .position(|(c, _)| c.eq_ignore_ascii_case(&record))
            .ok_or_else(|| unsupported("struct"))?;
        let mut values: Vec<Constant> = Vec::new();
        for row in &self.rows {
            let Some(Constant::Struct(known)) = &row[i].constant else {
                return Err(unsupported("struct"));
            };
            let Some((_, _, value)) = known.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(&name))
            else {
                return Err(unsupported("struct field"));
            };
            values.push(value.clone());
        }
        Ok(values)
    }
}
