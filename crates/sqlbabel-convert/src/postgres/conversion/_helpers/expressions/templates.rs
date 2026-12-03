//! `to_char` with a literal format template, and `to_date`, `to_timestamp` and `to_number` of text by one, which `readers` and `numbers` read: PostgreSQL's template read into its patterns as its own parser reads them, each pattern of the named subset written as one argument of a DuckDB `printf`, and any other pattern refused by name.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::numbers::to_number;
use crate::postgres::conversion::_helpers::expressions::readers::reader;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};
use crate::postgres::text_formats::constants::{
    DATETIME_PATTERNS, FILL_MODE_PREFIXES, NAME_WIDTH, ORDINAL_SUFFIXES, READER_FUNCTIONS,
    TEMPLATE_FUNCTIONS, TEMPLATE_RULE, TO_CHAR_FUNCTION, TO_NUMBER_FUNCTION, UNSUPPORTED_AFFIXES,
};

/// One piece of a datetime template: text copied as written, or a pattern with its fill-mode prefix and ordinal suffix.
#[derive(Debug, PartialEq)]
enum Piece {
    /// Text PostgreSQL copies to the output.
    Text(String),
    /// A pattern, whether `FM` precedes it, and its `TH` (true) or `th` (false) suffix.
    Pattern {
        name: &'static str,
        fill: bool,
        ordinal: Option<bool>,
    },
}

/// `to_char` of a date, timestamp or integer and a literal template; the refusal of a template other than one text literal for any type a template function reads; `None` for any other call. `to_date` and `to_number` read only text, which char also casts to; PostgreSQL has neither for another type, so any other argument is refused as outside the rule.
pub(crate) fn template_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let [value, template] = args else {
        return None;
    };
    if !TEMPLATE_FUNCTIONS.contains(&name)
        || !matches!(template.data_type, PostgresType::Text | PostgresType::Null)
    {
        return None;
    }
    let dated = value.data_type.is_dated();
    let integral = matches!(
        value.data_type,
        PostgresType::SmallInt | PostgresType::Integer | PostgresType::BigInt
    );
    let read = match name {
        "to_char" => {
            dated
                || integral
                || value.data_type.is_float()
                || matches!(
                    value.data_type,
                    PostgresType::Numeric { .. } | PostgresType::Interval
                )
        }
        _ => matches!(value.data_type, PostgresType::Text | PostgresType::Null),
    };
    if name == TO_CHAR_FUNCTION && value.data_type.is_text() && value.literal.is_none() {
        return Some(Err(outside_function(
            name,
            format!(
                "PostgreSQL has no to_char of {}, {}",
                value.data_type.name(),
                template.data_type.name()
            ),
        )));
    }
    let textual = |data_type: PostgresType| {
        data_type.is_text() || matches!(data_type, PostgresType::Bpchar { .. } | PostgresType::Null)
    };
    if matches!(name, "to_date" | TO_NUMBER_FUNCTION)
        && !(textual(value.data_type) && textual(template.data_type))
    {
        return Some(Err(outside_function(
            name,
            format!(
                "PostgreSQL has no {name} of {}, {}",
                value.data_type.name(),
                template.data_type.name()
            ),
        )));
    }
    if read && template.data_type == PostgresType::Text && template.literal.is_none() {
        return Some(Err(column_template(name)));
    }
    if READER_FUNCTIONS.contains(&name) && read {
        let _rule = site.log.rule(TEMPLATE_RULE);
        return Some(match &template.literal {
            Some(Literal::Text(text)) => reader(name, value, text),
            _ => {
                let result = match name {
                    "to_date" => PostgresType::Date,
                    _ => PostgresType::Timestamptz,
                };
                Ok(typed(
                    format!("CAST(NULL AS {})", result.duckdb_name()),
                    result,
                ))
            }
        });
    }
    if name == TO_NUMBER_FUNCTION && read {
        let _rule = site.log.rule(TEMPLATE_RULE);
        return Some(match &template.literal {
            Some(Literal::Text(text)) => to_number(value, text),
            _ => Ok(typed(
                "CAST(NULL AS DECIMAL(1, 0))".to_owned(),
                PostgresType::Numeric {
                    precision: 1,
                    scale: 0,
                    declared: false,
                    uniform: false,
                },
            )),
        });
    }
    if name != TO_CHAR_FUNCTION || !(dated || integral) {
        return None;
    }
    let _rule = site.log.rule(TEMPLATE_RULE);
    if value.data_type == PostgresType::Null || template.data_type == PostgresType::Null {
        return Some(Ok(typed(
            "CAST(NULL AS VARCHAR)".to_owned(),
            PostgresType::Text,
        )));
    }
    let Some(Literal::Text(text)) = &template.literal else {
        return None;
    };
    Some(match dated {
        true => datetime_template(value, text),
        false => integer_template(value, text),
    })
}

