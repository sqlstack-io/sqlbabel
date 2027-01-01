//! Typed expressions shared by projections, predicates and literal rows.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::analysis::main::beside_a_divide::beside_a_divide;
use crate::duckdb::conversion::_helpers::databricks::arithmetic::{arithmetic, guarded_quotient};
use crate::duckdb::conversion::_helpers::databricks::buckets::timezone;
use crate::duckdb::conversion::_helpers::databricks::casts::{
    decimal_string, hex_decimal, parsed_decimal, parsed_float,
};
use crate::duckdb::conversion::_helpers::databricks::cells::{
    cell_index_reader, cell_reader, geohash_point,
};
use crate::duckdb::conversion::_helpers::databricks::checked_maps;
use crate::duckdb::conversion::_helpers::databricks::clocks;
use crate::duckdb::conversion::_helpers::databricks::collections::{list_operator, stepped_slice};
use crate::duckdb::conversion::_helpers::databricks::date_pairs::date_pair;
use crate::duckdb::conversion::_helpers::databricks::decimal_ratios::decimal_ratio;
use crate::duckdb::conversion::_helpers::databricks::functions::{call, scalar};
use crate::duckdb::conversion::_helpers::databricks::hidden_divides::worked_out;
use crate::duckdb::conversion::_helpers::databricks::inline_text::{
    DISTANCE_DIGITS, character_distance, folded_similarity, phonetic_key, texts,
};
use crate::duckdb::conversion::_helpers::databricks::interval_fields::checked_interval;
use crate::duckdb::conversion::_helpers::databricks::json::json_call;
use crate::duckdb::conversion::_helpers::databricks::lambdas::{applied, comprehension};
use crate::duckdb::conversion::_helpers::databricks::lists::{array, element_at, element_type};
use crate::duckdb::conversion::_helpers::databricks::math::math_call;
use crate::duckdb::conversion::_helpers::databricks::positions;
use crate::duckdb::conversion::_helpers::databricks::records::member;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::step_calls::step_call;
use crate::duckdb::conversion::_helpers::databricks::steps;
use crate::duckdb::conversion::_helpers::databricks::subqueries::subquery;
use crate::duckdb::conversion::_helpers::databricks::temporal::{
    calendar_operator, checked_offset, extract, interval, interval_sql, period_end,
};
use crate::duckdb::conversion::_helpers::databricks::text::{
    literal as text_literal, text_index, text_operator,
};
use crate::duckdb::conversion::_helpers::expressions::casts::{blob_text, target_type, uuid_text};
use crate::duckdb::conversion::_helpers::expressions::literals::{number, numeric_fits};
use crate::duckdb::conversion::_helpers::expressions::temporal::{
    naive_instant, time_micros, zoned_instant,
};
use crate::duckdb::conversion::_helpers::support::recognition::weekday;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Limits};
use crate::duckdb::conversion::_helpers::support::text::decimal_text;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside, refused, understood, unresolved_node,
};
use crate::duckdb::conversion::constants::{
    ARITHMETIC_RULE, BITWISE_RULE, CARDINALITY, CASE_KIND, CAST_RULE, COMPARISON_RULE,
    CONDITIONAL_RULE, DATE_DISTANCE_DIGITS, DECIMAL_NUMERAL_PATTERN, DOUBLE_DECIMAL_DIGITS,
    H3_GRID_DISTANCE, H3_LATLNG_TO_CELL, INT64_DECIMAL_WIDTH, LIST_RULE, LITERAL_RULE, LOGIC_RULE,
    MAX_DECIMAL_PRECISION, MEDIAN_BIGINT_DIGITS, NUMERIC_INTEGER_DIGITS, NUMERIC_SCALE,
    REGEXP_EXTRACT_ALL, SOURCE_DIVIDES, TEMPORAL_RULE, TEXT_RULE,
};
use crate::duckdb::conversion::models::DatabricksInput as Input;
use crate::duckdb::conversion::models::{Constant, DuckdbType};

pub(super) fn name(node: &Value) -> Result<String, Refusal> {
    let name = identifier(node)?;
    if name.trim().is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b' ' | b'$'))
    {
        return Err(outside(
            "identifier",
            "only simple identifier names are supported".to_owned(),
        ));
    }
    Ok(name)
}

pub(super) fn result_alias(payload: &Value, standalone: bool) -> Result<(String, &Value), Refusal> {
    let alias = understood(payload, "alias", &["alias", "this"])?;
    let label = field(alias, "alias");
    let key = name(label).or_else(|error| {
        let text = identifier(label)?;
        let negative = text
            .strip_prefix('-')
            .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()));
        let call = text.strip_suffix("()").is_some_and(|function| {
            !function.is_empty()
                && function
                    .bytes()
                    .all(|b| b.is_ascii_alphabetic() || b == b'_')
        });
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        let quotient = text
            .split_once('/')
            .is_some_and(|(left, right)| digits(left) && digits(right));
        if standalone && (negative || call || quotient) {
            Ok(text)
        } else {
            Err(error)
        }
    })?;
    Ok((key, field(alias, "this")))
}

pub(super) fn column(node: &Value, columns: &Columns) -> Result<(String, DuckdbType), Refusal> {
    let fields = understood(node, "column", &["name"])?;
    let wanted = name(field(fields, "name"))?;
    lookup(&wanted, columns)
}

fn lookup(wanted: &str, columns: &Columns) -> Result<(String, DuckdbType), Refusal> {
    columns
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(wanted))
        .cloned()
        .ok_or_else(|| unresolved_node("column", format!("no input column named {wanted}")))
}

/// Helpers that render an unqualified name need a single, visible input.
pub(super) fn bound_column(
    payload: &Value,
    input: &Input,
) -> Result<(String, DuckdbType), Refusal> {
    if payload["table"].is_null() || input.outer.is_some() || input.generated.is_some() {
        return column(payload, &input.columns);
    }
    let fields = understood(payload, "column", &["name", "table"])?;
    let table = name(field(fields, "table"))?;
    if !input
        .relation
        .as_ref()
        .is_some_and(|(_, visible)| visible.eq_ignore_ascii_case(&table))
    {
        return Err(unresolved_node("column", format!("no input named {table}")));
    }
    lookup(&name(field(fields, "name"))?, &input.columns)
}

fn input_column(payload: &Value, columns: &Input) -> Result<(String, DuckdbType), Refusal> {
    let fields = understood(payload, "column", &["name", "table"])?;
    let (item, ty) = lookup(&name(field(fields, "name"))?, &columns.columns)?;
    let prefix = if field(fields, "table").is_null() {
        String::new()
    } else {
        let table = name(field(fields, "table"))?;
        let visible = columns
            .relation
            .as_ref()
            .is_some_and(|(_, visible)| visible.eq_ignore_ascii_case(&table))
            || columns
                .outer
                .as_ref()
                .is_some_and(|outer| outer.eq_ignore_ascii_case(&table));
        let bound = match &columns.generated {
            Some((alias, key)) if key == &item => alias.eq_ignore_ascii_case(&table),
            _ => visible,
        };
        if !bound {
            return Err(unresolved_node("column", format!("no input named {table}")));
        }
        format!("`{table}`.")
    };
    if columns.infinite.contains(&item) {
        return Err(outside(
            "column",
            "Databricks cannot represent an infinite date or timestamp".to_owned(),
        ));
    }
    Ok((format!("{prefix}`{item}`"), ty))
}

