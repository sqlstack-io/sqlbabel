//! Snowflake reads quoted names exactly. Bind them using DuckDB's ASCII case folding first.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::temporal::naive_instant;
use crate::duckdb::conversion::_helpers::queries::query::union_rows;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::duckdb::conversion::_helpers::support::text::decimal_text;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, refused, understood,
};
use crate::duckdb::conversion::constants::{
    AGGREGATE_RULE, DOUBLE_ZERO, FIXTURE_RULE, QUERY_RULE, SNOWFLAKE_IDENTIFIER_LIMIT,
    SPACE_SEPARATORS,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

fn unsupported(kind: &str) -> Refusal {
    refused(
        kind,
        format!("no typed Snowflake conversion for this DuckDB {kind}"),
    )
}

pub(super) fn quoted(name: &str) -> Result<String, Refusal> {
    if name.is_empty()
        || name.chars().count() > SNOWFLAKE_IDENTIFIER_LIMIT
        || name.chars().any(char::is_control)
    {
        return Err(unsupported("identifier"));
    }
    Ok(format!("\"{}\"", name.replace('"', "\"\"")))
}

fn typed(sql: &str, ty: DuckdbType) -> Result<String, Refusal> {
    let target = match ty {
        DuckdbType::Signed { bits: 8 } => "NUMBER(3,0)".to_owned(),
        DuckdbType::Signed { bits: 16 } => "NUMBER(5,0)".to_owned(),
        DuckdbType::INTEGER => "NUMBER(10,0)".to_owned(),
        DuckdbType::BIGINT => "NUMBER(19,0)".to_owned(),
        DuckdbType::Double => "FLOAT".to_owned(),
        DuckdbType::Date => "DATE".to_owned(),
        DuckdbType::Timestamp => "TIMESTAMP_NTZ(6)".to_owned(),
        DuckdbType::Decimal { precision, scale } => format!("NUMBER({precision},{scale})"),
        DuckdbType::Varchar => "VARCHAR".to_owned(),
        DuckdbType::Boolean => "BOOLEAN".to_owned(),
        _ => return Err(unsupported("type")),
    };
    Ok(format!("CAST({sql} AS {target})"))
}

/// Reuse DuckDB's typed constant reader, never another target's SQL or session assumptions.
fn literal(node: &Value, log: &ProvenanceLog) -> Result<Emitted, Refusal> {
    let mut inner = node;
    while let Some(("cast" | "neg" | "paren", payload)) = node_kind(inner) {
        inner = &payload["this"];
    }
    if !matches!(node_kind(inner), Some(("literal" | "boolean" | "null", _))) {
        return Err(unsupported("literal"));
    }
    let scope = Scope::default();
    let site = Site {
        scope: &scope,
        log,
        options: Default::default(),
        outputs: false,
        aggregates: false,
    };
    let mut value = expression(node, site).map_err(|_| unsupported("literal"))?;
    value.sql = match (&value.constant, value.data_type) {
        (Some(Constant::Null), _) => "NULL".to_owned(),
        (Some(Constant::Bool(b)), DuckdbType::Boolean) => b.to_string().to_ascii_uppercase(),
        (Some(Constant::Int(n)), DuckdbType::Signed { .. }) => n.to_string(),
        (Some(Constant::Temporal(_)), DuckdbType::Date | DuckdbType::Timestamp) => {
            if node != inner
                && (node["cast"]["this"] != *inner
                    || target_type(&node["cast"]["to"])? != value.data_type)
            {
                return Err(unsupported("literal"));
            }
            let text = inner["literal"]["value"]
                .as_str()
                .ok_or_else(|| unsupported("literal"))?;
            let micros = naive_instant(text).ok_or_else(|| unsupported("literal"))?;
            format!("TO_TIMESTAMP_NTZ({micros}, 6)")
        }
        (Some(Constant::Double(n)), DuckdbType::Double) if n.is_finite() && !n.is_subnormal() => {
            format!("'{n:e}'")
        }
        (Some(Constant::Decimal(n)), DuckdbType::Decimal { scale, .. }) => decimal_text(*n, scale),
        (Some(Constant::Text(s)), DuckdbType::Varchar) if !s.contains('\0') => {
            format!("'{}'", s.replace('\\', "\\\\").replace('\'', "''"))
        }
        _ => return Err(unsupported("literal")),
    };
    Ok(value)
}

/// Require uniform column types in VALUES and UNION ALL to avoid target-specific coercions.
fn fixture(with: &Value, log: &ProvenanceLog) -> Result<(String, Scope), Refusal> {
    let _rule = log.rule(FIXTURE_RULE);
    let with = understood(with, "with", &["ctes"])?;
    let [cte] = list(with, "ctes") else {
        return Err(unsupported("with"));
    };
    let cte = understood(cte, "cte", &["alias", "this", "columns"])?;
    let name = identifier(field(cte, "alias"))?;
    let body = field(cte, "this");
    let mut ids = list(cte, "columns");
    let mut values = body.get("values");
    if let Some(from) = body["select"].get("from").filter(|v| !v.is_null()) {
        let select = understood(&body["select"], "select", &["expressions", "from"])?;
        let [star] = list(select, "expressions") else {
            return Err(unsupported("select"));
        };
        understood(&star["star"], "star", &[])?;
        let from = understood(from, "from", &["expressions"])?;
        let [source] = list(from, "expressions") else {
            return Err(unsupported("from"));
        };
        let sub = understood(
            &source["subquery"],
            "subquery",
            &["alias", "this", "column_aliases"],
        )?;
        if !ids.is_empty() {
            return Err(unsupported("cte"));
        }
        ids = list(sub, "column_aliases");
        values = field(sub, "this").get("values");
    }
    let mut names: Vec<String> = ids.iter().map(identifier).collect::<Result<_, _>>()?;
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    if let Some(values) = values {
        for tuple in list(
            understood(values, "values", &["expressions"])?,
            "expressions",
        ) {
            let row = understood(tuple, "tuple", &["expressions"])?;
            rows.push(
                list(row, "expressions")
                    .iter()
                    .map(|cell| literal(cell, log))
                    .collect::<Result<_, _>>()?,
            );
        }
    } else {
        for select in union_rows(body)? {
            let mut row: Vec<Emitted> = Vec::new();
            for item in list(
                understood(select, "select", &["expressions"])?,
                "expressions",
            ) {
                let cell = if let Some(alias) = item.get("alias") {
                    let alias = understood(alias, "alias", &["this", "alias"])?;
                    if rows.is_empty() && ids.is_empty() {
                        names.push(identifier(field(alias, "alias"))?);
                    }
                    field(alias, "this")
                } else {
                    item
                };
                row.push(literal(cell, log)?);
            }
            rows.push(row);
        }
    }
    if names.is_empty() || rows.iter().any(|row| row.len() != names.len()) {
        return Err(unsupported("fixture"));
    }
    let mut columns: Columns = Vec::new();
    for (index, column) in names.iter().enumerate() {
        let mut types = rows
            .iter()
            .map(|row| row[index].data_type)
            .filter(|ty| *ty != DuckdbType::Null);
        let ty = types.next().ok_or_else(|| unsupported("type"))?;
        if ty == DuckdbType::Double {
            let mut signs = rows.iter().filter_map(|row| match row[index].constant {
                Some(Constant::Double(value)) if value == DOUBLE_ZERO => {
                    Some(value.is_sign_negative())
                }
                _ => None,
            });
            if let Some(first) = signs.next()
                && signs.any(|sign| sign != first)
            {
                return Err(unsupported("mixed signed zeros"));
            }
        }
        if types.any(|other| other != ty)
            || names[..index]
                .iter()
                .any(|n| n.eq_ignore_ascii_case(column))
        {
            return Err(unsupported("fixture"));
        }
        columns.push((column.clone(), ty));
    }
    let mut selects: Vec<String> = Vec::new();
    for row in rows {
        let mut cells: Vec<String> = Vec::new();
        for (value, (column, ty)) in row.iter().zip(&columns) {
            cells.push(format!(
                "{} AS {}",
                typed(&value.sql, *ty)?,
                quoted(column)?
            ));
        }
        selects.push(format!("SELECT {}", cells.join(", ")));
    }
    let prefix = format!(
        "WITH {} AS ({}) ",
        quoted(&name)?,
        selects.join(" UNION ALL ")
    );
    Ok((
        prefix,
        Scope {
            relation: Some(name),
            columns,
            ..Scope::default()
        },
    ))
}

fn column<'a>(node: &Value, scope: &'a Scope) -> Result<&'a (String, DuckdbType), Refusal> {
    let column = understood(&node["column"], "column", &["name", "table"])?;
    let name = identifier(field(column, "name"))?;
    if !field(column, "table").is_null() {
        let qualifier = identifier(field(column, "table"))?;
        if !scope
            .alias
            .as_ref()
            .or(scope.relation.as_ref())
            .is_some_and(|n| n.eq_ignore_ascii_case(&qualifier))
        {
            return Err(unsupported("qualifier"));
        }
    }
    scope
        .columns
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&name))
        .ok_or_else(|| unsupported("column"))
}

