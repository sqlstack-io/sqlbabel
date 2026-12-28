//! The input fixture, `input AS (SELECT * FROM values('ordinal UInt32, x1 T1, ...', (1, ...), ...))`, as a DuckDB `VALUES` list.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::conversions::zero_padded;
use crate::clickhouse::conversion::_helpers::queries::query::Table;
use crate::clickhouse::conversion::_helpers::support::scope::Column;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, list, node_kind, quoted, refused, refused_type, understood,
};
use crate::clickhouse::conversion::_helpers::support::typing::parsed_type;
use crate::clickhouse::conversion::constants::{
    CLOCK_TEXT_LENGTH, DATE_RANGE, DATE_TEXT_LENGTH, DATE32_RANGE, DATETIME_RANGE,
    DATETIME64_RANGE, FIXTURE_RULE, NEGATIVE_ZERO_BITS, WHOLE_FLOAT_LIMIT,
};
use crate::clickhouse::conversion::models::ClickHouseType;

/// One cell as written: a number with its sign, a string, or NULL.
enum Cell {
    /// A number literal, `-` before it when negated.
    Number(String),
    /// A string's value.
    Text(String),
    /// `NULL`.
    Null,
}

/// The fixture `name` defines, refused unless it is exactly `SELECT * FROM values('structure', rows...)`.
pub(crate) fn fixture(name: &str, node: &Value, log: &ProvenanceLog) -> Result<Table, Refusal> {
    let not_fixture = || {
        refused(
            "cte",
            format!("no rule converts `{name}` unless it is `SELECT * FROM values('...', ...)`"),
        )
    };
    let Some(("select", payload)) = node_kind(node) else {
        return Err(not_fixture());
    };
    let select = understood(payload, "select", &["expressions", "from"])?;
    let [item] = list(select, "expressions") else {
        return Err(not_fixture());
    };
    let Some(("star", star)) = node_kind(item) else {
        return Err(not_fixture());
    };
    understood(star, "star", &[])?;
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Err(not_fixture());
    };
    let Some(("function", function)) = node_kind(source) else {
        return Err(not_fixture());
    };
    let function = understood(function, "function", &["name", "args", "set_quantifier"])?;
    if field(function, "name").as_str() != Some("values")
        || !matches!(
            field(function, "set_quantifier").as_str(),
            None | Some("none")
        )
    {
        return Err(not_fixture());
    }
    let [structure, rows @ ..] = list(function, "args") else {
        return Err(not_fixture());
    };
    let Some(Cell::Text(structure)) = cell(structure) else {
        return Err(not_fixture());
    };
    let mut columns = structure_columns(&structure)?;
    let mut bounds: Vec<Option<Vec<i128>>> = columns
        .iter()
        .map(|column| column.data_type.is_number().then(Vec::new))
        .collect();
    let _rule = log.rule(FIXTURE_RULE);
    let mut rows_sql: Vec<String> = Vec::with_capacity(rows.len());
    for row in rows {
        let cells: Vec<&Value> = match node_kind(row) {
            Some(("tuple", tuple)) => {
                list(understood(tuple, "tuple", &["expressions"])?, "expressions")
                    .iter()
                    .collect()
            }
            Some(("paren", paren)) => vec![field(understood(paren, "paren", &["this"])?, "this")],
            _ => vec![row],
        };
        if cells.len() != columns.len() {
            return Err(refused(
                "values",
                format!(
                    "a row has {} values for {} columns",
                    cells.len(),
                    columns.len()
                ),
            ));
        }
        let mut written: Vec<String> = Vec::with_capacity(cells.len());
        for ((value, column), seen) in cells.into_iter().zip(&mut columns).zip(&mut bounds) {
            if let ClickHouseType::Array { .. } = column.data_type {
                let invalid = || refused("values", "expected an Array(Int32) literal".to_owned());
                let Some(("array", array)) = node_kind(value) else {
                    return Err(invalid());
                };
                let array = understood(array, "array", &["expressions"])?;
                let mut elements: Vec<String> = Vec::new();
                for item in list(array, "expressions") {
                    let Some(Cell::Number(digits)) = cell(item) else {
                        return Err(invalid());
                    };
                    let number = digits.parse::<i32>().map_err(|_| invalid())?;
                    elements.push(number.to_string());
                }
                written.push(format!("CAST([{}] AS INTEGER[])", elements.join(", ")));
                continue;
            }
            let Some(value) = cell(value) else {
                return Err(refused(
                    "values",
                    format!(
                        "no rule reads this value of the input column `{}`",
                        column.name
                    ),
                ));
            };
            if let Cell::Text(text) = &value {
                column.max_bytes = column.max_bytes.max(text.len());
            }
            if column.data_type == ClickHouseType::String {
                match &value {
                    Cell::Text(text) => column.texts.push(Some(text.clone())),
                    Cell::Null => column.texts.push(None),
                    Cell::Number(_) => {}
                }
            }
            let number = match (&value, &column.data_type) {
                (Cell::Number(digits), _) => Some(digits),
                (Cell::Text(digits), ClickHouseType::Decimal { .. }) => Some(digits),
                _ => None,
            };
            if let (Some(values), Some(digits)) = (seen.as_mut(), number) {
                match digits.parse::<i128>() {
                    Ok(number) => values.push(number),
                    Err(_) => match decimal_number(digits)
                        .filter(|number| number.abs() < WHOLE_FLOAT_LIMIT)
                    {
                        Some(number) => values.push(number.trunc() as i128),
                        None => *seen = None,
                    },
                }
            }
            written.push(cell_sql(value, column)?);
        }
        rows_sql.push(format!("({})", written.join(", ")));
    }
    if rows_sql.is_empty() {
        return Err(not_fixture());
    }
    for (column, values) in columns.iter_mut().zip(bounds) {
        if let Some(values) = values {
            column.bounds = values
                .iter()
                .min()
                .copied()
                .zip(values.iter().max().copied());
            if matches!(column.data_type, ClickHouseType::Integer { .. }) {
                column.integers = values;
            }
        }
    }
    let names: Vec<String> = columns.iter().map(|column| quoted(&column.name)).collect();
    Ok(Table {
        name: name.to_owned(),
        rows: rows.len(),
        sql: format!(
            "{} AS (SELECT * FROM (VALUES {}) AS {}({}))",
            quoted(name),
            rows_sql.join(", "),
            quoted(name),
            names.join(", ")
        ),
        columns,
    })
}

