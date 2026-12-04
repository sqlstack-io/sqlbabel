//! Text read as another type: a literal folded at convert time by PostgreSQL's input rules, a column guarded.

use sqlbabel_diagnostics::failures::constants::{ARGUMENT_REJECTED, TEXT_NOT_A_NUMBER};

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::bytes::{bytea_constant, bytea_input};
use crate::postgres::conversion::_helpers::expressions::datetimes::{
    datetime_literal, read_datetime, read_interval,
};
use crate::postgres::conversion::_helpers::expressions::geometry::{read_shape, shape_literal};
use crate::postgres::conversion::_helpers::expressions::json::{fold_json, read_json};
use crate::postgres::conversion::_helpers::expressions::jsonpath::jsonpath_literal;
use crate::postgres::conversion::_helpers::expressions::literals::{
    Decimal, double_constant, float, folded_number, integer, quoted_text, real_constant, typed,
};
use crate::postgres::conversion::_helpers::expressions::money::{
    char_literal, money_literal, read_char, read_money,
};
use crate::postgres::conversion::_helpers::expressions::network::{network_literal, read_network};
use crate::postgres::conversion::_helpers::expressions::ranges::range_literal;
use crate::postgres::conversion::_helpers::expressions::snapshots::{
    read_lsn_text, snapshot_literal,
};
use crate::postgres::conversion::_helpers::expressions::tsearch::{
    read_tsearch_text, tsearch_literal,
};
use crate::postgres::conversion::_helpers::expressions::xml::xml_literal;
use crate::postgres::conversion::_helpers::support::typing::CastTarget;
use crate::postgres::conversion::constants::{
    BOOLEAN_TEXT_ERROR, FALSE_TEXTS, FLOAT_OVERFLOW_ERROR, FLOAT_SPELLINGS, FLOAT_TEXT_ERROR,
    FLOAT_UNDERFLOW_ERROR, HEX_BYTEA_TEXT, INPUT_SPACE, INTEGER_SPELLINGS, INTEGER_TEXT_ERROR,
    MALFORMED_ARRAY_ERROR, MAX_DECIMAL_PRECISION, MAX_FOLDED_LENGTH, MAX_NAME_BYTES,
    NUMERIC_OVERFLOW_ERROR, NUMERIC_TEXT_ERROR, PLAIN_FLOAT_TEXT, PLAIN_INTEGER_TEXT,
    PLAIN_UUID_TEXT, REAL_ZERO, SPECIAL_FLOAT_TEXT, TRUE_TEXTS, UNREAD_BYTEA_ERROR,
    UNREAD_FLOAT_ERROR, UNREAD_INTEGER_ERROR, UNREAD_UUID_ERROR, UUID_HEX_DIGITS, UUID_SPELLINGS,
    UUID_TEXT_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};
use crate::postgres::text_formats::constants::{
    NUMERIC_EXPONENT_LIMIT, NUMERIC_EXPONENT_PREFIX, NUMERIC_SCALE_LIMIT, NUMERIC_TEXT,
    NUMERIC_TEXT_DIVERGENCE, NUMERIC_TEXT_GROUPS, NUMERIC_TEXT_RANGE_ERROR, NUMERIC_TEXT_SCALE,
    NUMERIC_TEXT_WHOLE, NUMERIC_TOP_PLACE,
};

/// The bytes PostgreSQL's input functions skip around a value: C's `isspace`.
fn is_input_space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C')
}

