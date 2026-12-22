//! Closed DuckDB queries. Type every input before UNION ALL and prove the order from its rows.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::temporal::{naive_instant, unit_type};
use crate::duckdb::conversion::_helpers::queries::typed_input;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::duckdb::conversion::_helpers::support::text::decimal_text;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, refused, understood,
};
use crate::duckdb::conversion::constants::{
    AGGREGATE_RULE, MICROS_PER_DAY, QUERY_RULE, WINDOW_RULE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Element, Emitted};

fn unsupported(kind: &str) -> Refusal {
    refused(
        kind,
        format!("no typed ClickHouse conversion for this DuckDB {kind}"),
    )
}

fn quoted(name: &str) -> Result<String, Refusal> {
    if name.is_empty() || name.chars().any(char::is_control) || name.contains(['\\', '.']) {
        return Err(unsupported("identifier"));
    }
    Ok(format!("`{}`", name.replace('`', "``")))
}

fn typed(value: &str, ty: DuckdbType) -> Result<String, Refusal> {
    if let DuckdbType::List(element) = ty {
        // ClickHouse has no nullable array, so a list column holds only non-NULL lists.
        let inner = typed("x", element.get())?;
        let name = inner
            .strip_prefix("CAST(x AS ")
            .and_then(|s| s.strip_suffix(')'))
            .ok_or_else(|| unsupported("type"))?;
        return Ok(format!("CAST({value} AS Array({name}))"));
    }
    let name = match ty {
        DuckdbType::Signed { bits: 8 } => "Int8",
        DuckdbType::Signed { bits: 16 } => "Int16",
        DuckdbType::INTEGER => "Int32",
        DuckdbType::BIGINT => "Int64",
        DuckdbType::Decimal { precision, scale } if precision <= 19 => {
            return Ok(format!(
                "CAST({value} AS Nullable(Decimal({precision}, {scale})))"
            ));
        }
        DuckdbType::Boolean => "Bool",
        DuckdbType::Date => "Date32",
        DuckdbType::Timestamp => "DateTime64(6, 'UTC')",
        DuckdbType::Varchar => "String",
        _ => return Err(unsupported("type")),
    };
    Ok(format!("CAST({value} AS Nullable({name}))"))
}

fn literal(node: &Value, log: &ProvenanceLog) -> Result<Emitted, Refusal> {
    let mut inner = node;
    while let Some(("cast" | "paren" | "neg", payload)) = node_kind(inner) {
        if unit_type(&payload["to"]).is_some() {
            return Err(unsupported("timestamp precision"));
        }
        inner = &payload["this"];
    }
    if !matches!(
        node_kind(inner),
        Some(("literal" | "null" | "boolean" | "array", _))
    ) {
        return Err(unsupported("literal"));
    }
    let mut value = expression(
        node,
        Site {
            scope: &Scope::default(),
            log,
            options: Default::default(),
            outputs: false,
            aggregates: false,
        },
    )?;
    value.sql = rendered(value.constant.as_ref(), value.data_type)?;
    Ok(value)
}

fn rendered(constant: Option<&Constant>, ty: DuckdbType) -> Result<String, Refusal> {
    Ok(match (constant, ty) {
        (Some(Constant::Null), DuckdbType::List(_)) => return Err(unsupported("NULL list")),
        (Some(Constant::Null), _) => "NULL".to_owned(),
        (Some(Constant::List(items)), DuckdbType::List(element)) => {
            let element = element.get();
            let cells = items
                .iter()
                .map(|item| rendered(Some(item), element).and_then(|sql| typed(&sql, element)))
                .collect::<Result<Vec<_>, _>>()?;
            format!("[{}]", cells.join(", "))
        }
        (Some(Constant::Int(n)), DuckdbType::Signed { .. }) => n.to_string(),
        (Some(Constant::Decimal(n)), DuckdbType::Decimal { scale, .. }) => {
            format!("'{}'", decimal_text(*n, scale))
        }
        (Some(Constant::Bool(b)), DuckdbType::Boolean) => b.to_string(),
        (Some(Constant::Temporal(sql)), DuckdbType::Date | DuckdbType::Timestamp) => {
            let text = temporal_text(sql)?;
            format!("'{text}'")
        }
        (Some(Constant::Text(s)), DuckdbType::Varchar) if !s.contains('\0') => {
            format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
        }
        _ => return Err(unsupported("literal")),
    })
}

fn temporal_text(sql: &str) -> Result<&str, Refusal> {
    sql.strip_prefix("DATE '")
        .or_else(|| sql.strip_prefix("DATETIME '"))
        .and_then(|s| s.strip_suffix('\''))
        .filter(|s| *s >= "1900-01-01" && *s < "2300-01-01" && naive_instant(s).is_some())
        .ok_or_else(|| unsupported("calendar range"))
}

