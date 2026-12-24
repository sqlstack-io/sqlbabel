//! Closed DuckDB queries. Type every input before UNION ALL and prove the order from its rows.

use std::collections::BTreeSet;
use std::num::FpCategory;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::temporal::{naive_instant, unit_type};
use crate::duckdb::conversion::_helpers::queries::clickhouse_aggregates::{
    AGGREGATES, aggregate, window, within_group,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_blobs::blob_call;
use crate::duckdb::conversion::_helpers::queries::clickhouse_casts::{list_cast, text_cast};
use crate::duckdb::conversion::_helpers::queries::clickhouse_dates::{
    at_time_zone, boundaries, calendar_name, epoch_ms, extract, formatted, interval_cell,
    interval_part, last_day, parsed, shifted, truncated, utc_text,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_effects::node_limit;
use crate::duckdb::conversion::_helpers::queries::clickhouse_json::{json_call, json_read};
use crate::duckdb::conversion::_helpers::queries::clickhouse_lambdas::{
    comprehension, lambda_call,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_lists::{list_call, list_slice};
use crate::duckdb::conversion::_helpers::queries::clickhouse_numeric::{
    float_arithmetic, numeric_call, numeric_cast, numeric_operator, wider,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_series::constant_rows;
use crate::duckdb::conversion::_helpers::queries::clickhouse_text::{
    quoted_text,
    like_operator, nocase, text_call, text_operator, text_subscript, ungraphemed,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_times::{
    clock_text, time_diff, time_part, time_shift,
};
use crate::duckdb::conversion::_helpers::queries::typed_input;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::duckdb::conversion::_helpers::support::text::decimal_text;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, refused, understood,
};
use crate::duckdb::conversion::constants::{
    CLICKHOUSE_DECIMAL_OPERAND_PRECISION, CLICKHOUSE_DECIMAL_PRECISION, CLICKHOUSE_JOIN_SETTINGS,
    CLICKHOUSE_PRECISE_FLOATS, CLICKHOUSE_TEXT_DOUBLE, CUSTOM_FIELD, DUCKDB_STATE_FUNCTIONS,
    DUCKDB_STATE_REASON, MICROS_PER_DAY, QUERY_RULE, TRY_STRPTIME_FUNCTION,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Element, Emitted};

pub(crate) fn unsupported(kind: &str) -> Refusal {
    refused(
        kind,
        format!("no typed ClickHouse conversion for this DuckDB {kind}"),
    )
}

pub(crate) fn quoted(name: &str) -> Result<String, Refusal> {
    if name.is_empty() || name.chars().any(char::is_control) || name.contains(['\\', '.']) {
        return Err(unsupported("identifier"));
    }
    Ok(format!("`{}`", name.replace('`', "``")))
}

/// ClickHouse has no nullable array, so a list column holds only non-NULL lists.
pub(crate) fn typed(value: &str, ty: DuckdbType) -> Result<String, Refusal> {
    if let DuckdbType::List(element) | DuckdbType::Array { element, .. } = ty {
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
        DuckdbType::Double => "Float64",
        DuckdbType::Decimal { precision, scale } if precision <= CLICKHOUSE_DECIMAL_PRECISION => {
            return Ok(format!(
                "CAST({value} AS Nullable(Decimal({precision}, {scale})))"
            ));
        }
        DuckdbType::Unsigned { bits } => {
            return Ok(format!("CAST({value} AS Nullable(UInt{bits}))"));
        }
        DuckdbType::Hugeint => "Int128",
        DuckdbType::Uuid => "UUID",
        DuckdbType::Time => "Time64(6)",
        DuckdbType::Boolean => "Bool",
        DuckdbType::Date => "Date32",
        DuckdbType::Timestamp => "DateTime64(6, 'UTC')",
        DuckdbType::TimestampTz => "DateTime64(6, 'Etc/UTC')",
        DuckdbType::Varchar | DuckdbType::Json | DuckdbType::Blob => "String",
        _ => return Err(unsupported("type")),
    };
    Ok(format!("CAST({value} AS Nullable({name}))"))
}

pub(crate) fn literal(node: &Value, log: &ProvenanceLog) -> Result<Emitted, Refusal> {
    let mut inner = node;
    while let Some(("cast" | "paren" | "neg", payload)) = node_kind(inner) {
        if unit_type(&payload["to"]).is_some() {
            return Err(unsupported("timestamp precision"));
        }
        inner = &payload["this"];
    }
    if !matches!(
        node_kind(inner),
        Some((
            "literal" | "null" | "boolean" | "array" | "struct" | "interval",
            _
        ))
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
        (Some(Constant::Struct(known)), DuckdbType::Struct) => tuple(known)?,
        (Some(Constant::List(items)), DuckdbType::List(element))
        | (Some(Constant::List(items)), DuckdbType::Array { element, .. }) => {
            if let DuckdbType::Array { size, .. } = ty
                && items.len() != size as usize
            {
                return Err(unsupported("array size"));
            }
            let element = element.get();
            if items
                .iter()
                .any(|item| matches!(item, Constant::Double(x) if x.classify() == FpCategory::Zero && x.is_sign_negative()))
            {
                return Err(unsupported("negative zero list"));
            }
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
        (Some(Constant::Double(n)), DuckdbType::Double) if n.is_finite() && !n.is_subnormal() => {
            format!("{n:?}")
        }
        (Some(Constant::Double(n)), DuckdbType::Double) if !n.is_finite() => {
            let sign = if n.is_sign_negative() { "-" } else { "" };
            let name = if n.is_nan() { "nan" } else { "inf" };
            format!("{sign}{name}")
        }
        (Some(Constant::Bool(b)), DuckdbType::Boolean) => b.to_string(),
        (Some(span @ Constant::Interval(_)), DuckdbType::Interval) => interval_cell(span)?,
        (Some(Constant::Temporal(sql)), DuckdbType::TimestampTz) => format!("'{}'", utc_text(sql)?),
        (Some(Constant::Temporal(sql)), DuckdbType::Time) => {
            let text = sql
                .strip_prefix("TIME '")
                .and_then(|s| s.strip_suffix('\''))
                .filter(|s| clock_text(s))
                .ok_or_else(|| unsupported("time"))?;
            format!("'{text}'")
        }
        (Some(Constant::Temporal(sql)), DuckdbType::Date | DuckdbType::Timestamp) => {
            let text = temporal_text(sql)?;
            format!("'{text}'")
        }
        (Some(Constant::Text(s)), DuckdbType::Varchar | DuckdbType::Json) if !s.contains('\0') => {
            format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
        }
        (Some(Constant::Bytes(bytes)), DuckdbType::Blob) => bytes_literal(bytes),
        _ => return Err(unsupported("literal")),
    })
}

/// A BLOB as ClickHouse SQL: printable ASCII as a string literal, other bytes through `unhex`, since a ClickHouse literal must read as UTF-8.
fn bytes_literal(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) if bytes.iter().all(|b| (b' '..=b'~').contains(b)) => quoted_text(text),
        _ => {
            let digits: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
            format!("unhex('{digits}')")
        }
    }
}

pub(crate) fn temporal_text(sql: &str) -> Result<&str, Refusal> {
    sql.strip_prefix("DATE '")
        .or_else(|| sql.strip_prefix("DATETIME '"))
        .and_then(|s| s.strip_suffix('\''))
        .filter(|s| *s >= "1900-01-01" && *s < "2300-01-01" && naive_instant(s).is_some())
        .ok_or_else(|| unsupported("calendar range"))
}

/// A column of `scope`, refused when it is an INTERVAL, which only interval arithmetic and parts read from its tuple.
pub(crate) fn column_of<'a>(
    node: &Value,
    scope: &'a Scope,
    refuse: fn(&str) -> Refusal,
) -> Result<&'a (String, DuckdbType), Refusal> {
    let column = typed_input::column(node, scope, refuse)?;
    if column.1 == DuckdbType::Interval {
        return Err(refuse("interval value"));
    }
    Ok(column)
}

