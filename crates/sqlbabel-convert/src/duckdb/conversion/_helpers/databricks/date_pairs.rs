//! Singleton transforms over date endpoints and pairs of nullable date records.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, guard_failure, name,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::records::position;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::constants::{CASE_KIND, CONDITIONAL_RULE, LAMBDA_RULE, STRUCT_RULE};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

type Scalar = (String, DuckdbType);

fn invalid() -> Refusal {
    outside(
        "struct_pack",
        "expected a singleton transform over date pairs".to_owned(),
    )
}

fn pair<'a>(node: &'a Value, keys: [&str; 2]) -> Result<[&'a Value; 2], Refusal> {
    let (op, [a, b]) = scalar(&node["function"])? else {
        return Err(invalid());
    };
    if !matches!(op.as_str(), "struct_pack") {
        return Err(invalid());
    }
    let member = |arg: &'a Value, key: &str| {
        let named = understood(
            &arg["named_argument"],
            "named_argument",
            &["name", "value", "separator"],
        )?;
        if name(field(named, "name"))? != key {
            return Err(invalid());
        }
        Ok(field(named, "value"))
    };
    Ok([member(a, keys[0])?, member(b, keys[1])?])
}

/// A record in this scope always has the same two DATE fields in the same order.
fn endpoints(begin: Scalar, end: Scalar) -> Result<Scalar, Refusal> {
    if begin.1 != DuckdbType::Date || end.1 != DuckdbType::Date {
        return Err(invalid());
    }
    Ok((
        format!("NAMED_STRUCT('b', {}, 'e', {})", begin.0, end.0),
        DuckdbType::Struct,
    ))
}

fn endpoint(record: Scalar, key: &str) -> Result<Scalar, Refusal> {
    if !matches!(key, "b" | "e") || record.1 != DuckdbType::Struct {
        return Err(invalid());
    }
    Ok((format!("({}).`{key}`", record.0), DuckdbType::Date))
}

fn body(
    node: &Value,
    scope: (&str, DuckdbType, DuckdbType),
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    use DuckdbType::{Boolean, Date, Null, Struct};
    let (kind, payload) = node_kind(node).ok_or_else(invalid)?;
    let emit = |arg| body(arg, scope, log);
    match kind {
        "subscript" => {
            let sub = understood(payload, kind, &["this", "index"])?;
            let key = literal(field(sub, "index"))?;
            let source = field(sub, "this");
            if let Some(column) = source.get("column") {
                let column = understood(column, "column", &["name"])?;
                if name(field(column, "name"))? != scope.0 {
                    return Err(invalid());
                }
                let ty = match key {
                    "l" => scope.1,
                    "r" => scope.2,
                    _ => return Err(invalid()),
                };
                return Ok((format!("p.`{key}`"), ty));
            }
            endpoint(emit(source)?, key)
        }
        "function" => {
            let (op, args) = scalar(payload)?;
            if let ("least" | "greatest", [left, right]) = (op.as_str(), args) {
                let (a, Date) = emit(left)? else {
                    return Err(invalid());
                };
                let (b, Date) = emit(right)? else {
                    return Err(invalid());
                };
                return Ok((format!("{}({a}, {b})", op.to_ascii_uppercase()), Date));
            }
            let [a, b] = pair(node, ["b", "e"])?;
            endpoints(emit(a)?, emit(b)?)
        }
        "is_null" => {
            let test = understood(payload, kind, &["this"])?;
            Ok((
                format!("({} IS NULL)", emit(field(test, "this"))?.0),
                Boolean,
            ))
        }
        "lt" | "lte" | "eq" | "and" | "or" => {
            let args = understood(payload, kind, &["left", "right"])?;
            let (a, ty) = emit(field(args, "left"))?;
            let (b, other) = emit(field(args, "right"))?;
            if ty != other {
                return Err(invalid());
            }
            let op = match (kind, ty) {
                ("lt", Date) => "<",
                ("lte", Date) => "<=",
                ("eq", Date | Struct) => "=",
                ("and", Boolean) => "AND",
                ("or", Boolean) => "OR",
                _ => return Err(invalid()),
            };
            Ok((format!("({a} {op} {b})"), Boolean))
        }
        CASE_KIND => {
            let _rule = log.rule(CONDITIONAL_RULE);
            let case = understood(payload, kind, &["whens", "else_"])?;
            let [branch] = list(case, "whens") else {
                return Err(invalid());
            };
            let (test, Boolean) = emit(&branch[0])? else {
                return Err(invalid());
            };
            let (yes, ty) = emit(&branch[1])?;
            let otherwise = field(case, "else_");
            let (no, other) = if otherwise.is_null() {
                ("NULL".to_owned(), Null)
            } else if let Some(message) = guard_failure(otherwise)? {
                let (message, _) = expression(message, &Input::default(), log)?;
                (format!("RAISE_ERROR({message})"), Null)
            } else {
                emit(otherwise)?
            };
            if ty != other && ty != Null && other != Null {
                return Err(invalid());
            }
            Ok((
                format!("CASE WHEN {test} THEN {yes} ELSE {no} END"),
                if ty == Null { other } else { ty },
            ))
        }
        "null" => Ok(("NULL".to_owned(), Null)),
        _ => Err(invalid()),
    }
}