fn extract(part: &str, sql: &str, ty: DuckdbType) -> Result<(String, DuckdbType), Refusal> {
    if !matches!(ty, DuckdbType::Date | DuckdbType::Timestamp) {
        return Err(unsupported("extract"));
    }
    let func = match part.to_ascii_lowercase().as_str() {
        "year" => "toYear",
        "quarter" => "toQuarter",
        "month" => "toMonth",
        "day" | "dayofmonth" => "toDayOfMonth",
        "dayofyear" | "doy" => {
            // toDayOfYear reports 364 on the last Date32 day, 2299-12-31.
            let first = format!("toDate32(concat(toString(toYear({sql})), '-01-01'))");
            return Ok((
                format!("dateDiff('day', {first}, {sql}) + 1"),
                DuckdbType::BIGINT,
            ));
        }
        "isodow" => "toDayOfWeek",
        "week" | "weekofyear" => "toISOWeek",
        "isoyear" => "toISOYear",
        "dayofweek" | "dow" | "weekday" => {
            return Ok((
                format!("toInt64(toDayOfWeek({sql}) % 7)"),
                DuckdbType::BIGINT,
            ));
        }
        "hour" if ty == DuckdbType::Timestamp => "toHour",
        "minute" if ty == DuckdbType::Timestamp => "toMinute",
        "second" if ty == DuckdbType::Timestamp => "toSecond",
        _ => return Err(unsupported("extract")),
    };
    Ok((format!("toInt64({func}({sql}))"), DuckdbType::BIGINT))
}

#[derive(Default)]
struct Input {
    scope: Scope,
    rows: Vec<Vec<Emitted>>,
}

impl Input {
    fn values(&self, node: &Value, log: &ProvenanceLog) -> Result<Vec<Constant>, Refusal> {
        if node.get("column").is_none() {
            let value = literal(node, log)?
                .constant
                .ok_or_else(|| unsupported("literal"))?;
            return Ok(vec![value; self.rows.len().max(1)]);
        }
        let column = typed_input::column(node, &self.scope, unsupported)?;
        let i = self
            .scope
            .columns
            .iter()
            .position(|c| c == column)
            .ok_or_else(|| unsupported("column"))?;
        self.rows
            .iter()
            .map(|row| row[i].constant.clone().ok_or_else(|| unsupported("column")))
            .collect()
    }
}

fn source(with: &Value, from: &Value, log: &ProvenanceLog) -> Result<(Input, String), Refusal> {
    if with.is_null() && from.is_null() {
        return Ok((Input::default(), String::new()));
    }
    let from = understood(from, "from", &["expressions"])?;
    let [table] = list(from, "expressions") else {
        return Err(unsupported("from"));
    };
    let derived;
    let (with, alias) = if with.is_null() {
        let Some(subquery) = table.get("subquery") else {
            return Err(unsupported("from"));
        };
        let sub = understood(subquery, "subquery", &["this", "alias", "column_aliases"])?;
        derived = serde_json::json!({"ctes":[{
            "alias": field(sub, "alias"), "columns": list(sub, "column_aliases"),
            "this": field(sub, "this")
        }]});
        (&derived, None)
    } else {
        let table = understood(&table["table"], "table", &["name", "alias"])?;
        let alias = field(table, "alias");
        (
            with,
            (!alias.is_null()).then(|| identifier(alias)).transpose()?,
        )
    };
    let (name, columns, rows) = typed_input::input(with, log, literal, unsupported)?;
    if let Some(table) = table.get("table")
        && !identifier(&table["name"])?.eq_ignore_ascii_case(&name)
    {
        return Err(unsupported("table"));
    }
    let mut distinct: Vec<String> = Vec::new();
    for (i, (column, ty)) in columns.iter().enumerate() {
        let unique = if *ty == DuckdbType::Timestamp {
            // Fractional trailing zeroes change the spelling, not the order key.
            let mut seen = BTreeSet::new();
            rows.iter().all(|row| {
                let instant = match &row[i].constant {
                    Some(Constant::Temporal(sql)) => {
                        temporal_text(sql).ok().and_then(naive_instant)
                    }
                    Some(Constant::Null) => return seen.insert(None),
                    _ => return false,
                };
                instant.is_some() && seen.insert(instant)
            })
        } else {
            let mut seen = BTreeSet::new();
            rows.iter().all(|row| seen.insert(&row[i].sql))
        };
        if unique {
            distinct.push(column.clone());
        }
    }
    let mut selects: Vec<String> = Vec::new();
    for row in &rows {
        let mut cells: Vec<String> = Vec::new();
        for (value, (column, ty)) in row.iter().zip(&columns) {
            if matches!(ty, DuckdbType::List(_)) && matches!(value.constant, Some(Constant::Null)) {
                return Err(unsupported("NULL list"));
            }
            cells.push(format!(
                "{} AS {}",
                typed(&value.sql, *ty)?,
                quoted(column)?
            ));
        }
        selects.push(format!("SELECT {}", cells.join(", ")));
    }
    let scope = Scope {
        relation: Some(name),
        alias,
        columns,
        distinct,
        ..Scope::default()
    };
    Ok((
        Input { scope, rows },
        format!("({})", selects.join(" UNION ALL ")),
    ))
}