fn binary(
    kind: &str,
    payload: &Value,
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let emit = |item: &Value| expression(item, columns, log);
    let pair = understood(payload, kind, &["left", "right"])?;
    if matches!(kind, "sub")
        && integer(field(pair, "right")) == Some(1)
        && let Some(result) = period_end(field(pair, "left"), columns, log)?
    {
        return Ok(result);
    }
    if matches!(kind, "sub") && !columns.infinite.is_empty() {
        let day = |side| {
            let Ok((key, DuckdbType::Date)) =
                column(&field(pair, side)["column"], &columns.columns)
            else {
                return None;
            };
            if !columns.infinite.contains(&key) {
                return Some(format!("UNIX_DATE(`{key}`)"));
            }
            let (_, values) = columns.text_values.iter().find(|(name, _)| *name == key)?;
            let first = values.first()?;
            if !values.iter().all(|v| v.eq_ignore_ascii_case(first)) {
                return None;
            }
            match first.to_ascii_lowercase().as_str() {
                "infinity" => Some(format!("{}L", i32::MAX)),
                "-infinity" => Some(format!("-{}L", i32::MAX)),
                _ => None,
            }
        };
        if let (Some(left), Some(right)) = (day("left"), day("right")) {
            let _rule = log.rule(TEMPORAL_RULE);
            return Ok((
                format!("(CAST({left} AS BIGINT) - {right})"),
                DuckdbType::BIGINT,
            ));
        }
    }
    let left = emit(field(pair, "left"))?;
    let right = emit(field(pair, "right"))?;
    if matches!(kind, "div") && !columns.small_decimals.is_empty() {
        let operand = |side, (sql, ty): (String, DuckdbType)| {
            if let Ok((key, DuckdbType::Decimal { .. })) =
                column(&field(pair, side)["column"], &columns.columns)
                && columns.small_decimals.contains(&key)
            {
                return (sql, DuckdbType::Double);
            }
            (sql, ty)
        };
        return arithmetic(kind, &operand("left", left), &operand("right", right), log);
    }
    if matches!(kind, "add" | "sub")
        && let (
            DuckdbType::Decimal {
                precision: MAX_DECIMAL_PRECISION,
                scale: a,
            },
            DuckdbType::Decimal {
                precision: MAX_DECIMAL_PRECISION,
                scale: b,
            },
        ) = (left.1, right.1)
        && bounded_addend(field(pair, "left"), a, columns)
        && bounded_addend(field(pair, "right"), b, columns)
    {
        let _rule = log.rule(ARITHMETIC_RULE);
        let x = format!("CAST({} AS DECIMAL({INT64_DECIMAL_WIDTH},{a}))", left.0);
        let y = format!("CAST({} AS DECIMAL({INT64_DECIMAL_WIDTH},{b}))", right.0);
        let op = if matches!(kind, "add") { "+" } else { "-" };
        let result = DuckdbType::Decimal {
            precision: MAX_DECIMAL_PRECISION,
            scale: a.max(b),
        };
        let spelling = cast_type(result, result)?;
        return Ok((format!("CAST(({x} {op} {y}) AS {spelling})"), result));
    }
    if matches!(kind, "add" | "sub")
        && let Some(result) = calendar_operator(kind, &left, &right, columns)
    {
        let _rule = log.rule(TEMPORAL_RULE);
        return Ok(result);
    }
    if !matches!(kind, "bitwise_and" | "bitwise_or" | "concat") {
        return arithmetic(kind, &left, &right, log);
    }
    let ((a, ty), (b, other)) = (left, right);
    if matches!(kind, "concat")
        && matches!(
            (ty, other),
            (DuckdbType::Varchar, DuckdbType::Signed { .. })
                | (DuckdbType::Signed { .. }, DuckdbType::Varchar)
        )
    {
        let _rule = log.rule(TEXT_RULE);
        return Ok((
            format!("CONCAT(CAST({a} AS STRING), CAST({b} AS STRING))"),
            DuckdbType::Varchar,
        ));
    }
    let (symbol, rule) = match (kind, ty) {
        ("concat", DuckdbType::List(_)) if ty == other => ("||", LIST_RULE),
        ("concat", DuckdbType::Blob | DuckdbType::Varchar) if ty == other => ("||", TEXT_RULE),
        ("bitwise_and", DuckdbType::Signed { .. }) if ty == other => ("&", BITWISE_RULE),
        ("bitwise_or", DuckdbType::Signed { .. }) if ty == other => ("|", BITWISE_RULE),
        _ => {
            return Err(outside(
                kind,
                format!("unsupported operands {ty:?} and {other:?}"),
            ));
        }
    };
    let _rule = log.rule(rule);
    Ok((format!("({a} {symbol} {b})"), ty))
}

pub(super) fn expression(
    node: &Value,
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let (kind, payload) = node_kind(node)
        .ok_or_else(|| refused("expression", "expected one expression".to_owned()))?;
    if let Some(operands) = beside_a_divide(kind, payload, SOURCE_DIVIDES) {
        return worked_out(node, (kind, payload), &operands, (columns, log));
    }
    converted(node, (kind, payload), columns, log)
}

