//! The string and bytes functions, `||` included: STRING through DuckDB's VARCHAR functions, BYTES through each byte's hex digits.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::rendered;
use crate::bigquery::conversion::_helpers::expressions::literals::text_value;
use crate::bigquery::conversion::_helpers::functions::case_sets::{LOWER_SPECIAL, UPPER_SPECIAL};
use crate::bigquery::conversion::_helpers::support::guards::{
    Conditions, conditions, guarded, part, quoted_text, typed,
};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::outside_function;
use crate::bigquery::conversion::constants::{
    ASCII_ERROR, ASCII_LIMIT, BASE64_ERROR, BASE64_MAX_PADDING, BASE64_PATTERN, BASE64_QUAD,
    BASE64_SPACE_CLASS, CODEPOINT_ERROR, HEX_ERROR, HEX_PATTERN, LEFT_ERROR, PAD_EMPTY_ERROR,
    PAD_SIZE_ERROR, REPEAT_ERROR, RIGHT_ERROR, SPECIAL_CASING_CONSTRUCT_LOWER,
    SPECIAL_CASING_CONSTRUCT_UPPER, SPECIAL_CASING_DIVERGENCE, STRING_FUNCTIONS, STRING_RULE,
    SUBSTR_ERROR, TRIM_SPACE_CLASS, UNICODE_MAX, UNICODE_SURROGATES,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

use BigqueryType::{Bool, Bytes, Int64, String as Text};

/// The STRING or BYTES function `name` of `values`; `None` when `name` is no such function.
pub(crate) fn string_call(
    name: &str,
    values: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let kinds: Vec<BigqueryType> = values.iter().map(|value| value.data_type).collect();
    let arity = || {
        Err(outside_function(
            name,
            format!(
                "no rule converts {name} of {}",
                kinds
                    .iter()
                    .map(|kind| kind.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ))
    };
    let result = match (name, kinds.as_slice(), values) {
        ("LENGTH" | "CHAR_LENGTH" | "CHARACTER_LENGTH", [Text], [x]) => {
            Ok(typed(format!("length({})", x.sql), Int64))
        }
        ("LENGTH" | "BYTE_LENGTH" | "OCTET_LENGTH", [Bytes], [x]) => {
            Ok(typed(format!("octet_length({})", x.sql), Int64))
        }
        ("BYTE_LENGTH" | "OCTET_LENGTH", [Text], [x]) => {
            Ok(typed(format!("octet_length(encode({}))", x.sql), Int64))
        }
        ("UPPER" | "LOWER", [Text], [x]) => Ok(case_mapped(name, x, site)),
        ("UPPER" | "LOWER", [Bytes], [x]) => Ok(bytes_case(name, x)),
        ("REVERSE", [Text], [x]) => Ok(text_reverse(x)),
        ("REVERSE", [Bytes], [x]) => Ok(from_pairs(format!("list_reverse({})", pairs(&x.sql)))),
        ("STARTS_WITH" | "ENDS_WITH", [Text, Text], [x, y]) => Ok(typed(
            format!("{}({}, {})", name.to_ascii_lowercase(), x.sql, y.sql),
            Bool,
        )),
        ("STARTS_WITH" | "ENDS_WITH", [Bytes, Bytes], [x, y]) => Ok(typed(
            format!(
                "{}(hex({}), hex({}))",
                name.to_ascii_lowercase(),
                x.sql,
                y.sql
            ),
            Bool,
        )),
        ("STRPOS", [Text, Text], [x, y]) => {
            Ok(typed(format!("strpos({}, {})", x.sql, y.sql), Int64))
        }
        ("CONCAT", _, _) if !values.is_empty() => concatenated(name, values),
        ("LEFT" | "RIGHT", [Text | Bytes, Int64], [x, n]) => Ok(guarded(
            vec![(negative(n), side_error(name))],
            sided(name, x, n),
            x.data_type,
            false,
        )),
        ("REPEAT", [Text, Int64], [x, n]) => Ok(guarded(
            vec![(negative(n), REPEAT_ERROR)],
            format!("repeat({}, {})", x.sql, n.sql),
            Text,
            false,
        )),
        ("REPEAT", [Bytes, Int64], [x, n]) => Ok(guarded(
            vec![(negative(n), REPEAT_ERROR)],
            unhexed(format!("repeat(hex({}), {})", x.sql, n.sql)),
            Bytes,
            false,
        )),
        ("LPAD" | "RPAD", [Text, Int64], [x, n]) => Ok(padded(name, x, n, None)),
        ("LPAD" | "RPAD", [Text, Int64, Text] | [Bytes, Int64, Bytes], [x, n, pattern]) => {
            Ok(padded(name, x, n, Some(pattern)))
        }
        ("LPAD" | "RPAD", [Bytes, Int64], [x, n]) => Ok(padded(name, x, n, None)),
        ("SUBSTR" | "SUBSTRING", [Text | Bytes, Int64], [x, start]) => {
            Ok(substring(x, start, None))
        }
        ("SUBSTR" | "SUBSTRING", [Text | Bytes, Int64, Int64], [x, start, length]) => {
            Ok(substring(x, start, Some(length)))
        }
        ("TRIM" | "LTRIM" | "RTRIM", [Text], [x]) => Ok(typed(spaces_trimmed(name, &x.sql), Text)),
        ("TRIM" | "LTRIM" | "RTRIM", [Text, Text], [x, characters]) => Ok(typed(
            format!(
                "{}({}, {})",
                name.to_ascii_lowercase(),
                x.sql,
                characters.sql
            ),
            Text,
        )),
        ("REPLACE", [Text, Text, Text], [x, from, to]) => Ok(typed(
            format!("replace({}, {}, {})", x.sql, from.sql, to.sql),
            Text,
        )),
        ("TO_HEX", [Bytes], [x]) => Ok(typed(format!("lower(hex({}))", x.sql), Text)),
        ("FROM_HEX", [Text], [x]) => Ok(from_hex(x)),
        ("TO_BASE64", [Bytes], [x]) => Ok(typed(format!("to_base64({})", x.sql), Text)),
        ("FROM_BASE64", [Text], [x]) => Ok(from_base64(x)),
        ("MD5" | "SHA1" | "SHA256", [Text | Bytes], [x]) => Ok(typed(
            format!("unhex({}({}))", name.to_ascii_lowercase(), x.sql),
            Bytes,
        )),
        ("UNICODE", [Text], [x]) => Ok(typed(
            match &x.constant {
                Some(Constant::Text(text)) => text.chars().next().map_or(0, u32::from).to_string(),
                _ => format!("CAST(unicode({} || chr(0)) AS BIGINT)", x.sql),
            },
            Int64,
        )),
        ("ASCII", [Text], [x]) => Ok(guarded(
            vec![(
                conditions(vec![part(
                    x,
                    |constant| matches!(constant, Constant::Text(text) if text.chars().next().is_some_and(|first| !first.is_ascii())),
                    format!("ascii({}) > {ASCII_LIMIT}", x.sql),
                )]),
                ASCII_ERROR,
            )],
            format!("CAST(ascii({}) AS BIGINT)", x.sql),
            Int64,
            false,
        )),
        ("ASCII", [Bytes], [x]) => Ok(typed(
            format!(
                "(CASE WHEN octet_length({0}) = 0 THEN 0 ELSE CAST(('0x' || left(hex({0}), 2)) AS BIGINT) END)",
                x.sql
            ),
            Int64,
        )),
        ("CHR", [Int64], [x]) => Ok(guarded(
            vec![(
                conditions(vec![part(
                    x,
                    |constant| matches!(constant, Constant::Int(code) if !valid_code_point(*code)),
                    format!(
                        "({0} < 0 OR {0} > {UNICODE_MAX} OR {0} BETWEEN {1} AND {2})",
                        x.sql, UNICODE_SURROGATES.0, UNICODE_SURROGATES.1
                    ),
                )]),
                CODEPOINT_ERROR,
            )],
            format!("chr(CAST({} AS INTEGER))", x.sql),
            Text,
            false,
        )),
        _ if STRING_FUNCTIONS.contains(&name) => arity(),
        _ => return None,
    };
    let _rule = site.log.rule(STRING_RULE);
    Some(result)
}

/// `a || b`: the operands joined, NULL when either is NULL.
pub(crate) fn concatenated(name: &str, values: &[Emitted]) -> Result<Emitted, Refusal> {
    let data_type = match values.first().map(|value| value.data_type) {
        Some(data_type @ (Text | Bytes)) => data_type,
        _ => {
            return Err(outside_function(
                name,
                format!("no rule converts {name} of other than STRING or BYTES"),
            ));
        }
    };
    if values.iter().any(|value| value.data_type != data_type) {
        return Err(outside_function(
            name,
            format!("no rule converts {name} of mixed types"),
        ));
    }
    let parts: Vec<&str> = values.iter().map(|value| value.sql.as_str()).collect();
    Ok(typed(format!("({})", parts.join(" || ")), data_type))
}

/// `UPPER` or `LOWER` of a STRING: DuckDB's simple case mapping, raising the `special_casing` divergence where BigQuery's differs.
fn case_mapped(name: &str, x: &Emitted, site: Site<'_>) -> Emitted {
    let (special, construct) = match name {
        "UPPER" => (UPPER_SPECIAL, SPECIAL_CASING_CONSTRUCT_UPPER),
        _ => (LOWER_SPECIAL, SPECIAL_CASING_CONSTRUCT_LOWER),
    };
    let plain = format!("{}({})", name.to_ascii_lowercase(), x.sql);
    let test = conditions(vec![part(
        x,
        |constant| matches!(constant, Constant::Text(text) if text.chars().any(|character| in_ranges(character, special))),
        format!("regexp_matches({}, '{}')", x.sql, character_class(special)),
    )]);
    if test.is_some() {
        site.log.divergence(SPECIAL_CASING_DIVERGENCE, construct);
    }
    let message =
        format!("{SPECIAL_CASING_DIVERGENCE}: {name} of a character DuckDB cases otherwise");
    guarded(vec![(test, &message)], plain, Text, false)
}

/// Whether `character` is in one of the inclusive code point `ranges`.
fn in_ranges(character: char, ranges: &[(u32, u32)]) -> bool {
    let point = u32::from(character);
    ranges
        .iter()
        .any(|(low, high)| (*low..=*high).contains(&point))
}

/// A regular expression class of the code point `ranges`.
fn character_class(ranges: &[(u32, u32)]) -> String {
    let mut class = String::from("[");
    for (low, high) in ranges {
        let (Some(low), Some(high)) = (char::from_u32(*low), char::from_u32(*high)) else {
            continue;
        };
        class.push(low);
        if high != low {
            class.push('-');
            class.push(high);
        }
    }
    class.push(']');
    class
}

/// `UPPER` or `LOWER` of BYTES: only the ASCII letters change.
fn bytes_case(name: &str, x: &Emitted) -> Emitted {
    let (low, high, offset) = match name {
        "UPPER" => ("61", "7A", "- 32"),
        _ => ("41", "5A", "+ 32"),
    };
    from_pairs(format!(
        "list_transform({}, lambda h: CASE WHEN h BETWEEN '{low}' AND '{high}' THEN printf('%02X', CAST(('0x' || h) AS INTEGER) {offset}) ELSE h END)",
        pairs(&x.sql)
    ))
}

/// A STRING's code points in reverse order, as BigQuery reverses; DuckDB's `reverse` keeps a character's combining marks after it.
fn text_reverse(x: &Emitted) -> Emitted {
    match &x.constant {
        Some(Constant::Text(text)) => text_value(&text.chars().rev().collect::<String>()),
        _ => typed(
            format!(
                "array_to_string(list_reverse(regexp_extract_all({}, '(?s).')), '')",
                x.sql
            ),
            Text,
        ),
    }
}

/// `sql` as an operand of a slice or a sign: as written when it is a name, a number, a quoted name or a quoted string, else in parentheses.
fn operand(sql: &str) -> String {
    let quoted = ['\'', '"'].iter().any(|quote| {
        sql.len() > 1
            && sql.starts_with(*quote)
            && sql.ends_with(*quote)
            && !sql[1..sql.len() - 1]
                .replace(&format!("{quote}{quote}"), "")
                .contains(*quote)
    });
    match quoted
        || sql
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '.'))
    {
        true => sql.to_owned(),
        false => format!("({sql})"),
    }
}

/// `LEFT` or `RIGHT` of `x` by the non-negative count `n`: DuckDB's `left` and `right` for a STRING and a small literal count, else slices, which take any count and keep a NULL count NULL.
fn sided(name: &str, x: &Emitted, n: &Emitted) -> String {
    let small = matches!(n.constant, Some(Constant::Int(value)) if (0..=i64::from(i32::MAX)).contains(&value));
    let value = operand(&x.sql);
    let count = operand(&n.sql);
    match (name, small && x.data_type == Text) {
        (_, true) => format!("{}({}, {})", name.to_ascii_lowercase(), x.sql, n.sql),
        ("LEFT", false) => format!("{value}[:{count}]"),
        _ => format!("{value}[-{count}:][:{count}]"),
    }
}

/// The hex digit pairs of the BYTES `sql`, one per byte.
fn pairs(sql: &str) -> String {
    format!("regexp_extract_all(hex({sql}), '..')")
}

/// BYTES from a list of hex digit pairs.
fn from_pairs(list: String) -> Emitted {
    typed(unhexed(format!("array_to_string({list}, '')")), Bytes)
}

/// BYTES from hex digits.
fn unhexed(hex: String) -> String {
    format!("unhex({hex})")
}

/// The check that the INT64 `n` is negative.
fn negative(n: &Emitted) -> Conditions {
    conditions(vec![part(
        n,
        |constant| matches!(constant, Constant::Int(value) if *value < 0),
        format!("{} < 0", n.sql),
    )])
}

/// The error `LEFT` or `RIGHT` raises for a negative length.
fn side_error(name: &str) -> &'static str {
    match name {
        "LEFT" => LEFT_ERROR,
        _ => RIGHT_ERROR,
    }
}