/// The refusal of a format template held in a column, whose patterns are known only when the statement runs.
fn column_template(name: &str) -> Refusal {
    refused_function(
        name,
        "no rule converts a format template other than one text literal, such as one held in a column, whose patterns are known only when the statement runs".to_owned(),
    )
}

/// `to_char` of a date or timestamp: one `printf` of the template's text and its patterns' values, NULL where the value is infinite, as PostgreSQL returns.
fn datetime_template(value: &Emitted, template: &str) -> Result<Emitted, Refusal> {
    if template.is_empty() {
        return Ok(typed(
            "CAST(NULL AS VARCHAR)".to_owned(),
            PostgresType::Text,
        ));
    }
    let local = match value.data_type {
        PostgresType::Timestamptz => format!("timezone('UTC', {})", value.sql),
        _ => value.sql.clone(),
    };
    let mut format = String::new();
    let mut arguments: Vec<String> = Vec::new();
    for piece in pieces(template)? {
        match piece {
            Piece::Text(text) => format.push_str(&text.replace('%', "%%")),
            Piece::Pattern {
                name,
                fill,
                ordinal,
            } => {
                let (spec, argument) = pattern_argument(name, fill, &local)?;
                format.push_str(spec);
                arguments.push(argument.clone());
                if let Some(upper) = ordinal {
                    format.push_str("%s");
                    arguments.push(ordinal_suffix(&argument, upper));
                }
            }
        }
    }
    let sql = match arguments.is_empty() {
        true => format!(
            "CASE WHEN isfinite({}) THEN {} END",
            value.sql,
            quoted_text(&format.replace("%%", "%"))
        ),
        false => format!("printf({}, {})", quoted_text(&format), arguments.join(", ")),
    };
    Ok(typed(sql, PostgresType::Text))
}

/// The `printf` conversion and the DuckDB value of one pattern of the subset over the local timestamp `local`, a numeric pattern spelled in either case; FM drops the padding of every number but `MS` and `US`, which PostgreSQL always writes in full; every value is NULL for an infinite one.
fn pattern_argument(
    name: &'static str,
    fill: bool,
    local: &str,
) -> Result<(&'static str, String), Refusal> {
    let width = |padded: &'static str| match fill {
        true => "%d",
        false => padded,
    };
    let named = |padded: &'static str| match fill {
        true => "%s",
        false => padded,
    };
    let year = format!("CASE WHEN year({local}) > 0 THEN year({local}) ELSE 1 - year({local}) END");
    let cased = |sql: String| match name.chars().take(2).collect::<String>() {
        two if two.chars().all(|character| character.is_ascii_uppercase()) => {
            format!("upper({sql})")
        }
        two if two.chars().all(|character| character.is_ascii_lowercase()) => {
            format!("lower({sql})")
        }
        _ => sql,
    };
    let numeric = name.to_ascii_uppercase();
    let field = match name {
        "AM" | "PM" | "am" | "pm" | "MONTH" | "Month" | "month" | "MON" | "Mon" | "mon" | "DAY"
        | "Day" | "day" | "DY" | "Dy" | "dy" => name,
        _ => numeric.as_str(),
    };
    Ok(match field {
        "HH24" => (width("%02d"), format!("hour({local})")),
        "HH12" | "HH" => (width("%02d"), format!("(hour({local}) + 11) % 12 + 1")),
        "MI" => (width("%02d"), format!("minute({local})")),
        "SS" => (width("%02d"), format!("second({local})")),
        "MS" => ("%03d", format!("microsecond({local}) % 1000000 // 1000")),
        "US" => ("%06d", format!("microsecond({local}) % 1000000")),
        "YYYY" => (width("%04d"), year),
        "YY" => (width("%02d"), format!("({year}) % 100")),
        "MM" => (width("%02d"), format!("month({local})")),
        "DD" => (width("%02d"), format!("day({local})")),
        "DDD" => (width("%03d"), format!("dayofyear({local})")),
        "D" => ("%d", format!("dayofweek({local}) + 1")),
        "Q" => ("%d", format!("quarter({local})")),
        "AM" | "PM" | "am" | "pm" => {
            let (morning, afternoon) = match name.starts_with(char::is_uppercase) {
                true => ("AM", "PM"),
                false => ("am", "pm"),
            };
            (
                "%s",
                format!(
                    "CASE WHEN hour({local}) < 12 THEN '{morning}' WHEN hour({local}) >= 12 THEN '{afternoon}' END"
                ),
            )
        }
        "MONTH" | "Month" | "month" => (named(NAME_WIDTH), cased(format!("monthname({local})"))),
        "MON" | "Mon" | "mon" => ("%s", cased(format!("left(monthname({local}), 3)"))),
        "DAY" | "Day" | "day" => (named(NAME_WIDTH), cased(format!("dayname({local})"))),
        "DY" | "Dy" | "dy" => ("%s", cased(format!("left(dayname({local}), 3)"))),
        _ => return Err(unsupported(name)),
    })
}