/// `node` by the rule for its kind.
pub(super) fn converted(
    node: &Value,
    (kind, payload): (&str, &Value),
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if matches!(kind, "concat")
        && let Some(args) = checked_offset(node, columns)
    {
        let _rule = log.rule(TEMPORAL_RULE);
        return step_call(&args, None, columns, log);
    }
    let emit = |item: &Value| expression(item, columns, log);
    match kind {
        "column" => input_column(payload, columns),
        "at_time_zone" => {
            let fields = understood(payload, kind, &["this", "zone"])?;
            timezone(field(fields, "zone"), field(fields, "this"), columns, log)
        }
        "exists" | "subquery" | "all" | "any" => subquery(kind, payload, columns, log),
        "in" if !payload["query"].is_null() => subquery(kind, payload, columns, log),
        "in" => {
            let _rule = log.rule(COMPARISON_RULE);
            let fields = understood(payload, kind, &["this", "expressions", "not"])?;
            let (left, ty) = emit(field(fields, "this"))?;
            let mut items: Vec<String> = Vec::new();
            for item in list(fields, "expressions") {
                let (sql, other) = emit(item)?;
                if other != DuckdbType::Null
                    && !matches!((ty, other), (DuckdbType::Decimal { scale: a, .. }, DuckdbType::Decimal { scale: b, .. }) if a == b)
                {
                    comparable(ty, other)?;
                }
                items.push(sql);
            }
            if items.is_empty()
                || (ty == DuckdbType::Date && !columns.infinite.is_empty())
                || !matches!(
                    ty,
                    DuckdbType::Signed { .. }
                        | DuckdbType::Varchar
                        | DuckdbType::Boolean
                        | DuckdbType::Decimal { .. }
                        | DuckdbType::Date
                )
            {
                return Err(outside(kind, "expected a scalar IN list".to_owned()));
            }
            let op = if flag(fields, "not") { "NOT IN" } else { "IN" };
            Ok((
                format!("({left} {op} ({}))", items.join(", ")),
                DuckdbType::Boolean,
            ))
        }
        "extract" => extract(payload, columns, log),
        CASE_KIND => case(payload, columns, log, false),
        "j_s_o_n_extract" | "operator"
            if matches!(kind, "j_s_o_n_extract")
                || matches!(payload["operator"]["var"]["this"].as_str(), Some("->>")) =>
        {
            let (name, keys): (&str, &[_]) = match kind {
                "operator" => ("json_extract_string", &["this", "expression", "operator"]),
                _ => ("json_extract", &["this", "expression"]),
            };
            let fields = understood(payload, kind, keys)?;
            json_call(
                name,
                (
                    field(fields, "this"),
                    std::slice::from_ref(field(fields, "expression")),
                ),
                columns,
                log,
            )
        }
        "operator" if matches!(payload["operator"]["var"]["this"].as_str(), Some("//")) => {
            let fields = understood(payload, kind, &["this", "operator", "expression"])?;
            arithmetic(
                "divide",
                &emit(field(fields, "this"))?,
                &emit(field(fields, "expression"))?,
                log,
            )
        }
        "operator"
            if !matches!(
                payload["operator"]["var"]["this"].as_str(),
                Some("^@" | "~*")
            ) =>
        {
            let fields = understood(payload, kind, &["this", "operator", "expression"])?;
            if matches!(
                field(fields, "operator")["var"]["this"].as_str(),
                Some("^" | "**")
            ) {
                return math_call(
                    "pow",
                    (field(fields, "this"), Some(field(fields, "expression"))),
                    columns,
                    log,
                );
            }
            list_operator(
                field(fields, "operator")["var"]["this"]
                    .as_str()
                    .unwrap_or_default(),
                emit(field(fields, "this"))?,
                emit(field(fields, "expression"))?,
                log,
            )
        }
        "array_slice" | "operator" | "like" | "i_like" | "glob" | "similar_to" => {
            text_operator(kind, payload, columns, log)
        }
        "comprehension" => comprehension(payload, columns, log),
        "array" => array(payload, None, columns, log),
        "subscript" => subscript(node, columns, log),
        "try_cast"
            if target_type(&payload["to"]).is_ok_and(|to| to == DuckdbType::BIGINT)
                && let Ok((sql, DuckdbType::Decimal { scale: 0, .. })) =
                    emit(field(understood(payload, kind, &["this", "to"])?, "this")) =>
        {
            let _rule = log.rule(CAST_RULE);
            Ok((format!("TRY_CAST({sql} AS BIGINT)"), DuckdbType::BIGINT))
        }
        "interval" => {
            let _rule = log.rule(TEMPORAL_RULE);
            interval(payload)
        }
        "paren" => {
            let value = field(understood(payload, kind, &["this"])?, "this");
            if value.get("case").is_some() {
                for convert in [
                    guarded_quotient,
                    decimal_ratio,
                    parsed_decimal,
                    parsed_float,
                ] {
                    if let Some(result) = convert(node, columns, log)? {
                        return Ok(result);
                    }
                }
            }
            emit(value)
        }
        "neg" | "pos" | "bitwise_not"
            if payload["this"].get("literal").is_none() || !matches!(kind, "neg") =>
        {
            let (sql, ty) = emit(field(understood(payload, kind, &["this"])?, "this"))?;
            let (symbol, rule) = match kind {
                "neg" if ty.is_numeric() => ("-", ARITHMETIC_RULE),
                "pos" if ty.is_numeric() => ("+", ARITHMETIC_RULE),
                "bitwise_not" if ty.is_integer() => ("~", BITWISE_RULE),
                _ => return Err(outside(kind, format!("unsupported unary operand {ty:?}"))),
            };
            let _rule = log.rule(rule);
            Ok((format!("({symbol}{sql})"), ty))
        }
        "add"
        | "sub"
        | "mul"
        | "div"
        | "mod"
        | "bitwise_left_shift"
        | "bitwise_right_shift"
        | "bitwise_and"
        | "bitwise_or"
        | "concat" => binary(kind, payload, columns, log),
        "literal" | "neg" | "boolean" | "null" => {
            let _rule = log.rule(LITERAL_RULE);
            literal(kind, payload)
        }
        "function" => {
            if matches!(payload["name"].as_str(), Some("unhex"))
                && let Some(sql) = positions::binary_edge(node, columns, log)?
            {
                return Ok((sql, DuckdbType::Blob));
            }
            call(payload, columns, log)
        }
        "cast" => cast(payload, columns, log),
        "is_null" | "not" => {
            let _rule = log.rule(LOGIC_RULE);
            let fields = understood(payload, kind, &["this", "not", "postfix_form"])?;
            let (sql, ty) = clocks::operand(field(fields, "this"), columns, log)?;
            let text = match kind {
                "not" if ty == DuckdbType::Boolean => format!("(NOT {sql})"),
                "not" => return Err(outside(kind, "NOT needs a boolean".to_owned())),
                _ if flag(fields, "not") => format!("({sql} IS NOT NULL)"),
                _ => format!("({sql} IS NULL)"),
            };
            Ok((text, DuckdbType::Boolean))
        }
        "between" => {
            let _rule = log.rule(COMPARISON_RULE);
            let fields = understood(payload, kind, &["this", "low", "high", "not"])?;
            let (sql, ty) = emit(field(fields, "this"))?;
            let (low, start) = emit(field(fields, "low"))?;
            let (high, end) = emit(field(fields, "high"))?;
            comparable(ty, start)?;
            comparable(ty, end)?;
            let not = if flag(fields, "not") { "NOT " } else { "" };
            Ok((
                format!("({sql} {not}BETWEEN {low} AND {high})"),
                DuckdbType::Boolean,
            ))
        }
        _ => predicate(kind, payload, columns, log),
    }
}