fn text_call(name: &str, args: &[String]) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Boolean, Varchar};

    let call = match (name, args) {
        ("length" | "char_length" | "character_length", [x]) => {
            (format!("LENGTH({x})"), DuckdbType::BIGINT)
        }
        ("strlen", [x]) => (format!("OCTET_LENGTH({x})"), DuckdbType::BIGINT),
        ("bit_length", [x]) => (format!("BIT_LENGTH({x})"), DuckdbType::BIGINT),
        ("ascii", [x]) => (format!("UNICODE({x})"), DuckdbType::INTEGER),
        ("unicode" | "ord", [x]) => (
            format!("IFF({x} = '', -1, UNICODE({x}))"),
            DuckdbType::INTEGER,
        ),
        ("md5", [x]) => (format!("MD5({x})"), Varchar),
        ("sha1", [x]) => (format!("SHA1({x})"), Varchar),
        ("sha256", [x]) => (format!("SHA2({x}, 256)"), Varchar),
        ("ltrim" | "rtrim" | "trim", [x]) => (
            format!("{}({x}, '{SPACE_SEPARATORS}')", name.to_ascii_uppercase()),
            Varchar,
        ),
        ("ltrim" | "rtrim" | "trim", [x, chars]) => (
            format!("{}({x}, {chars})", name.to_ascii_uppercase()),
            Varchar,
        ),
        ("prefix" | "starts_with", [x, y]) => (format!("STARTSWITH({x}, {y})"), Boolean),
        ("suffix" | "ends_with", [x, y]) => (format!("ENDSWITH({x}, {y})"), Boolean),
        ("contains", [x, y]) => (format!("CONTAINS({x}, {y})"), Boolean),
        ("instr" | "strpos", [x, y]) => (format!("POSITION({y}, {x})"), DuckdbType::BIGINT),
        ("replace", [x, pattern, replacement]) => {
            (format!("REPLACE({x}, {pattern}, {replacement})"), Varchar)
        }
        _ => return Err(unsupported(name)),
    };
    Ok(call)
}