/// `LPAD` or `RPAD` to `n` characters or bytes with `pattern`, a space by default.
fn padded(name: &str, x: &Emitted, n: &Emitted, pattern: Option<&Emitted>) -> Emitted {
    let function = name.to_ascii_lowercase();
    let empty = pattern.and_then(|pattern| {
        conditions(vec![part(
            pattern,
            |constant| match constant {
                Constant::Text(text) => text.is_empty(),
                Constant::Bytes(bytes) => bytes.is_empty(),
                _ => false,
            },
            match pattern.data_type {
                Bytes => format!("octet_length({}) = 0", pattern.sql),
                _ => format!("{} = ''", pattern.sql),
            },
        )])
    });
    let (result, data_type) = match x.data_type {
        Bytes => (
            unhexed(format!(
                "{function}(hex({}), 2 * {}, {})",
                x.sql,
                rendered(n),
                pattern.map_or_else(
                    || "'20'".to_owned(),
                    |pattern| format!("hex({})", pattern.sql)
                )
            )),
            Bytes,
        ),
        _ => (
            format!(
                "{function}({}, {}, {})",
                x.sql,
                n.sql,
                pattern.map_or_else(|| "' '".to_owned(), |pattern| pattern.sql.clone())
            ),
            Text,
        ),
    };
    guarded(
        vec![(negative(n), PAD_SIZE_ERROR), (empty, PAD_EMPTY_ERROR)],
        result,
        data_type,
        false,
    )
}