fn arithmetic(
    kind: &str,
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let (a, b) = if kind == "operator" {
        let pair = understood(payload, kind, &["this", "operator", "expression"])?;
        let op = understood(&field(pair, "operator")["var"], "var", &["this"])?;
        if field(op, "this") != "//" {
            return Err(unsupported(kind));
        }
        (field(pair, "this"), field(pair, "expression"))
    } else {
        let pair = understood(payload, kind, &["left", "right"])?;
        (field(pair, "left"), field(pair, "right"))
    };
    let (left, ty) = scalar(a, input, log)?;
    if matches!(ty, DuckdbType::Date | DuckdbType::Timestamp)
        && matches!(kind, "add" | "sub")
        && b.get("interval").is_some()
    {
        let interval = expression(
            b,
            Site {
                scope: &Scope::default(),
                log,
                options: Default::default(),
                outputs: false,
                aggregates: false,
            },
        )?;
        let Some(Constant::Interval(span)) = interval.constant else {
            return Err(unsupported("interval"));
        };
        if span.months != 0 {
            return Err(unsupported("calendar months"));
        }
        let micros = i128::from(span.days) * i128::from(MICROS_PER_DAY) + i128::from(span.micros);
        let delta = if kind == "sub" { -micros } else { micros };
        if i64::try_from(delta).is_err() {
            return Err(unsupported("interval range"));
        }
        for value in input.values(a, log)? {
            if let Constant::Temporal(text) = value {
                let start =
                    naive_instant(temporal_text(&text)?).ok_or_else(|| unsupported("timestamp"))?;
                let day = (i128::from(start) + delta).div_euclid(i128::from(MICROS_PER_DAY));
                if !(-25567..=120529).contains(&day) {
                    return Err(unsupported("timestamp range"));
                }
            }
        }
        let stamp = typed(&left, DuckdbType::Timestamp)?;
        return Ok((
            format!("addMicroseconds({stamp}, {delta})"),
            DuckdbType::Timestamp,
        ));
    }
    let (right, other) = scalar(b, input, log)?;
    if ty == DuckdbType::Date && other == DuckdbType::INTEGER && matches!(kind, "add" | "sub") {
        for (day, delta) in input.values(a, log)?.into_iter().zip(input.values(b, log)?) {
            if let (Constant::Temporal(day), Constant::Int(delta)) = (day, delta) {
                let micros =
                    naive_instant(temporal_text(&day)?).ok_or_else(|| unsupported("date"))?;
                let days = i128::from(micros / MICROS_PER_DAY)
                    + if kind == "add" { delta } else { -delta };
                if !(-25567..=120529).contains(&days) {
                    return Err(unsupported("date range"));
                }
            }
        }
        let func = if kind == "add" {
            "addDays"
        } else {
            "subtractDays"
        };
        return Ok((format!("{func}({left}, {right})"), ty));
    }
    if ty != other {
        return Err(unsupported(kind));
    }
    if let DuckdbType::Decimal { precision, scale } = ty {
        if precision > 18 || !matches!(kind, "add" | "sub" | "mul") {
            return Err(unsupported(kind));
        }
        let (op, width, places) = match kind {
            "add" => ("plus", precision + 1, scale),
            "sub" => ("minus", precision + 1, scale),
            _ => ("multiply", (2 * precision).min(18), scale * 2),
        };
        if places > width {
            return Err(unsupported("decimal scale"));
        }
        if kind == "mul" {
            for (x, y) in input.values(a, log)?.into_iter().zip(input.values(b, log)?) {
                if let (Constant::Decimal(x), Constant::Decimal(y)) = (x, y)
                    && (x * y).abs() >= 10_i128.pow(u32::from(width))
                {
                    return Err(unsupported("decimal overflow"));
                }
            }
        }
        let result = DuckdbType::Decimal {
            precision: width,
            scale: places,
        };
        // Addition can cross a storage boundary before the result cast.
        let sql = format!("{op}(toDecimal128({left}, {scale}), toDecimal128({right}, {scale}))");
        return Ok((typed(&sql, result)?, result));
    }
    let DuckdbType::Signed { bits } = ty else {
        return Err(unsupported(kind));
    };
    // ClickHouse widens narrow integers and wraps overflow. Check every input pair before casting back.
    let limit = 1_i128 << (bits - 1);
    for (x, y) in input.values(a, log)?.into_iter().zip(input.values(b, log)?) {
        // ClickHouse checks a zero divisor even when the dividend is NULL.
        if matches!(kind, "operator" | "mod") && matches!(y, Constant::Int(0)) {
            return Err(unsupported("integer division"));
        }
        let (Constant::Int(x), Constant::Int(y)) = (x, y) else {
            continue;
        };
        let result = match kind {
            "add" => x + y,
            "sub" => x - y,
            "mul" => x * y,
            _ if x == -limit && y == -1 => return Err(unsupported("integer division")),
            _ => x / y,
        };
        if !(-limit..limit).contains(&result) {
            return Err(unsupported("integer overflow"));
        }
    }
    let func = match kind {
        "add" => "plus",
        "sub" => "minus",
        "mul" => "multiply",
        "mod" => "modulo",
        _ => "intDiv",
    };
    Ok((typed(&format!("{func}({left}, {right})"), ty)?, ty))
}

