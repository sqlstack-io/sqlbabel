//! DuckDB's unnamed structs built by `row(...)` as ClickHouse tuples, and the searches of their fields.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{Input, scalar, typed, unsupported};
use crate::duckdb::conversion::_helpers::queries::clickhouse_maps::text_key;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, node_kind, understood};
use crate::duckdb::conversion::models::DuckdbType;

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
    if name == "struct_contains" {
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