/// The string literal `value` read as `target`, `None` when no rule folds it or PostgreSQL rejects it.
pub(crate) fn text_value(value: &str, target: CastTarget) -> Option<Emitted> {
    let trimmed = value.trim_matches(is_input_space);
    match target {
        CastTarget::Exact(to @ (PostgresType::Text | PostgresType::Varchar)) => {
            Some(typed(quoted_text(value), to))
        }
        CastTarget::Exact(to) if to.is_integral() => integer(integer_text(trimmed)?, to),
        CastTarget::Exact(PostgresType::Double) => match special_float(trimmed) {
            Some(special) => Some(double_constant(special)),
            None => match plain_float(trimmed)?.parse::<f64>() {
                Ok(value) => float(value, trimmed),
                Err(_) => None,
            },
        },
        CastTarget::Exact(PostgresType::Real) => {
            let value = match special_float(trimmed) {
                Some(special) => special as f32,
                None => match plain_float(trimmed)?.parse::<f32>() {
                    Ok(value) => value,
                    Err(_) => return None,
                },
            };
            let nonzero = trimmed
                .split(['e', 'E'])
                .next()
                .is_some_and(|mantissa| mantissa.bytes().any(|byte| (b'1'..=b'9').contains(&byte)));
            match value.is_infinite() && special_float(trimmed).is_none()
                || (value == REAL_ZERO && nonzero)
            {
                true => None,
                false => Some(real_constant(value)),
            }
        }
        CastTarget::Exact(PostgresType::Boolean) => {
            let lowered = trimmed.to_ascii_lowercase();
            let reads = |words: &[(&str, usize)]| {
                words.iter().any(|(word, shortest)| {
                    lowered.len() >= *shortest && word.starts_with(lowered.as_str())
                })
            };
            let sql = match (reads(TRUE_TEXTS), reads(FALSE_TEXTS)) {
                (true, false) => "TRUE",
                (false, true) => "FALSE",
                _ => return None,
            };
            Some(typed(sql.to_owned(), PostgresType::Boolean))
        }
        CastTarget::Exact(
            to @ (PostgresType::Date
            | PostgresType::Timestamp
            | PostgresType::Timestamptz
            | PostgresType::Time
            | PostgresType::Timetz
            | PostgresType::Interval),
        ) => datetime_literal(trimmed, to),
        CastTarget::Exact(PostgresType::Uuid) => uuid_text(value).map(|uuid| {
            typed(
                format!("CAST({} AS UUID)", quoted_text(&uuid)),
                PostgresType::Uuid,
            )
        }),
        CastTarget::Exact(PostgresType::Numeric { .. }) | CastTarget::Numeric => {
            folded_number(&numeric_text(trimmed)?.text(), PostgresType::Null, target)
        }
        CastTarget::Exact(PostgresType::Bytea) => {
            bytea_input(value).map(|bytes| typed(bytea_constant(&bytes), PostgresType::Bytea))
        }
        CastTarget::Exact(PostgresType::Name) => {
            let mut name = String::new();
            for character in value.chars() {
                if name.len() + character.len_utf8() > MAX_NAME_BYTES {
                    break;
                }
                name.push(character);
            }
            Some(typed(quoted_text(&name), PostgresType::Name))
        }
        CastTarget::Exact(to @ PostgresType::Bpchar { length, .. }) => {
            let Ok(count) = usize::try_from(length) else {
                return None;
            };
            match length <= MAX_FOLDED_LENGTH {
                true => {
                    let mut padded: String = value.chars().take(count).collect();
                    let short = count.saturating_sub(padded.chars().count());
                    padded.push_str(&" ".repeat(short));
                    Some(typed(quoted_text(&padded), to))
                }
                false => Some(typed(padded_sql(&quoted_text(value), length), to)),
            }
        }
        CastTarget::Exact(to @ (PostgresType::IntegerArray | PostgresType::TextArray)) => {
            let Some(items) = array_items(value) else {
                return malformed_array(value).then(|| {
                    typed(
                        format!(
                            "CAST(error({}) AS {})",
                            rejected(MALFORMED_ARRAY_ERROR),
                            to.duckdb_name()
                        ),
                        to,
                    )
                });
            };
            let items: Option<Vec<String>> = items
                .iter()
                .map(|item| match (item, to) {
                    (None, _) => Some("NULL".to_owned()),
                    (Some(text), PostgresType::IntegerArray) => array_integer(text),
                    (Some(text), _) => Some(quoted_text(text)),
                })
                .collect();
            Some(typed(
                format!("CAST([{}] AS {})", items?.join(", "), to.duckdb_name()),
                to,
            ))
        }
        CastTarget::Exact(to @ (PostgresType::Json | PostgresType::Jsonb)) => fold_json(value, to),
        CastTarget::Exact(PostgresType::JsonPath) => jsonpath_literal(value),
        CastTarget::Exact(PostgresType::Geometric(shape)) => shape_literal(value, shape),
        CastTarget::Exact(PostgresType::Money) => money_literal(value),
        CastTarget::Exact(PostgresType::Network(net)) => Some(network_literal(value, net)),
        CastTarget::Exact(to @ (PostgresType::Range(_) | PostgresType::Multirange(_))) => {
            Some(range_literal(value, to))
        }
        CastTarget::Exact(PostgresType::Char) => Some(char_literal(value)),
        CastTarget::Exact(
            to @ (PostgresType::Lsn | PostgresType::Xid8 | PostgresType::Snapshot { .. }),
        ) => snapshot_literal(value, to),
        CastTarget::Exact(to @ (PostgresType::TsVector | PostgresType::TsQuery)) => {
            tsearch_literal(value, to)
        }
        CastTarget::Exact(PostgresType::Xml) => xml_literal(value),
        CastTarget::Exact(_) | CastTarget::Bits { .. } => None,
    }
}