/// `SUBSTR(x, start [, length])` as slices, which match BigQuery: a start of 0 reads as 1, a negative start counts from the end and stops at the first character, and any NULL bound gives NULL; a negative length raises.
fn substring(x: &Emitted, start: &Emitted, length: Option<&Emitted>) -> Emitted {
    let from = format!("{}[{}:]", operand(&x.sql), operand(&start.sql));
    let call = match length {
        Some(length) => format!("{from}[:{}]", operand(&length.sql)),
        None => from,
    };
    let checks = length.map_or_else(Vec::new, |length| vec![(negative(length), SUBSTR_ERROR)]);
    guarded(checks, call, x.data_type, false)
}

/// `TRIM`, `LTRIM` or `RTRIM` of the whitespace BigQuery trims: tab, line feed, form feed, carriage return and Unicode's separators.
fn spaces_trimmed(name: &str, sql: &str) -> String {
    let pattern = match name {
        "LTRIM" => format!("^{TRIM_SPACE_CLASS}+"),
        "RTRIM" => format!("{TRIM_SPACE_CLASS}+$"),
        _ => format!("^{TRIM_SPACE_CLASS}+|{TRIM_SPACE_CLASS}+$"),
    };
    format!("regexp_replace({sql}, '{pattern}', '', 'g')")
}