fn predicate(
    kind: &str,
    payload: &Value,
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let emit = |node: &Value| expression(node, columns, log);
    let operator = match kind {
        "eq" => "=",
        "neq" => "<>",
        "lt" => "<",
        "lte" => "<=",
        "gt" => ">",
        "gte" => ">=",
        "null_safe_eq" | "null_safe_neq" => "<=>",
        "and" => "AND",
        "or" => "OR",
        _ => return Err(refused(kind, format!("no Databricks rule for {kind}"))),
    };
    let logic = matches!(kind, "and" | "or");
    let _rule = log.rule(if logic { LOGIC_RULE } else { COMPARISON_RULE });
    let fields = understood(payload, kind, &["left", "right"])?;
    if !logic && let Some(payload) = field(fields, "left").get("collation") {
        let collate = understood(payload, "collation", &["this", "collation"])?;
        let invalid = || {
            outside(
                "collation",
                "expected NOCASE on text with shared lowercase mappings".to_owned(),
            )
        };
        if !field(collate, "collation")
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("nocase"))
        {
            return Err(invalid());
        }
        let lower = |node: &Value| {
            let (key, ty) = column(&node["column"], &columns.columns)?;
            let (_, values) = columns
                .text_values
                .iter()
                .find(|(k, _)| *k == key)
                .ok_or_else(invalid)?;
            if ty != DuckdbType::Varchar
                || values
                    .iter()
                    .flat_map(|s| s.chars())
                    .any(|c| !matches!(c, '\0'..='\u{ff}' | '\u{1f300}'..='\u{1faff}'))
            {
                return Err(invalid());
            }
            Ok(format!("LOWER(`{key}`)"))
        };
        let left = lower(field(collate, "this"))?;
        let right = lower(field(fields, "right"))?;
        let sql = format!("({left} {operator} {right})");
        return Ok((
            if matches!(kind, "null_safe_neq") {
                format!("(NOT {sql})")
            } else {
                sql
            },
            DuckdbType::Boolean,
        ));
    }
    let bound = &field(fields, "right")["literal"];
    if let Some(call) = field(fields, "left").get("function")
        && matches!(bound["literal_type"].as_str(), Some("number"))
        && matches!(
            (kind, bound["value"].as_str()),
            ("gte", Some("0")) | ("lt", Some("1"))
        )
        && let (op, []) = scalar(call)?
        && matches!(op.as_str(), "random")
    {
        let (right, _) = emit(field(fields, "right"))?;
        return Ok((format!("(RAND() {operator} {right})"), DuckdbType::Boolean));
    }
    if matches!(kind, "lt")
        && let Some(sql) =
            clocks::midnight_before_clock(field(fields, "left"), field(fields, "right"), columns)?
    {
        let _rule = log.rule(TEMPORAL_RULE);
        return Ok((sql, DuckdbType::Boolean));
    }
    let (mut left, a) = clocks::operand(field(fields, "left"), columns, log)?;
    let (mut right, b) = clocks::operand(field(fields, "right"), columns, log)?;
    if logic && (a != DuckdbType::Boolean || b != DuckdbType::Boolean) {
        return Err(outside(
            kind,
            "logical operands must be booleans".to_owned(),
        ));
    }
    match (a, b) {
        (DuckdbType::INTEGER, DuckdbType::Double) | (DuckdbType::Double, DuckdbType::INTEGER) => {}
        (DuckdbType::BIGINT, DuckdbType::Double) | (DuckdbType::Double, DuckdbType::BIGINT) => {
            let side = if a == DuckdbType::Double {
                "left"
            } else {
                "right"
            };
            if !small_double_column(field(fields, side), columns) {
                comparable(a, b)?;
            }
        }
        (int @ DuckdbType::Signed { .. }, target @ DuckdbType::Decimal { .. })
        | (target @ DuckdbType::Decimal { .. }, int @ DuckdbType::Signed { .. }) => {
            if let Err(reason) = cast_type(int, target) {
                let (side, sql) = if a == int {
                    ("left", &mut left)
                } else {
                    ("right", &mut right)
                };
                if integer(field(fields, side)) != Some(0) {
                    return Err(reason);
                }
                *sql = format!("CAST({sql} AS {})", cast_type(target, target)?);
            }
        }
        (
            DuckdbType::Decimal {
                precision: p,
                scale: s,
            },
            DuckdbType::Decimal {
                precision: q,
                scale: t,
            },
        ) if a != b => {
            let scale = s.max(t);
            let fits = |side, precision, fractional| {
                precision - fractional <= MAX_DECIMAL_PRECISION - scale
                    || (fractional == 0
                        && DOUBLE_DECIMAL_DIGITS < MAX_DECIMAL_PRECISION - scale
                        && bound_column(&field(fields, side)["column"], columns)
                            .is_ok_and(|(key, _)| columns.small_decimals.contains(&key)))
            };
            if !fits("left", p, s) || !fits("right", q, t) {
                comparable(a, b)?;
            }
            let common = format!("DECIMAL({MAX_DECIMAL_PRECISION},{scale})");
            left = format!("CAST({left} AS {common})");
            right = format!("CAST({right} AS {common})");
        }
        _ => comparable(a, b)?,
    }
    let sql = format!("({left} {operator} {right})");
    let sql = if matches!(kind, "null_safe_neq") {
        format!("(NOT {sql})")
    } else {
        sql
    };
    Ok((sql, DuckdbType::Boolean))
}

/// The deliberately invalid integer cast raises only when the guard selects it.
pub(super) fn guard_failure(node: &Value) -> Result<Option<&Value>, Refusal> {
    if let Some(cast) = node.get("cast")
        && matches!(cast["to"]["data_type"].as_str(), Some("custom"))
        && matches!(cast["to"]["name"].as_str(), Some("NULL"))
        && let Some(inner) = cast["this"].get("cast")
        && target_type(&inner["to"])? == DuckdbType::INTEGER
        && let Ok(message) = text_literal(&inner["this"])
        && message.starts_with(|c: char| c.is_ascii_alphabetic())
        && message.contains(' ')
    {
        understood(cast, "cast", &["this", "to"])?;
        understood(inner, "cast", &["this", "to"])?;
        return Ok(Some(&inner["this"]));
    }
    Ok(None)
}

pub(super) fn case(
    payload: &Value,
    columns: &Input,
    log: &ProvenanceLog,
    guarded_lambda: bool,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(CONDITIONAL_RULE);
    let fields = understood(payload, CASE_KIND, &["operand", "whens", "else_"])?;
    let emit = |node: &Value| expression(node, columns, log);
    let (mut sql, expected) = match field(fields, "operand") {
        Value::Null => ("CASE".to_owned(), DuckdbType::Boolean),
        node => {
            let (operand, ty) = emit(node)?;
            (format!("CASE {operand}"), ty)
        }
    };
    let mut ty = DuckdbType::Null;
    let mut branch = |node: &Value| {
        let (value, other) = if guarded_lambda
            && let Some(cast) = node.get("cast")
            && let Ok(target @ (DuckdbType::Double | DuckdbType::Varchar | DuckdbType::Blob)) =
                target_type(&cast["to"])
            && let Some(failure) = guard_failure(&cast["this"])?
        {
            understood(cast, "cast", &["this", "to"])?;
            let (message, _) = emit(failure)?;
            let sql_type = cast_type(target, target)?;
            (
                format!("CAST(RAISE_ERROR({message}) AS {sql_type})"),
                target,
            )
        } else if (guarded_lambda
            || matches!(
                node_kind(field(fields, "else_")),
                Some(("column" | "div", _))
            ))
            && let Some(failure) = guard_failure(node)?
        {
            let (message, _) = emit(failure)?;
            return Ok(format!("RAISE_ERROR({message})"));
        } else {
            emit(node)?
        };
        if ty == DuckdbType::Null {
            ty = other;
        }
        if matches!(
            (ty, other),
            (DuckdbType::INTEGER, DuckdbType::BIGINT) | (DuckdbType::BIGINT, DuckdbType::INTEGER)
        ) {
            ty = DuckdbType::BIGINT;
        } else if other != DuckdbType::Null && other != ty {
            return Err(outside(
                CASE_KIND,
                "CASE branches need a shared type".to_owned(),
            ));
        }
        Ok(value)
    };
    for pair in list(fields, "whens") {
        let (test, actual) = emit(&pair[0])?;
        comparable(expected, actual)?;
        sql.push_str(&format!(" WHEN {test} THEN {}", branch(&pair[1])?));
    }
    let otherwise = field(fields, "else_");
    if !otherwise.is_null() {
        sql.push_str(&format!(" ELSE {}", branch(otherwise)?));
    }
    Ok((format!("{sql} END"), ty))
}