/// The ordinal suffix PostgreSQL appends to the number `value` writes: `th` after 11 to 13, else `st`, `nd` or `rd` after a last digit of 1, 2 or 3; capitals for `TH`.
fn ordinal_suffix(value: &str, upper: bool) -> String {
    let [first, second, third, other] = match upper {
        true => ["ST", "ND", "RD", "TH"],
        false => ["st", "nd", "rd", "th"],
    };
    format!(
        "CASE WHEN ({value}) % 100 BETWEEN 11 AND 13 THEN '{other}' WHEN ({value}) % 10 = 1 THEN '{first}' \
         WHEN ({value}) % 10 = 2 THEN '{second}' WHEN ({value}) % 10 = 3 THEN '{third}' ELSE '{other}' END"
    )
}

/// The refusal of a template pattern outside the subset, naming it.
fn unsupported(pattern: &str) -> Refusal {
    refused_function(
        "to_char",
        format!("no rule converts the to_char template pattern `{pattern}`"),
    )
}

/// The template's pieces as PostgreSQL's format parser reads them: at each place a fill-mode prefix, then the first pattern of its keyword table the text starts with, then an ordinal suffix; double-quoted text copied; any other character copied. A backslash, the `TM` prefix and `SP` suffix, an ordinal suffix on a name, and a prefix before no pattern, which PostgreSQL drops, are refused by name.
fn pieces(template: &str) -> Result<Vec<Piece>, Refusal> {
    if template.contains('\\') {
        return Err(unsupported("\\"));
    }
    let mut pieces: Vec<Piece> = Vec::new();
    let mut rest = template;
    let mut text = String::new();
    while !rest.is_empty() {
        if let Some(affix) = UNSUPPORTED_AFFIXES
            .iter()
            .find(|affix| rest.starts_with(**affix))
        {
            return Err(unsupported(affix));
        }
        let fill = FILL_MODE_PREFIXES
            .iter()
            .any(|prefix| rest.starts_with(prefix));
        let after = match fill {
            true => &rest[2..],
            false => rest,
        };
        if let Some(name) = keyword(after) {
            let mut tail = &after[name.len()..];
            let ordinal = ORDINAL_SUFFIXES
                .iter()
                .find(|(suffix, _)| tail.starts_with(suffix))
                .map(|(suffix, upper)| {
                    tail = &tail[suffix.len()..];
                    *upper
                });
            if tail.starts_with("SP") {
                return Err(unsupported("SP"));
            }
            if !text.is_empty() {
                pieces.push(Piece::Text(std::mem::take(&mut text)));
            }
            pieces.push(Piece::Pattern {
                name,
                fill,
                ordinal,
            });
            rest = tail;
            continue;
        }
        if fill {
            let named = UNSUPPORTED_AFFIXES
                .iter()
                .find(|affix| after.starts_with(**affix))
                .map_or(&rest[..2], |affix| *affix);
            return Err(unsupported(named));
        }
        if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').unwrap_or(quoted.len());
            text.push_str(&quoted[..end]);
            rest = quoted.get(end + 1..).unwrap_or_default();
            continue;
        }
        let character = rest.chars().next().unwrap_or_default();
        text.push(character);
        rest = &rest[character.len_utf8()..];
    }
    if !text.is_empty() {
        pieces.push(Piece::Text(text));
    }
    for piece in &pieces {
        if let Piece::Pattern { name, ordinal, .. } = piece {
            let numeric = !matches!(
                name.to_ascii_uppercase().as_str(),
                "AM" | "PM" | "MONTH" | "MON" | "DAY" | "DY"
            );
            if ordinal.is_some() && !numeric {
                return Err(unsupported(&format!("{name}TH")));
            }
        }
    }
    Ok(pieces)
}