/// The columns a structure string declares, `name Type, ...`, each of a type a rule holds.
fn structure_columns(structure: &str) -> Result<Vec<Column>, Refusal> {
    let mut columns: Vec<Column> = Vec::new();
    for declaration in top_level(structure) {
        let declaration = declaration.trim();
        let Some((name, written)) = declaration.split_once(' ') else {
            return Err(refused(
                "values",
                format!("no rule reads the column declaration `{declaration}`"),
            ));
        };
        let valid_name = !name.is_empty()
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            && !name.as_bytes()[0].is_ascii_digit();
        if !valid_name {
            return Err(refused(
                "values",
                format!("no rule reads the column name `{name}`"),
            ));
        }
        let unheld = || {
            refused_type(
                written,
                format!("no rule holds the input column `{name}` of type {written}"),
            )
        };
        let (data_type, nullable) = match written.trim() {
            "Array(Int32)" => (
                ClickHouseType::Array {
                    element: "Int32",
                    nullable: false,
                    target: "INTEGER",
                },
                false,
            ),
            _ => parsed_type(written).ok_or_else(unheld)?,
        };
        if matches!(data_type, ClickHouseType::Integer { bits: 128, .. }) {
            return Err(unheld());
        }
        if columns
            .iter()
            .any(|column: &Column| column.name.eq_ignore_ascii_case(name))
        {
            return Err(refused(
                "values",
                format!("`{name}` is declared twice, or twice but for case"),
            ));
        }
        columns.push(Column {
            name: name.to_owned(),
            data_type,
            nullable,
            bounds: None,
            integers: Vec::new(),
            texts: Vec::new(),
            max_bytes: 0,
        });
    }
    Ok(columns)
}