fn cast(
    payload: &Value,
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(CAST_RULE);
    let cast = understood(payload, "cast", &["this", "to"])?;
    let to = field(cast, "to");
    let target = target_type(to).map_err(|mut failure| {
        let kind = to
            .get("data_type")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        failure.reason = format!("no Databricks conversion for this DuckDB {kind} cast");
        failure
    })?;
    let value = field(cast, "this");
    if let Some(failure) = guard_failure(value)? {
        let (message, _) = expression(failure, columns, log)?;
        let sql_type = cast_type(target, target)?;
        return Ok((
            format!("CAST(RAISE_ERROR({message}) AS {sql_type})"),
            target,
        ));
    }
    if let DuckdbType::Decimal {
        precision: 18..,
        scale: 0,
    } = target
        && let Some(call) = value["function"]["name"].as_str()
        && (call.eq_ignore_ascii_case(H3_LATLNG_TO_CELL)
            || call.eq_ignore_ascii_case(H3_GRID_DISTANCE))
        && let (sql, DuckdbType::Unsigned { bits: 64 } | DuckdbType::BIGINT) =
            expression(value, columns, log)?
    {
        let spelling = cast_type(target, target)?;
        return Ok((format!("CAST({sql} AS {spelling})"), target));
    }
    if let DuckdbType::Decimal { scale: 0, .. } = target
        && let Ok((op, _)) = scalar(&value["function"])
        && op == CARDINALITY
        && let (sql, DuckdbType::INTEGER) = expression(value, columns, log)?
    {
        let spelling = cast_type(target, target)?;
        return Ok((format!("CAST({sql} AS {spelling})"), target));
    }
    if let DuckdbType::Decimal {
        precision,
        scale: 0,
    } = target
        && checked_maps::value_precision(&value["function"])?.is_some_and(|p| p <= precision)
    {
        let (sql, _) = expression(value, columns, log)?;
        return Ok((format!("CAST({sql} AS DECIMAL({precision},0))"), target));
    }
    if target == DuckdbType::list_of(DuckdbType::Double)
        && let Ok((op, [_, pattern])) = scalar(&value["function"])
        && op == REGEXP_EXTRACT_ALL
        && text_literal(pattern).is_ok_and(|p| p == DECIMAL_NUMERAL_PATTERN)
        && let (sql, ty) = expression(value, columns, log)?
        && ty == DuckdbType::list_of(DuckdbType::Varchar)
    {
        return Ok((format!("CAST({sql} AS ARRAY<DOUBLE>)"), target));
    }
    if target == DuckdbType::INTEGER
        && let Some(negated) = value.get("neg")
        && negated["this"]["literal"]["literal_type"].as_str() == Some("number")
        && let Some(text) = negated["this"]["literal"]["value"].as_str()
        && let Ok(n) = text.parse::<i64>()
        && i32::try_from(n).is_err()
        && let Ok(n) = i32::try_from(-n)
    {
        return Ok((format!("CAST('{n}' AS INT)"), target));
    }
    if let DuckdbType::Decimal {
        precision,
        scale: 0,
    } = target
        && let Some(sql) = positions::search(value, precision, columns, log)?
    {
        return Ok((format!("CAST({sql} AS DECIMAL({precision},0))"), target));
    }
    if let DuckdbType::Decimal {
        precision,
        scale: 0,
    } = target
        && precision >= DISTANCE_DIGITS
        && value.get("subscript").is_some()
        && let Some(distance) = character_distance(value, columns, log)?
    {
        return Ok((
            format!("CAST({distance} AS DECIMAL({precision},0))"),
            target,
        ));
    }
    if matches!(target, DuckdbType::Decimal { .. })
        && let Ok((op, [arg, zero])) = scalar(&value["function"])
        && matches!(op.as_str(), "coalesce")
        && integer(zero) == Some(0)
        && let Ok((sql, ty)) = input_column(&arg["column"], columns)
        && ty == target
    {
        let spelling = cast_type(ty, target)?;
        return Ok((format!("COALESCE({sql}, CAST(0 AS {spelling}))"), target));
    }
    if target == DuckdbType::Varchar
        && let Some(call) = value.get("function")
        && matches!(call["name"].as_str(), Some(s) if s.eq_ignore_ascii_case("get_type") || s.eq_ignore_ascii_case("make_type"))
    {
        let (name, args) = scalar(call)?;
        let ty = match (name.as_str(), args) {
            ("get_type", [arg]) => Some(column(&arg["column"], &columns.columns)?.1),
            ("make_type", [kind, p, s])
                if matches!(kind["literal"]["literal_type"].as_str(), Some("string"))
                    && matches!(kind["literal"]["value"].as_str(), Some("DECIMAL"))
                    && let (Some(precision), Some(scale)) = (integer(p), integer(s))
                    && (1..=i64::from(MAX_DECIMAL_PRECISION)).contains(&precision)
                    && (0..=precision).contains(&scale) =>
            {
                Some(DuckdbType::Decimal {
                    precision: precision as u8,
                    scale: scale as u8,
                })
            }
            _ => None,
        };
        if let Some(
            ty @ (DuckdbType::Signed { .. }
            | DuckdbType::Decimal { .. }
            | DuckdbType::Double
            | DuckdbType::Varchar
            | DuckdbType::Boolean
            | DuckdbType::Date
            | DuckdbType::Blob),
        ) = ty
        {
            return Ok((format!("'{}'", ty.name()), target));
        }
    }
    if target == DuckdbType::BIGINT
        && let Some(call) = value.get("function")
        && matches!(call["name"].as_str(), Some(s) if s.eq_ignore_ascii_case("json_array_length"))
        && let (name, [doc, rest @ ..]) = scalar(call)?
    {
        let (length, _) = json_call(&name, (doc, rest), columns, log)?;
        return Ok((format!("CAST({length} AS BIGINT)"), target));
    }
    if target == DuckdbType::Json {
        let (sql, source) = expression(value, columns, log)?;
        if source == DuckdbType::Null {
            return Ok(("CAST(NULL AS STRING)".to_owned(), target));
        }
        if source == DuckdbType::Varchar
            && let Some(text) = value["literal"]["value"].as_str()
            && crate::duckdb::conversion::_helpers::expressions::json_literals::document(text)
                .is_some()
        {
            return Ok((sql, target));
        }
        return Err(outside(
            "cast",
            "expected a validated JSON literal".to_owned(),
        ));
    }
    if let Some(items) = value.get("array")
        && matches!(target, DuckdbType::List(_) | DuckdbType::Array { .. })
    {
        return array(items, Some(target), columns, log);
    }
    if let Some(literal) = value.get("literal") {
        let fields = understood(literal, "literal", &["literal_type", "value"])?;
        let kind = field(fields, "literal_type").as_str();
        if let Some(text) = field(fields, "value").as_str()
            && (kind == Some("string")
                || (target == DuckdbType::Double
                    && kind == Some("number")
                    && (text.contains(['e', 'E']) || wide_double_literal(text))))
            && let Some(sql) = typed_text(text, target)
        {
            return Ok((sql, target));
        }
    }
    if let DuckdbType::Decimal { precision, scale } = target
        && let Some(sql) = wide_decimal(value, precision, scale)
    {
        let _literal = log.rule(LITERAL_RULE);
        return Ok((sql, target));
    }
    if let DuckdbType::Decimal {
        precision,
        scale: 0,
    } = target
        && let Some(inner) = value.get("cast")
        && let Some(sql) = hex_decimal(inner, precision, columns, log)?
    {
        return Ok((sql, target));
    }
    let (sql, source) = expression(value, columns, log)?;
    if target == DuckdbType::Double
        && matches!(source, DuckdbType::Decimal { .. })
        && let Ok((key, _)) = bound_column(&value["column"], columns)
        && columns.small_decimals.contains(&key)
    {
        return Ok((format!("CAST({sql} AS DOUBLE)"), target));
    }
    if let DuckdbType::Decimal { precision, scale } = target
        && ((matches!(source, DuckdbType::Signed { .. })
            && decimal_integer_fits(value, precision - scale, columns))
            || (matches!(
                source,
                DuckdbType::Decimal {
                    precision: MAX_DECIMAL_PRECISION,
                    scale: 0
                }
            ) && bounded_integer_sum(value, precision - scale, columns)))
    {
        return Ok((
            format!("CAST({sql} AS DECIMAL({precision},{scale}))"),
            target,
        ));
    }
    if let DuckdbType::Decimal { precision, scale } = source
        && target == DuckdbType::BIGINT
        && (precision <= MEDIAN_BIGINT_DIGITS
            || (scale == 0
                && bound_column(&value["column"], columns)
                    .is_ok_and(|(key, _)| columns.small_decimals.contains(&key))))
    {
        return Ok((format!("CAST(ROUND({sql}, 0) AS BIGINT)"), target));
    }
    let spelling = match (source, target) {
        (DuckdbType::BIGINT, DuckdbType::INTEGER)
            if bound_column(&value["cast"]["this"]["column"], columns)
                .is_ok_and(|(key, _)| columns.int_decimals.contains(&key)) =>
        {
            "INT".to_owned()
        }
        (DuckdbType::Date, DuckdbType::Varchar) if columns.infinite.is_empty() => {
            "STRING".to_owned()
        }
        (DuckdbType::Timestamp, DuckdbType::Date) => "DATE".to_owned(),
        (DuckdbType::Boolean, DuckdbType::BIGINT) => "BIGINT".to_owned(),
        _ => cast_type(source, target)?,
    };
    Ok((format!("CAST({sql} AS {spelling})"), target))
}