/// `FROM_HEX(x)`: an odd count of digits reads with a leading 0, and a character that is no hex digit raises.
fn from_hex(x: &Emitted) -> Emitted {
    let digits = match &x.constant {
        Some(Constant::Text(text)) if text.len() % 2 == 0 => x.sql.clone(),
        Some(Constant::Text(text)) => quoted_text(&format!("0{text}")),
        _ => format!(
            "(CASE WHEN length({0}) % 2 = 1 THEN '0' || {0} ELSE {0} END)",
            x.sql
        ),
    };
    let invalid = conditions(vec![part(
        x,
        |constant| matches!(constant, Constant::Text(text) if !text.bytes().all(|byte| byte.is_ascii_hexdigit())),
        format!("NOT regexp_full_match({}, '{HEX_PATTERN}')", x.sql),
    )]);
    guarded(vec![(invalid, HEX_ERROR)], unhexed(digits), Bytes, false)
}

/// `FROM_BASE64(x)`: whitespace skipped, missing padding allowed, any other text raising.
fn from_base64(x: &Emitted) -> Emitted {
    let clean = |text: &str| -> String {
        text.chars()
            .filter(|character| !matches!(character, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' '))
            .collect()
    };
    if let Some(Constant::Text(text)) = &x.constant {
        let digits = clean(text);
        let padded = format!(
            "{digits}{}",
            "=".repeat((BASE64_QUAD - digits.len() % BASE64_QUAD) % BASE64_QUAD)
        );
        let valid = regex_valid_base64(&digits);
        return match valid {
            true => typed(format!("from_base64({})", quoted_text(&padded)), Bytes),
            false => guarded(
                vec![(Some(Vec::new()), BASE64_ERROR)],
                String::new(),
                Bytes,
                false,
            ),
        };
    }
    let digits = format!("regexp_replace({}, '{BASE64_SPACE_CLASS}', '', 'g')", x.sql);
    typed(
        format!(
            "(CASE WHEN NOT regexp_full_match({digits}, '{BASE64_PATTERN}') OR length({digits}) % 4 = 1 OR (length({digits}) % 4 <> 0 AND contains({digits}, '=')) THEN CAST(error({}) AS BLOB) ELSE from_base64(rpad({digits}, CAST(ceil(length({digits}) / 4) * 4 AS INTEGER), '=')) END)",
            quoted_text(BASE64_ERROR)
        ),
        Bytes,
    )
}

/// Whether whitespace-free text is base64 BigQuery reads: whole groups, then an optional group of 2 or 3 digits, padded or not.
fn regex_valid_base64(digits: &str) -> bool {
    let body = digits.trim_end_matches('=');
    let padding = digits.len() - body.len();
    let alphabet = body
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'));
    let tail = body.len() % BASE64_QUAD;
    alphabet
        && tail != 1
        && match padding {
            0 => true,
            _ => {
                (body.len() + padding).is_multiple_of(BASE64_QUAD) && padding <= BASE64_MAX_PADDING
            }
        }
}

/// Whether BigQuery's `CHR` accepts the code point: 0 to 0x10FFFF, surrogates excluded.
fn valid_code_point(code: i64) -> bool {
    (0..=UNICODE_MAX).contains(&code)
        && !(UNICODE_SURROGATES.0..=UNICODE_SURROGATES.1).contains(&code)
}
