//! Preserve DuckDB's formatting where Java and DuckDB differ on rounding or field width.

use serde_json::Value;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    column, string_literal, typed_text,
};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::formatting::{
    BAR_MAX_WIDTH, BAR_WIDTH, BYTE_UNITS, Kind, bar_text, fmt_fields, printf_fields,
};
use crate::duckdb::conversion::_helpers::expressions::json_numbers::printed_double;
use crate::duckdb::conversion::constants::{
    BINARY_UNITS, DECIMAL_UNITS, TO_BASE_LENGTHS, TO_BASE_RADIXES,
};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

type Scalar = (String, DuckdbType);

pub(super) fn doubles(
    node: &Value,
    input: &Input,
    render: impl Fn(f64) -> Option<String>,
) -> Option<String> {
    let Ok((key, DuckdbType::Double)) = column(node.get("column")?, &input.columns) else {
        return None;
    };
    let (_, values) = input.numeric_values.iter().find(|(name, _)| *name == key)?;
    let mut arms: Vec<String> = Vec::new();
    for &x in values.iter().flatten() {
        let number = typed_text(&format!("{x:?}"), DuckdbType::Double)?;
        arms.push(format!(
            "WHEN {number} THEN {}",
            string_literal(&render(x)?)
        ));
    }
    if arms.is_empty() {
        return Some("CAST(NULL AS STRING)".to_owned());
    }
    Some(format!(
        "CASE `{key}` {} ELSE IF(`{key}` IS NULL, NULL, RAISE_ERROR('Unexpected numeric value')) END",
        arms.join(" ")
    ))
}

/// DuckDB multiplies in DOUBLE. Require both the integer and its product to be exact.
pub(super) fn parsed_size(key: &str, values: &[String]) -> Option<String> {
    if values.is_empty() {
        return Some("NULL".to_owned());
    }
    let mut sql = format!("CASE `{key}`");
    for text in values {
        let (digits, suffix) = text.split_at(text.find(|c: char| !c.is_ascii_digit())?);
        let unit = suffix.trim_start_matches(' ').to_ascii_lowercase();
        let (_, factor) = BYTE_UNITS
            .iter()
            .find(|(names, _)| names.contains(&unit.as_str()))?;
        let Ok(amount) = digits.parse::<u64>() else {
            return None;
        };
        let bytes = amount.checked_mul(*factor)?;
        if bytes > 1 << f64::MANTISSA_DIGITS {
            return None;
        }
        sql.push_str(&format!(" WHEN {} THEN {bytes}L", string_literal(text)));
    }
    Some(format!("{sql} END"))
}

fn size(sql: &str, decimal: bool) -> String {
    let (base, units) = if decimal { DECIMAL_UNITS } else { BINARY_UNITS };
    let n = format!("ABS(CAST({sql} AS DECIMAL(20,0)))");
    let mut result = format!("CONCAT(IF({sql} < 0, '-', ''), CASE");
    for (i, unit) in units.iter().enumerate().rev() {
        let lower = base.pow(i as u32);
        let divisor = lower * base;
        result.push_str(&format!(" WHEN {n} >= {divisor}L THEN CONCAT(CAST(({n} DIV {divisor}L) AS STRING), '.', CAST((((({n} % {divisor}L) DIV {lower}L) * 10) DIV {base}) AS STRING), ' {unit}')"));
    }
    format!("{result} ELSE CONCAT(CAST({n} AS STRING), IF({n} = 1, ' byte', ' bytes')) END)")
}

fn pattern(name: &str, args: &[Scalar], raw: &[Value], input: &Input) -> Option<String> {
    let Ok(pattern) = literal(raw.first()?) else {
        return None;
    };
    let types: Vec<_> = args.iter().skip(1).map(|arg| arg.1).collect();
    let fields = if matches!(name, "printf") {
        printf_fields(pattern)?
    } else {
        fmt_fields(pattern, &types)?
    };
    let mut parts: Vec<String> = Vec::new();
    let mut values = fields.written.iter();
    let mut chars = fields.spec.chars().peekable();
    let mut text = String::new();
    while let Some(c) = chars.next() {
        if c != '%' || chars.next_if_eq(&'%').is_some() {
            text.push(c);
            continue;
        }
        if !text.is_empty() {
            parts.push(string_literal(&text));
            text.clear();
        }
        let left = chars.next_if_eq(&'-').is_some();
        if chars.peek() == Some(&'0') {
            return None;
        }
        let mut width = String::new();
        while let Some(c) = chars.next_if(char::is_ascii_digit) {
            width.push(c);
        }
        if !matches!(chars.next()?, 's' | 'd') {
            return None;
        }
        let &(index, kind) = values.next()?;
        let (sql, ty) = args.get(index + 1)?;
        let value = match (kind, ty) {
            (Kind::Text, DuckdbType::Varchar) => sql.clone(),
            (Kind::Integer, DuckdbType::Signed { .. }) => format!("CAST({sql} AS STRING)"),
            (Kind::Fixed(places), DuckdbType::Double) => doubles(&raw[index + 1], input, |x| {
                Some(format!("{x:.prec$}", prec = usize::from(places)).to_ascii_lowercase())
            })?,
            _ => return None,
        };
        if width.is_empty() {
            parts.push(value);
        } else {
            let pad = if left { "RPAD" } else { "LPAD" };
            parts.push(format!(
                "{pad}({value}, GREATEST(LENGTH({value}), {width}), ' ')"
            ));
        }
    }
    if !text.is_empty() {
        parts.push(string_literal(&text));
    }
    if parts.is_empty() || fields.written.len() != types.len() {
        return None;
    }
    Some(format!("CONCAT({})", parts.join(", ")))
}