/// `text` split at its commas outside parentheses.
fn top_level(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = Vec::new();
    let (mut depth, mut start) = (0usize, 0usize);
    for (index, character) in text.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&text[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

/// A cell as written: a literal, a negated number, or NULL; `None` for any other expression.
fn cell(node: &Value) -> Option<Cell> {
    match node_kind(node)? {
        ("null", _) => Some(Cell::Null),
        ("literal", literal) => {
            let value = literal.get("value")?.as_str()?.to_owned();
            match literal.get("literal_type")?.as_str()? {
                "number" => Some(Cell::Number(value)),
                "string" => Some(Cell::Text(value)),
                _ => None,
            }
        }
        ("column", column)
            if special_float(column.get("name")?.get("name")?.as_str()?).is_some() =>
        {
            Some(Cell::Number(
                column.get("name")?.get("name")?.as_str()?.to_owned(),
            ))
        }
        ("neg", neg) => match cell(neg.get("this")?)? {
            Cell::Number(digits) if !digits.starts_with('-') => {
                Some(Cell::Number(format!("-{digits}")))
            }
            _ => None,
        },
        _ => None,
    }
}

/// One cell as DuckDB SQL of its column's type, holding the value ClickHouse stores; refused where ClickHouse would clamp, round or raise. A negative zero is written as text, as DuckDB reads `-0.0` as a decimal, which has no negative zero.
fn cell_sql(value: Cell, column: &Column) -> Result<String, Refusal> {
    let outside = || {
        refused(
            "values",
            format!(
                "no rule stores this value in the input column `{}` as ClickHouse does",
                column.name
            ),
        )
    };
    let duckdb = column.data_type.duckdb_name();
    let text = match value {
        Cell::Null if column.nullable => return Ok(format!("CAST(NULL AS {duckdb})")),
        Cell::Null => return Err(outside()),
        Cell::Number(digits) => digits,
        Cell::Text(text) if matches!(column.data_type, ClickHouseType::Decimal { .. }) => text,
        Cell::Text(text) => {
            return text_cell(&text, &column.data_type)
                .ok_or_else(outside)
                .map(|sql| format!("CAST({sql} AS {duckdb})"));
        }
    };
    let sql = match column.data_type {
        ClickHouseType::Integer { .. } | ClickHouseType::Bool => {
            let (low, high) = column.data_type.range().ok_or_else(outside)?;
            let number: i128 = text.parse().map_err(|_| outside())?;
            if !(low..=high).contains(&number) {
                return Err(outside());
            }
            match column.data_type {
                ClickHouseType::Bool => (number == 1).to_string(),
                _ => number.to_string(),
            }
        }
        ClickHouseType::Float32 | ClickHouseType::Float64 if special_float(&text).is_some() => {
            format!("'{}'", special_float(&text).unwrap_or_default())
        }
        ClickHouseType::Float64 | ClickHouseType::Float32 => {
            let number: f64 = decimal_number(&text).ok_or_else(outside)?;
            if column.data_type == ClickHouseType::Float32 && f64::from(number as f32) != number {
                return Err(outside());
            }
            match number.to_bits() == NEGATIVE_ZERO_BITS {
                true => "'-0.0'".to_owned(),
                false => format!("{number:?}"),
            }
        }
        ClickHouseType::Decimal { precision, scale } => {
            decimal_cell(&text, (precision, scale)).ok_or_else(outside)?
        }
        _ => return Err(outside()),
    };
    Ok(format!("CAST({sql} AS {duckdb})"))
}

/// A plain decimal number's value: digits with an optional sign, point and exponent, no hex and no words.
fn decimal_number(text: &str) -> Option<f64> {
    let body = text.strip_prefix('-').unwrap_or(text);
    let plain = !body.is_empty()
        && body.as_bytes()[0].is_ascii_digit()
        && body
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-'))
        && !body.starts_with("0x")
        && !body.starts_with("0b");
    match (plain, text.parse()) {
        (true, Ok(number)) => Some(number),
        _ => None,
    }
}

/// The DuckDB spelling of a float word ClickHouse reads in any case: `inf`, `infinity` or `nan`, signed.
fn special_float(text: &str) -> Option<&'static str> {
    let (negative, word) = match text.strip_prefix('-') {
        Some(word) => (true, word),
        None => (false, text),
    };
    match (word.to_ascii_lowercase().as_str(), negative) {
        ("inf" | "infinity", false) => Some("inf"),
        ("inf" | "infinity", true) => Some("-inf"),
        ("nan", _) => Some("nan"),
        _ => None,
    }
}

/// A decimal cell's exact digits, `-12.5`, when they fit `Decimal(precision, scale)` without rounding.
fn decimal_cell(text: &str, (precision, scale): (u8, u8)) -> Option<String> {
    let body = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = body.split_once('.').unwrap_or((body, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let significant = whole.trim_start_matches('0').len();
    (!whole.is_empty()
        && digits(whole)
        && digits(fraction)
        && fraction.len() <= usize::from(scale)
        && significant <= usize::from(precision - scale))
    .then(|| text.to_owned())
}

/// `text` when it is a date written `YYYY-MM-DD`.
fn date(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    (bytes.len() == DATE_TEXT_LENGTH
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit()))
    .then_some(text)
}

/// A string cell as a DuckDB literal of what ClickHouse stores from it: text as it is, a `FixedString`'s padded with zero bytes to its length and refused beyond it, dates and times only in their plain form within range.
fn text_cell(text: &str, data_type: &ClickHouseType) -> Option<String> {
    let literal = format!("'{}'", text.replace('\'', "''"));
    let time = |text: &str, fraction: u8| {
        let (clock, digits) = match text.split_once('.') {
            Some((clock, digits)) => (clock, digits),
            None => (text, ""),
        };
        let bytes = clock.as_bytes();
        (bytes.len() == CLOCK_TEXT_LENGTH
            && bytes[2] == b':'
            && bytes[5] == b':'
            && digits.len() <= usize::from(fraction)
            && digits.bytes().all(|byte| byte.is_ascii_digit())
            && bytes
                .iter()
                .enumerate()
                .all(|(index, byte)| matches!(index, 2 | 5) || byte.is_ascii_digit()))
        .then_some(())
    };
    let within = |value: &str, (low, high): (&str, &str)| (low..=high).contains(&value);
    match data_type {
        ClickHouseType::String => Some(literal),
        ClickHouseType::FixedString { length } => Some(zero_padded(
            &literal,
            (*length as usize).checked_sub(text.len())?,
        )),
        ClickHouseType::Date => within(date(text)?, DATE_RANGE).then_some(literal),
        ClickHouseType::Date32 => within(date(text)?, DATE32_RANGE).then_some(literal),
        ClickHouseType::DateTime | ClickHouseType::DateTime64 { .. } => {
            let (day, clock) = text.split_once(' ')?;
            date(day)?;
            let fraction = match data_type {
                ClickHouseType::DateTime64 { precision } => precision,
                _ => &0,
            };
            time(clock, *fraction)?;
            let range = match data_type {
                ClickHouseType::DateTime => DATETIME_RANGE,
                _ => DATETIME64_RANGE,
            };
            within(&text[..19], range).then_some(literal)
        }
        _ => None,
    }
}