fn transform(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<Scalar, Refusal> {
    let _rule = log.rule(LAMBDA_RULE);
    let sub = understood(node, "subscript", &["this", "index"])?;
    let (op, [array, lambda]) = scalar(&field(sub, "this")["function"])? else {
        return Err(invalid());
    };
    if !matches!(op.as_str(), "list_transform") || position(field(sub, "index"))? != 0 {
        return Err(invalid());
    }
    let items = understood(&array["array"], "array", &["expressions"])?;
    let [item] = list(items, "expressions") else {
        return Err(invalid());
    };
    let [left, right] = pair(item, ["l", "r"])?;
    let bind = |arg: &Value| {
        if let Some(sub) = arg.get("subscript") {
            return transform(sub, input, log);
        }
        if let Ok([begin, end]) = pair(arg, ["b", "e"]) {
            return endpoints(expression(begin, input, log)?, expression(end, input, log)?);
        }
        let (sql, DuckdbType::Date) = expression(arg, input, log)? else {
            return Err(invalid());
        };
        Ok((sql, DuckdbType::Date))
    };
    let (a, first) = bind(left)?;
    let (b, second) = bind(right)?;
    let lambda = understood(
        &lambda["lambda"],
        "lambda",
        &["parameters", "parameter_types", "body", "colon"],
    )?;
    let [parameter] = list(lambda, "parameters") else {
        return Err(invalid());
    };
    if list(lambda, "parameter_types")
        .iter()
        .any(|ty| !ty.is_null())
    {
        return Err(invalid());
    }
    let (sql, ty) = body(
        field(lambda, "body"),
        (&name(parameter)?, first, second),
        log,
    )?;
    Ok((
        format!("GET(TRANSFORM(ARRAY(NAMED_STRUCT('l', {a}, 'r', {b})), p -> {sql}), 0)"),
        ty,
    ))
}

pub(super) fn date_pair(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    let source = &node["this"];
    let nested = source.get("paren").map(|p| &p["this"]);
    let value = nested.map_or(node, |inner| &inner["subscript"]);
    let call = &value["this"]["function"];
    let packed = &call["args"][0]["array"]["expressions"][0];
    let record = if let Some(inner) = nested
        && let Ok([a, b]) = pair(inner, ["b", "e"])
    {
        endpoints(expression(a, input, log)?, expression(b, input, log)?)?
    } else if call["name"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("list_transform"))
        && let Ok([left, _]) = pair(packed, ["l", "r"])
        && (!left["column"].is_object()
            || matches!(
                bound_column(&left["column"], input),
                Ok((_, DuckdbType::Date))
            ))
    {
        transform(value, input, log)?
    } else {
        return Ok(None);
    };
    let _rule = log.rule(STRUCT_RULE);
    if nested.is_some() {
        understood(&source["paren"], "paren", &["this"])?;
        return endpoint(record, literal(&node["index"])?).map(Some);
    }
    if !matches!(record.1, DuckdbType::Boolean | DuckdbType::Date) {
        return Err(invalid());
    }
    Ok(Some(record))
}