/// Whether PostgreSQL's `array_in` rejects `value`, which `array_items` does not read: braces around a body without a nested brace, so neither dimensions nor nesting, where an element is empty, a quote is unclosed or text follows one.
fn malformed_array(value: &str) -> bool {
    value
        .trim_matches(is_input_space)
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .is_some_and(|body| !body.contains('{'))
}

/// An element of an `integer[]` literal, `None` unless it is an integer.
fn array_integer(item: &str) -> Option<String> {
    match item.trim_matches(is_input_space).parse::<i32>() {
        Ok(number) => Some(number.to_string()),
        Err(_) => None,
    }
}

/// The elements of a one-dimensional array literal as `array_in` reads them, `None` for an unquoted NULL; `None` for any other shape, which PostgreSQL rejects or bounds.
pub(crate) fn array_items(value: &str) -> Option<Vec<Option<String>>> {
    let body = value
        .trim_matches(is_input_space)
        .strip_prefix('{')?
        .strip_suffix('}')?;
    if body.trim_matches(is_input_space).is_empty() {
        return Some(Vec::new());
    }
    let mut items: Vec<Option<String>> = Vec::new();
    let mut chars = body.chars();
    loop {
        let mut text = String::new();
        let mut kept = 0;
        let mut quoted = false;
        let mut escaped = false;
        let ended = loop {
            match chars.next() {
                None => break true,
                Some(',') => break false,
                Some('"') if text.is_empty() && !quoted && !escaped => {
                    quoted = true;
                    loop {
                        match chars.next()? {
                            '"' => break,
                            '\\' => text.push(chars.next()?),
                            character => text.push(character),
                        }
                    }
                    kept = text.len();
                }
                Some(character) if is_input_space(character) => {
                    if !text.is_empty() || escaped {
                        text.push(character);
                    }
                }
                Some(_) if quoted => return None,
                Some('{' | '}' | '"') => return None,
                Some('\\') => {
                    text.push(chars.next()?);
                    escaped = true;
                    kept = text.len();
                }
                Some(character) => {
                    text.push(character);
                    kept = text.len();
                }
            }
        };
        text.truncate(kept);
        if text.is_empty() && !quoted && !escaped {
            return None;
        }
        let null = !quoted && !escaped && text.eq_ignore_ascii_case("NULL");
        items.push((!null).then_some(text));
        if ended {
            return Some(items);
        }
    }
}

/// Text SQL cut to `length` characters and padded with spaces to it, as a cast to `character(n)` is.
fn padded_sql(text: &str, length: u32) -> String {
    format!("rpad(left({text}, {length}), {length}, ' ')")
}