fn scalar(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if node.get("column").is_some() {
        let (name, ty) = typed_input::column(node, &input.scope, unsupported)?;
        return Ok((format!("`src`.{}", quoted(name)?), *ty));
    }
    match node_kind(node) {
        Some((kind @ ("add" | "sub" | "mul" | "operator" | "mod"), payload)) => {
            return arithmetic(kind, payload, input, log);
        }
        Some((
            "and" | "or" | "not" | "eq" | "neq" | "lt" | "lte" | "gt" | "gte" | "between",
            _,
        )) => {
            let sql = predicate(node, input, log)?;
            return Ok((format!("toBool({sql})"), DuckdbType::Boolean));
        }
        Some(("subscript", payload)) => {
            let node = understood(payload, "subscript", &["this", "index"])?;
            let (s, ty) = scalar(field(node, "this"), input, log)?;
            let (i, index) = scalar(field(node, "index"), input, log)?;
            return match (ty, index) {
                (DuckdbType::List(element), DuckdbType::Signed { .. }) => {
                    element_at(&s, element, &i, field(node, "index"), input, log)
                }
                _ => Err(unsupported("subscript")),
            };
        }
        Some(("paren", payload)) => {
            let inner = understood(payload, "paren", &["this"])?;
            return scalar(field(inner, "this"), input, log);
        }
        Some(("extract", payload)) => {
            let node = understood(payload, "extract", &["field", "this"])?;
            let part = field(node, "field")
                .as_str()
                .ok_or_else(|| unsupported("extract"))?;
            let (sql, ty) = scalar(field(node, "this"), input, log)?;
            return extract(part, &sql, ty);
        }
        Some((kind @ ("cast" | "try_cast"), payload))
            if payload["this"].get("column").is_some() =>
        {
            let node = understood(payload, kind, &["this", "to"])?;
            let arg = field(node, "this");
            let (sql, ty) = scalar(arg, input, log)?;
            if unit_type(field(node, "to")).is_some() {
                return Err(unsupported("timestamp precision"));
            }
            let dest = target_type(field(node, "to"))?;
            if dest == ty
                || (dest == DuckdbType::Varchar && matches!(ty, DuckdbType::Signed { .. }))
            {
                return Ok((typed(&sql, dest)?, dest));
            }
            let DuckdbType::Signed { bits } = dest else {
                return Err(unsupported(kind));
            };
            if !matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Varchar) {
                return Err(unsupported(kind));
            }
            let limit = 1_i128 << (bits - 1);
            for value in input.values(arg, log)? {
                let n = match value {
                    Constant::Null => continue,
                    Constant::Int(n) => n,
                    Constant::Text(s)
                        if kind == "try_cast" && s.bytes().all(|b| b.is_ascii_alphabetic()) =>
                    {
                        continue;
                    }
                    Constant::Text(s) if !s.starts_with('+') => {
                        s.parse::<i128>().map_err(|_| unsupported(kind))?
                    }
                    _ => return Err(unsupported(kind)),
                };
                if !(-limit..limit).contains(&n) {
                    return Err(unsupported("cast range"));
                }
            }
            if kind == "try_cast" && ty == DuckdbType::Varchar {
                return Ok((format!("toInt{bits}OrNull({sql})"), dest));
            }
            return Ok((typed(&sql, dest)?, dest));
        }
        Some(("function", payload)) => {
            let call = understood(payload, "function", &["name", "args", "set_quantifier"])?;
            let name = field(call, "name")
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if field(call, "set_quantifier").as_str() != Some("none") {
                return Err(unsupported(&name));
            }
            let args = list(call, "args")
                .iter()
                .map(|arg| scalar(arg, input, log))
                .collect::<Result<Vec<_>, _>>()?;
            let text = DuckdbType::Varchar;
            return match (name.as_str(), args.as_slice()) {
                ("datepart" | "date_part", [_, (s, ty)]) => {
                    let Some(Constant::Text(part)) = literal(&list(call, "args")[0], log)?.constant
                    else {
                        return Err(unsupported("date part"));
                    };
                    extract(&part, s, *ty)
                }
                (_, [(s, ty @ (DuckdbType::Date | DuckdbType::Timestamp))])
                    if name != "dow" && name != "doy" =>
                {
                    extract(&name, s, *ty)
                }
                ("lower" | "upper" | "lcase" | "ucase", [(s, ty)]) if *ty == text => {
                    let values = input.values(&list(call, "args")[0], log)?;
                    if values
                        .iter()
                        .any(|c| matches!(c, Constant::Text(t) if !t.is_ascii()))
                    {
                        return Err(unsupported("non-ASCII case conversion"));
                    }
                    let func = if name.starts_with('l') {
                        "lower"
                    } else {
                        "upper"
                    };
                    Ok((format!("{func}({s})"), text))
                }
                ("substr" | "substring", [(s, ty), (start, DuckdbType::Signed { .. })])
                    if *ty == text =>
                {
                    let values = input.values(&list(call, "args")[1], log)?;
                    if values.iter().any(|c| matches!(c, Constant::Int(n) if !(-2147483647..=2147483647).contains(n))) {return Err(unsupported("substring range"));}
                    Ok((
                        format!("substringUTF8({s}, if({start} = 0, 1, {start}))"),
                        text,
                    ))
                }
                ("coalesce" | "ifnull", [(a, x), (b, y)]) if x == y => {
                    Ok((format!("coalesce({a}, {b})"), *x))
                }
                ("length" | "len" | "array_length", [(s, DuckdbType::List(_))]) => {
                    Ok((format!("toInt64(length({s}))"), DuckdbType::BIGINT))
                }
                (
                    "list_extract" | "list_element" | "array_extract",
                    [
                        (s, DuckdbType::List(element)),
                        (i, DuckdbType::Signed { .. }),
                    ],
                ) => element_at(s, *element, i, &list(call, "args")[1], input, log),
                ("length" | "char_length" | "character_length", [(s, ty)]) if *ty == text => {
                    Ok((format!("toInt64(lengthUTF8({s}))"), DuckdbType::BIGINT))
                }
                (
                    "starts_with" | "prefix" | "ends_with" | "suffix" | "contains",
                    [(s, a), (p, b)],
                ) if *a == text && *b == text => {
                    let test = match name.as_str() {
                        "starts_with" | "prefix" => format!("startsWith({s}, {p})"),
                        "ends_with" | "suffix" => format!("endsWith({s}, {p})"),
                        _ => format!("position({s}, {p}) > 0"),
                    };
                    Ok((format!("toBool({test})"), DuckdbType::Boolean))
                }
                _ => Err(unsupported(&name)),
            };
        }
        Some(("case", payload)) => {
            let case = understood(payload, "case", &["whens", "else_"])?;
            let (mut sql, ty) = scalar(field(case, "else_"), input, log)?;
            for when in list(case, "whens").iter().rev() {
                let Some([condition, result]) = when.as_array().map(Vec::as_slice) else {
                    return Err(unsupported("case"));
                };
                let test = predicate(condition, input, log)?;
                let (branch, other) = scalar(result, input, log)?;
                if ty != other {
                    return Err(unsupported("case"));
                }
                sql = format!("if({test}, {branch}, {sql})");
            }
            return Ok((sql, ty));
        }
        _ => {}
    }
    if let Some(test) = node.get("is_null") {
        let test = understood(test, "is_null", &["this", "not"])?;
        let (sql, _) = scalar(field(test, "this"), input, log)?;
        let op = if flag(test, "not") {
            "IS NOT NULL"
        } else {
            "IS NULL"
        };
        return Ok((format!("toBool({sql} {op})"), DuckdbType::Boolean));
    }
    let value = literal(node, log)?;
    Ok((typed(&value.sql, value.data_type)?, value.data_type))
}