/// Keep a carry digit available so Spark cannot reduce the fractional scale of an addition.
fn bounded_addend(node: &Value, scale: u8, input: &Input) -> bool {
    let arg = &node["cast"]["this"];
    if let Some(cast) = arg.get("cast") {
        let Ok(DuckdbType::Decimal {
            precision,
            scale: inner,
        }) = target_type(&cast["to"])
        else {
            return false;
        };
        if inner != scale {
            return false;
        }
        if precision <= INT64_DECIMAL_WIDTH {
            true
        } else {
            let Ok((op, [column, zero])) = scalar(&cast["this"]["function"]) else {
                return false;
            };
            matches!(op.as_str(), "coalesce")
                && integer(zero) == Some(0)
                && bound_column(&column["column"], input).is_ok_and(|(key, ty)| {
                    ty.as_decimal() == Some((precision, scale))
                        && input.small_decimals.contains(&key)
                })
        }
    } else {
        scale == 0 && integer(arg).is_some()
    }
}

fn bounded_integer_sum(value: &Value, digits: u8, input: &Input) -> bool {
    let node = value.get("paren").map_or(value, |p| &p["this"]);
    let Some(pair) = node.get("add").or_else(|| node.get("sub")) else {
        return false;
    };
    ["left", "right"].iter().all(|side| {
        let term = &pair[*side];
        if !matches!(
            target_type(&term["cast"]["to"]),
            Ok(DuckdbType::Decimal { scale: 0, .. })
        ) || !bounded_addend(term, 0, input)
        {
            return false;
        }
        if digits > INT64_DECIMAL_WIDTH {
            return true;
        }
        let arg = &term["cast"]["this"];
        match target_type(&arg["cast"]["to"]) {
            Ok(DuckdbType::Decimal {
                precision,
                scale: 0,
            }) => precision < digits,
            _ => integer(arg)
                .is_some_and(|n| n.unsigned_abs().to_string().len() < usize::from(digits)),
        }
    })
}

/// A remainder by a literal stays below its divisor; a flag marks that one took part.
fn remainder_bound(node: &Value) -> Option<(u128, bool)> {
    let node = node.get("paren").map_or(node, |p| &p["this"]);
    let number = |v: &Value| integer(v).filter(|n| *n >= 0).map(i64::unsigned_abs);
    if let Some(negated) = node.get("neg") {
        return remainder_bound(&negated["this"]);
    }
    if let Some(n) = number(node) {
        return Some((u128::from(n), false));
    }
    if let Some(rest) = node.get("mod") {
        return Some((u128::from(number(&rest["right"])?.checked_sub(1)?), true));
    }
    let pair = node.get("add").or_else(|| node.get("sub"))?;
    let (left, a) = remainder_bound(&pair["left"])?;
    let (right, b) = remainder_bound(&pair["right"])?;
    Some((left.checked_add(right)?, a || b))
}

/// Calendar fields and the magnitude of a signed literal can fit narrower decimals than BIGINT.
fn decimal_integer_fits(value: &Value, digits: u8, columns: &Input) -> bool {
    let inner = value.get("paren").map_or(value, |p| &p["this"]);
    if let Some((bound, true)) = remainder_bound(inner) {
        return bound < 10_u128.pow(u32::from(digits));
    }
    if let Some(diff) = inner.get("sub") {
        let date = |v: &Value| {
            matches!(
                bound_column(&v["column"], columns),
                Ok((_, DuckdbType::Date))
            ) || matches!(v["literal"]["literal_type"].as_str(), Some("date"))
                || matches!(target_type(&v["cast"]["to"]), Ok(DuckdbType::Date))
                    && text_literal(&v["cast"]["this"])
                        .is_ok_and(|s| typed_text(s, DuckdbType::Date).is_some())
        };
        return digits >= DATE_DISTANCE_DIGITS
            && columns.infinite.is_empty()
            && date(&diff["left"])
            && date(&diff["right"]);
    }
    let magnitude = inner.get("neg").map_or(inner, |neg| &neg["this"]);
    if let Some(text) = magnitude["literal"]["value"].as_str() {
        return text.len() <= usize::from(digits) && text.bytes().all(|b| b.is_ascii_digit());
    }
    if let Ok((op, [haystack, _])) = scalar(&value["function"])
        && matches!(op.as_str(), "instr" | "strpos")
        && let Some(values) = texts(haystack, columns)
    {
        let bound = values.iter().map(|s| s.len()).max().unwrap_or(0).max(1);
        return bound.to_string().len() <= usize::from(digits);
    }
    let Ok((name, [arg])) = scalar(&value["function"]) else {
        return false;
    };
    let required = match name.as_str() {
        "hour"
            if matches!(
                bound_column(&arg["column"], columns),
                Ok((_, DuckdbType::Time))
            ) || matches!(scalar(&arg["function"]), Ok((op, [_, _])) if op == "timezone") =>
        {
            2
        }
        "year" | "isoyear" | "day" | "hour"
            if matches!(
                bound_column(&arg["column"], columns),
                Ok((
                    _,
                    DuckdbType::Date | DuckdbType::Timestamp | DuckdbType::TimestampTz
                ))
            ) || matches!(scalar(&arg["function"]), Ok((op, [_])) if op == "make_timestamp") =>
        {
            if matches!(name.as_str(), "year" | "isoyear") {
                4
            } else {
                2
            }
        }
        "quarter" | "sign" => 1,
        "month" | "minute" | "second" | "dayofweek" | "dow" | "isodow" | "week" | "weekofyear"
        | "dayofmonth" | "days_in_month" => 2,
        "dayofyear" => 3,
        "length" | "char_length" | "octet_length" => 10,
        _ => return false,
    };
    digits >= required
}