fn valid_base_args(raw: &[Value], input: &Input) -> bool {
    let bounds = [(0, i128::from(i64::MAX)), TO_BASE_RADIXES, TO_BASE_LENGTHS];
    for (arg, (low, high)) in raw.iter().zip(bounds) {
        if let Ok((key, _)) = column(&arg["column"], &input.columns) {
            let Some((_, rows)) = input.numeric_values.iter().find(|(k, _)| *k == key) else {
                return false;
            };
            if rows
                .iter()
                .flatten()
                .any(|x| !(low as f64..=high as f64).contains(x))
            {
                return false;
            }
            continue;
        }
        let Some(text) = arg["literal"]["value"].as_str() else {
            return false;
        };
        if !text
            .parse::<i128>()
            .is_ok_and(|n| (low..=high).contains(&n))
        {
            return false;
        }
    }
    true
}

pub(super) fn formatted(
    name: &str,
    args: &[Scalar],
    raw: &[Value],
    input: &Input,
) -> Option<String> {
    use DuckdbType::{Double, Varchar};
    match (name, args) {
        (
            "to_base",
            [
                (number, DuckdbType::INTEGER | DuckdbType::BIGINT),
                (base, DuckdbType::INTEGER),
                rest @ ..,
            ],
        ) if matches!(rest, [] | [(_, DuckdbType::INTEGER)]) => {
            if !valid_base_args(raw, input) {
                for arg in raw {
                    let Ok((key, _)) = column(&arg["column"], &input.columns) else {
                        continue;
                    };
                    if let Some((_, rows)) = input.numeric_values.iter().find(|(k, _)| *k == key)
                        && rows.iter().all(Option::is_none)
                    {
                        return Some("CAST(NULL AS STRING)".to_owned());
                    }
                }
                return None;
            }
            let width = rest.first().map_or("0", |arg| arg.0.as_str());
            let digits = format!("CONV(CAST({number} AS STRING), 10, {base})");
            Some(format!(
                "IF({width} IS NULL, NULL, LPAD({digits}, GREATEST({width}, LENGTH({digits})), '0'))"
            ))
        }
        (
            "format_bytes" | "formatreadablesize" | "pg_size_pretty" | "formatreadabledecimalsize",
            [(sql, DuckdbType::Signed { .. })],
        ) => Some(size(sql, matches!(name, "formatreadabledecimalsize"))),
        ("concat", _) if args.iter().any(|(_, ty)| *ty == Double) => {
            let mut parts: Vec<String> = Vec::new();
            for ((sql, ty), node) in args.iter().zip(raw) {
                parts.push(match ty {
                    Double => doubles(node, input, printed_double)?,
                    Varchar | DuckdbType::Signed { .. } | DuckdbType::Null => {
                        format!("CAST({sql} AS STRING)")
                    }
                    _ => return None,
                });
            }
            Some(format!("CONCAT_WS('', {})", parts.join(", ")))
        }
        ("format" | "printf", [(_, Varchar), _, ..]) => pattern(name, args, raw, input),
        ("bar", [(_, Double), _, _, rest @ ..]) => {
            let bound = |i: usize| -> Option<f64> {
                if args[i].1 != DuckdbType::INTEGER {
                    return None;
                }
                let Ok(value) = raw[i]["literal"]["value"].as_str()?.parse::<i32>() else {
                    return None;
                };
                Some(f64::from(value))
            };
            let (low, high) = (bound(1)?, bound(2)?);
            let width = match rest {
                [] => BAR_WIDTH,
                [_] => bound(3)?,
                _ => return None,
            };
            if high <= low || !(1.0..=BAR_MAX_WIDTH).contains(&width) {
                return None;
            }
            doubles(&raw[0], input, |x| Some(bar_text(x, low, high, width)))
        }
        _ => None,
    }
}
