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
    AGGREGATE_RULE, CLICKHOUSE_DECIMAL_OPERAND_PRECISION, CLICKHOUSE_DECIMAL_PRECISION,
    MICROS_PER_DAY, QUERY_RULE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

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
    let name = match ty {
        DuckdbType::Signed { bits: 8 } => "Int8",
        DuckdbType::Signed { bits: 16 } => "Int16",
        DuckdbType::INTEGER => "Int32",
        DuckdbType::BIGINT => "Int64",
        DuckdbType::Decimal { precision, scale } if precision <= CLICKHOUSE_DECIMAL_PRECISION => {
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
    if !matches!(node_kind(inner), Some(("literal" | "null" | "boolean", _))) {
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
    value.sql = match (&value.constant, value.data_type) {
        (Some(Constant::Null), _) => "NULL".to_owned(),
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
    };
    Ok(value)
}

fn temporal_text(sql: &str) -> Result<&str, Refusal> {
    sql.strip_prefix("DATE '")
        .or_else(|| sql.strip_prefix("DATETIME '"))
        .and_then(|s| s.strip_suffix('\''))
        .filter(|s| *s >= "1900-01-01" && *s < "2300-01-01" && naive_instant(s).is_some())
        .ok_or_else(|| unsupported("calendar range"))
}

/// Day of year counts from January 1 because toDayOfYear reports 364 on the last Date32 day, 2299-12-31.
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

/// Timestamps compare by instant: fractional trailing zeroes change the spelling, not the order key.
fn unique_instants(rows: &[Vec<Emitted>], i: usize) -> Result<bool, Refusal> {
    let mut seen: BTreeSet<Option<i64>> = BTreeSet::new();
    for row in rows {
        let key = match &row[i].constant {
            Some(Constant::Temporal(sql)) => match naive_instant(temporal_text(sql)?) {
                Some(instant) => Some(instant),
                None => return Ok(false),
            },
            Some(Constant::Null) => None,
            _ => return Ok(false),
        };
        if !seen.insert(key) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The input columns whose rows hold no repeated value, so they can make an order total.
fn distinct(columns: &Columns, rows: &[Vec<Emitted>]) -> Result<Vec<String>, Refusal> {
    let mut distinct: Vec<String> = Vec::new();
    for (i, (column, ty)) in columns.iter().enumerate() {
        let unique = if *ty == DuckdbType::Timestamp {
            unique_instants(rows, i)?
        } else {
            let mut seen: BTreeSet<&String> = BTreeSet::new();
            rows.iter().all(|row| seen.insert(&row[i].sql))
        };
        if unique {
            distinct.push(column.clone());
        }
    }
    Ok(distinct)
}

fn source(with: &Value, from: &Value, log: &ProvenanceLog) -> Result<(Input, String), Refusal> {
    if with.is_null() && from.is_null() {
        return Ok((Input::default(), String::new()));
    }
    if with.is_null() {
        return Err(unsupported("from"));
    }
    let (name, columns, rows) = typed_input::input(with, log, literal, unsupported)?;
    let from = understood(from, "from", &["expressions"])?;
    let [table] = list(from, "expressions") else {
        return Err(unsupported("from"));
    };
    let table = understood(&table["table"], "table", &["name", "alias"])?;
    if !identifier(field(table, "name"))?.eq_ignore_ascii_case(&name) {
        return Err(unsupported("table"));
    }
    let alias = field(table, "alias");
    let alias = (!alias.is_null()).then(|| identifier(alias)).transpose()?;
    let distinct = distinct(&columns, &rows)?;
    let mut selects: Vec<String> = Vec::new();
    for row in &rows {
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
    let scope = Scope {
        relation: Some(name),
        alias,
        columns,
        distinct,
        ..Scope::default()
    };
    Ok((
        Input { scope, rows },
        format!(" FROM ({}) AS `src`", selects.join(" UNION ALL ")),
    ))
}

/// DuckDB binary arithmetic the writer converts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Arith {
    Add,
    Sub,
    Mul,
    IntDiv,
    Mod,
}

impl Arith {
    fn of(kind: &str) -> Option<Self> {
        match kind {
            "add" => Some(Self::Add),
            "sub" => Some(Self::Sub),
            "mul" => Some(Self::Mul),
            "operator" => Some(Self::IntDiv),
            "mod" => Some(Self::Mod),
            _ => None,
        }
    }
}

/// One arithmetic node with its operand trees and converted operands.
struct Operands<'a> {
    kind: &'a str,
    op: Arith,
    a: &'a Value,
    b: &'a Value,
    left: String,
    input: &'a Input,
    log: &'a ProvenanceLog,
}

impl Operands<'_> {
    fn pairs(&self) -> Result<Vec<(Constant, Constant)>, Refusal> {
        Ok(self
            .input
            .values(self.a, self.log)?
            .into_iter()
            .zip(self.input.values(self.b, self.log)?)
            .collect())
    }
}

/// A date or timestamp plus or minus a day-time interval, checked against the Date32 range.
fn shift_instant(ops: &Operands) -> Result<(String, DuckdbType), Refusal> {
    let interval = expression(
        ops.b,
        Site {
            scope: &Scope::default(),
            log: ops.log,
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
    let delta = if ops.op == Arith::Sub {
        -micros
    } else {
        micros
    };
    if i64::try_from(delta).is_err() {
        return Err(unsupported("interval range"));
    }
    for value in ops.input.values(ops.a, ops.log)? {
        if let Constant::Temporal(text) = value {
            let start =
                naive_instant(temporal_text(&text)?).ok_or_else(|| unsupported("timestamp"))?;
            let day = (i128::from(start) + delta).div_euclid(i128::from(MICROS_PER_DAY));
            if !(-25567..=120529).contains(&day) {
                return Err(unsupported("timestamp range"));
            }
        }
    }
    let stamp = typed(&ops.left, DuckdbType::Timestamp)?;
    Ok((
        format!("addMicroseconds({stamp}, {delta})"),
        DuckdbType::Timestamp,
    ))
}

/// A date plus or minus whole days, checked against the Date32 range.
fn shift_date(ops: &Operands, right: &str) -> Result<(String, DuckdbType), Refusal> {
    let add = ops.op == Arith::Add;
    for (day, delta) in ops.pairs()? {
        if let (Constant::Temporal(day), Constant::Int(delta)) = (day, delta) {
            let micros = naive_instant(temporal_text(&day)?).ok_or_else(|| unsupported("date"))?;
            let days = i128::from(micros / MICROS_PER_DAY) + if add { delta } else { -delta };
            if !(-25567..=120529).contains(&days) {
                return Err(unsupported("date range"));
            }
        }
    }
    let func = if add { "addDays" } else { "subtractDays" };
    Ok((format!("{func}({}, {right})", ops.left), DuckdbType::Date))
}

/// Decimal sums, differences and products, widened to Decimal128 since a sum can cross storage widths.
fn decimal(
    ops: &Operands,
    right: &str,
    precision: u8,
    scale: u8,
) -> Result<(String, DuckdbType), Refusal> {
    if precision > CLICKHOUSE_DECIMAL_OPERAND_PRECISION
        || !matches!(ops.op, Arith::Add | Arith::Sub | Arith::Mul)
    {
        return Err(unsupported(ops.kind));
    }
    let (op, width, places) = match ops.op {
        Arith::Add => ("plus", precision + 1, scale),
        Arith::Sub => ("minus", precision + 1, scale),
        _ => (
            "multiply",
            (2 * precision).min(CLICKHOUSE_DECIMAL_OPERAND_PRECISION),
            scale * 2,
        ),
    };
    if places > width {
        return Err(unsupported("decimal scale"));
    }
    if ops.op == Arith::Mul {
        for (x, y) in ops.pairs()? {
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
    let left = &ops.left;
    let sql = format!("{op}(toDecimal128({left}, {scale}), toDecimal128({right}, {scale}))");
    Ok((typed(&sql, result)?, result))
}

/// Integer arithmetic, refusing any overflow ClickHouse would wrap and any zero divisor, even beside NULL.
fn integer(ops: &Operands, right: &str, ty: DuckdbType) -> Result<(String, DuckdbType), Refusal> {
    let DuckdbType::Signed { bits } = ty else {
        return Err(unsupported(ops.kind));
    };
    let limit = 1_i128 << (bits - 1);
    for (x, y) in ops.pairs()? {
        if matches!(ops.op, Arith::IntDiv | Arith::Mod) && matches!(y, Constant::Int(0)) {
            return Err(unsupported("integer division"));
        }
        let (Constant::Int(x), Constant::Int(y)) = (x, y) else {
            continue;
        };
        let result = match ops.op {
            Arith::Add => x + y,
            Arith::Sub => x - y,
            Arith::Mul => x * y,
            _ if x == -limit && y == -1 => return Err(unsupported("integer division")),
            _ => x / y,
        };
        if !(-limit..limit).contains(&result) {
            return Err(unsupported("integer overflow"));
        }
    }
    let func = match ops.op {
        Arith::Add => "plus",
        Arith::Sub => "minus",
        Arith::Mul => "multiply",
        Arith::Mod => "modulo",
        Arith::IntDiv => "intDiv",
    };
    Ok((typed(&format!("{func}({}, {right})", ops.left), ty)?, ty))
}

fn arithmetic(
    kind: &str,
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let op = Arith::of(kind).ok_or_else(|| unsupported(kind))?;
    let (a, b) = if op == Arith::IntDiv {
        let pair = understood(payload, kind, &["this", "operator", "expression"])?;
        let var = understood(&field(pair, "operator")["var"], "var", &["this"])?;
        if !matches!(field(var, "this").as_str(), Some("//")) {
            return Err(unsupported(kind));
        }
        (field(pair, "this"), field(pair, "expression"))
    } else {
        let pair = understood(payload, kind, &["left", "right"])?;
        (field(pair, "left"), field(pair, "right"))
    };
    let (left, ty) = scalar(a, input, log)?;
    let shift = matches!(op, Arith::Add | Arith::Sub);
    let ops = Operands {
        kind,
        op,
        a,
        b,
        left,
        input,
        log,
    };
    if matches!(ty, DuckdbType::Date | DuckdbType::Timestamp)
        && shift
        && b.get("interval").is_some()
    {
        return shift_instant(&ops);
    }
    let (right, other) = scalar(b, input, log)?;
    if ty == DuckdbType::Date && other == DuckdbType::INTEGER && shift {
        return shift_date(&ops, &right);
    }
    if ty != other {
        return Err(unsupported(kind));
    }
    if let DuckdbType::Decimal { precision, scale } = ty {
        return decimal(&ops, &right, precision, scale);
    }
    integer(&ops, &right, ty)
}

/// A cast of an input column, with every input value checked against the target range.
fn cast(
    kind: &str,
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let lenient = matches!(kind, "try_cast");
    let node = understood(payload, kind, &["this", "to"])?;
    let arg = field(node, "this");
    let (sql, ty) = scalar(arg, input, log)?;
    if unit_type(field(node, "to")).is_some() {
        return Err(unsupported("timestamp precision"));
    }
    let dest = target_type(field(node, "to"))?;
    if dest == ty || (dest == DuckdbType::Varchar && matches!(ty, DuckdbType::Signed { .. })) {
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
            Constant::Text(s) if lenient && s.bytes().all(|b| b.is_ascii_alphabetic()) => {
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
    if lenient && ty == DuckdbType::Varchar {
        return Ok((format!("toInt{bits}OrNull({sql})"), dest));
    }
    Ok((typed(&sql, dest)?, dest))
}

/// A scalar function call over converted arguments.
fn call(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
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
    match (name.as_str(), args.as_slice()) {
        ("datepart" | "date_part", [_, (s, ty)]) => {
            let Some(Constant::Text(part)) = literal(&list(call, "args")[0], log)?.constant else {
                return Err(unsupported("date part"));
            };
            extract(&part, s, *ty)
        }
        (_, [(s, ty @ (DuckdbType::Date | DuckdbType::Timestamp))])
            if !matches!(name.as_str(), "dow" | "doy") =>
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
        ("substr" | "substring", [(s, ty), (start, DuckdbType::Signed { .. })]) if *ty == text => {
            let values = input.values(&list(call, "args")[1], log)?;
            if values
                .iter()
                .any(|c| matches!(c, Constant::Int(n) if !(-2147483647..=2147483647).contains(n)))
            {
                return Err(unsupported("substring range"));
            }
            Ok((
                format!("substringUTF8({s}, if({start} = 0, 1, {start}))"),
                text,
            ))
        }
        ("coalesce" | "ifnull", [(a, x), (b, y)]) if x == y => {
            Ok((format!("coalesce({a}, {b})"), *x))
        }
        ("length" | "char_length" | "character_length", [(s, ty)]) if *ty == text => {
            Ok((format!("toInt64(lengthUTF8({s}))"), DuckdbType::BIGINT))
        }
        ("starts_with" | "prefix" | "ends_with" | "suffix" | "contains", [(s, a), (p, b)])
            if *a == text && *b == text =>
        {
            let test = match name.as_str() {
                "starts_with" | "prefix" => format!("startsWith({s}, {p})"),
                "ends_with" | "suffix" => format!("endsWith({s}, {p})"),
                _ => format!("position({s}, {p}) > 0"),
            };
            Ok((format!("toBool({test})"), DuckdbType::Boolean))
        }
        _ => Err(unsupported(&name)),
    }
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
            return cast(kind, payload, input, log);
        }
        Some(("function", payload)) => return call(payload, input, log),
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

fn count(node: &Value, scope: &Scope, log: &ProvenanceLog) -> Result<String, Refusal> {
    let _rule = log.rule(AGGREGATE_RULE);
    let Some((kind @ ("function" | "aggregate_function"), payload)) = node_kind(node) else {
        return Err(unsupported("aggregate"));
    };
    let call = understood(payload, kind, &["name", "args", "set_quantifier"])?;
    let name = field(call, "name").as_str().unwrap_or_default();
    let [arg] = list(call, "args") else {
        return Err(unsupported(name));
    };
    if !name.eq_ignore_ascii_case("count")
        || !matches!(field(call, "set_quantifier").as_str(), Some("none"))
    {
        return Err(unsupported(name));
    }
    let sql = if let Some(star) = arg.get("star") {
        understood(star, "star", &[])?;
        "*".to_owned()
    } else {
        let (name, _) = typed_input::column(arg, scope, unsupported)?;
        format!("`src`.{}", quoted(name)?)
    };
    Ok(format!("toInt64(count({sql}))"))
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
            "order_by",
            "limit",
            "offset",
        ],
    )?;
    let (input, mut tail) = source(field(select, "with"), field(select, "from"), log)?;
    let mut columns: Columns = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut shadowed: Vec<String> = Vec::new();
    let mut counts = 0;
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
            if payload["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("count")))
        {
            counts += 1;
            (count(value, &input.scope, log)?, DuckdbType::BIGINT)
        } else {
            scalar(value, &input, log)?
        };
        items.push(format!("{sql} AS {}", quoted(&name)?));
        columns.push((name, ty));
    }
    if counts != 0 && counts != items.len() {
        return Err(unsupported("mixed aggregate"));
    }
    let filter = field(select, "where_clause");
    if !filter.is_null() {
        let filter = understood(filter, "where", &["this"])?;
        let sql = predicate(field(filter, "this"), &input, log)?;
        tail.push_str(&format!(" WHERE {sql}"));
    }
    let order = field(select, "order_by");
    if !order.is_null() {
        let order = understood(order, "order_by", &["expressions"])?;
        let mut keys: Vec<String> = Vec::new();
        let mut unique = false;
        for entry in list(order, "expressions") {
            let key = understood(entry, "ordered", &["this", "desc", "nulls_first"])?;
            let (name, _) = typed_input::column(field(key, "this"), &input.scope, unsupported)?;
            if shadowed.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                return Err(unsupported("shadowed order key"));
            }
            unique |= input.scope.distinct.contains(name);
            let direction = if flag(key, "desc") { "DESC" } else { "ASC" };
            let nulls = if flag(key, "nulls_first") {
                "FIRST"
            } else {
                "LAST"
            };
            keys.push(format!("`src`.{} {direction} NULLS {nulls}", quoted(name)?));
        }
        if !unique || counts != 0 {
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
            || (order.is_null() && counts == 0 && input.scope.relation.is_some())
            || field(select, "limit").is_null()
        {
            return Err(unsupported(clause));
        }
        tail.push_str(&format!(" {} {n}", clause.to_ascii_uppercase()));
    }
    Ok((format!("SELECT {}{tail}", items.join(", ")), columns))
}