/// Keep the original digits for a direct DOUBLE cast rather than rounding through a target DECIMAL.
fn wide_double_literal(text: &str) -> bool {
    let Some((whole, fraction)) = text.split_once('.') else {
        return false;
    };
    let precision = whole.len() + fraction.len();
    precision <= usize::from(INT64_DECIMAL_WIDTH)
        && (precision > usize::from(DOUBLE_DECIMAL_DIGITS)
            || fraction.len() > usize::from(NUMERIC_SCALE))
        && !whole.is_empty()
        && !fraction.is_empty()
        && whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
}

/// A typed decimal literal can exceed the standalone numeric range without passing through DOUBLE.
fn wide_decimal(value: &Value, precision: u8, scale: u8) -> Option<String> {
    let (negative, node) = match value.get("neg") {
        Some(neg) => (true, &neg["this"]),
        None => (false, value),
    };
    let literal = &node["literal"];
    let text = literal["value"].as_str()?;
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if !matches!(literal["literal_type"].as_str(), Some("number"))
        || whole.len() > usize::from(precision - scale)
        || fraction.len() > usize::from(scale)
        || whole.is_empty()
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    if text.contains('.') {
        if whole.len() <= usize::from(NUMERIC_INTEGER_DIGITS)
            && fraction.len() <= usize::from(NUMERIC_SCALE)
        {
            return None;
        }
    } else if let Ok(magnitude) = whole.parse::<u64>()
        && magnitude <= i64::MAX as u64 + u64::from(negative)
    {
        return None;
    }
    let sign = if negative { "-" } else { "" };
    Some(format!(
        "CAST('{sign}{text}' AS DECIMAL({precision},{scale}))"
    ))
}

/// Rounding a large BIGINT cannot cross a DOUBLE strictly inside the exact integer range.
fn small_double_column(node: &Value, input: &Input) -> bool {
    let Ok((key, DuckdbType::Double)) = column(&node["column"], &input.columns) else {
        return false;
    };
    let Some((_, values)) = input.numeric_values.iter().find(|(k, _)| *k == key) else {
        return false;
    };
    values
        .iter()
        .flatten()
        .all(|v| v.abs() < (1_u64 << f64::MANTISSA_DIGITS) as f64)
}

fn comparable(a: DuckdbType, b: DuckdbType) -> Result<(), Refusal> {
    if (a == b
        && !matches!(
            a,
            DuckdbType::Interval | DuckdbType::List(_) | DuckdbType::Array { .. }
        ))
        || matches!(
            (a, b),
            (DuckdbType::Signed { .. }, DuckdbType::Signed { .. })
        )
    {
        return Ok(());
    }
    Err(outside(
        "comparison",
        format!("no shared comparison type for {a:?} and {b:?}"),
    ))
}

pub(super) fn binary_literal(bytes: &[u8]) -> String {
    let hex = bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<String>();
    format!("UNHEX('{hex}')")
}

pub(super) fn string_literal(text: &str) -> String {
    if text.contains(['\'', '\\', '$']) {
        format!("DECODE({}, 'UTF-8')", binary_literal(text.as_bytes()))
    } else {
        format!("'{text}'")
    }
}

pub(super) fn typed_text(text: &str, target: DuckdbType) -> Option<String> {
    use DuckdbType::{Blob, Date, Double, Timestamp, TimestampTz};
    match target {
        DuckdbType::Uuid => Some(string_literal(&uuid_text(text)?)),
        DuckdbType::Time => Some(format!("{}L", time_micros(text)?)),
        DuckdbType::Interval => Some(interval_sql(checked_interval(text)?)),
        Blob => Some(binary_literal(&blob_text(text)?)),
        Double => {
            let value = match text.to_ascii_lowercase().as_str() {
                "inf" | "+inf" | "infinity" => "Infinity",
                "-inf" | "-infinity" => "-Infinity",
                "nan" => "NaN",
                _ if text.parse::<f64>().is_ok_and(f64::is_finite) => text,
                _ => return None,
            };
            Some(format!("CAST('{value}' AS DOUBLE)"))
        }
        Date if text.len() == "YYYY-MM-DD".len()
            && text.bytes().all(|b| b.is_ascii_digit() || b == b'-') =>
        {
            naive_instant(text)?;
            Some(format!("DATE '{text}'"))
        }
        Timestamp => Some(format!(
            "CAST(TIMESTAMP_MICROS({}) AS TIMESTAMP_NTZ)",
            naive_instant(text)?
        )),
        TimestampTz => Some(format!(
            "TIMESTAMP_MICROS({})",
            zoned_instant(text).or_else(|| naive_instant(text))?
        )),
        _ => None,
    }
}

pub(super) fn cast_type(source: DuckdbType, target: DuckdbType) -> Result<String, Refusal> {
    use DuckdbType::{Boolean, Decimal, Double, Null, Signed, Varchar};
    let exact = source == Null
        || source == target
        || match (source, target) {
            (Signed { bits: a }, Signed { bits: b }) => a <= b,
            (Signed { .. }, Varchar | Double) => true,
            (Decimal { precision, scale }, Varchar) => precision > scale,
            (DuckdbType::List(from), DuckdbType::List(to)) => matches!(
                (from.get(), to.get()),
                (DuckdbType::BIGINT, DuckdbType::INTEGER)
                    | (DuckdbType::INTEGER, DuckdbType::BIGINT)
            ),
            (Signed { bits }, Decimal { precision, scale }) => {
                precision - scale
                    >= match bits {
                        32 => 10,
                        _ => 19,
                    }
            }
            (
                Decimal {
                    precision: p,
                    scale: s,
                },
                Decimal { precision, scale },
            ) => s <= scale && p - s <= precision - scale,
            (Decimal { precision, .. }, Double) => precision <= DOUBLE_DECIMAL_DIGITS,
            _ => false,
        };
    match target {
        Boolean if exact => Ok("BOOLEAN".to_owned()),
        DuckdbType::Time if exact => Ok("BIGINT".to_owned()),
        DuckdbType::Interval if exact => Ok("ARRAY<BIGINT>".to_owned()),
        DuckdbType::List(_) | DuckdbType::Array { .. } if exact => {
            let ty = element_type(target)?;
            Ok(format!("ARRAY<{}>", cast_type(ty, ty)?))
        }
        DuckdbType::Date if exact => Ok("DATE".to_owned()),
        DuckdbType::Timestamp if exact => Ok("TIMESTAMP_NTZ".to_owned()),
        DuckdbType::TimestampTz if exact => Ok("TIMESTAMP".to_owned()),
        DuckdbType::Blob if exact => Ok("BINARY".to_owned()),
        DuckdbType::Uuid if exact => Ok("STRING".to_owned()),
        Varchar if exact => Ok("STRING".to_owned()),
        Double if exact => Ok("DOUBLE".to_owned()),
        DuckdbType::INTEGER if exact => Ok("INT".to_owned()),
        DuckdbType::BIGINT if exact => Ok("BIGINT".to_owned()),
        Decimal { precision, scale } if exact => Ok(format!("DECIMAL({precision},{scale})")),
        _ => Err(outside(
            "cast",
            format!("no Databricks cast from {source:?} to {target:?}"),
        )),
    }
}