/// DuckDB's 1-based element, counting from the end when negative; NULL outside the list.
fn element_at(
    list: &str,
    element: Element,
    index: &str,
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    // A zero or NULL index reads no element in DuckDB; only nonzero known indexes are proven.
    if input
        .values(node, log)?
        .iter()
        .any(|i| !matches!(i, Constant::Int(n) if *n != 0 && i64::try_from(*n).is_ok()))
    {
        return Err(unsupported("list index"));
    }
    let ty = element.get();
    Ok((typed(&format!("arrayElement({list}, {index})"), ty)?, ty))
}

fn predicate(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    let (kind, payload) = node_kind(node).ok_or_else(|| unsupported("where"))?;
    let signed = |node| {
        let (sql, ty) = scalar(node, input, log)?;
        if !matches!(ty, DuckdbType::Signed { .. }) {
            return Err(unsupported("between"));
        }
        Ok(sql)
    };
    match kind {
        "not" => {
            let unary = understood(payload, kind, &["this"])?;
            let inner = predicate(field(unary, "this"), input, log)?;
            Ok(format!("(NOT {inner})"))
        }
        "and" | "or" => {
            let pair = understood(payload, kind, &["left", "right"])?;
            let left = predicate(field(pair, "left"), input, log)?;
            let right = predicate(field(pair, "right"), input, log)?;
            Ok(format!("({left} {} {right})", kind.to_ascii_uppercase()))
        }
        "between" => {
            let test = understood(payload, kind, &["this", "low", "high"])?;
            let x = signed(field(test, "this"))?;
            let low = signed(field(test, "low"))?;
            let high = signed(field(test, "high"))?;
            Ok(format!("({x} BETWEEN {low} AND {high})"))
        }
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" => {
            let pair = understood(payload, kind, &["left", "right"])?;
            let (left, a) = scalar(field(pair, "left"), input, log)?;
            let (right, b) = scalar(field(pair, "right"), input, log)?;
            if a != b
                && !matches!(
                    (a, b),
                    (DuckdbType::Signed { .. }, DuckdbType::Signed { .. })
                )
            {
                return Err(unsupported(kind));
            }
            let op = match kind {
                "eq" => "=",
                "neq" => "!=",
                "lt" => "<",
                "lte" => "<=",
                "gt" => ">",
                _ => ">=",
            };
            Ok(format!("({left} {op} {right})"))
        }
        _ => match scalar(node, input, log)? {
            (sql, DuckdbType::Boolean) => Ok(sql),
            _ => Err(unsupported("where")),
        },
    }
}

