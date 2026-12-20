//! The string and bytes functions, `||` included: STRING through DuckDB's VARCHAR functions, BYTES through each byte's hex digits.

use sqlbabel_diagnostics::refusals::models::Refusal;

use serde_json::Value;

use crate::bigquery::conversion::_helpers::expressions::dispatch::expression;
use crate::bigquery::conversion::_helpers::expressions::literals::text_value;
use crate::bigquery::conversion::_helpers::functions::case_sets::{LOWER_SPECIAL, UPPER_SPECIAL};
use crate::bigquery::conversion::_helpers::functions::regexps::{extracted, extracted_groups};
use crate::bigquery::conversion::_helpers::functions::text_format::text_format;
use crate::bigquery::conversion::_helpers::support::guards::{
    Conditions, conditions, guarded, part, quoted_text, typed,
};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, outside_function, understood,
};
use crate::bigquery::conversion::constants::{
    ASCII_ERROR, ASCII_FORMAT_ERROR, ASCII_LIMIT, BASE32_ALPHABET, BASE32_BITS, BASE32_ERROR,
    BASE32_GROUP, BASE32_TAILS, BASE64_ERROR, BASE64_MAX_PADDING, BASE64_PATTERN, BASE64_QUAD,
    BASE64_SPACE_CLASS, BYTES_CASE_FOLDING_DIVERGENCE, CASE_FLAG_PATTERN, CODEPOINT_ERROR,
    EDIT_ALPHABET, EDIT_ALPHABET_DIVERGENCE, HEX_ERROR, HEX_PATTERN, INITCAP_DELIMITERS,
    LEFT_ERROR, LOG_ANALYZER, LOG_DELIMITERS, MAX_DISTANCE_ERROR, NO_OP_ANALYZER,
    NON_ASCII_PATTERN, OCCURRENCE_ERROR, OUTPUT_LIMIT, PAD_EMPTY_ERROR, PAD_OUTPUT_ERROR,
    PAD_SIZE_ERROR, POSITION_ERROR, POSITION_PARAMETER, REPEAT_ERROR, REPEAT_OUTPUT_ERROR,
    RIGHT_ERROR, SOUNDEX_LENGTH, SPECIAL_CASING_CONSTRUCT_LOWER, SPECIAL_CASING_CONSTRUCT_UPPER,
    SPECIAL_CASING_DIVERGENCE, STRING_FUNCTIONS, STRING_RULE, SUBSTR_ERROR, TEXT_ANALYZE,
    TRANSLATE_ERROR, TRIM_SPACE_CLASS, UNICODE_MAX, UNICODE_SURROGATES, UTF8_WIDTH,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

use BigqueryType::{Bool, Bytes, Int64, String as Text};

/// Each ASCII letter's SOUNDEX digit, `a` to `z`: 0 for a vowel, Y, H and W, which BigQuery skips without ending a run of one digit.
const SOUNDEX_DIGITS: &str = "01230120022455012623010202";
/// Hex digits of one whole UTF-8 sequence, or of any one byte.
const UTF8_SEQUENCE_OR_BYTE: &str = "[0-7].|C[2-9A-F][89AB].|D.[89AB].|E0[AB].[89AB].|E[1-9A-CEF][89AB].[89AB].|ED[89].[89AB].|F0[9AB].[89AB].[89AB].|F[1-3][89AB].[89AB].[89AB].|F48.[89AB].[89AB].|..";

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
        ("SOUNDEX", [Text], [x]) => Ok(soundex(x)),
        (
            TEXT_ANALYZE,
            [Text | BigqueryType::Null] | [Text | BigqueryType::Null, Text],
            [x, rest @ ..],
        ) => {
            let tokens = match rest.first().map(|value| &value.constant) {
                Some(Some(Constant::Text(name))) if name == NO_OP_ANALYZER => {
                    format!("[CAST({} AS VARCHAR)]", x.sql)
                }
                None => log_tokens(&x.sql),
                Some(Some(Constant::Text(name))) if name == LOG_ANALYZER => log_tokens(&x.sql),
                _ => return Some(arity()),
            };
            Ok(typed(
                format!("list_filter({tokens}, lambda token: token <> '')"),
                BigqueryType::ArrayString,
            ))
        }
        ("SPLIT", [Text], [x]) => Ok(typed(
            format!("string_split({}, ',')", x.sql),
            BigqueryType::ArrayString,
        )),
        ("SPLIT", [Text, Text] | [Bytes, Bytes], [x, delimiter]) => {
            // DuckDB 2.0.1 splits empty text by an empty delimiter into no part; BigQuery returns one empty part.
            let known =
                matches!(&delimiter.constant, Some(Constant::Text(text)) if !text.is_empty());
            let split = |x: &str, d: &str| match known {
                true => format!("string_split({x}, {d})"),
                false => format!("(CASE WHEN {x} = '' THEN [''] ELSE string_split({x}, {d}) END)"),
            };
            let (parts, kind) = if x.data_type == Bytes {
                (
                    format!(
                        "list_transform({}, lambda piece: {})",
                        split(&latin1(x), &latin1(delimiter)),
                        from_latin1("piece".to_owned())
                    ),
                    BigqueryType::ArrayBytes,
                )
            } else {
                (split(&x.sql, &delimiter.sql), BigqueryType::ArrayString)
            };
            Ok(typed(
                format!(
                    "(CASE WHEN {} IS NULL THEN NULL ELSE {parts} END)",
                    delimiter.sql
                ),
                kind,
            ))
        }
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
        ("STRPOS", [Text, Text] | [Bytes, Bytes], [x, y]) => Ok(position(x, y)),
        ("CONCAT", _, _) if !values.is_empty() => concatenated(name, values),
        ("FORMAT", [Text, ..], _) => text_format(values, site),
        ("REGEXP_EXTRACT_GROUPS", [Text, Text] | [Bytes, Bytes], [x, p]) => {
            extracted_groups(x, p).map_or_else(arity, Ok)
        }
        (
            "REGEXP_EXTRACT" | "REGEXP_SUBSTR" | "REGEXP_INSTR" | "REGEXP_EXTRACT_ALL",
            [Text, Text, rest @ ..] | [Bytes, Bytes, rest @ ..],
            _,
        ) if rest.iter().all(|kind| *kind == Int64) => extracted(name, values, site),
        ("INSTR", [Text, Text] | [Bytes, Bytes], [x, y]) => Ok(position(x, y)),
        ("INSTR", [Text, Text, Int64, Int64], [x, y, p, o]) => Ok(occurrence(x, y, p, o)),
        ("REGEXP_CONTAINS", [Bytes, Bytes], [x, r]) => {
            let (folding, message) = case_folding(name, x, r, site);
            Ok(guarded(
                vec![(folding, &message)],
                format!("regexp_matches({}, {})", latin1(x), latin1(r)),
                Bool,
                false,
            ))
        }
        ("REGEXP_REPLACE", [Bytes, Bytes, Bytes], [x, r, s]) => {
            let (folding, message) = case_folding(name, x, r, site);
            Ok(guarded(
                vec![(folding, &message)],
                from_latin1(format!(
                    "regexp_replace({}, {}, {}, 'g')",
                    latin1(x),
                    latin1(r),
                    latin1(s)
                )),
                Bytes,
                false,
            ))
        }
        ("REGEXP_CONTAINS", [Text, Text], [x, r]) => {
            Ok(typed(format!("regexp_matches({}, {})", x.sql, r.sql), Bool))
        }
        ("REGEXP_REPLACE", [Text, Text, Text], [x, r, s]) => Ok(typed(
            format!("regexp_replace({}, {}, {}, 'g')", x.sql, r.sql, s.sql),
            Text,
        )),
        ("TRANSLATE", [Text, Text, Text] | [Bytes, Bytes, Bytes], [x, from, to]) => {
            Ok(translated(x, from, to))
        }
        ("INITCAP", [Text], [x]) => Ok(capitalized(x, None, site)),
        ("INITCAP", [Text, Text], [x, delimiters]) => Ok(capitalized(x, Some(delimiters), site)),
        ("EDIT_DISTANCE", [Text, Text] | [Bytes, Bytes], [x, y]) => {
            Ok(edit_distance(x, y, None, site))
        }
        ("EDIT_DISTANCE", [Text, Text, Int64] | [Bytes, Bytes, Int64], [x, y, most]) => {
            Ok(edit_distance(x, y, Some(most), site))
        }
        ("TO_BASE32", [Bytes], [x]) => Ok(to_base32(x)),
        ("FROM_BASE32", [Text], [x]) => Ok(from_base32(x)),
        ("TYPEOF", [_], [x]) => Ok(typed(quoted_text(x.data_type.name()), Text)),
        ("LEFT" | "RIGHT", [Text | Bytes, Int64], [x, n]) => Ok(guarded(
            vec![(negative(n), side_error(name))],
            sided(name, x, n),
            x.data_type,
            false,
        )),
        ("REPEAT", [Text | Bytes, Int64], [x, n]) => Ok(guarded(
            vec![
                (negative(n), REPEAT_ERROR),
                (repeat_output(x, n), REPEAT_OUTPUT_ERROR),
            ],
            match x.data_type {
                Bytes => unhexed(format!("repeat(hex({}), {})", x.sql, n.sql)),
                _ => format!("repeat({}, {})", x.sql, n.sql),
            },
            x.data_type,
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
        ("TRIM" | "LTRIM" | "RTRIM", [Bytes, Bytes], [x, bytes]) => Ok(typed(
            unmarked(format!(
                "regexp_replace({}, {}, '', 'g')",
                marked(&x.sql),
                byte_trim(name, bytes)
            )),
            Bytes,
        )),
        ("REPLACE", [Bytes, Bytes, Bytes], [x, from, to]) => Ok(typed(
            unmarked(format!(
                "replace({}, {}, {})",
                marked(&x.sql),
                marked(&from.sql),
                marked(&to.sql)
            )),
            Bytes,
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

/// LOG_ANALYZER lowercases only ASCII letters, including hex digits in encoded delimiters.
fn log_tokens(sql: &str) -> String {
    format!(
        "string_split_regex(translate(coalesce({sql}, ''), 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz'), {})",
        quoted_text(LOG_DELIMITERS)
    )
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

/// `SOUNDEX(x)` as ZetaSQL computes it: of x's ASCII letters alone, the first as written, then the digits of the rest, skipping 0s and any digit equal to the last one written, to three digits padded with 0; empty without a letter.
fn soundex(x: &Emitted) -> Emitted {
    if let Some(Constant::Text(text)) = &x.constant {
        let code = soundex_code(text);
        return Emitted {
            constant: Some(Constant::Text(code.clone())),
            ..typed(quoted_text(&code), Text)
        };
    }
    let letters = format!("regexp_replace({}, '[^A-Za-z]', '', 'g')", x.sql);
    let digits =
        format!("translate(lower({letters}), 'abcdefghijklmnopqrstuvwxyz', '{SOUNDEX_DIGITS}')");
    let runs = format!(
        "regexp_replace(replace({digits}, '0', ''), '(1)1*|(2)2*|(3)3*|(4)4*|(5)5*|(6)6*', '\\1\\2\\3\\4\\5\\6', 'g')"
    );
    typed(
        format!(
            "(CASE WHEN {letters} = '' THEN '' ELSE left({letters}, 1) || rpad(left(CASE WHEN left({digits}, 1) = '0' THEN {runs} ELSE {runs}[2:] END, 3), 3, '0') END)"
        ),
        Text,
    )
}

/// [`soundex`] of known text.
fn soundex_code(text: &str) -> String {
    let mut code = String::new();
    let mut previous = '0';
    for letter in text.chars().filter(char::is_ascii_alphabetic) {
        let index = usize::from(letter.to_ascii_lowercase() as u8 - b'a');
        let digit = char::from(SOUNDEX_DIGITS.as_bytes()[index]);
        if code.is_empty() {
            code.push(letter);
            previous = digit;
        } else if digit != '0' && digit != previous && code.len() < SOUNDEX_LENGTH {
            code.push(digit);
            previous = digit;
        }
    }
    match code.is_empty() {
        true => code,
        false => format!("{code:0<4}"),
    }
}

/// Whether `character` is in one of the inclusive code point `ranges`.
pub(crate) fn in_ranges(character: char, ranges: &[(u32, u32)]) -> bool {
    let point = u32::from(character);
    ranges
        .iter()
        .any(|(low, high)| (*low..=*high).contains(&point))
}

/// A regular expression class of the code point `ranges`.
pub(crate) fn character_class(ranges: &[(u32, u32)]) -> String {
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

/// The first position of `y` in `x`, by character or byte, 0 when it is absent and 1 when `y` is empty.
fn position(x: &Emitted, y: &Emitted) -> Emitted {
    match x.data_type {
        Bytes => typed(
            format!("((instr({}, {}) + 2) // 3)", marked(&x.sql), marked(&y.sql)),
            Int64,
        ),
        _ => typed(format!("strpos({}, {})", x.sql, y.sql), Int64),
    }
}

/// `INSTR(x, y, p, o)`: the start of the `o`th overlapping `y` in `x` from position `p` forwards, or backwards over starts up to `length(x) + p + 1` (one more for an empty `y`) when `p` is negative, else 0; NULL before either error.
fn occurrence(x: &Emitted, y: &Emitted, p: &Emitted, o: &Emitted) -> Emitted {
    if matches!(
        (&p.constant, &o.constant),
        (Some(Constant::Int(1)), Some(Constant::Int(1)))
    ) {
        return position(x, y);
    }
    let arguments = [x, y, p, o];
    let mut i = POSITION_PARAMETER.to_owned();
    while arguments.iter().any(|argument| argument.sql.contains(&i)) {
        i.push('_');
    }
    let starts = format!(
        "list_filter(range(1, length({0}) + 2), lambda {i}: substring({0}, {i}, length({1})) = {1})",
        x.sql, y.sql
    );
    let forwards = format!(
        "coalesce(list_filter({starts}, lambda {i}: {i} >= {})[{}], 0)",
        p.sql, o.sql
    );
    let backwards = format!(
        "coalesce(list_reverse(list_filter({starts}, lambda {i}: {i} <= length({}) + {} + 2 - least(length({}), 1)))[{}], 0)",
        x.sql, p.sql, y.sql, o.sql
    );
    let found = match &p.constant {
        Some(Constant::Int(start)) if *start > 0 => forwards,
        Some(Constant::Int(start)) if *start < 0 => backwards,
        _ => format!(
            "CASE WHEN {} > 0 THEN {forwards} ELSE {backwards} END",
            p.sql
        ),
    };
    let nulls: Vec<String> = arguments
        .iter()
        .filter(|argument| argument.constant.is_none())
        .map(|argument| format!("{} IS NULL", argument.sql))
        .collect();
    let checked = guarded(
        vec![
            (
                conditions(vec![part(
                    p,
                    |constant| matches!(constant, Constant::Int(0)),
                    format!("{} = 0", p.sql),
                )]),
                POSITION_ERROR,
            ),
            (
                conditions(vec![part(
                    o,
                    |constant| matches!(constant, Constant::Int(count) if *count <= 0),
                    format!("{} <= 0", o.sql),
                )]),
                OCCURRENCE_ERROR,
            ),
        ],
        found,
        Int64,
        false,
    );
    match (
        arguments
            .iter()
            .any(|argument| matches!(argument.constant, Some(Constant::Null))),
        nulls.is_empty(),
    ) {
        (true, _) => typed("CAST(NULL AS BIGINT)".to_owned(), Int64),
        (false, true) => checked,
        (false, false) => typed(
            format!(
                "(CASE WHEN {} THEN NULL ELSE {} END)",
                nulls.join(" OR "),
                checked.sql
            ),
            Int64,
        ),
    }
}

/// The BYTES `x` as text of one character per byte, the character of the byte's value, so DuckDB's LIKE and RE2 read it as BigQuery's read bytes; a literal of printable ASCII as it is.
pub(crate) fn latin1(x: &Emitted) -> String {
    match &x.constant {
        Some(Constant::Bytes(bytes)) if bytes.iter().all(|byte| (b' '..=b'~').contains(byte)) => {
            quoted_text(&String::from_utf8_lossy(bytes))
        }
        _ => format!(
            "array_to_string(list_transform(regexp_extract_all(hex({}), '..'), lambda h: chr(CAST(('0x' || h) AS INTEGER))), '')",
            x.sql
        ),
    }
}

/// BYTES from text `latin1` wrote.
pub(crate) fn from_latin1(sql: String) -> String {
    unhexed(format!(
        "array_to_string(list_transform(regexp_extract_all({sql}, '(?s).'), lambda c: printf('%02X', unicode(c))), '')"
    ))
}

/// The check that a BYTES regular expression of `x` and pattern `r` sets the `i` flag where a byte above 0x7F could fold, logging the `bytes_case_folding` divergence it raises, and its message.
pub(crate) fn case_folding(
    name: &str,
    x: &Emitted,
    r: &Emitted,
    site: Site<'_>,
) -> (Conditions, String) {
    let folding = match (&r.constant, &x.constant) {
        (Some(Constant::Bytes(pattern)), _) if !regex_case_flag(pattern) => None,
        (Some(Constant::Bytes(pattern)), Some(Constant::Bytes(value)))
            if pattern.is_ascii() && value.is_ascii() =>
        {
            None
        }
        _ => Some(vec![format!(
            "regexp_matches({0}, '{CASE_FLAG_PATTERN}') AND regexp_matches({1} || {0}, '{NON_ASCII_PATTERN}')",
            latin1(r),
            latin1(x)
        )]),
    };
    if folding.is_some() {
        site.log
            .divergence(BYTES_CASE_FOLDING_DIVERGENCE, &format!("fn:{name}"));
    }
    let message =
        format!("{BYTES_CASE_FOLDING_DIVERGENCE}: {name} with the i flag over a byte above 0x7F");
    (folding, message)
}

/// Whether a literal BYTES pattern could set RE2's case-insensitive flag.
fn regex_case_flag(pattern: &[u8]) -> bool {
    pattern.windows(2).any(|pair| pair == b"(?")
}

/// The BYTES `sql` as `<` and two hex digits per byte, so a match in it starts on a byte.
fn marked(sql: &str) -> String {
    format!("regexp_replace(hex({sql}), '(..)', '<\\1', 'g')")
}

/// BYTES from text `marked` wrote.
fn unmarked(sql: String) -> String {
    unhexed(format!("replace({sql}, '<', '')"))
}

/// The pattern matching the bytes of `bytes` that `TRIM`, `LTRIM` or `RTRIM` removes from marked text, one literal when `bytes` is a literal.
fn byte_trim(name: &str, bytes: &Emitted) -> String {
    let anchored = |set: &str| match name {
        "LTRIM" => format!("^{set}"),
        "RTRIM" => format!("{set}$"),
        _ => format!("^{set}|{set}$"),
    };
    match &bytes.constant {
        Some(Constant::Bytes(set)) => quoted_text(&anchored(&format!(
            "(?:{})*",
            set.iter()
                .map(|byte| format!("<{byte:02X}"))
                .collect::<Vec<_>>()
                .join("|")
        ))),
        _ => {
            let set = format!(
                "' || ('(?:' || rtrim(regexp_replace(hex({}), '(..)', '<\\1|', 'g'), '|') || ')*') || '",
                bytes.sql
            );
            format!("('{}')", anchored(&set))
        }
    }
}

/// The hex digit pairs of the BYTES `sql`, one per byte.
pub(crate) fn pairs(sql: &str) -> String {
    format!("regexp_extract_all(hex({sql}), '..')")
}

/// BYTES from a list of hex digit pairs.
fn from_pairs(list: String) -> Emitted {
    typed(unhexed(format!("array_to_string({list}, '')")), Bytes)
}

/// BYTES `x` read as UTF-8, each byte that begins no whole sequence written as U+FFFD, as SAFE_CONVERT_BYTES_TO_STRING writes it.
pub(crate) fn utf8_replaced(x: &Emitted) -> Emitted {
    if let Some(Constant::Bytes(bytes)) = &x.constant {
        let mut text = String::new();
        let mut rest: &[u8] = bytes;
        while !rest.is_empty() {
            match std::str::from_utf8(rest) {
                Ok(valid) => {
                    text.push_str(valid);
                    rest = &[];
                }
                Err(error) => {
                    let (valid, after) = rest.split_at(error.valid_up_to());
                    text.push_str(std::str::from_utf8(valid).unwrap_or_default());
                    text.push(char::REPLACEMENT_CHARACTER);
                    rest = &after[1..];
                }
            }
        }
        return Emitted {
            constant: Some(Constant::Text(text.clone())),
            ..typed(quoted_text(&text), Text)
        };
    }
    typed(
        format!(
            "decode(unhex(array_to_string(list_transform(regexp_extract_all(hex({}), '{UTF8_SEQUENCE_OR_BYTE}'), lambda h: CASE WHEN length(h) = 2 AND h >= '80' THEN 'EFBFBD' ELSE h END), '')))",
            x.sql
        ),
        Text,
    )
}

/// BYTES from hex digits.
pub(crate) fn unhexed(hex: String) -> String {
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

/// The check that `REPEAT(x, n)` writes more than OUTPUT_LIMIT bytes, folded where `x` or `n` is a literal.
fn repeat_output(x: &Emitted, n: &Emitted) -> Conditions {
    let width = match &x.constant {
        Some(Constant::Text(text)) => Some(text.len()),
        Some(Constant::Bytes(bytes)) => Some(bytes.len()),
        _ => None,
    };
    match (
        width.map(|width| i64::try_from(width).unwrap_or(i64::MAX)),
        &n.constant,
    ) {
        (Some(0), _) | (_, Some(Constant::Int(0))) => None,
        (Some(width), _) => conditions(vec![part(
            n,
            |constant| matches!(constant, Constant::Int(count) if *count > OUTPUT_LIMIT / width),
            format!("{} > {}", n.sql, OUTPUT_LIMIT / width),
        )]),
        (None, Some(Constant::Int(count))) if *count > 0 => Some(vec![format!(
            "{} > {}",
            byte_count(x),
            OUTPUT_LIMIT / count
        )]),
        _ => conditions(vec![part(
            x,
            |_| false,
            format!(
                "{0} > 0 AND {1} > {OUTPUT_LIMIT} // greatest({0}, 1)",
                n.sql,
                byte_count(x)
            ),
        )]),
    }
}

/// The bytes of the STRING or BYTES `x`.
fn byte_count(x: &Emitted) -> String {
    match x.data_type {
        Bytes => format!("octet_length({})", x.sql),
        _ => format!("strlen({})", x.sql),
    }
}

/// `LPAD` or `RPAD` to `n` characters or bytes with `pattern`, a space by default, raising past OUTPUT_LIMIT bytes: a size beyond it, or the bytes a STRING writes unless its size is too small to reach it.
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
    let small = |bound: i64| matches!(n.constant, Some(Constant::Int(size)) if size <= bound);
    let (result, data_type) = match x.data_type {
        Bytes => (
            unhexed(format!(
                "{function}(hex({}), CAST(2 * {} AS INTEGER), {})",
                x.sql,
                n.sql,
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
                match small(OUTPUT_LIMIT) {
                    true => n.sql.clone(),
                    false => format!("CAST({} AS INTEGER)", n.sql),
                },
                pattern.map_or_else(|| "' '".to_owned(), |pattern| pattern.sql.clone())
            ),
            Text,
        ),
    };
    let size = conditions(vec![part(
        n,
        |constant| matches!(constant, Constant::Int(size) if *size > OUTPUT_LIMIT),
        format!("{} > {OUTPUT_LIMIT}", n.sql),
    )]);
    let written = match data_type == Text && !small(OUTPUT_LIMIT / UTF8_WIDTH) {
        true => Some(vec![format!("strlen({result}) > {OUTPUT_LIMIT}")]),
        false => None,
    };
    guarded(
        vec![
            (negative(n), PAD_SIZE_ERROR),
            (empty, PAD_EMPTY_ERROR),
            (size, PAD_OUTPUT_ERROR),
            (written, PAD_OUTPUT_ERROR),
        ],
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

/// `x [NOT] LIKE pattern` and `x [NOT] LIKE ANY|SOME|ALL (patterns)` over STRING: DuckDB's LIKE with BigQuery's backslash escape, a quantifier as OR or AND of each pattern.
pub(crate) fn like(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let like = understood(payload, "like", &["left", "right", "negated", "quantifier"])?;
    let value = expression(field(like, "left"), site)?;
    let right = field(like, "right");
    let quantifier = like.get("quantifier").and_then(Value::as_str);
    let patterns: Vec<Emitted> = match (quantifier, node_kind(right)) {
        (Some(_), Some(("tuple", tuple))) => {
            list(understood(tuple, "tuple", &["expressions"])?, "expressions")
                .iter()
                .map(|pattern| expression(pattern, site))
                .collect::<Result<_, _>>()?
        }
        (None, _) => vec![expression(right, site)?],
        _ => {
            return Err(outside(
                "like",
                "no rule converts a quantified LIKE of other than a list of patterns".to_owned(),
            ));
        }
    };
    let kinds: Vec<BigqueryType> = [&value]
        .into_iter()
        .chain(&patterns)
        .map(|item| item.data_type)
        .filter(|data_type| *data_type != BigqueryType::Null)
        .collect();
    let bytes = match kinds.as_slice() {
        [] => false,
        [first, rest @ ..]
            if matches!(first, Text | Bytes) && rest.iter().all(|kind| kind == first) =>
        {
            *first == Bytes
        }
        _ => {
            return Err(outside(
                "like",
                "no rule converts LIKE of other than STRING or BYTES alone".to_owned(),
            ));
        }
    };
    let text = |item: &Emitted| match bytes {
        true => latin1(item),
        false => item.sql.clone(),
    };
    let _rule = site.log.rule(STRING_RULE);
    let operator = match like.get("negated").and_then(Value::as_bool) {
        Some(true) => "NOT LIKE",
        _ => "LIKE",
    };
    let joiner = match quantifier {
        Some("ALL") => " AND ",
        _ => " OR ",
    };
    let each: Vec<String> = patterns
        .iter()
        .map(|pattern| format!("{} {operator} {} ESCAPE '\\'", text(&value), text(pattern)))
        .collect();
    Ok(typed(format!("({})", each.join(joiner)), Bool))
}

/// A lambda parameter named `base`, lengthened until no SQL in `around` holds it.
fn parameter(base: &str, around: &[&str]) -> String {
    let mut name = base.to_owned();
    while around.iter().any(|sql| sql.contains(&name)) {
        name.push('_');
    }
    name
}

/// The characters of the text `sql`, newlines included.
fn characters(sql: &str) -> String {
    format!("regexp_extract_all({sql}, '(?s).')")
}

/// `TRANSLATE(x, from, to)`: DuckDB's translate, over each byte's character for BYTES, raising where `from` holds a character twice.
fn translated(x: &Emitted, from: &Emitted, to: &Emitted) -> Emitted {
    let bytes = x.data_type == Bytes;
    let text = |item: &Emitted| match bytes {
        true => latin1(item),
        false => item.sql.clone(),
    };
    let twice = conditions(vec![part(
        from,
        |constant| match constant {
            Constant::Text(text) => {
                text.chars()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    < text.chars().count()
            }
            Constant::Bytes(bytes) => {
                bytes
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    < bytes.len()
            }
            _ => false,
        },
        format!(
            "len(list_distinct({0})) < len({0})",
            characters(&text(from))
        ),
    )]);
    let result = format!("translate({}, {}, {})", text(x), text(from), text(to));
    match bytes {
        true => guarded(
            vec![(twice, TRANSLATE_ERROR)],
            from_latin1(result),
            Bytes,
            false,
        ),
        false => guarded(vec![(twice, TRANSLATE_ERROR)], result, Text, false),
    }
}

/// `INITCAP(x [, delimiters])`: each character after a delimiter, or first, by DuckDB's upper and the rest by its lower, raising `special_casing` where BigQuery's simple mappings could differ.
fn capitalized(x: &Emitted, delimiters: Option<&Emitted>, site: Site<'_>) -> Emitted {
    let around: Vec<&str> = [Some(x), delimiters]
        .into_iter()
        .flatten()
        .map(|item| item.sql.as_str())
        .collect();
    let i = parameter(POSITION_PARAMETER, &around);
    let previous = format!("substring({}, {i} - 1, 1)", x.sql);
    let current = format!("substring({}, {i}, 1)", x.sql);
    let (unchanged, after) = match delimiters {
        Some(delimiters) => (
            format!(
                "WHEN contains({0}, {current}) THEN {current} ",
                delimiters.sql
            ),
            format!("contains({}, {previous})", delimiters.sql),
        ),
        None => (
            String::new(),
            format!(
                "regexp_matches({previous}, '{}')",
                TRIM_SPACE_CLASS.replacen('[', &format!("[{INITCAP_DELIMITERS}"), 1)
            ),
        ),
    };
    let result = format!(
        "array_to_string(list_transform(range(1, length({0}) + 1), lambda {i}: CASE {unchanged}WHEN {i} = 1 OR {after} THEN upper({current}) ELSE lower({current}) END), '')",
        x.sql
    );
    let special: Vec<(u32, u32)> = UPPER_SPECIAL.iter().chain(LOWER_SPECIAL).copied().collect();
    let test = conditions(vec![part(
        x,
        |constant| matches!(constant, Constant::Text(text) if text.chars().any(|character| in_ranges(character, &special))),
        format!("regexp_matches({}, '{}')", x.sql, character_class(&special)),
    )]);
    if test.is_some() {
        site.log.divergence(SPECIAL_CASING_DIVERGENCE, "fn:INITCAP");
    }
    let message =
        format!("{SPECIAL_CASING_DIVERGENCE}: INITCAP of a character DuckDB cases otherwise");
    let checked = guarded(vec![(test, &message)], result, Text, false);
    match delimiters.filter(|delimiters| delimiters.constant.is_none()) {
        Some(delimiters) => typed(
            format!(
                "(CASE WHEN {} IS NULL THEN NULL ELSE {} END)",
                delimiters.sql, checked.sql
            ),
            Text,
        ),
        None => checked,
    }
}

/// The Levenshtein distance between two literal sequences.
fn levenshtein<T: PartialEq>(x: &[T], y: &[T]) -> i64 {
    let mut row: Vec<usize> = (0..=y.len()).collect();
    for (i, a) in x.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, b) in y.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(a != b));
            diagonal = above;
        }
    }
    i64::try_from(row[y.len()]).unwrap_or(i64::MAX)
}

/// `EDIT_DISTANCE(x, y [, max_distance])` by characters or bytes: DuckDB's byte-wise levenshtein over one one-byte character per distinct character, folded for literals.
fn edit_distance(x: &Emitted, y: &Emitted, most: Option<&Emitted>, site: Site<'_>) -> Emitted {
    let folded = match (&x.constant, &y.constant) {
        (Some(Constant::Text(a)), Some(Constant::Text(b))) => Some(levenshtein(
            &a.chars().collect::<Vec<_>>(),
            &b.chars().collect::<Vec<_>>(),
        )),
        (Some(Constant::Bytes(a)), Some(Constant::Bytes(b))) => Some(levenshtein(a, b)),
        _ => None,
    };
    let (distance, alphabet) = match folded {
        Some(distance) => (distance.to_string(), None),
        None => {
            let text = |item: &Emitted| match item.data_type {
                Bytes => latin1(item),
                _ => item.sql.clone(),
            };
            let (a, b) = (text(x), text(y));
            let c = parameter("c", &[&a, &b]);
            let distinct = format!(
                "list_sort(list_distinct({}))",
                characters(&format!("{a} || {b}"))
            );
            let mapped = |sql: &str| {
                format!(
                    "array_to_string(list_transform({}, lambda {c}: chr(list_position({distinct}, {c}))), '')",
                    characters(sql)
                )
            };
            site.log
                .divergence(EDIT_ALPHABET_DIVERGENCE, "fn:EDIT_DISTANCE");
            (
                format!("levenshtein({}, {})", mapped(&a), mapped(&b)),
                Some(vec![format!("len({distinct}) > {EDIT_ALPHABET}")]),
            )
        }
    };
    let message = format!(
        "{EDIT_ALPHABET_DIVERGENCE}: EDIT_DISTANCE of more than {EDIT_ALPHABET} distinct characters"
    );
    let Some(most) = most else {
        return guarded(vec![(alphabet, &message)], distance, Int64, false);
    };
    let negative_most = conditions(vec![part(
        most,
        |constant| matches!(constant, Constant::Int(value) if *value < 0),
        format!("{} < 0", most.sql),
    )]);
    let bounded = format!("least({distance}, {})", most.sql);
    let checked = guarded(
        vec![(negative_most, MAX_DISTANCE_ERROR), (alphabet, &message)],
        bounded,
        Int64,
        false,
    );
    let nulls: Vec<String> = [x, y, most]
        .into_iter()
        .filter(|item| item.constant.is_none())
        .map(|item| format!("{} IS NULL", item.sql))
        .collect();
    match nulls.is_empty() {
        true => checked,
        false => typed(
            format!(
                "(CASE WHEN {} THEN NULL ELSE {} END)",
                nulls.join(" OR "),
                checked.sql
            ),
            Int64,
        ),
    }
}

/// `TO_BASE32(x)`: the bits of `x` in groups of five as base32 digits, padded with `=` to whole groups of eight.
fn to_base32(x: &Emitted) -> Emitted {
    let g = parameter("g", &[&x.sql]);
    let bits = format!("CAST(CAST({} AS BIT) AS VARCHAR)", x.sql);
    let digits = format!("CAST(ceil(length({bits}) / {BASE32_BITS}) AS INTEGER)");
    typed(
        format!(
            "(CASE WHEN octet_length({x}) = 0 THEN '' ELSE rpad(array_to_string(list_transform(regexp_extract_all(rpad({bits}, {digits} * {BASE32_BITS}, '0'), '.{{{BASE32_BITS}}}'), lambda {g}: substring('{BASE32_ALPHABET}', CAST(('0b' || {g}) AS INTEGER) + 1, 1)), ''), CAST(ceil({digits} / {BASE32_GROUP}) AS INTEGER) * {BASE32_GROUP}, '=') END)",
            x = x.sql
        ),
        Text,
    )
}

/// `FROM_BASE32(x)`: digits of either case in whole groups or ending in 2, 4, 5 or 7, padded to a whole group or not at all, the bits left over zero; otherwise BigQuery's error.
fn from_base32(x: &Emitted) -> Emitted {
    let digits = format!("rtrim(upper({}), '=')", x.sql);
    let c = parameter("c", &[&x.sql]);
    let bits = format!(
        "array_to_string(list_transform(regexp_extract_all({digits}, '.'), lambda {c}: lpad(bin(strpos('{BASE32_ALPHABET}', {c}) - 1), {BASE32_BITS}, '0')), '')"
    );
    let whole = format!("(length({digits}) * {BASE32_BITS} // 8 * 8)");
    let invalid = format!(
        "NOT regexp_full_match(upper({x}), '[A-Z2-7]*=*') OR length({digits}) % {BASE32_GROUP} NOT IN {BASE32_TAILS} OR length({x}) NOT IN (length({digits}), length({digits}) + ({BASE32_GROUP} - length({digits}) % {BASE32_GROUP}) % {BASE32_GROUP}) OR contains(substring({bits}, {whole} + 1), '1')",
        x = x.sql
    );
    let result = format!(
        "(CASE WHEN {whole} = 0 THEN CAST('' AS BLOB) ELSE CAST(CAST(substring({bits}, 1, {whole}) AS BIT) AS BLOB) END)"
    );
    guarded(
        vec![(conditions(vec![part(x, |_| false, invalid)]), BASE32_ERROR)],
        result,
        Bytes,
        false,
    )
}

/// `CAST(value AS target FORMAT format)` between BYTES and STRING for the formats with a rule; `None` for any other.
pub(crate) fn formatted(value: &Emitted, target: BigqueryType, format: &str) -> Option<Emitted> {
    let format = format.to_ascii_uppercase();
    Some(match (value.data_type, target, format.as_str()) {
        (Bytes, Text, "HEX" | "BASE16") => typed(format!("lower(hex({}))", value.sql), Text),
        (Bytes, Text, "BASE64") => typed(format!("to_base64({})", value.sql), Text),
        (Bytes, Text, "BASE32") => to_base32(value),
        (Bytes, Text, "ASCII") => guarded(
            vec![(
                conditions(vec![part(
                    value,
                    |constant| matches!(constant, Constant::Bytes(bytes) if !bytes.is_ascii()),
                    format!("regexp_matches(hex({}), '^(?:..)*[89A-F]')", value.sql),
                )]),
                ASCII_FORMAT_ERROR,
            )],
            format!("decode({})", value.sql),
            Text,
            false,
        ),
        (Text, Bytes, "HEX" | "BASE16") => from_hex(value),
        (Text, Bytes, "BASE64") => from_base64(value),
        (Text, Bytes, "BASE32") => from_base32(value),
        (Text, Bytes, "UTF-8" | "UTF8") => typed(format!("encode({})", value.sql), Bytes),
        (Text, Bytes, "ASCII") => guarded(
            vec![(
                conditions(vec![part(
                    value,
                    |constant| matches!(constant, Constant::Text(text) if !text.is_ascii()),
                    format!("regexp_matches({}, '{NON_ASCII_PATTERN}')", value.sql),
                )]),
                ASCII_FORMAT_ERROR,
            )],
            format!("encode({})", value.sql),
            Bytes,
            false,
        ),
        _ => return None,
    })
}