fn multi_arg(
    name: &str,
    args: &[Value],
    scope: &Scope,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let mut sql: Vec<String> = Vec::new();
    let mut result = DuckdbType::Null;
    for (index, arg) in args.iter().enumerate() {
        let (x, ty) = scalar(arg, scope, log)?;
        if matches!((name, index, ty), ("nullif", 0, DuckdbType::Null)) {
            return Err(unsupported(name));
        }
        if matches!((name, index), ("if", 0)) {
            if ty != DuckdbType::Boolean {
                return Err(unsupported(name));
            }
        } else if ty != DuckdbType::Null {
            if result != DuckdbType::Null && result != ty {
                return Err(unsupported(name));
            }
            result = ty;
        }
        sql.push(x);
    }
    let target = match (name, args) {
        ("if", [_, _, _]) => "IFF",
        ("ifnull", [_, _]) | ("coalesce", [_, _, ..]) => "COALESCE",
        ("nullif", [_, _]) => "NULLIF",
        ("greatest", [_, _, ..]) => "GREATEST_IGNORE_NULLS",
        ("least", [_, _, ..]) => "LEAST_IGNORE_NULLS",
        ("xor", [_, _]) if result.is_integer() => "BITXOR",
        ("translate", [_, from, to]) if result == DuckdbType::Varchar => {
            let (Some(Constant::Text(from)), Some(Constant::Text(to))) =
                (literal(from, log)?.constant, literal(to, log)?.constant)
            else {
                return Err(unsupported(name));
            };
            let keys = from.chars().collect::<std::collections::BTreeSet<_>>();
            if keys.len() != from.chars().count() || to.chars().count() > keys.len() {
                return Err(unsupported(name));
            }
            "TRANSLATE"
        }
        ("concat", [_, _, ..]) if result == DuckdbType::Varchar => {
            let parts: Vec<String> = sql.iter().map(|x| format!("COALESCE({x}, '')")).collect();
            return Ok((format!("CONCAT({})", parts.join(", ")), result));
        }
        _ if result == DuckdbType::Varchar => return text_call(name, &sql),
        _ => return Err(unsupported(name)),
    };
    if result == DuckdbType::Null {
        return Err(unsupported(name));
    }
    Ok((format!("{target}({})", sql.join(", ")), result))
}