fn aggregate(
    node: &Value,
    scope: &Scope,
    log: &ProvenanceLog,
    over: &str,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(AGGREGATE_RULE);
    let Some((kind @ ("function" | "aggregate_function"), payload)) = node_kind(node) else {
        return Err(unsupported("aggregate"));
    };
    let call = understood(payload, kind, &["name", "args", "set_quantifier"])?;
    let name = field(call, "name").as_str().unwrap_or_default();
    let [arg] = list(call, "args") else {
        return Err(unsupported(name));
    };
    if !matches!(field(call, "set_quantifier").as_str(), Some("none")) {
        return Err(unsupported(name));
    }
    if let Some(star) = arg.get("star")
        && name.eq_ignore_ascii_case("count")
    {
        understood(star, "star", &[])?;
        return Ok((format!("toInt64(count(*){over})"), DuckdbType::BIGINT));
    }
    let (column, ty) = typed_input::column(arg, scope, unsupported)?;
    let sql = format!("`src`.{}", quoted(column)?);
    match name.to_ascii_lowercase().as_str() {
        "count" => Ok((format!("toInt64(count({sql}){over})"), DuckdbType::BIGINT)),
        "min" => Ok((format!("minOrNull({sql}){over}"), *ty)),
        "max" => Ok((format!("maxOrNull({sql}){over}"), *ty)),
        "sum" => match ty {
            DuckdbType::Signed { .. } => Ok((
                format!("sumOrNull(toInt128({sql})){over}"),
                DuckdbType::Hugeint,
            )),
            DuckdbType::Decimal { scale, .. } => Ok((
                format!("sumOrNull(toDecimal128({sql}, {scale})){over}"),
                DuckdbType::Decimal {
                    precision: 38,
                    scale: *scale,
                },
            )),
            _ => Err(unsupported(name)),
        },
        _ => Err(unsupported(name)),
    }
}

fn order_key(entry: &Value, scope: &Scope) -> Result<(String, String), Refusal> {
    let ordered = understood(entry, "ordered", &["this", "desc", "nulls_first"])?;
    let (name, _) = typed_input::column(field(ordered, "this"), scope, unsupported)?;
    let direction = if flag(ordered, "desc") { "DESC" } else { "ASC" };
    let nulls = if flag(ordered, "nulls_first") {
        "FIRST"
    } else {
        "LAST"
    };
    Ok((
        name.clone(),
        format!("`src`.{} {direction} NULLS {nulls}", quoted(name)?),
    ))
}

fn window(
    payload: &Value,
    scope: &Scope,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(WINDOW_RULE);
    let node = understood(payload, "window_function", &["this", "over"])?;
    let spec = understood(
        field(node, "over"),
        "over",
        &["partition_by", "order_by", "frame"],
    )?;
    let mut parts = Vec::new();
    let mut partition = Vec::new();
    for col in list(spec, "partition_by") {
        let (name, _) = typed_input::column(col, scope, unsupported)?;
        partition.push(format!("`src`.{}", quoted(name)?));
    }
    if !partition.is_empty() {
        parts.push(format!("PARTITION BY {}", partition.join(", ")));
    }
    let order = list(spec, "order_by");
    let mut unique = false;
    if !order.is_empty() {
        let mut keys = Vec::new();
        for entry in order {
            let (name, sql) = order_key(entry, scope)?;
            unique |= scope.distinct.contains(&name);
            keys.push(sql);
        }
        parts.push(format!("ORDER BY {}", keys.join(", ")));
    }
    let this = field(node, "this");
    let Some((kind @ ("function" | "aggregate_function"), call)) = node_kind(this) else {
        return Err(unsupported("window"));
    };
    let call = understood(call, kind, &["name", "args", "set_quantifier"])?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let frame = field(spec, "frame");
    if matches!(name.as_str(), "row_number" | "rank" | "dense_rank") {
        if order.is_empty()
            || (name == "row_number" && !unique)
            || !frame.is_null()
            || !list(call, "args").is_empty()
            || field(call, "set_quantifier") != "none"
        {
            return Err(unsupported("window rank"));
        }
        return Ok((
            format!("toInt64({name}() OVER ({}))", parts.join(" ")),
            DuckdbType::BIGINT,
        ));
    }
    if !frame.is_null() {
        let frame = understood(
            frame,
            "frame",
            &[
                "kind",
                "start",
                "end",
                "kind_text",
                "start_side_text",
                "end_side_text",
            ],
        )?;
        if !unique || field(frame, "kind") != "Rows" || field(frame, "end") != "CurrentRow" {
            return Err(unsupported("window frame"));
        }
        let start = field(frame, "start");
        let start = if start == "UnboundedPreceding" {
            "UNBOUNDED".to_owned()
        } else {
            let Some(Constant::Int(n)) = literal(&start["Preceding"], log)?.constant else {
                return Err(unsupported("window frame"));
            };
            i32::try_from(n)
                .ok()
                .filter(|n| *n >= 0)
                .ok_or_else(|| unsupported("window frame"))?
                .to_string()
        };
        parts.push(format!("ROWS BETWEEN {start} PRECEDING AND CURRENT ROW"));
    } else if !order.is_empty() && !unique {
        return Err(unsupported("window order"));
    }
    aggregate(this, scope, log, &format!(" OVER ({})", parts.join(" ")))
}

pub(crate) fn query(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let (sql, columns) = statement(node, log)?;
    // ClickHouse arrays come back as text no comparator types, so lists stay inputs only.
    if columns
        .iter()
        .any(|(_, ty)| matches!(ty, DuckdbType::List(_)))
    {
        return Err(unsupported("list result"));
    }
    Ok((sql, columns))
}