fn literal(kind: &str, payload: &Value) -> Result<(String, DuckdbType), Refusal> {
    match kind {
        "null" => return Ok(("NULL".to_owned(), DuckdbType::Null)),
        "boolean" => {
            let fields = understood(payload, kind, &["value"])?;
            return Ok((flag(fields, "value").to_string(), DuckdbType::Boolean));
        }
        _ => {}
    }
    let negative = matches!(kind, "neg");
    let payload = if negative {
        let neg = understood(payload, kind, &["this"])?;
        &field(neg, "this")["literal"]
    } else {
        payload
    };
    let fields = understood(payload, "literal", &["literal_type", "value"])?;
    let tag = field(fields, "literal_type").as_str();
    let value = field(fields, "value");
    let text = match tag {
        Some("tagged_dollar_string") => value[0].as_str(),
        _ => value.as_str(),
    }
    .ok_or_else(|| outside(kind, "expected a literal value".to_owned()))?;
    match tag {
        Some(tag @ ("date" | "time" | "timestamp")) if !negative => {
            let ty = match tag {
                "date" => DuckdbType::Date,
                "time" => DuckdbType::Time,
                _ => DuckdbType::Timestamp,
            };
            typed_text(text, ty)
                .map(|sql| (sql, ty))
                .ok_or_else(|| outside(kind, format!("unsupported {tag} literal")))
        }
        Some("hex_string")
            if !negative
                && text.len().is_multiple_of(2)
                && text.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            Ok((format!("UNHEX('{text}')"), DuckdbType::Blob))
        }
        Some("string" | "escape_string" | "dollar_string" | "tagged_dollar_string")
            if !negative && !text.contains('\0') =>
        {
            Ok((string_literal(text), DuckdbType::Varchar))
        }
        Some("number") if text.contains(['e', 'E']) => {
            let Ok(value) = text.parse::<f64>() else {
                return Err(outside(kind, "invalid scientific notation".to_owned()));
            };
            if !value.is_finite() {
                return Err(outside(kind, "expected a finite number".to_owned()));
            }
            let value = if negative { -value } else { value };
            Ok((format!("CAST('{value:?}' AS DOUBLE)"), DuckdbType::Double))
        }
        Some("number") => {
            let limits = Limits::default();
            let value = number(text, negative, limits).and_then(|value| {
                numeric_fits(value.data_type, limits)?;
                Ok(value)
            }).map_err(|mut failure| {
                failure.reason = format!("no exact Databricks conversion for numeric literal `{text}`: expected a signed 64-bit integer or a decimal with at most 29 whole and 9 fractional digits");
                failure
            })?;
            let sql = match (value.constant, value.data_type) {
                (Some(Constant::Int(n)), DuckdbType::INTEGER) => format!("CAST('{n}' AS INT)"),
                (Some(Constant::Int(n)), DuckdbType::BIGINT) => format!("CAST('{n}' AS BIGINT)"),
                (Some(Constant::Decimal(n)), DuckdbType::Decimal { precision, scale }) => format!(
                    "CAST('{}' AS DECIMAL({precision},{scale}))",
                    decimal_text(n, scale)
                ),
                _ => {
                    return Err(outside(
                        kind,
                        "expected an integer or fixed-point literal".to_owned(),
                    ));
                }
            };
            Ok((sql, value.data_type))
        }
        _ => Err(outside(
            kind,
            "unsupported literal or string escape".to_owned(),
        )),
    }
}

fn subscript(
    node: &Value,
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if let Some(args) = weekday(node) {
        return step_call(&args, None, columns, log);
    }
    for convert in [
        steps::h3_cells,
        steps::h3_ordered,
        steps::h3_polygon,
        steps::h3_disk,
        steps::h3_children,
        checked_maps::sorted_keys,
        cell_reader,
        cell_index_reader,
        geohash_point,
        parsed_decimal,
        decimal_string,
    ] {
        if let Some(result) = convert(node, columns, log)? {
            return Ok(result);
        }
    }
    if let Some(sql) = phonetic_key(node, columns, log)? {
        return Ok((sql, DuckdbType::Varchar));
    }
    if let Some(result) = folded_similarity(node, columns, log)? {
        return Ok(result);
    }
    if let Some(sql) = positions::slice(node, columns, log)? {
        return Ok((sql, DuckdbType::Varchar));
    }
    if let Some(sql) = positions::tokens(node, columns, log)? {
        return Ok((sql, DuckdbType::list_of(DuckdbType::Varchar)));
    }
    let payload = &node["subscript"];
    let fields = understood(payload, "subscript", &["this", "index"])?;
    if let Some(value) = date_pair(payload, columns, log)? {
        return Ok(value);
    }
    if columns.columns.is_empty()
        && let [(parameter, members)] = columns.records.as_slice()
        && let Some(column) = field(fields, "this").get("column")
        && name(field(understood(column, "column", &["name"])?, "name"))?
            .eq_ignore_ascii_case(parameter)
        && let Some((key, ty)) = member(members, field(fields, "index"))?
    {
        return Ok((format!("`{parameter}`.`{key}`"), *ty));
    }
    let (sql, ty) = match expression(field(fields, "this"), columns, log) {
        Ok(value) => value,
        Err(refusal) => return applied(node, columns, log)?.ok_or(refusal),
    };
    if matches!(ty, DuckdbType::List(_))
        && let Some(slice) = field(fields, "index").get("slice")
    {
        return Ok((stepped_slice(&sql, slice, columns, log)?, ty));
    }
    let index = expression(field(fields, "index"), columns, log)?;
    if ty == DuckdbType::Varchar {
        let _rule = log.rule(TEXT_RULE);
        return text_index(&sql, &index);
    }
    if ty == DuckdbType::list_of(DuckdbType::Blob) {
        return element_at(&sql, DuckdbType::Blob, &index);
    }
    if let DuckdbType::List(element) = ty
        && let decimal @ DuckdbType::Decimal { .. } = element.get()
        && field(fields, "this").get("function").is_some()
    {
        return element_at(&sql, decimal, &index);
    }
    element_at(&sql, element_type(ty)?, &index)
}