/// ISO fields ignore the session's WEEK_START and WEEK_OF_YEAR_POLICY.
fn calendar_part(name: &str, x: &str, ty: DuckdbType) -> Result<(String, DuckdbType), Refusal> {
    if !matches!(ty, DuckdbType::Date | DuckdbType::Timestamp) {
        return Err(unsupported(name));
    }
    let sql = match name {
        "year" => format!("YEAR({x})"),
        "month" => format!("MONTH({x})"),
        "quarter" => format!("QUARTER({x})"),
        "day" | "dayofmonth" => format!("DAYOFMONTH({x})"),
        "dayofyear" | "doy" => format!("DAYOFYEAR({x})"),
        "week" | "weekofyear" => format!("WEEKISO({x})"),
        "isoyear" => format!("YEAROFWEEKISO({x})"),
        "yearweek" => format!("(100 * YEAROFWEEKISO({x}) + WEEKISO({x}))"),
        "isodow" => format!("DAYOFWEEKISO({x})"),
        "dayofweek" | "weekday" | "dow" => format!("MOD(DAYOFWEEKISO({x}), 7)"),
        "hour" | "minute" | "second" if ty == DuckdbType::Timestamp => {
            format!("{}({x})", name.to_ascii_uppercase())
        }
        _ => return Err(unsupported(name)),
    };
    Ok((sql, DuckdbType::BIGINT))
}