/// The months, days and microseconds of an INTERVAL input column, read from its tuple.
fn interval_column(node: &Value, input: &Input) -> Result<Option<[String; 3]>, Refusal> {
    if node.get("column").is_none() {
        return Ok(None);
    }
    let Ok((name, DuckdbType::Interval)) = typed_input::column(node, &input.scope, unsupported)
    else {
        return Ok(None);
    };
    let column = input.column_sql(name)?;
    Ok(Some(
        [1, 2, 3].map(|i| format!("tupleElement({column}, {i})")),
    ))
}

#[derive(Default)]
pub(crate) struct Input {
    pub(crate) scope: Scope,
    pub(crate) rows: Vec<Vec<Emitted>>,
    /// Each STRUCT column's fields, the same in every row.
    pub(crate) records: Vec<(String, Vec<(String, DuckdbType)>)>,
    /// Columns read unqualified, as in a statement on a table, which ClickHouse mutations name without an alias.
    pub(crate) bare: bool,
}

impl Input {
    /// A column as this input reads it.
    pub(crate) fn column_sql(&self, name: &str) -> Result<String, Refusal> {
        let column = quoted(name)?;
        Ok(if self.bare {
            column
        } else {
            format!("`src`.{column}")
        })
    }

    pub(crate) fn values(
        &self,
        node: &Value,
        log: &ProvenanceLog,
    ) -> Result<Vec<Constant>, Refusal> {
        if node.get("column").is_none() {
            let value = literal(node, log)?
                .constant
                .ok_or_else(|| unsupported("literal"))?;
            return Ok(vec![value; self.rows.len().max(1)]);
        }
        if struct_read(node, self) {
            return self.fields(node);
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

    /// Each row's value of the STRUCT field `x.a` names, matched ignoring case as DuckDB does.
    fn fields(&self, node: &Value) -> Result<Vec<Constant>, Refusal> {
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

/// A STRUCT constant as a named, typed tuple; field names must be distinct ignoring case.
fn tuple(known: &[(String, DuckdbType, Constant)]) -> Result<String, Refusal> {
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

/// Whether a qualified column reads a field of a STRUCT input rather than naming a relation.
fn struct_read(node: &Value, input: &Input) -> bool {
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
fn struct_cell(
    value: &Emitted,
    column: &str,
) -> Result<(String, Vec<(String, DuckdbType)>), Refusal> {
    let Some(Constant::Struct(known)) = &value.constant else {
        return Err(unsupported("NULL struct"));
    };
    let fields: Vec<(String, DuckdbType)> = known.iter().map(|(n, t, _)| (n.clone(), *t)).collect();
    Ok((format!("{} AS {}", value.sql, quoted(column)?), fields))
}

fn source(with: &Value, from: &Value, log: &ProvenanceLog) -> Result<(Input, String), Refusal> {
    if with.is_null() && from.is_null() {
        return Ok((Input::default(), String::new()));
    }
    let from = understood(from, "from", &["expressions"])?;
    let [table] = list(from, "expressions") else {
        return Err(unsupported("from"));
    };
    let series;
    let table = match constant_rows(table, log)? {
        Some(rows) => {
            series = rows;
            &series
        }
        None => table,
    };
    if let Some(name) = from_function(table) {
        return Err(table_function_limit(name));
    }
    let derived;
    // A FROM subquery reads only itself, so an input it leaves unread changes nothing.
    let (with, alias) = if with.is_null() || table.get("subquery").is_some() {
        let Some(subquery) = table.get("subquery") else {
            return Err(unsupported("from"));
        };
        let sub = understood(subquery, "subquery", &["this", "alias", "column_aliases"])?;
        let (relation, columns) = values_names(sub);
        derived = serde_json::json!({"ctes":[{
            "alias": relation, "columns": columns, "this": field(sub, "this")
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
    let distinct = distinct(&columns, &rows)?;
    let mut selects: Vec<String> = Vec::new();
    let mut records: Vec<(String, Vec<(String, DuckdbType)>)> = Vec::new();
    for row in &rows {
        let mut cells: Vec<String> = Vec::new();
        for (value, (column, ty)) in row.iter().zip(&columns) {
            if matches!(ty, DuckdbType::List(_)) && matches!(value.constant, Some(Constant::Null)) {
                return Err(unsupported("NULL list"));
            }
            if *ty == DuckdbType::Struct {
                let (cell, fields) = struct_cell(value, column)?;
                match records.iter().find(|(c, _)| c == column) {
                    Some((_, seen)) if *seen != fields => return Err(unsupported("struct schema")),
                    Some(_) => {}
                    None => records.push((column.clone(), fields)),
                }
                cells.push(cell);
                continue;
            }
            if *ty == DuckdbType::Interval {
                let value = value
                    .constant
                    .as_ref()
                    .ok_or_else(|| unsupported("interval"))?;
                cells.push(format!("{} AS {}", interval_cell(value)?, quoted(column)?));
                continue;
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
        Input {
            scope,
            rows,
            records,
            bare: false,
        },
        format!("({})", selects.join(" UNION ALL ")),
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
    Div,
    Pow,
}

impl Arith {
    fn of(kind: &str) -> Option<Self> {
        match kind {
            "add" => Some(Self::Add),
            "sub" => Some(Self::Sub),
            "mul" => Some(Self::Mul),
            "operator" => Some(Self::IntDiv),
            "mod" => Some(Self::Mod),
            "div" => Some(Self::Div),
            _ => None,
        }
    }

    /// The operator a DuckDB arithmetic function applies; `divide` is `//`.
    fn function(name: &str) -> Option<Self> {
        match name {
            "add" => Some(Self::Add),
            "subtract" => Some(Self::Sub),
            "multiply" => Some(Self::Mul),
            "divide" => Some(Self::IntDiv),
            "pow" | "power" => Some(Self::Pow),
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
        let stamp = typed(&ops.left, DuckdbType::Timestamp)?;
        let parts = [span.months, span.days, span.micros].map(|n| n.to_string());
        let starts = ops.input.values(ops.a, ops.log)?;
        let pairs: Vec<_> = starts
            .into_iter()
            .map(|start| (start, Constant::Interval(span)))
            .collect();
        return shifted(&stamp, parts, &pairs, ops.op == Arith::Sub);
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
        Arith::IntDiv | Arith::Div | Arith::Pow => "intDiv",
    };
    Ok((typed(&format!("{func}({}, {right})", ops.left), ty)?, ty))
}

fn arithmetic(
    kind: &str,
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let mut op = Arith::of(kind).ok_or_else(|| unsupported(kind))?;
    let (a, b) = if op == Arith::IntDiv {
        let pair = understood(payload, kind, &["this", "operator", "expression"])?;
        let var = understood(&field(pair, "operator")["var"], "var", &["this"])?;
        op = match field(var, "this").as_str() {
            Some(arrow @ ("->" | "->>")) => {
                let nodes = [
                    field(pair, "this").clone(),
                    field(pair, "expression").clone(),
                ];
                let (j, ty) = scalar(&nodes[0], input, log)?;
                if ty != DuckdbType::Json {
                    return Err(unsupported("JSON operand"));
                }
                let name = match arrow {
                    "->" => "json_extract",
                    _ => "json_extract_string",
                };
                return json_read(name, (&j, &nodes), input, log);
            }
            Some("//") => Arith::IntDiv,
            Some("**" | "^") => Arith::Pow,
            Some(name @ ("@>" | "<@" | "&&" | "~*" | "!~*")) => {
                return named_operator(
                    name,
                    (field(pair, "this"), field(pair, "expression")),
                    input,
                    log,
                );
            }
            _ => return Err(unsupported(kind)),
        };
        (field(pair, "this"), field(pair, "expression"))
    } else {
        let pair = understood(payload, kind, &["left", "right"])?;
        (field(pair, "left"), field(pair, "right"))
    };
    binary((kind, op), (a, b), input, log)
}

/// DuckDB binary arithmetic of operands `a` and `b`, written as an operator or a function.
fn binary(
    (kind, op): (&str, Arith),
    (a, b): (&Value, &Value),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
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
    if ty == DuckdbType::Time
        && shift
        && let Some(parts) = interval_column(b, input)?
    {
        return time_shift(&ops.left, &parts, op == Arith::Sub);
    }
    if matches!(ty, DuckdbType::Date | DuckdbType::Timestamp) && shift {
        if let Some(parts) = interval_column(b, input)? {
            let stamp = typed(&ops.left, DuckdbType::Timestamp)?;
            return shifted(&stamp, parts, &ops.pairs()?, op == Arith::Sub);
        }
        if b.get("interval").is_some() {
            return shift_instant(&ops);
        }
    }
    let (right, other) = scalar(b, input, log)?;
    if ty == DuckdbType::Date && other == DuckdbType::INTEGER && shift {
        return shift_date(&ops, &right);
    }
    if matches!(op, Arith::Div | Arith::Pow)
        || ty == DuckdbType::Double
        || other == DuckdbType::Double
    {
        let func = match op {
            Arith::Add => "plus",
            Arith::Sub => "minus",
            Arith::Mul => "multiply",
            Arith::Div | Arith::IntDiv => "divide",
            Arith::Mod => "modulo",
            Arith::Pow => "pow",
        };
        return float_arithmetic(func, (&ops.left, ty), (&right, other), &ops.pairs()?);
    }
    if let DuckdbType::Decimal { precision, scale } = ty
        && ty == other
    {
        return decimal(&ops, &right, precision, scale);
    }
    let ty = wider(ty, other).ok_or_else(|| unsupported(kind))?;
    integer(&ops, &right, ty)
}

/// DuckDB's list containment and case-insensitive match operators, as the functions they stand for: `~*` matches part of the text ignoring case.
fn named_operator(
    name: &str,
    (a, b): (&Value, &Value),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let insensitive = serde_json::json!({"literal": {"literal_type": "string", "value": "i"}});
    let (function, args) = match name {
        "@>" => ("list_has_all", vec![a, b]),
        "<@" => ("list_has_all", vec![b, a]),
        "&&" => ("list_has_any", vec![a, b]),
        _ => ("regexp_matches", vec![a, b, &insensitive]),
    };
    let node =
        serde_json::json!({"function": {"name": function, "args": args, "set_quantifier": "none"}});
    let (sql, ty) = scalar(&node, input, log)?;
    if name == "!~*" {
        return Ok((typed(&format!("not({sql})"), ty)?, ty));
    }
    Ok((sql, ty))
}

/// The relation and column names of a FROM subquery: those it is given, or for a bare VALUES list DuckDB's `valueslist` and `col0`, `col1` and on.
fn values_names(sub: &Payload) -> (Value, Value) {
    let alias = field(sub, "alias").clone();
    let columns = Value::Array(list(sub, "column_aliases").to_vec());
    let width = field(sub, "this")["values"]["expressions"][0]["expressions"]
        .as_array()
        .map_or(0, Vec::len);
    let name = |text: String| serde_json::json!({"name": text, "quoted": false});
    match (
        alias.is_null(),
        list(sub, "column_aliases").is_empty(),
        width,
    ) {
        (true, true, 1..) => (
            name("valueslist".to_owned()),
            Value::Array((0..width).map(|i| name(format!("col{i}"))).collect()),
        ),
        _ => (alias, columns),
    }
}

/// The name of a table function read in `FROM`, bare or under an alias.
fn from_function(item: &Value) -> Option<&str> {
    match node_kind(item)? {
        ("function", call) => call["name"].as_str(),
        ("alias" | "lateral", aliased) => from_function(&aliased["this"]),
        _ => None,
    }
}

/// Why the writer refuses table function `name`: DuckDB's catalog, settings, logs and file readers read DuckDB's own state, which ClickHouse has no counterpart for.
fn table_function_limit(name: &str) -> Refusal {
    let name = name.to_ascii_lowercase();
    let catalog = ["duckdb_", "pragma_", "parquet_", "read_"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        || DUCKDB_STATE_FUNCTIONS.contains(&name.as_str());
    match catalog {
        true => refused("table_function", DUCKDB_STATE_REASON.to_owned()),
        false => unsupported("table function"),
    }
}

/// A cast of a computed value, whose values are unknown, so only a cast that keeps every value or raises where DuckDB raises converts: an integer narrowed by ClickHouse's raising `accurateCast`, and a UUID's lowercase text.
fn computed_cast(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let node = understood(payload, "cast", &["this", "to"])?;
    if unit_type(field(node, "to")).is_some() {
        return Err(unsupported("timestamp precision"));
    }
    let (sql, ty) = scalar(field(node, "this"), input, log)?;
    let dest = target_type(field(node, "to"))?;
    let sql = match (ty, dest) {
        _ if ty == dest => sql,
        (DuckdbType::Signed { .. } | DuckdbType::Unsigned { .. }, DuckdbType::Signed { bits }) => {
            format!("accurateCast({sql}, 'Nullable(Int{bits})')")
        }
        (DuckdbType::Uuid, DuckdbType::Varchar) => format!("toString({sql})"),
        _ => return Err(unsupported("cast")),
    };
    Ok((typed(&sql, dest)?, dest))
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
    if let Some(converted) = numeric_cast((&sql, ty), dest, &input.values(arg, log)?)? {
        return Ok(converted);
    }
    if let Some(converted) = list_cast(&sql, (ty, dest), &input.values(arg, log)?)? {
        return Ok(converted);
    }
    if ty == DuckdbType::Blob && dest == DuckdbType::Varchar {
        return Err(unsupported("BLOB to text cast"));
    }
    if ty == DuckdbType::Varchar
        && let Some(converted) = text_cast(&sql, dest, &input.values(arg, log)?, lenient)?
    {
        return Ok(converted);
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
    let name = ungraphemed(name, list(call, "args").first(), input, log)?;
    if matches!(name.as_str(), "struct_extract")
        && let [record, index] = list(call, "args")
        && let Some(read) = row_field(record, index, input, log)?
    {
        return Ok(read);
    }
    if matches!(name.as_str(), "struct_extract")
        && let [record, key] = list(call, "args")
        && record.get("column").is_some()
        && let Some(Constant::Text(key)) = literal(key, log)?.constant
    {
        let (column, ty) = column_of(record, &input.scope, unsupported)?;
        if *ty != DuckdbType::Struct {
            return Err(unsupported("struct_extract"));
        }
        return member(input, column, &key);
    }
    if let (Some(op), [a, b]) = (Arith::function(&name), list(call, "args")) {
        return binary((&name, op), (a, b), input, log);
    }
    if let Some(converted) = lambda_call(&name, list(call, "args"), input, log) {
        return converted;
    }
    if list(call, "args").first().is_some_and(is_map) {
        return map_call(&name, list(call, "args"), input, log);
    }
    if let [.., last] = list(call, "args")
        && let Some(parts) = interval_column(last, input)?
    {
        return match (name.as_str(), list(call, "args")) {
            ("date_part" | "datepart", [part, _]) => {
                let Some(Constant::Text(part)) = literal(part, log)?.constant else {
                    return Err(unsupported("date part"));
                };
                interval_part(&part, &parts)
            }
            ("epoch", [_]) => interval_part("epoch", &parts),
            _ => Err(unsupported(&name)),
        };
    }
    let args = list(call, "args")
        .iter()
        .map(|arg| scalar(arg, input, log))
        .collect::<Result<Vec<_>, _>>()?;
    let text = DuckdbType::Varchar;
    match (name.as_str(), args.as_slice()) {
        (
            "strftime",
            [
                (s, ty @ (DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz)),
                _,
            ],
        ) => {
            let Some(Constant::Text(format)) = literal(&list(call, "args")[1], log)?.constant
            else {
                return Err(unsupported("strftime"));
            };
            formatted(&format, s, *ty)
        }
        ("strptime" | "try_strptime", [(s, DuckdbType::Varchar), _]) => {
            let formats: Vec<String> = match literal(&list(call, "args")[1], log)?.constant {
                Some(Constant::Text(format)) => vec![format],
                Some(Constant::List(items)) => items
                    .into_iter()
                    .map(|item| match item {
                        Constant::Text(format) => Ok(format),
                        _ => Err(unsupported(&name)),
                    })
                    .collect::<Result<_, _>>()?,
                _ => return Err(unsupported(&name)),
            };
            let values = input
                .values(&list(call, "args")[0], log)?
                .into_iter()
                .map(|value| match value {
                    Constant::Text(text) => Ok(Some(text)),
                    Constant::Null => Ok(None),
                    _ => Err(unsupported(&name)),
                })
                .collect::<Result<Vec<_>, _>>()?;
            parsed(s, &formats, &values, name == TRY_STRPTIME_FUNCTION)
        }
        (
            "datepart" | "date_part" | "date_diff" | "datediff" | "date_sub" | "datesub",
            [_, (a, DuckdbType::Time), rest @ ..],
        ) => {
            let Some(Constant::Text(part)) = literal(&list(call, "args")[0], log)?.constant else {
                return Err(unsupported("date part"));
            };
            match (name.as_str(), rest) {
                ("datepart" | "date_part", []) => time_part(&part, a),
                ("date_diff" | "datediff", [(b, DuckdbType::Time)]) => {
                    time_diff(&part, (a, b), false)
                }
                ("date_sub" | "datesub", [(b, DuckdbType::Time)]) => time_diff(&part, (a, b), true),
                _ => Err(unsupported(&name)),
            }
        }
        ("datepart" | "date_part", [_, (s, ty)]) => {
            let Some(Constant::Text(part)) = literal(&list(call, "args")[0], log)?.constant else {
                return Err(unsupported("date part"));
            };
            extract(&part, s, *ty)
        }
        (
            "date_trunc" | "datetrunc" | "date_diff" | "datediff",
            [
                _,
                (a, x @ (DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz)),
                rest @ ..,
            ],
        ) => {
            let Some(Constant::Text(part)) = literal(&list(call, "args")[0], log)?.constant else {
                return Err(unsupported("date part"));
            };
            match rest {
                [] => truncated(&part, a, *x),
                [(b, y)] if y == x => boundaries(&part, (a, b), *x),
                _ => Err(unsupported(&name)),
            }
        }
        ("dayname", [(s, DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz)]) => {
            Ok(calendar_name("weekday", s))
        }
        (
            "monthname",
            [(s, DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz)],
        ) => Ok(calendar_name("month", s)),
        ("last_day", [(s, DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz)]) => {
            Ok(last_day(s))
        }
        ("epoch_us", [(s, DuckdbType::Timestamp | DuckdbType::TimestampTz)]) => {
            Ok((format!("toUnixTimestamp64Micro({s})"), DuckdbType::BIGINT))
        }
        ("epoch_ms", [(s, DuckdbType::Timestamp | DuckdbType::TimestampTz)]) => Ok(epoch_ms(s)),
        (_, [(s, ty @ (DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz))])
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
        (
            "json_extract" | "json_extract_string" | "json_extract_path" | "json_extract_path_text",
            [(j, DuckdbType::Json), (_, DuckdbType::Varchar)],
        ) => {
            let read = if name.ends_with("string") || name.ends_with("text") {
                "json_extract_string"
            } else {
                "json_extract"
            };
            json_read(read, (j, list(call, "args")), input, log)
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
        ) => element_at((s, *element), (i, &list(call, "args")[1]), input, log),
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
        _ if let Some(converted) = json_call(&name, (&args, list(call, "args")), input, log)? => {
            Ok(converted)
        }
        _ => match numeric_call(&name, (&args, list(call, "args")), input, log)?.map_or_else(
            || list_call(&name, (&args, list(call, "args")), input, log),
            |c| Ok(Some(c)),
        )? {
            Some(converted) => Ok(converted),
            None => match blob_call(&name, (&args, list(call, "args")), input, log)? {
                Some(converted) => Ok(converted),
                None => text_call(&name, (&args, list(call, "args")), input, log)?
                    .ok_or_else(|| unsupported(&name)),
            },
        },
    }
}

/// `x[i]` and `x[a:b:c]`: a STRUCT field, a map value, a text character or slice, a list element, or a list slice.
fn subscript(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let node = understood(payload, "subscript", &["this", "index"])?;
    if let Some(("slice", slice)) = node_kind(field(node, "index")) {
        let slice = understood(slice, "slice", &["this", "expression", "step", "end_dash"])?;
        let bound = |name: &str| Some(field(slice, name)).filter(|b| !b.is_null());
        let list = scalar(field(node, "this"), input, log)?;
        return list_slice(
            (&list.0, list.1),
            (bound("this"), bound("expression"), bound("step")),
            log,
        );
    }
    if let Some(read) = row_field(field(node, "this"), field(node, "index"), input, log)? {
        return Ok(read);
    }
    if field(node, "this").get("column").is_some()
        && let (column, DuckdbType::Struct) =
            column_of(field(node, "this"), &input.scope, unsupported)?
    {
        let Some(Constant::Text(key)) = literal(field(node, "index"), log)?.constant else {
            return Err(unsupported("subscript"));
        };
        return member(input, column, &key);
    }
    if is_map(field(node, "this")) {
        let (m, ty) = map_value(field(node, "this"), input, log)?;
        let key = text_key(field(node, "index"), log)?;
        return Ok((typed(&format!("{m}[{key}]"), ty)?, ty));
    }
    let (s, ty) = scalar(field(node, "this"), input, log)?;
    if ty == DuckdbType::Varchar {
        return text_subscript(&s, field(node, "index"), log);
    }
    let (i, index) = scalar(field(node, "index"), input, log)?;
    match (ty, index) {
        (DuckdbType::List(element), DuckdbType::Signed { .. }) => {
            element_at((&s, element), (&i, field(node, "index")), input, log)
        }
        _ => Err(unsupported("subscript")),
    }
}

/// One scalar expression; `x.a` reads a STRUCT field only where no relation is named `x`.
pub(crate) fn scalar(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if let Some(column) = node.get("column")
        && !column["table"].is_null()
    {
        let record = identifier(&column["table"])?;
        let field_name = identifier(&column["name"])?;
        if let Some((column, _)) = input
            .records
            .iter()
            .find(|(c, _)| c.eq_ignore_ascii_case(&record))
        {
            if [&input.scope.alias, &input.scope.relation]
                .iter()
                .any(|n| n.as_ref().is_some_and(|n| n.eq_ignore_ascii_case(&record)))
            {
                return Err(unsupported("struct qualifier"));
            }
            return member(input, column, &field_name);
        }
    }
    if node.get("column").is_some() {
        let (name, ty) = column_of(node, &input.scope, unsupported)?;
        return Ok((input.column_sql(name)?, *ty));
    }
    match node_kind(node) {
        Some((kind @ ("add" | "sub" | "mul" | "operator" | "mod" | "div"), payload)) => {
            return arithmetic(kind, payload, input, log);
        }
        Some((
            kind @ ("pos"
            | "bitwise_not"
            | "bitwise_and"
            | "bitwise_or"
            | "bitwise_left_shift"
            | "bitwise_right_shift"),
            payload,
        )) => return numeric_operator(kind, payload, input, log),
        Some(("neg", payload)) if literal(node, log).is_err() => {
            return numeric_operator("neg", payload, input, log);
        }
        Some((
            "and" | "or" | "not" | "eq" | "neq" | "lt" | "lte" | "gt" | "gte" | "between"
            | "null_safe_eq" | "null_safe_neq" | "in",
            _,
        )) => {
            let sql = predicate(node, input, log)?;
            return Ok((format!("toBool({sql})"), DuckdbType::Boolean));
        }
        Some(("subscript", payload)) => return subscript(payload, input, log),
        Some(("array_slice", payload))
            if matches!(
                scalar(&payload["this"], input, log),
                Ok((_, DuckdbType::List(_)))
            ) =>
        {
            let node = understood(payload, "array_slice", &["this", "start", "end"])?;
            let bound = |name: &str| Some(field(node, name)).filter(|b| !b.is_null());
            let list = scalar(field(node, "this"), input, log)?;
            return list_slice((&list.0, list.1), (bound("start"), bound("end"), None), log);
        }
        Some((kind @ ("concat" | "array_slice" | "similar_to" | "glob"), payload)) => {
            return text_operator(kind, payload, input, log);
        }
        Some((kind @ ("like" | "i_like"), payload)) => {
            return like_operator(kind, payload, input, log);
        }
        Some(("j_s_o_n_extract", payload)) => {
            let node = understood(payload, "j_s_o_n_extract", &["this", "expression"])?;
            let nodes = [
                field(node, "this").clone(),
                field(node, "expression").clone(),
            ];
            let (j, ty) = scalar(&nodes[0], input, log)?;
            if ty != DuckdbType::Json {
                return Err(unsupported("JSON operand"));
            }
            return json_read("json_extract", (&j, &nodes), input, log);
        }
        Some(("paren", payload)) => {
            let inner = understood(payload, "paren", &["this"])?;
            return scalar(field(inner, "this"), input, log);
        }
        Some(("extract", payload)) => {
            let node = understood(payload, "extract", &["field", "this"])?;
            let key = field(node, "field");
            let part = key
                .as_str()
                .or_else(|| key[CUSTOM_FIELD].as_str())
                .ok_or_else(|| unsupported("extract"))?;
            if let Some(parts) = interval_column(field(node, "this"), input)? {
                return interval_part(part, &parts);
            }
            let (sql, ty) = scalar(field(node, "this"), input, log)?;
            if ty == DuckdbType::Time {
                return time_part(part, &sql);
            }
            return extract(part, &sql, ty);
        }
        Some((kind @ ("cast" | "try_cast"), payload))
            if payload["this"].get("column").is_some() =>
        {
            return cast(kind, payload, input, log);
        }
        Some(("cast", payload)) if literal(&payload["this"], log).is_err() => {
            return computed_cast(payload, input, log);
        }
        Some(("function", payload)) => return call(payload, input, log),
        Some(("at_time_zone", payload)) => return at_time_zone(payload, input, log),
        Some(("comprehension", payload)) => return comprehension(payload, input, log),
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

/// Field `index` (from 1) of `row(...)` over bare columns is that column; DuckDB binds the index, so it must be a literal in range.
fn row_field(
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
fn member(input: &Input, column: &str, name: &str) -> Result<(String, DuckdbType), Refusal> {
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

/// Whether a node builds a DuckDB map, possibly in parentheses.
fn is_map(node: &Value) -> bool {
    match node_kind(node) {
        Some(("paren", payload)) => is_map(&payload["this"]),
        Some(("map", _)) => true,
        Some(("function", payload)) => matches!(
            payload["name"]
                .as_str()
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("map" | "map_from_entries" | "map_concat")
        ),
        _ => false,
    }
}

/// A non-NULL text literal, as a ClickHouse string literal.
fn text_key(node: &Value, log: &ProvenanceLog) -> Result<String, Refusal> {
    let value = literal(node, log)?;
    if !matches!(value.constant, Some(Constant::Text(_))) {
        return Err(unsupported("map key"));
    }
    Ok(value.sql)
}

/// The key and value nodes of a map literal, `map(keys, values)` or `map_from_entries(rows)`.
fn map_pairs<'a>(node: &'a Value, name: &str) -> Result<Vec<(&'a Value, &'a Value)>, Refusal> {
    let items = |node: &'a Value| -> Result<&'a [Value], Refusal> {
        Ok(list(
            understood(&node["array"], "array", &["expressions"])?,
            "expressions",
        ))
    };
    if let Some(map) = node.get("map") {
        let fields = understood(map, "map", &["keys", "values"])?;
        if list(fields, "keys").len() != list(fields, "values").len() {
            return Err(unsupported("map"));
        }
        return Ok(list(fields, "keys")
            .iter()
            .zip(list(fields, "values"))
            .collect());
    }
    let call = understood(
        &node["function"],
        "function",
        &["name", "args", "set_quantifier"],
    )?;
    match (name, list(call, "args")) {
        ("map", [keys, values]) if items(keys)?.len() == items(values)?.len() => {
            Ok(items(keys)?.iter().zip(items(values)?).collect())
        }
        ("map_from_entries", [rows]) => {
            let mut pairs: Vec<(&Value, &Value)> = Vec::new();
            for row in items(rows)? {
                let tuple = understood(&row["tuple"], "tuple", &["expressions"])?;
                let [key, value] = list(tuple, "expressions") else {
                    return Err(unsupported("map entry"));
                };
                pairs.push((key, value));
            }
            Ok(pairs)
        }
        _ => Err(unsupported("map")),
    }
}

/// A DuckDB map of unique text keys over one scalar value type, as a ClickHouse Map of Nullable values.
fn map_value(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if let Some(("paren", payload)) = node_kind(node) {
        return map_value(&payload["this"], input, log);
    }
    let name = node["function"]["name"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if matches!(name.as_str(), "map_concat") {
        let call = understood(
            &node["function"],
            "function",
            &["name", "args", "set_quantifier"],
        )?;
        let [a, b] = list(call, "args") else {
            return Err(unsupported("map_concat"));
        };
        let (left, x) = map_value(a, input, log)?;
        let (right, y) = map_value(b, input, log)?;
        if x != y {
            return Err(unsupported("map_concat"));
        }
        return Ok((format!("mapUpdate({left}, {right})"), x));
    }
    let pairs = map_pairs(node, &name)?;
    let mut keys: Vec<String> = Vec::new();
    let mut cells: Vec<String> = Vec::new();
    let mut value_type: Option<DuckdbType> = None;
    for (key, value) in pairs {
        let key = text_key(key, log)?;
        let (sql, ty) = scalar(value, input, log)?;
        if keys.contains(&key)
            || matches!(ty, DuckdbType::List(_) | DuckdbType::Struct)
            || value_type.is_some_and(|t| t != ty)
        {
            return Err(unsupported("map"));
        }
        value_type = Some(ty);
        cells.push(format!("{key}, {}", typed(&sql, ty)?));
        keys.push(key);
    }
    let ty = value_type.ok_or_else(|| unsupported("empty map"))?;
    let cast = typed("x", ty)?;
    let inner = cast
        .strip_prefix("CAST(x AS ")
        .and_then(|s| s.strip_suffix(')'))
        .ok_or_else(|| unsupported("map"))?;
    Ok((
        format!("CAST(map({}) AS Map(String, {inner}))", cells.join(", ")),
        ty,
    ))
}

/// A probe value for a map: a non-NULL literal of the map's value type.
fn map_probe(
    node: &Value,
    ty: DuckdbType,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    if matches!(literal(node, log)?.constant, Some(Constant::Null) | None) {
        return Err(unsupported("map probe"));
    }
    let (sql, probe) = scalar(node, input, log)?;
    if probe != ty {
        return Err(unsupported("map probe"));
    }
    Ok(sql)
}

/// A function reading a DuckDB map; NULL keys and probes refuse, as DuckDB answers them with NULL.
fn map_call(
    name: &str,
    args: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let [map, rest @ ..] = args else {
        return Err(unsupported(name));
    };
    let (m, ty) = map_value(map, input, log)?;
    match (name, rest) {
        ("map_extract_value", [key]) => {
            let key = text_key(key, log)?;
            Ok((typed(&format!("{m}[{key}]"), ty)?, ty))
        }
        ("map_contains", [key]) => {
            let key = text_key(key, log)?;
            Ok((
                format!("toBool(mapContains({m}, {key}))"),
                DuckdbType::Boolean,
            ))
        }
        ("map_contains_value", [probe]) => {
            let probe = map_probe(probe, ty, input, log)?;
            Ok((
                format!("toBool(has(mapValues({m}), {probe}))"),
                DuckdbType::Boolean,
            ))
        }
        ("map_contains_entry", [key, probe]) => {
            let key = text_key(key, log)?;
            let probe = map_probe(probe, ty, input, log)?;
            Ok((
                format!("toBool(mapContains({m}, {key}) AND ifNull({m}[{key}] = {probe}, false))"),
                DuckdbType::Boolean,
            ))
        }
        ("cardinality", []) => Ok((
            format!("CAST(length({m}) AS Nullable(UInt64))"),
            DuckdbType::Unsigned { bits: 64 },
        )),
        _ => Err(unsupported(name)),
    }
}

/// DuckDB's 1-based element, from the end when negative, and NULL past either end, where ClickHouse reads the element type's default; zero and NULL indexes read none, so refuse.
fn element_at(
    (list, element): (&str, Element),
    (index, node): (&str, &Value),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if input
        .values(node, log)?
        .iter()
        .any(|i| !matches!(i, Constant::Int(n) if *n != 0 && i64::try_from(*n).is_ok()))
    {
        return Err(unsupported("list index"));
    }
    let ty = element.get();
    let sql = format!("if(abs({index}) <= length({list}), arrayElement({list}, {index}), NULL)");
    Ok((typed(&sql, ty)?, ty))
}

/// A condition. DuckDB compares an integer with a DOUBLE as the integer's DOUBLE, where ClickHouse compares exactly, so the integer reads as Float64.
pub(crate) fn predicate(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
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
        "in" => any_of(payload, input, log),
        "between" => {
            let test = understood(payload, kind, &["this", "low", "high"])?;
            let x = signed(field(test, "this"))?;
            let low = signed(field(test, "low"))?;
            let high = signed(field(test, "high"))?;
            Ok(format!("({x} BETWEEN {low} AND {high})"))
        }
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" | "null_safe_eq" | "null_safe_neq" => {
            let pair = understood(payload, kind, &["left", "right"])?;
            if let Some(collation) = field(pair, "left").get("collation") {
                return nocase(kind, (collation, field(pair, "right")), input, log);
            }
            let (mut left, mut a) = scalar(field(pair, "left"), input, log)?;
            let (mut right, mut b) = scalar(field(pair, "right"), input, log)?;
            match (a, b) {
                (DuckdbType::Double, DuckdbType::Signed { .. }) => {
                    right = format!("toFloat64({right})");
                    b = DuckdbType::Double;
                }
                (DuckdbType::Signed { .. }, DuckdbType::Double) => {
                    left = format!("toFloat64({left})");
                    a = DuckdbType::Double;
                }
                _ => {}
            }
            if a != b
                && !matches!(
                    (a, b),
                    (DuckdbType::Signed { .. }, DuckdbType::Signed { .. })
                )
            {
                return Err(unsupported(kind));
            }
            Ok(compared(kind, &left, &right))
        }
        _ => match scalar(node, input, log)? {
            (sql, DuckdbType::Boolean) => Ok(sql),
            _ => Err(unsupported("where")),
        },
    }
}

/// `x [NOT] IN (a, b, ...)` as an OR of equalities, a NULL item kept as NULL: both engines take OR and NOT over three values. A subquery is refused.
fn any_of(payload: &Value, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    let test = understood(payload, "in", &["this", "expressions", "not", "query"])?;
    if !field(test, "query").is_null() || list(test, "expressions").is_empty() {
        return Err(unsupported("in"));
    }
    let mut tests: Vec<String> = Vec::new();
    for item in list(test, "expressions") {
        tests.push(match node_kind(item) {
            Some(("null", _)) => "NULL".to_owned(),
            _ => {
                let pair = serde_json::json!({"eq": {"left": field(test, "this"), "right": item}});
                predicate(&pair, input, log)?
            }
        });
    }
    let any = format!("({})", tests.join(" OR "));
    Ok(if flag(test, "not") {
        format!("(NOT {any})")
    } else {
        any
    })
}

/// The comparison `kind` of two converted operands.
pub(crate) fn compared(kind: &str, left: &str, right: &str) -> String {
    let op = match kind {
        "null_safe_eq" => return format!("isNotDistinctFrom({left}, {right})"),
        "null_safe_neq" => return format!("(NOT isNotDistinctFrom({left}, {right}))"),
        "eq" => "=",
        "neq" => "!=",
        "lt" => "<",
        "lte" => "<=",
        "gt" => ">",
        _ => ">=",
    };
    format!("({left} {op} {right})")
}

pub(crate) fn order_key(entry: &Value, scope: &Scope) -> Result<(String, String), Refusal> {
    let ordered = understood(entry, "ordered", &["this", "desc", "nulls_first"])?;
    let (name, _) = column_of(field(ordered, "this"), scope, unsupported)?;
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

/// Whether any SELECT in the tree joins, so the statement must set ClickHouse's join_use_nulls itself.
fn joins(node: &Value) -> bool {
    match node {
        Value::Object(map) => map.iter().any(|(key, value)| {
            (matches!(key.as_str(), "joins") && value.as_array().is_some_and(|j| !j.is_empty()))
                || joins(value)
        }),
        Value::Array(items) => items.iter().any(joins),
        _ => false,
    }
}

/// A closed query; a list result holds no NULL list, since ClickHouse has no NULL array and every list the writer builds refuses one.
pub(crate) fn query(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let (mut sql, columns) = statement(node, log)?;
    if columns.iter().any(|(_, ty)| *ty == DuckdbType::Struct) {
        return Err(unsupported("struct result"));
    }
    let joined = joins(node);
    if joined {
        sql.push_str(CLICKHOUSE_JOIN_SETTINGS);
    }
    if sql.contains(CLICKHOUSE_TEXT_DOUBLE) {
        sql.push_str(if joined { ", " } else { " SETTINGS " });
        sql.push_str(CLICKHOUSE_PRECISE_FLOATS);
    }
    Ok((sql, columns))
}

fn statement(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let _rule = log.rule(QUERY_RULE);
    if let Some((kind, payload)) = node_kind(node)
        && !matches!(kind, "select" | "union")
    {
        return Err(node_limit(kind, payload));
    }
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
    let mut keys: Vec<String> = Vec::new();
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
        let (side, (name, ty)) = match column_of(col, left, unsupported) {
            Ok(column) => ("src", column),
            Err(_) => ("rhs", column_of(col, &right, unsupported)?),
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
    let mut items: Vec<String> = Vec::new();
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

/// HAVING one aggregate above an integer literal.
fn having_clause(having: &Value, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    let clause = understood(having, "having", &["this"])?;
    let cmp = understood(&field(clause, "this")["gt"], "gt", &["left", "right"])?;
    let (sql, ty) = aggregate(field(cmp, "left"), input, log, "")?;
    let Some(Constant::Int(n)) = literal(field(cmp, "right"), log)?.constant else {
        return Err(unsupported("having"));
    };
    if !matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Hugeint) || i64::try_from(n).is_err() {
        return Err(unsupported("having"));
    }
    Ok(format!(" HAVING {sql} > {n}"))
}

/// LIMIT and OFFSET literals; refused over an unordered relation, whose rows have no fixed order.
fn bounds(select: &Payload, open: bool, log: &ProvenanceLog) -> Result<String, Refusal> {
    let mut tail = String::new();
    for clause in ["limit", "offset"] {
        let bound = field(select, clause);
        if bound.is_null() {
            continue;
        }
        let bound = understood(bound, clause, &["this"])?;
        let Some(Constant::Int(n)) = literal(field(bound, "this"), log)?.constant else {
            return Err(unsupported(clause));
        };
        if !(0..=i128::from(i64::MAX)).contains(&n) || open || field(select, "limit").is_null() {
            return Err(unsupported(clause));
        }
        tail.push_str(&format!(" {} {n}", clause.to_ascii_uppercase()));
    }
    Ok(tail)
}

/// A SELECT list with what later clauses check against it.
struct Projection {
    columns: Columns,
    items: Vec<String>,
    shadowed: Vec<String>,
    aggregates: usize,
}

/// Convert each SELECT item, keeping grouped items to the key or aggregates.
fn projection(
    select: &Payload,
    input: &Input,
    key: Option<&String>,
    log: &ProvenanceLog,
) -> Result<Projection, Refusal> {
    let mut columns: Columns = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut shadowed: Vec<String> = Vec::new();
    let mut aggregates: usize = 0;
    for item in list(select, "expressions") {
        if let Some(star) = item.get("star") {
            understood(star, "star", &[])?;
            if key.is_some() || !items.is_empty() || list(select, "expressions").len() != 1 {
                return Err(unsupported("star"));
            }
            for (name, ty) in &input.scope.columns {
                if matches!(ty, DuckdbType::Interval | DuckdbType::Struct) {
                    return Err(unsupported("star"));
                }
                items.push(format!("{} AS {}", input.column_sql(name)?, quoted(name)?));
                columns.push((name.clone(), *ty));
            }
            continue;
        }
        let (value, name) = if let Some(alias) = item.get("alias") {
            let alias = understood(alias, "alias", &["this", "alias"])?;
            (field(alias, "this"), identifier(field(alias, "alias"))?)
        } else {
            (item, column_of(item, &input.scope, unsupported)?.0.clone())
        };
        if columns.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            return Err(unsupported("duplicate result name"));
        }
        if value.get("column").is_none()
            || struct_read(value, input)
            || !column_of(value, &input.scope, unsupported)?
                .0
                .eq_ignore_ascii_case(&name)
        {
            shadowed.push(name.clone());
        }
        let (sql, ty) = if matches!(node_kind(value), Some(("function" | "aggregate_function", payload))
            if payload["name"].as_str().is_some_and(|n| AGGREGATES.contains(&n.to_ascii_lowercase().as_str())))
        {
            aggregates += 1;
            aggregate(value, input, log, "")?
        } else if value.get("within_group").is_some() {
            aggregates += 1;
            within_group(value, input, log)?
        } else if let Some(payload) = value.get("window_function") {
            if key.is_some() {
                return Err(unsupported("grouped window"));
            }
            window(payload, input, log)?
        } else {
            if let Some(key) = key
                && &column_of(value, &input.scope, unsupported)?.0 != key
            {
                return Err(unsupported("group_by"));
            }
            scalar(value, input, log)?
        };
        items.push(format!("{sql} AS {}", quoted(&name)?));
        columns.push((name, ty));
    }
    if key.is_none() && aggregates != 0 && aggregates != items.len() {
        return Err(unsupported("mixed aggregate"));
    }
    Ok(Projection {
        columns,
        items,
        shadowed,
        aggregates,
    })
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
        Some(&column_of(node, &input.scope, unsupported)?.0)
    };
    let distinct = flag(select, "distinct");
    let Projection {
        columns,
        items,
        shadowed,
        aggregates,
    } = projection(select, &input, key, log)?;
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
        tail.push_str(&having_clause(having, &input, log)?);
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
    let open =
        order.is_null() && (aggregates == 0 || key.is_some()) && input.scope.relation.is_some();
    tail.push_str(&bounds(select, open, log)?);
    let qualifier = if distinct { "DISTINCT " } else { "" };
    Ok((
        format!("SELECT {qualifier}{}{tail}", items.join(", ")),
        columns,
    ))
}