fn statement(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let _rule = log.rule(QUERY_RULE);
    if let Some(union) = node.get("union") {
        let op = understood(
            union,
            "union",
            &["left", "right", "all", "distinct", "with", "order_by"],
        )?;
        let with = field(op, "with");
        let (left, columns) = block(field(op, "left"), with, log)?;
        let (right, other) = block(field(op, "right"), with, log)?;
        if columns.iter().map(|c| c.1).ne(other.iter().map(|c| c.1)) {
            return Err(unsupported("union types"));
        }
        let mode = if flag(op, "all") { "ALL" } else { "DISTINCT" };
        let mut sql = format!("SELECT * FROM (({left}) UNION {mode} ({right})) AS `combined`");
        if !field(op, "order_by").is_null() {
            sql.push_str(&order_all(field(op, "order_by"), &columns)?);
        }
        return Ok((sql, columns));
    }
    block(node, &Value::Null, log)
}

fn order_all(order: &Value, columns: &Columns) -> Result<String, Refusal> {
    let order = understood(order, "order_by", &["all"])?;
    understood(field(order, "all"), "all", &[])?;
    let mut keys = Vec::new();
    for (name, _) in columns {
        keys.push(format!("{} ASC NULLS LAST", quoted(name)?));
    }
    Ok(format!(" ORDER BY {}", keys.join(", ")))
}

fn joined(node: &Value, input: &Input, source: &str) -> Result<(String, Columns), Refusal> {
    let select = understood(
        node,
        "select",
        &["with", "from", "joins", "expressions", "order_by"],
    )?;
    let [join] = list(select, "joins") else {
        return Err(unsupported("joins"));
    };
    let join = understood(
        join,
        "join",
        &[
            "kind",
            "this",
            "on",
            "use_outer_keyword",
            "use_inner_keyword",
        ],
    )?;
    let kind = match field(join, "kind").as_str() {
        Some("Inner") => "INNER",
        Some("Left") => "LEFT",
        _ => return Err(unsupported("join")),
    };
    let table = understood(&field(join, "this")["table"], "table", &["name", "alias"])?;
    let left = &input.scope;
    let right = identifier(field(table, "alias"))?;
    let relation = identifier(field(table, "name"))?;
    if !left
        .relation
        .as_ref()
        .is_some_and(|n| n.eq_ignore_ascii_case(&relation))
        || left
            .alias
            .as_ref()
            .is_none_or(|a| a.eq_ignore_ascii_case(&right))
    {
        return Err(unsupported("join source"));
    }
    let right = Scope {
        alias: Some(right),
        columns: left.columns.clone(),
        ..Scope::default()
    };
    let read = |col: &Value| {
        if col["column"]["table"].is_null() {
            return Err(unsupported("join qualifier"));
        }
        let (side, (name, ty)) = match typed_input::column(col, left, unsupported) {
            Ok(column) => ("src", column),
            Err(_) => ("rhs", typed_input::column(col, &right, unsupported)?),
        };
        Ok((side, name, *ty))
    };
    let eq = understood(&field(join, "on")["eq"], "eq", &["left", "right"])?;
    let (a, x, tx) = read(field(eq, "left"))?;
    let (b, y, ty) = read(field(eq, "right"))?;
    if a == b || tx != ty {
        return Err(unsupported("join key"));
    }
    let mut columns: Columns = Vec::new();
    let mut items = Vec::new();
    for item in list(select, "expressions") {
        let (col, alias) = if let Some(alias) = item.get("alias") {
            let alias = understood(alias, "alias", &["this", "alias"])?;
            (
                field(alias, "this"),
                Some(identifier(field(alias, "alias"))?),
            )
        } else {
            (item, None)
        };
        let (side, name, ty) = read(col)?;
        let output = alias.unwrap_or_else(|| name.clone());
        if columns.iter().any(|(n, _)| n.eq_ignore_ascii_case(&output)) {
            return Err(unsupported("duplicate result name"));
        }
        items.push(format!(
            "`{side}`.{} AS {}",
            quoted(name)?,
            quoted(&output)?
        ));
        columns.push((output, ty));
    }
    let mut sql = format!(
        "SELECT {} FROM {source} AS `src` {kind} ALL JOIN {source} AS `rhs` ON `{a}`.{} = `{b}`.{}",
        items.join(", "),
        quoted(x)?,
        quoted(y)?
    );
    if !field(select, "order_by").is_null() {
        sql.push_str(&order_all(field(select, "order_by"), &columns)?);
    }
    Ok((sql, columns))
}