/// An integer as PostgreSQL's integer input reads it: a sign, then decimal digits or a `0x`, `0o` or `0b` prefix and its digits, with single underscores between digits.
pub(crate) fn integer_text(text: &str) -> Option<i128> {
    let (negative, body) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let (radix, digits) = [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ]
    .iter()
    .find_map(|(prefix, radix)| Some((*radix, body.strip_prefix(prefix)?)))
    .unwrap_or((10, body));
    let separated = !digits.is_empty()
        && !digits.starts_with(['_', '+', '-'])
        && !digits.ends_with('_')
        && !digits.contains("__");
    if !separated {
        return None;
    }
    let Ok(value) = i128::from_str_radix(&digits.replace('_', ""), radix) else {
        return None;
    };
    Some(if negative { -value } else { value })
}

/// `pg_input_is_valid(value, type)` of a literal value, or NULL, and the literal name of an integer type, folded as PostgreSQL reads the text: `true` when it is an integer the type holds, `false` when it is one past its range or holds a character integer input never reads; `None` for any other text, type or argument, which no rule folds.
pub(crate) fn input_is_valid(value: &Emitted, type_name: &Emitted) -> Option<Emitted> {
    let Some(Literal::Text(type_name)) = &type_name.literal else {
        return None;
    };
    let (low, high) = match type_name.as_str() {
        "smallint" | "int2" => (i128::from(i16::MIN), i128::from(i16::MAX)),
        "integer" | "int" | "int4" => (i128::from(i32::MIN), i128::from(i32::MAX)),
        "bigint" | "int8" => (i128::from(i64::MIN), i128::from(i64::MAX)),
        _ => return None,
    };
    let text = match (&value.literal, value.data_type) {
        (Some(Literal::Text(text)), _) => text.trim_matches(is_input_space),
        (_, PostgresType::Null) => {
            return Some(typed(
                "CAST(NULL AS BOOLEAN)".to_owned(),
                PostgresType::Boolean,
            ));
        }
        _ => return None,
    };
    let valid = match integer_text(text) {
        Some(number) => (low..=high).contains(&number),
        None if text.chars().any(|character| {
            !(character.is_ascii_alphanumeric() || matches!(character, '_' | '+' | '-'))
        }) =>
        {
            false
        }
        None => return None,
    };
    Some(typed(valid.to_string(), PostgresType::Boolean))
}

/// PostgreSQL's spelling of a special float value, read in any case.
pub(crate) fn special_float(text: &str) -> Option<f64> {
    match text.to_ascii_lowercase().as_str() {
        "nan" => Some(f64::NAN),
        "infinity" | "+infinity" | "inf" | "+inf" => Some(f64::INFINITY),
        "-infinity" | "-inf" => Some(f64::NEG_INFINITY),
        _ => None,
    }
}