fn scalar(
    node: &Value,
    scope: &Scope,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let (kind, payload) = node_kind(node).ok_or_else(|| unsupported("expression"))?;
    match kind {
        "column" => {
            let (name, ty) = column(node, scope)?;
            Ok((quoted(name)?, *ty))
        }
        "extract" => {
            let fields = understood(payload, kind, &["field", "this"])?;
            let key = field(fields, "field");
            let name = key
                .as_str()
                .or_else(|| key["Custom"].as_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let (x, ty) = scalar(field(fields, "this"), scope, log)?;
            calendar_part(&name, &x, ty)
        }
        "is_null" => {
            let test = understood(payload, kind, &["this", "not"])?;
            let (x, _) = scalar(field(test, "this"), scope, log)?;
            let op = if flag(test, "not") {
                "IS NOT NULL"
            } else {
                "IS NULL"
            };
            Ok((format!("({x} {op})"), DuckdbType::Boolean))
        }
        "not" | "paren" => {
            let unary = understood(payload, kind, &["this"])?;
            let (x, ty) = scalar(field(unary, "this"), scope, log)?;
            if matches!(kind, "paren") {
                return Ok((format!("({x})"), ty));
            }
            if ty != DuckdbType::Boolean {
                return Err(unsupported(kind));
            }
            Ok((format!("(NOT {x})"), ty))
        }
        "between" => {
            let test = understood(payload, kind, &["this", "low", "high", "not"])?;
            let (x, ty) = scalar(field(test, "this"), scope, log)?;
            let (low, a) = scalar(field(test, "low"), scope, log)?;
            let (high, b) = scalar(field(test, "high"), scope, log)?;
            if ty != a || ty != b || ty == DuckdbType::Null {
                return Err(unsupported(kind));
            }
            let op = if flag(test, "not") {
                "NOT BETWEEN"
            } else {
                "BETWEEN"
            };
            Ok((format!("({x} {op} {low} AND {high})"), DuckdbType::Boolean))
        }
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" | "null_safe_eq" | "null_safe_neq" | "and"
        | "or" | "concat" => {
            let binary = understood(payload, kind, &["left", "right"])?;
            let (x, a) = scalar(field(binary, "left"), scope, log)?;
            let (y, b) = scalar(field(binary, "right"), scope, log)?;
            if a != b || a == DuckdbType::Null {
                return Err(unsupported(kind));
            }
            let op = match kind {
                "eq" => "=",
                "neq" => "<>",
                "lt" => "<",
                "lte" => "<=",
                "gt" => ">",
                "gte" => ">=",
                "null_safe_eq" => "IS NOT DISTINCT FROM",
                "null_safe_neq" => "IS DISTINCT FROM",
                "and" if a == DuckdbType::Boolean => "AND",
                "or" if a == DuckdbType::Boolean => "OR",
                "concat" if a == DuckdbType::Varchar => return Ok((format!("({x} || {y})"), a)),
                _ => return Err(unsupported(kind)),
            };
            Ok((format!("({x} {op} {y})"), DuckdbType::Boolean))
        }
        "function" => {
            let call = understood(payload, kind, &["name", "args", "set_quantifier"])?;
            if !matches!(field(call, "set_quantifier").as_str(), Some("none")) {
                return Err(unsupported(kind));
            }
            let name = field(call, "name")
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let args = list(call, "args");
            if let ("date_part" | "datepart", [part, arg]) = (name.as_str(), args) {
                let Some(Constant::Text(unit)) = literal(part, log)?.constant else {
                    return Err(unsupported(&name));
                };
                let (x, ty) = scalar(arg, scope, log)?;
                return calendar_part(&unit.to_ascii_lowercase(), &x, ty);
            }
            let [arg] = args else {
                return multi_arg(&name, args, scope, log);
            };
            let (x, ty) = scalar(arg, scope, log)?;
            match (name.as_str(), ty) {
                (_, DuckdbType::Varchar) => text_call(&name, &[x]),
                ("dow" | "doy", _) => Err(unsupported(&name)),
                (_, DuckdbType::Date | DuckdbType::Timestamp) => calendar_part(&name, &x, ty),
                ("sign", _) if ty.is_numeric() => {
                    Ok((format!("SIGN({x})"), DuckdbType::Signed { bits: 8 }))
                }
                ("trunc", DuckdbType::Signed { .. }) => Ok((x, ty)),
                ("ceil" | "ceiling" | "floor", DuckdbType::Signed { .. }) => {
                    Ok((typed(&x, DuckdbType::Double)?, DuckdbType::Double))
                }
                (
                    "ceil" | "ceiling" | "floor" | "trunc",
                    DuckdbType::Decimal { .. } | DuckdbType::Double,
                ) => {
                    let result = match ty {
                        DuckdbType::Decimal { precision, .. } => DuckdbType::Decimal {
                            precision,
                            scale: 0,
                        },
                        _ => ty,
                    };
                    let op = match name.as_str() {
                        "floor" => "FLOOR",
                        "trunc" => "TRUNC",
                        _ => "CEIL",
                    };
                    Ok((format!("{op}({x})"), result))
                }
                ("abs", DuckdbType::Decimal { .. } | DuckdbType::Double) => {
                    Ok((format!("ABS({x})"), ty))
                }
                ("abs", DuckdbType::Signed { .. }) => {
                    let value = literal(arg, log)?;
                    if let (Some(Constant::Int(n)), Some((low, _))) =
                        (value.constant, ty.integer_range())
                        && n > low
                    {
                        return Ok((format!("ABS({x})"), ty));
                    }
                    Err(unsupported(&name))
                }
                _ => Err(unsupported(&name)),
            }
        }
        _ => {
            let value = literal(node, log)?;
            if value.data_type == DuckdbType::Null {
                return Ok((value.sql, value.data_type));
            }
            Ok((typed(&value.sql, value.data_type)?, value.data_type))
        }
    }
}

fn aggregate(
    node: &Value,
    scope: &Scope,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(AGGREGATE_RULE);
    let Some((kind @ ("function" | "aggregate_function"), payload)) = node_kind(node) else {
        return Err(unsupported("aggregate"));
    };
    let call = understood(payload, kind, &["name", "args", "set_quantifier"])?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let distinct = match field(call, "set_quantifier").as_str() {
        Some("none") => "",
        Some("distinct") => "DISTINCT ",
        _ => return Err(unsupported(&name)),
    };
    let [arg] = list(call, "args") else {
        return Err(unsupported(&name));
    };
    if matches!(name.as_str(), "COUNT")
        && distinct.is_empty()
        && let Some(star) = arg.get("star")
    {
        understood(star, "star", &[])?;
        return Ok(("COUNT(*)".to_owned(), DuckdbType::BIGINT));
    }
    let (x, ty) = scalar(arg, scope, log)?;
    let result = match name.as_str() {
        "COUNT" => DuckdbType::BIGINT,
        "MIN" | "MAX" if ty == DuckdbType::Double && arg.get("column").is_none() => {
            return Err(unsupported("computed floating-point extrema"));
        }
        "MIN" | "MAX" if ty != DuckdbType::Null => ty,
        _ => return Err(unsupported(&name)),
    };
    Ok((format!("{name}({distinct}{x})"), result))
}

fn source(
    with: &Value,
    from: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Scope, String), Refusal> {
    if with.is_null() && from.is_null() {
        return Ok((String::new(), Scope::default(), String::new()));
    }
    if with.is_null() {
        return Err(unsupported("from"));
    }
    let (prefix, mut scope) = fixture(with, log)?;
    let from = understood(from, "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Err(unsupported("from"));
    };
    let table = understood(&source["table"], "table", &["name", "alias"])?;
    let name = scope
        .relation
        .as_deref()
        .ok_or_else(|| unsupported("table"))?;
    if !identifier(field(table, "name"))?.eq_ignore_ascii_case(name) {
        return Err(unsupported("table"));
    }
    if !field(table, "alias").is_null() {
        scope.alias = Some(identifier(field(table, "alias"))?);
    }
    let tail = format!(" FROM {}", quoted(name)?);
    Ok((prefix, scope, tail))
}

pub(crate) fn query(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let _rule = log.rule(QUERY_RULE);
    let select = understood(
        &node["select"],
        "select",
        &[
            "with",
            "from",
            "expressions",
            "where_clause",
            "group_by",
            "order_by",
            "distinct",
        ],
    )?;
    let (prefix, scope, mut tail) = source(field(select, "with"), field(select, "from"), log)?;
    let mut groups: Vec<String> = Vec::new();
    if !field(select, "group_by").is_null() {
        let group = understood(field(select, "group_by"), "group_by", &["expressions"])?;
        for key in list(group, "expressions") {
            groups.push(column(key, &scope)?.0.clone());
        }
        if groups.is_empty() {
            return Err(unsupported("group_by"));
        }
    }
    let projections = list(select, "expressions");
    let grouped = !groups.is_empty() || projections.iter().any(|item| {
        let value = item.get("alias").map_or(item, |alias| &alias["this"]);
        matches!(node_kind(value), Some(("function" | "aggregate_function", call)) if call["name"].as_str().is_some_and(|n| matches!(n.to_ascii_lowercase().as_str(), "count" | "min" | "max")))
    });
    let mut items: Vec<String> = Vec::new();
    let mut direct: Vec<String> = Vec::new();
    let mut columns: Columns = Vec::new();
    for item in projections {
        let (value, name) = if let Some(alias) = item.get("alias") {
            let alias = understood(alias, "alias", &["this", "alias"])?;
            (field(alias, "this"), identifier(field(alias, "alias"))?)
        } else {
            (item, column(item, &scope)?.0.clone())
        };
        if columns.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            return Err(unsupported("duplicate result name"));
        }
        let (sql, ty) = if !grouped
            || (value.get("column").is_some() && groups.contains(&column(value, &scope)?.0))
        {
            scalar(value, &scope, log)?
        } else {
            aggregate(value, &scope, log)?
        };
        if value.get("column").is_some() && column(value, &scope)?.0 == name {
            direct.push(name.clone());
        }
        if matches!(ty, DuckdbType::Date | DuckdbType::Timestamp) {
            return Err(unsupported("type"));
        }
        items.push(format!("{} AS {}", typed(&sql, ty)?, quoted(&name)?));
        columns.push((name, ty));
    }
    if !field(select, "where_clause").is_null() {
        let filter = understood(field(select, "where_clause"), "where", &["this"])?;
        let (sql, ty) = scalar(field(filter, "this"), &scope, log)?;
        if ty != DuckdbType::Boolean {
            return Err(unsupported("where"));
        }
        tail.push_str(&format!(" WHERE {sql}"));
    }
    if !groups.is_empty() {
        let keys: Vec<String> = groups
            .iter()
            .map(|name| quoted(name))
            .collect::<Result<_, _>>()?;
        tail.push_str(&format!(" GROUP BY {}", keys.join(", ")));
    }
    let distinct = if flag(select, "distinct") {
        "DISTINCT "
    } else {
        ""
    };
    if !field(select, "order_by").is_null() {
        let order = understood(field(select, "order_by"), "order_by", &["expressions"])?;
        let mut keys: Vec<String> = Vec::new();
        for entry in list(order, "expressions") {
            let key = understood(entry, "ordered", &["this", "desc", "nulls_first"])?;
            let (name, _) = column(field(key, "this"), &scope)?;
            if grouped && !groups.contains(name) {
                return Err(unsupported("order_by"));
            }
            let sql = quoted(name)?;
            let projected = direct.contains(name);
            if !projected
                && (!distinct.is_empty()
                    || columns.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)))
            {
                return Err(unsupported("order_by"));
            }
            let direction = if flag(key, "desc") { "DESC" } else { "ASC" };
            let nulls = if flag(key, "nulls_first") {
                "FIRST"
            } else {
                "LAST"
            };
            keys.push(format!("{sql} {direction} NULLS {nulls}"));
        }
        tail.push_str(&format!(" ORDER BY {}", keys.join(", ")));
    }
    Ok((
        format!("{prefix}SELECT {distinct}{}{tail}", items.join(", ")),
        columns,
    ))
}