fn block(
    node: &Value,
    inherited: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let select = understood(
        &node["select"],
        "select",
        &[
            "with",
            "from",
            "joins",
            "expressions",
            "where_clause",
            "group_by",
            "having",
            "distinct",
            "order_by",
            "limit",
            "offset",
        ],
    )?;
    let with = match (field(select, "with"), inherited) {
        (own, Value::Null) => own,
        (Value::Null, parent) => parent,
        _ => return Err(unsupported("nested with")),
    };
    let (input, from) = source(with, field(select, "from"), log)?;
    if !list(select, "joins").is_empty() {
        return joined(&node["select"], &input, &from);
    }
    let mut tail = if from.is_empty() {
        String::new()
    } else {
        format!(" FROM {from} AS `src`")
    };
    let group = field(select, "group_by");
    let key = if group.is_null() {
        None
    } else {
        let group = understood(group, "group_by", &["expressions"])?;
        let [node] = list(group, "expressions") else {
            return Err(unsupported("group_by"));
        };
        Some(&typed_input::column(node, &input.scope, unsupported)?.0)
    };
    let distinct = flag(select, "distinct");
    let mut columns: Columns = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut shadowed: Vec<String> = Vec::new();
    let mut aggregates = 0;
    for item in list(select, "expressions") {
        let (value, name) = if let Some(alias) = item.get("alias") {
            let alias = understood(alias, "alias", &["this", "alias"])?;
            (field(alias, "this"), identifier(field(alias, "alias"))?)
        } else {
            (
                item,
                typed_input::column(item, &input.scope, unsupported)?
                    .0
                    .clone(),
            )
        };
        if columns.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            return Err(unsupported("duplicate result name"));
        }
        if value.get("column").is_none()
            || !typed_input::column(value, &input.scope, unsupported)?
                .0
                .eq_ignore_ascii_case(&name)
        {
            shadowed.push(name.clone());
        }
        let (sql, ty) = if matches!(node_kind(value), Some(("function" | "aggregate_function", payload))
            if payload["name"].as_str().is_some_and(|n| matches!(n.to_ascii_lowercase().as_str(), "count" | "sum" | "min" | "max")))
        {
            aggregates += 1;
            aggregate(value, &input.scope, log, "")?
        } else if let Some(payload) = value.get("window_function") {
            if key.is_some() {
                return Err(unsupported("grouped window"));
            }
            window(payload, &input.scope, log)?
        } else {
            if let Some(key) = key
                && &typed_input::column(value, &input.scope, unsupported)?.0 != key
            {
                return Err(unsupported("group_by"));
            }
            scalar(value, &input, log)?
        };
        items.push(format!("{sql} AS {}", quoted(&name)?));
        columns.push((name, ty));
    }
    if key.is_none() && aggregates != 0 && aggregates != items.len() {
        return Err(unsupported("mixed aggregate"));
    }
    let filter = field(select, "where_clause");
    if !filter.is_null() {
        let filter = understood(filter, "where", &["this"])?;
        let sql = predicate(field(filter, "this"), &input, log)?;
        tail.push_str(&format!(" WHERE {sql}"));
    }
    if let Some(key) = key {
        if shadowed.iter().any(|n| n.eq_ignore_ascii_case(key)) {
            return Err(unsupported("shadowed group key"));
        }
        tail.push_str(&format!(" GROUP BY `src`.{}", quoted(key)?));
    }
    let having = field(select, "having");
    if !having.is_null() {
        if key.is_none() {
            return Err(unsupported("having"));
        }
        let clause = understood(having, "having", &["this"])?;
        let cmp = understood(&field(clause, "this")["gt"], "gt", &["left", "right"])?;
        let (sql, ty) = aggregate(field(cmp, "left"), &input.scope, log, "")?;
        let Some(Constant::Int(n)) = literal(field(cmp, "right"), log)?.constant else {
            return Err(unsupported("having"));
        };
        if !matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Hugeint)
            || i64::try_from(n).is_err()
        {
            return Err(unsupported("having"));
        }
        tail.push_str(&format!(" HAVING {sql} > {n}"));
    }
    let order = field(select, "order_by");
    if !order["all"].is_null() {
        tail.push_str(&order_all(order, &columns)?);
    } else if !order.is_null() {
        let order = understood(order, "order_by", &["expressions"])?;
        let mut keys: Vec<String> = Vec::new();
        let mut unique = false;
        for entry in list(order, "expressions") {
            let (name, sql) = order_key(entry, &input.scope)?;
            if shadowed.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                return Err(unsupported("shadowed order key"));
            }
            if let Some(group) = key
                && group != &name
            {
                return Err(unsupported("group order"));
            }
            if distinct && !columns.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                return Err(unsupported("distinct order"));
            }
            unique |= key.is_some()
                || input.scope.distinct.contains(&name)
                || (distinct && columns.len() == 1);
            keys.push(sql);
        }
        if !unique || (aggregates != 0 && key.is_none()) {
            return Err(unsupported("order_by"));
        }
        tail.push_str(&format!(" ORDER BY {}", keys.join(", ")));
    }
    for clause in ["limit", "offset"] {
        let bound = field(select, clause);
        if bound.is_null() {
            continue;
        }
        let bound = understood(bound, clause, &["this"])?;
        let Some(Constant::Int(n)) = literal(field(bound, "this"), log)?.constant else {
            return Err(unsupported(clause));
        };
        if !(0..=i128::from(i64::MAX)).contains(&n)
            || (order.is_null()
                && (aggregates == 0 || key.is_some())
                && input.scope.relation.is_some())
            || field(select, "limit").is_null()
        {
            return Err(unsupported(clause));
        }
        tail.push_str(&format!(" {} {n}", clause.to_ascii_uppercase()));
    }
    let qualifier = if distinct { "DISTINCT " } else { "" };
    Ok((
        format!("SELECT {qualifier}{}{tail}", items.join(", ")),
        columns,
    ))
}