/// The first pattern of PostgreSQL's keyword table that `text` starts with, by its first character's block in table order; supported or not.
fn keyword(text: &str) -> Option<&'static str> {
    DATETIME_PATTERNS
        .iter()
        .copied()
        .find(|pattern| text.starts_with(pattern))
}

/// `to_char` of an integer: a template of one run of `9`s or of `0`s, after `FM` or not; PostgreSQL writes the number right-aligned behind a sign place, `0`s padding with zeros, and fills every digit place with `#` when the number has more digits. A literal number is written at convert time.
fn integer_template(value: &Emitted, template: &str) -> Result<Emitted, Refusal> {
    let (fill, digits) = match FILL_MODE_PREFIXES
        .iter()
        .find_map(|prefix| template.strip_prefix(prefix))
    {
        Some(rest) => (true, rest),
        None => (false, template),
    };
    let zeros = !digits.is_empty() && digits.chars().all(|character| character == '0');
    if digits.is_empty() || !(zeros || digits.chars().all(|character| character == '9')) {
        let pattern = digits
            .chars()
            .find(|character| !matches!(character, '9' | '0'))
            .map_or_else(|| digits.to_owned(), String::from);
        return Err(refused_function(
            "to_char",
            format!(
                "no rule converts the to_char number template pattern `{pattern}`: only one run of 9s or of 0s, after FM or not"
            ),
        ));
    }
    let places = digits.len();
    let spec = match (zeros, fill) {
        (false, false) => format!("%{}d", places + 1),
        (false, true) => "%d".to_owned(),
        (true, _) => format!("% 0{}d", places + 1),
    };
    let written = |number: &str| match (zeros, fill) {
        (true, true) => format!("replace(printf('{spec}', {number}), ' ', '')"),
        _ => format!("printf('{spec}', {number})"),
    };
    let hashes = "#".repeat(places);
    let lead = ["", " "][usize::from(!fill)];
    if let Some(Literal::Number(number)) = &value.literal
        && let Ok(number) = number.parse::<i128>()
    {
        let fits = number.unsigned_abs() < 10_u128.pow(u32::try_from(places.min(38)).unwrap_or(38));
        let text = match (fits, zeros, fill) {
            (false, _, _) => format!("{}{hashes}", [lead, "-"][usize::from(number < 0)]),
            (true, false, false) => format!("{number:>width$}", width = places + 1),
            (true, false, true) => number.to_string(),
            (true, true, _) => {
                let sign = match (number < 0, fill) {
                    (true, _) => "-",
                    (false, true) => "",
                    (false, false) => " ",
                };
                format!("{sign}{:0places$}", number.unsigned_abs())
            }
        };
        return Ok(typed(quoted_text(&text), PostgresType::Text));
    }
    let largest = match value.data_type {
        PostgresType::SmallInt => i128::from(i16::MAX),
        PostgresType::Integer => i128::from(i32::MAX),
        _ => i128::from(i64::MAX),
    };
    let bound = 10_i128.checked_pow(u32::try_from(places).unwrap_or(u32::MAX));
    let sql = match bound.filter(|bound| *bound <= largest) {
        None => written(&value.sql),
        Some(bound) => format!(
            "CASE WHEN {v} < -{top} THEN '-{hashes}' WHEN {v} > {top} THEN '{lead}{hashes}' ELSE {} END",
            written(&value.sql),
            v = value.sql,
            top = bound - 1
        ),
    };
    Ok(typed(sql, PostgresType::Text))
}