/// `text` when it is a plain decimal float: a sign, digits with at most one point, and an exponent.
pub(crate) fn plain_float(text: &str) -> Option<&str> {
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (unsigned, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let exponent_plain = exponent.is_none_or(|exponent| {
        let digits_only = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        !digits_only.is_empty() && digits(digits_only)
    });
    (!(whole.is_empty() && fraction.is_empty())
        && digits(whole)
        && digits(fraction)
        && exponent_plain)
        .then_some(text)
}

/// A plain `numeric` as PostgreSQL's numeric input reads it: a sign, digits with one point and single underscores between digits, and an exponent.
pub(crate) fn numeric_text(text: &str) -> Option<Decimal> {
    let (negative, body) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    if body.starts_with('_')
        || body.ends_with('_')
        || body.contains("__")
        || body.contains("_.")
        || body.contains("._")
    {
        return None;
    }
    let body = body.replace('_', "");
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => {
            let Ok(exponent) = exponent.parse::<i64>() else {
                return None;
            };
            (mantissa, exponent)
        }
        None => (body.as_str(), 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    Decimal::from_parts(negative, whole, fraction, exponent)
}

/// A UUID as PostgreSQL's input reads it, in its canonical lower-case spelling: 32 hex digits, optionally in braces, with a hyphen allowed after any group of four.
fn uuid_text(text: &str) -> Option<String> {
    let body = match text.strip_prefix('{') {
        Some(rest) => rest.strip_suffix('}')?,
        None => text,
    };
    let mut digits = String::with_capacity(UUID_HEX_DIGITS);
    let mut after_hyphen = false;
    for character in body.chars() {
        match character {
            '-' if !after_hyphen
                && !digits.is_empty()
                && digits.len().is_multiple_of(4)
                && digits.len() < UUID_HEX_DIGITS =>
            {
                after_hyphen = true;
            }
            hex if hex.is_ascii_hexdigit() => {
                digits.push(hex.to_ascii_lowercase());
                after_hyphen = false;
            }
            _ => return None,
        }
    }
    if digits.len() != UUID_HEX_DIGITS || after_hyphen {
        return None;
    }
    Some(format!(
        "{}-{}-{}-{}-{}",
        &digits[..8],
        &digits[8..12],
        &digits[12..16],
        &digits[16..20],
        &digits[20..]
    ))
}

/// The words `words` lists, each from its shortest abbreviation to the whole word, as quoted SQL strings.
fn spellings(words: &[(&str, usize)]) -> String {
    let mut spellings: Vec<String> = Vec::new();
    for (word, shortest) in words {
        for length in *shortest..=word.len() {
            spellings.push(quoted_text(&word[..length]));
        }
    }
    spellings.join(", ")
}

/// The text `x` without the white space PostgreSQL's input skips around a value, in lower case.
fn trimmed_lower(x: &str) -> String {
    format!(
        "lower(regexp_replace({x}, '^{plus}|{plus}$', '', 'g'))",
        plus = INPUT_SPACE.replace('*', "+")
    )
}

/// SQL true when the text `x`, not NULL, reads as `target` as PostgreSQL reads it and false where PostgreSQL rejects it, as its soft input errors tell; it raises where `read_text` raises for text no rule reads. `None` for a type no rule tells.
pub(crate) fn text_is_valid(x: &str, target: CastTarget) -> Option<String> {
    let space = INPUT_SPACE;
    let matches = |pattern: &str| format!("regexp_full_match({x}, '{space}({pattern}){space}')");
    match target {
        CastTarget::Exact(PostgresType::Text | PostgresType::Varchar) => Some("TRUE".to_owned()),
        CastTarget::Exact(to) if to.is_integral() => Some(format!(
            "(CASE WHEN {} THEN TRY_CAST(CAST({x} AS DECIMAL(38, 0)) AS {}) IS NOT NULL \
             WHEN {} THEN CAST(error('{UNREAD_INTEGER_ERROR}') AS BOOLEAN) ELSE FALSE END)",
            matches(PLAIN_INTEGER_TEXT),
            to.duckdb_name(),
            matches(INTEGER_SPELLINGS),
        )),
        CastTarget::Exact(PostgresType::Boolean) => Some(format!(
            "({} IN ({}, {}))",
            trimmed_lower(x),
            spellings(TRUE_TEXTS),
            spellings(FALSE_TEXTS)
        )),
        _ => None,
    }
}

/// Text read as plain `numeric`, or as `numeric(p, s)` when `declared` gives them, as PostgreSQL's `numeric_in` reads it: one regular expression takes `NaN`, an infinity, a hexadecimal, octal or binary integer, or decimal digits with a point and an exponent, then the digits are placed by the exponent as written. PostgreSQL's own overflows raise as it raises them: an exponent past its limit, more digits after the point than it holds, or a first digit beyond its places. A `numeric(p, s)` rounds half away from zero at `s` and raises where the result needs more than `p - s` places before the point. Plain `numeric` is held as a DECIMAL(38,18), and text whose value it holds only by rounding, or with more places after the point than 18, raises the numeric-text divergence, as do `NaN` and an infinity, which no DuckDB DECIMAL holds.
fn read_numeric(x: &str, declared: Option<(u8, u8)>) -> Emitted {
    let part = |name: &str| format!("numeric_parts['{name}']");
    let bare = |name: &str| format!("replace({}, '_', '')", part(name));
    let read = |name: &str| format!("numeric_read['{name}']");
    let written = format!("{} || {}", bare("int"), bare("frac"));
    let exponent = format!(
        "CASE WHEN {} = '' THEN 0 ELSE TRY_CAST({} AS BIGINT) END",
        part("exp"),
        bare("exp")
    );
    let (precision, scale) = declared.unwrap_or((MAX_DECIMAL_PRECISION, NUMERIC_TEXT_SCALE as u8));
    let data_type = PostgresType::Numeric {
        precision,
        scale,
        declared: declared.is_some(),
        uniform: declared.is_some(),
    };
    let name = data_type.duckdb_name();
    let raise = |message: &str| format!("CAST(error('{message}') AS {name})");
    let overflow = raise(NUMERIC_OVERFLOW_ERROR);
    let diverged = raise(&format!(
        "{NUMERIC_TEXT_DIVERGENCE}: {NUMERIC_TEXT_RANGE_ERROR}"
    ));
    let (whole, too_big) = match declared {
        Some((precision, scale)) => (i64::from(precision - scale), &overflow),
        None => (NUMERIC_TEXT_WHOLE as i64, &diverged),
    };
    let signed = |value: &str| {
        format!(
            "CASE WHEN {} = '-' THEN -{value} ELSE {value} END",
            part("sign")
        )
    };
    let based = format!(
        "list_reduce(list_transform(string_split(lower({} || {} || {}), ''), lambda numeric_place: \
         CAST(strpos('0123456789abcdef', numeric_place) - 1 AS UHUGEINT)), lambda numeric_total, numeric_place: \
         try(numeric_total * CAST(CASE WHEN {} <> '' THEN 16 WHEN {} <> '' THEN 8 ELSE 2 END AS UHUGEINT) + numeric_place), \
         CAST(0 AS UHUGEINT))",
        bare("hex"),
        bare("oct"),
        bare("bin"),
        part("hex"),
        part("oct"),
    );
    let based = format!(
        "list_transform([{based}], lambda numeric_value: CASE WHEN numeric_value IS NULL \
         OR numeric_value >= CAST('1{}' AS UHUGEINT) THEN {too_big} ELSE {} END)[1]",
        "0".repeat(whole as usize),
        signed(&format!("CAST(numeric_value AS {name})")),
    );
    let kept = usize::from(scale) + 1;
    let digits = read("digits");
    let places = read("places");
    let text = format!(
        "{} || CASE WHEN {digits} = '' THEN '0' WHEN {places} <= 0 THEN '.' || left(repeat('0', least(-{places}, {kept})) || {digits}, {kept}) \
         WHEN {places} >= length({digits}) THEN {digits} || repeat('0', {places} - length({digits})) \
         ELSE left({digits}, {places}) || '.' || left(substr({digits}, {places} + 1), {kept}) END",
        part("sign")
    );
    let (special, past, value) = match declared {
        Some(_) => (
            &overflow,
            format!("WHEN {digits} <> '' AND {places} > {whole} THEN {overflow}"),
            format!(
                "list_transform([TRY_CAST({text} AS {name})], lambda numeric_value: \
                 CASE WHEN numeric_value IS NULL THEN {overflow} ELSE numeric_value END)[1]"
            ),
        ),
        None => (
            &diverged,
            format!(
                "WHEN {} > {NUMERIC_TEXT_SCALE} OR {digits} <> '' AND {places} > {whole} THEN {diverged}",
                read("scale")
            ),
            format!("CAST({text} AS {name})"),
        ),
    };
    let empty = ["nan", "inf", "hex", "oct", "bin", "int", "frac"]
        .iter()
        .map(|group| format!("{} = ''", part(group)))
        .collect::<Vec<_>>()
        .join(" AND ");
    let exponent_overflow = format!(
        "coalesce(TRY_CAST(ltrim(replace(regexp_extract({x}, '{NUMERIC_EXPONENT_PREFIX}', 1), '_', ''), '0') AS HUGEINT) > {NUMERIC_EXPONENT_LIMIT}, \
         length(ltrim(replace(regexp_extract({x}, '{NUMERIC_EXPONENT_PREFIX}', 1), '_', ''), '0')) > 38)"
    );
    typed(
        format!(
            "(CASE WHEN {x} IS NOT NULL THEN list_transform([regexp_extract({x}, '{NUMERIC_TEXT}', {NUMERIC_TEXT_GROUPS})], lambda numeric_parts: \
             list_transform([{{'digits': ltrim({written}, '0'), 'places': length({int}) - length({written}) + length(ltrim({written}, '0')) + ({exponent}), \
             'exponent': {exponent}, 'scale': greatest(0, length({frac}) - ({exponent}))}}], lambda numeric_read: \
             CASE WHEN {empty} AND {exponent_overflow} THEN {overflow} \
             WHEN {empty} THEN CAST(error('{TEXT_NOT_A_NUMBER}: {NUMERIC_TEXT_ERROR}') AS {name}) \
             WHEN {nan} <> '' THEN {diverged} WHEN {inf} <> '' THEN {special} \
             WHEN {hex} <> '' OR {oct} <> '' OR {bin} <> '' THEN {based} \
             WHEN {exponent_read} IS NULL OR abs({exponent_read}) > {NUMERIC_EXPONENT_LIMIT} THEN {overflow} \
             WHEN {scale_read} > {NUMERIC_SCALE_LIMIT} OR {digits} <> '' AND {places} > {NUMERIC_TOP_PLACE} THEN {overflow} \
             {past} ELSE {value} END)[1])[1] END)",
            int = bare("int"),
            frac = bare("frac"),
            nan = part("nan"),
            inf = part("inf"),
            hex = part("hex"),
            oct = part("oct"),
            bin = part("bin"),
            exponent_read = read("exponent"),
            scale_read = read("scale"),
        ),
        data_type,
    )
}

/// The text column `source` read as `target` as PostgreSQL reads it, raising where it rejects the text.
pub(crate) fn read_text(source: &Emitted, target: CastTarget) -> Option<Emitted> {
    let x = &source.sql;
    let space = INPUT_SPACE;
    let matches = |pattern: &str| format!("regexp_full_match({x}, '{space}({pattern}){space}')");
    match target {
        CastTarget::Exact(to @ (PostgresType::Text | PostgresType::Varchar)) => {
            Some(typed(x.clone(), to))
        }
        CastTarget::Exact(to) if to.is_integral() => {
            let name = to.duckdb_name();
            Some(typed(
                format!(
                    "(CASE WHEN {} THEN CAST(CAST({x} AS DECIMAL(38, 0)) AS {name}) \
                     WHEN {} THEN CAST(error('{UNREAD_INTEGER_ERROR}') AS {name}) \
                     WHEN {x} IS NOT NULL THEN CAST(error('{TEXT_NOT_A_NUMBER}: {INTEGER_TEXT_ERROR}') AS {name}) END)",
                    matches(PLAIN_INTEGER_TEXT),
                    matches(INTEGER_SPELLINGS),
                ),
                to,
            ))
        }
        CastTarget::Exact(to @ (PostgresType::Double | PostgresType::Real)) => {
            let name = to.duckdb_name();
            let read = format!("CAST({x} AS {name})");
            Some(typed(
                format!(
                    "(CASE WHEN {} THEN (CASE WHEN isinf({read}) THEN error('{FLOAT_OVERFLOW_ERROR}') \
                     WHEN {read} = 0 AND regexp_matches({x}, '^[^eE]*[1-9]') THEN error('{FLOAT_UNDERFLOW_ERROR}') \
                     ELSE {read} END) \
                     WHEN {} THEN CAST({x} AS {name}) \
                     WHEN {} THEN CAST(error('{UNREAD_FLOAT_ERROR}') AS {name}) \
                     WHEN {x} IS NOT NULL THEN CAST(error('{TEXT_NOT_A_NUMBER}: {FLOAT_TEXT_ERROR}') AS {name}) END)",
                    matches(PLAIN_FLOAT_TEXT),
                    matches(SPECIAL_FLOAT_TEXT),
                    matches(FLOAT_SPELLINGS),
                ),
                to,
            ))
        }
        CastTarget::Exact(PostgresType::Boolean) => {
            let lowered = trimmed_lower(x);
            Some(typed(
                format!(
                    "(CASE WHEN {lowered} IN ({}) THEN TRUE WHEN {lowered} IN ({}) THEN FALSE \
                     WHEN {x} IS NOT NULL THEN CAST(error('{BOOLEAN_TEXT_ERROR}') AS BOOLEAN) END)",
                    spellings(TRUE_TEXTS),
                    spellings(FALSE_TEXTS),
                ),
                PostgresType::Boolean,
            ))
        }
        CastTarget::Exact(
            to @ (PostgresType::Date
            | PostgresType::Timestamp
            | PostgresType::Timestamptz
            | PostgresType::Time
            | PostgresType::Timetz),
        ) => read_datetime(x, to),
        CastTarget::Numeric => Some(read_numeric(x, None)),
        CastTarget::Exact(PostgresType::Numeric {
            precision, scale, ..
        }) => Some(read_numeric(x, Some((precision, scale)))),
        CastTarget::Exact(PostgresType::Interval) => Some(read_interval(x)),
        CastTarget::Exact(to @ (PostgresType::Json | PostgresType::Jsonb)) => {
            Some(read_json(source, to))
        }
        CastTarget::Exact(PostgresType::Bytea) => Some(typed(
            format!(
                "(CASE WHEN regexp_full_match({x}, '{HEX_BYTEA_TEXT}') THEN unhex(substr({x}, 3)) \
                 WHEN strpos({x}, '\\') = 0 THEN encode({x}) \
                 WHEN {x} IS NOT NULL THEN CAST(error('{UNREAD_BYTEA_ERROR}') AS BLOB) END)"
            ),
            PostgresType::Bytea,
        )),
        CastTarget::Exact(PostgresType::Name) => Some(typed(
            format!(
                "(CASE WHEN strlen({x}) > {MAX_NAME_BYTES} THEN array_to_string(list_filter(string_split({x}, ''), \
                 lambda c, i: strlen(left({x}, i)) <= {MAX_NAME_BYTES}), '') ELSE {x} END)"
            ),
            PostgresType::Name,
        )),
        CastTarget::Exact(to @ PostgresType::Bpchar { length, .. }) => {
            Some(typed(padded_sql(x, length), to))
        }
        CastTarget::Exact(PostgresType::Uuid) => Some(typed(
            format!(
                "(CASE WHEN regexp_full_match({x}, '{PLAIN_UUID_TEXT}') THEN CAST({x} AS UUID) \
                 WHEN regexp_full_match({x}, '{UUID_SPELLINGS}') THEN CAST(error('{UNREAD_UUID_ERROR}') AS UUID) \
                 WHEN {x} IS NOT NULL THEN CAST(error('{ARGUMENT_REJECTED}: {UUID_TEXT_ERROR}') AS UUID) END)"
            ),
            PostgresType::Uuid,
        )),
        CastTarget::Exact(PostgresType::Geometric(shape)) => Some(read_shape(x, shape)),
        CastTarget::Exact(PostgresType::Money) => Some(read_money(x)),
        CastTarget::Exact(PostgresType::Network(net)) => Some(read_network(x, net)),
        CastTarget::Exact(PostgresType::Char) => Some(read_char(x)),
        CastTarget::Exact(PostgresType::Lsn) => Some(read_lsn_text(x)),
        CastTarget::Exact(to @ (PostgresType::TsVector | PostgresType::TsQuery)) => {
            read_tsearch_text(x, to)
        }
        _ => None,
    }
}
