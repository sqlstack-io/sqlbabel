//! String functions, with Databricks's handling of empty, NULL and out-of-range arguments written out.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{
    cast_value, quoted_text, typed,
};
use crate::databricks::conversion::_helpers::expressions::patterns::{case_mapped, lower_cased};
use crate::databricks::conversion::_helpers::functions::arrays::captured;
use crate::databricks::conversion::_helpers::functions::rewrites::{
    Rewrite, int_count, small_integer,
};
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    constant_text, field, identifier, node_kind, refused_function, understood,
};
use crate::databricks::conversion::constants::{
    ALPHABET_ERROR, ASCII_ALPHABET, ASCII_LOWER, ASCII_UPPER, CAPITAL_DOTTED_I, CASE_MAPPING_ERROR,
    CHARACTER_KIND_ERROR, CHR_MODULUS, COMBINING_DOT, DEFAULT_COLLATION, DEFAULT_MASKS,
    DEFAULT_PAD, DOTTED_SPLIT_ERROR, FORMAT_SPECIFIER_ERROR, HIGH_SURROGATE, JARO_BOOST_ERROR,
    JARO_PARAMETERS, JARO_UNIT, JARO_WINKLER_PREFIX, JVM_ARRAY_ERROR, JVM_ARRAY_LIMIT,
    JVM_LENGTH_OVERFLOW_ERROR, KINDED_CHARACTERS, LAMBDA_ELEMENT, LAMBDA_INDEX, LATIN_LOWER_I,
    LOW_SURROGATE, LOWERED_CHARACTERS, LPAD_SAFE_LENGTH, LPAD_WINDOW_ERROR, LPAD_WINDOW_LIMIT,
    MASKED_KINDS, NAMED_ARGUMENT_KIND, REWRITE_RULE, SEARCH_MODE_NAME, SOUNDEX_CODES,
    SUBSTRING_INDEX_COUNT_ERROR, SUBSTRING_LENGTH, SUBSTRING_MODE, UNTITLED_CHARACTERS,
    UPPERED_CHARACTERS, UTF16_SUPPLEMENTARY,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, Literal};

/// The text SENTENCES reads as one sentence of words, as recorded: Latin-1 letters, ASCII digits, spaces, commas, hyphens and pictographs, with no sentence end, line break or other script.
const SENTENCE_TEXT: &str = r"[ ,A-Za-z0-9À-ÖØ-öø-ÿ\x{1F300}-\x{1FAFF}-]*";
/// Where a comma meets a digit, a hyphen a letter or a letter a digit, which Java's word breaks may join into one word; no recording shows them.
const SENTENCE_UNSURE: &str = r"[0-9],|,[0-9]|[A-Za-zÀ-ÖØ-öø-ÿ]-|-[A-Za-zÀ-ÖØ-öø-ÿ]|[A-Za-zÀ-ÖØ-öø-ÿ][0-9]|[0-9][A-Za-zÀ-ÖØ-öø-ÿ]";
/// A word SENTENCES keeps: a run of letters or of digits.
const SENTENCE_WORD: &str = "[A-Za-z0-9À-ÖØ-öø-ÿ]+";

/// `SEARCH(x, ..., pattern)` or, with `folds`, `ISEARCH` in substring mode: whether a STRING argument holds the constant pattern, lowered on both sides as UTF8_LCASE lowers them with `folds`, as an `OR` that is NULL when none does and one is NULL; other scalar arguments are skipped.
pub(crate) fn search(
    name: &str,
    args: &[Value],
    folds: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let refusal =
        |reason: &str| refused_function(name, format!("no rule converts {name} {reason}"));
    let args = match args.split_last() {
        Some((last, rest)) => match node_kind(last) {
            Some((NAMED_ARGUMENT_KIND, named)) => {
                let named =
                    understood(named, NAMED_ARGUMENT_KIND, &["name", "value", "separator"])?;
                let substring = constant_text(field(named, "value"))
                    .is_some_and(|mode| mode.eq_ignore_ascii_case(SUBSTRING_MODE));
                if !identifier(field(named, "name"))?.eq_ignore_ascii_case(SEARCH_MODE_NAME)
                    || !substring
                {
                    return Err(refusal("in a mode other than substring"));
                }
                rest
            }
            _ => args,
        },
        None => args,
    };
    let Some((pattern, targets)) = args.split_last().filter(|(_, targets)| !targets.is_empty())
    else {
        return Err(refusal("without a pattern and an expression to search"));
    };
    let pattern = expression(pattern, site)?;
    let _rule = site.log.rule(REWRITE_RULE);
    let pattern = match (&pattern.literal, pattern.data_type) {
        (_, DatabricksType::Null) => {
            return Ok(typed(
                "CAST(NULL AS BOOLEAN)".to_owned(),
                DatabricksType::Boolean,
            ));
        }
        (Some(Literal::Text(text)), DatabricksType::String) if !text.is_empty() => pattern,
        _ => {
            return Err(refusal(
                "of a pattern other than a non-empty constant string",
            ));
        }
    };
    let fold = |text: Emitted| match folds {
        true => lower_cased(text),
        false => text,
    };
    let lowered = match &pattern.literal {
        Some(Literal::Text(text)) => text.to_lowercase(),
        _ => String::new(),
    };
    let splits_dotted =
        folds && (lowered.starts_with(COMBINING_DOT) || lowered.ends_with(LATIN_LOWER_I));
    let pattern = fold(pattern);
    let mut tests: Vec<String> = Vec::new();
    for target in targets {
        let target = expression(target, site)?;
        match target.data_type {
            DatabricksType::String | DatabricksType::Null => {
                let raw = target.sql.clone();
                let test = format!("contains({}, {})", fold(target).sql, pattern.sql);
                tests.push(match splits_dotted {
                    true => format!(
                        "(CASE WHEN contains({raw}, '{CAPITAL_DOTTED_I}') \
                         THEN CAST(error('{DOTTED_SPLIT_ERROR}') AS BOOLEAN) ELSE {test} END)"
                    ),
                    false => test,
                });
            }
            DatabricksType::Array(_)
            | DatabricksType::Map(..)
            | DatabricksType::Struct(_)
            | DatabricksType::StructArray(_)
            | DatabricksType::Variant => {
                return Err(refusal(
                    "of an array, map, struct or VARIANT, whose strings it searches",
                ));
            }
            _ => {}
        }
    }
    let sql = match tests.is_empty() {
        true => "FALSE".to_owned(),
        false => format!("({})", tests.join(" OR ")),
    };
    Ok(typed(sql, DatabricksType::Boolean))
}

/// `SENTENCES(s)` of a STRING: NULL for NULL, no sentence for empty text, and for [`SENTENCE_TEXT`] holding a word, one sentence of its words, as Java's sentence and word breaks split it. Any other text raises, as no recording shows where Java breaks it.
fn sentences(values: &[Emitted]) -> Option<Emitted> {
    let [text] = values else { return None };
    if text.data_type != DatabricksType::String {
        return None;
    }
    Some(typed(
        format!(
            "CASE WHEN {s} IS NULL THEN NULL WHEN {s} = '' THEN CAST([] AS VARCHAR[][]) \
             WHEN regexp_full_match({s}, '{SENTENCE_TEXT}') AND NOT regexp_matches({s}, '{SENTENCE_UNSURE}') \
             AND regexp_matches({s}, '{SENTENCE_WORD}') THEN [regexp_extract_all({s}, '{SENTENCE_WORD}')] \
             ELSE {unsure} END",
            s = text.sql,
            unsure = raised(
                "SENTENCES of text no recording shows Java's sentence and word breaks splitting"
            ),
        ),
        DatabricksType::NestedArray(Element::String),
    ))
}

/// The rewrite of the string function `name`, `None` when none handles it; lengths count code points in both engines.
pub(crate) fn string_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "LENGTH" | "LEN" | "CHAR_LENGTH" | "CHARACTER_LENGTH" => {
            |values| sized(values, "length({s})", 1)
        }
        "OCTET_LENGTH" => |values| sized(values, "strlen({s})", 1),
        "BIT_LENGTH" => |values| sized(values, "strlen({s})", 8),
        "MD5" => |values| digest(values, "md5"),
        "SENTENCES" => sentences,
        "SHA" | "SHA1" => |values| digest(values, "sha1"),
        "ASCII" => |values| counted(values, "ascii({s})"),
        "INSTR" => |values| found(values, false),
        "LOCATE" | "POSITION" | "CHARINDEX" => |values| found(values, true),
        "CONTAINS" => |values| tested(values, "contains"),
        "STARTSWITH" => |values| tested(values, "starts_with"),
        "ENDSWITH" => |values| tested(values, "ends_with"),
        "RIGHT" => right,
        "SUBSTR" | "SUBSTRING" => substring,
        "SUBSTRING_INDEX" => substring_index,
        "OVERLAY" => overlay,
        "LPAD" => |values| padded(values, "lpad"),
        "RPAD" => |values| padded(values, "rpad"),
        "SPACE" => space,
        "CHR" | "CHAR" => chr,
        "REPLACE" => replace,
        "TRANSLATE" => translate,
        "BTRIM" => btrim,
        "CONCAT_WS" => concat_ws,
        "FIND_IN_SET" => find_in_set,
        "LOWER" | "LCASE" => |values| case_function(values, "lower", LOWERED_CHARACTERS),
        "UPPER" | "UCASE" => |values| case_function(values, "upper", UPPERED_CHARACTERS),
        "INITCAP" => initcap,
        "MASK" => mask,
        "LUHN_CHECK" => luhn_check,
        "LEVENSHTEIN" => levenshtein,
        "JARO_WINKLER_SIMILARITY" => jaro_winkler,
        "FORMAT_STRING" | "PRINTF" => format_string,
        "COLLATION" => collation,
        "SOUNDEX" => soundex,
        "IS_VALID_UTF8" => |values| valid_text(values, true),
        "VALIDATE_UTF8" | "TRY_VALIDATE_UTF8" | "MAKE_VALID_UTF8" => {
            |values| valid_text(values, false)
        }
        _ => return None,
    };
    Some(rewrite)
}

/// A count over one string as INT.
fn counted(values: &[Emitted], template: &str) -> Option<Emitted> {
    let [text] = strings::<1>(values)?;
    Some(typed(
        format!("CAST({} AS INTEGER)", template.replace("{s}", &text.sql)),
        DatabricksType::Int,
    ))
}

/// A length of a string as INT, or of a byte string its bytes times `bits`, as Databricks counts both.
fn sized(values: &[Emitted], template: &str, bits: u8) -> Option<Emitted> {
    let [value] = values else { return None };
    let count = match value.data_type {
        DatabricksType::String => template.replace("{s}", &value.sql),
        DatabricksType::Binary => format!("octet_length({})", value.sql),
        _ => return None,
    };
    let scaled = match bits {
        1 => count,
        bits => format!("{count} * {bits}"),
    };
    Some(typed(
        format!("CAST({scaled} AS INTEGER)"),
        DatabricksType::Int,
    ))
}

/// A digest of a string's UTF-8 bytes or of a byte string, in lower-case hex as both engines write it.
pub(crate) fn digest(values: &[Emitted], function: &str) -> Option<Emitted> {
    let [value] = values else { return None };
    matches!(
        value.data_type,
        DatabricksType::String | DatabricksType::Binary
    )
    .then(|| typed(format!("{function}({})", value.sql), DatabricksType::String))
}

/// `INSTR(s, t)`, or with `swapped` `LOCATE(t, s)`: the 1-based character position of `t` in `s`, 0 if absent.
fn found(values: &[Emitted], swapped: bool) -> Option<Emitted> {
    let [first, second] = strings::<2>(values)?;
    let (haystack, needle) = match swapped {
        true => (second, first),
        false => (first, second),
    };
    Some(typed(
        format!("CAST(instr({}, {}) AS INTEGER)", haystack.sql, needle.sql),
        DatabricksType::Int,
    ))
}

/// A test of two strings, or of byte strings and the UTF-8 bytes of strings compared as hex at whole bytes; TRUE for an empty second argument.
fn tested(values: &[Emitted], function: &str) -> Option<Emitted> {
    let [text, part] = values else { return None };
    let sql = match (text.data_type, part.data_type) {
        (DatabricksType::String, DatabricksType::String) => {
            format!("{function}({}, {})", text.sql, part.sql)
        }
        (
            DatabricksType::String | DatabricksType::Binary,
            DatabricksType::String | DatabricksType::Binary,
        ) => {
            let (a, b) = (format!("hex({})", text.sql), format!("hex({})", part.sql));
            match function {
                "contains" => format!("regexp_matches({a}, '^(..)*' || {b})"),
                _ => format!("{function}({a}, {b})"),
            }
        }
        _ => return None,
    };
    Some(typed(sql, DatabricksType::Boolean))
}

/// `RIGHT(s, n)`: '' for a zero or negative length, where DuckDB counts from the start.
fn right(values: &[Emitted]) -> Option<Emitted> {
    let [text, length] = values else { return None };
    let length = &int_count(length)?;
    if text.data_type != DatabricksType::String || !small_integer(length.data_type) {
        return None;
    }
    Some(typed(
        format!(
            "CASE WHEN {s} IS NULL OR {n} IS NULL THEN NULL WHEN {n} <= 0 THEN '' ELSE right({s}, {n}) END",
            s = text.sql,
            n = length.sql
        ),
        DatabricksType::String,
    ))
}

/// `SUBSTR(s, pos[, len])` as Spark's substringSQL, of characters or of a BINARY's bytes: a negative `pos` counts from the end, 0 is 1, `len` defaults to INT's largest.
fn substring(values: &[Emitted]) -> Option<Emitted> {
    let (text, position, length) = match values {
        [text, position] => (text, int_count(position)?, SUBSTRING_LENGTH.to_owned()),
        [text, position, length] => (
            text,
            int_count(position)?,
            format!("CAST({} AS BIGINT)", int_count(length)?.sql),
        ),
        _ => return None,
    };
    let position = &position;
    let bytes = match text.data_type {
        DatabricksType::String => false,
        DatabricksType::Binary => true,
        _ => return None,
    };
    let (s, p) = (&text.sql, &position.sql);
    Some(typed(
        format!(
            "CASE WHEN {s} IS NULL OR {p} IS NULL OR {length} IS NULL THEN NULL ELSE {} END",
            sliced(s, p, &length, bytes)
        ),
        text.data_type,
    ))
}

/// Spark's substringSQL of non-NULL `s` from `p` for `length` characters, as BIGINT arithmetic.
fn substring_sql(s: &str, p: &str, length: &str) -> String {
    sliced(s, p, length, false)
}

/// Spark's substringSQL of non-NULL `s`, by characters or, for `bytes`, by the bytes of a BLOB through its hex digits.
fn sliced(s: &str, p: &str, length: &str, bytes: bool) -> String {
    let size = match bytes {
        true => format!("octet_length({s})"),
        false => format!("length({s})"),
    };
    let start = format!(
        "(CASE WHEN {p} > 0 THEN CAST({p} AS BIGINT) - 1 WHEN {p} < 0 THEN {size} + {p} ELSE 0 END)"
    );
    let end = format!("({start} + {length})");
    let from = format!("greatest({start}, 0)");
    let (empty, part) = match bytes {
        true => (
            "unhex('')".to_owned(),
            format!("unhex(substring(hex({s}), 2 * {from} + 1, 2 * ({end} - {from})))"),
        ),
        false => (
            "''".to_owned(),
            format!("substring({s}, {from} + 1, {end} - {from})"),
        ),
    };
    format!("(CASE WHEN {from} >= {end} THEN {empty} ELSE {part} END)")
}

/// `OVERLAY(s PLACING r FROM p [FOR n])` as Databricks computes it: `p - 1` and `p + n` never wrap.
fn overlay(values: &[Emitted]) -> Option<Emitted> {
    let (text, replacement, position, length) = match values {
        [text, replacement, position] => (text, replacement, int_count(position)?, None),
        [text, replacement, position, length] => (
            text,
            replacement,
            int_count(position)?,
            Some(int_count(length)?),
        ),
        _ => return None,
    };
    let (position, length) = (&position, length.as_ref());
    let strings = [text, replacement]
        .iter()
        .all(|value| value.data_type == DatabricksType::String);
    let counts = small_integer(position.data_type)
        && length.is_none_or(|length| small_integer(length.data_type));
    if !strings || !counts {
        return None;
    }
    let (s, r, p) = (&text.sql, &replacement.sql, &position.sql);
    let skipped = match length {
        Some(length) => format!(
            "CASE WHEN {n} >= 0 THEN CAST({n} AS BIGINT) ELSE length({r}) END",
            n = length.sql
        ),
        None => format!("length({r})"),
    };
    let before = format!("(CAST({p} AS BIGINT) - 1)");
    let after = format!("(CAST({p} AS BIGINT) + {skipped})");
    let nulls = std::iter::once(&text.sql)
        .chain([r, p])
        .chain(length.map(|length| &length.sql))
        .map(|sql| format!("{sql} IS NULL"))
        .collect::<Vec<_>>()
        .join(" OR ");
    Some(typed(
        format!(
            "CASE WHEN {nulls} THEN NULL ELSE {} || {r} || {} END",
            substring_sql(s, "1", &before),
            substring_sql(s, &after, SUBSTRING_LENGTH)
        ),
        DatabricksType::String,
    ))
}

/// `LPAD` or `RPAD(s, n[, pad])`: '' for `n` of zero or less, `s` cut to `n` for an empty pad, raising where the padded string has more bytes than the JVM allocates, and for LPAD already past LPAD_WINDOW_LIMIT; a BINARY `s` without `pad` takes zero bytes.
fn padded(values: &[Emitted], function: &str) -> Option<Emitted> {
    if let [bytes, length] = values
        && bytes.data_type == DatabricksType::Binary
    {
        return padded_bytes(bytes, &int_count(length)?, function);
    }
    let (text, length, pad) = match values {
        [text, length] => (text, int_count(length)?, DEFAULT_PAD.to_owned()),
        [text, length, pad] if pad.data_type == DatabricksType::String => {
            (text, int_count(length)?, pad.sql.clone())
        }
        _ => return None,
    };
    let length = &length;
    if text.data_type != DatabricksType::String || !small_integer(length.data_type) {
        return None;
    }
    let (s, n) = (&text.sql, &length.sql);
    let bytes = format!(
        "(strlen({s}) + strlen({pad}) * (({n} - length({s})) // length({pad})) \
         + strlen(left({pad}, CAST(({n} - length({s})) % length({pad}) AS INTEGER))))"
    );
    let value = format!("{function}({s}, {n}, {pad})");
    let value = match function {
        "lpad" => format!(
            "(CASE WHEN {bytes} > {LPAD_WINDOW_LIMIT} THEN CAST({} AS VARCHAR) ELSE {value} END)",
            raised(LPAD_WINDOW_ERROR)
        ),
        _ => value,
    };
    Some(typed(
        format!(
            "CASE WHEN {s} IS NULL OR {n} IS NULL OR {pad} IS NULL THEN NULL WHEN {n} <= 0 THEN '' \
             WHEN {pad} = '' OR {n} <= length({s}) THEN left({s}, {n}) \
             ELSE {} END",
            jvm_bounded(&bytes, &value),
        ),
        DatabricksType::String,
    ))
}

/// Whether LPAD of text can pass LPAD_WINDOW_LIMIT: its length is no literal small enough that four bytes a character stay under it.
pub(crate) fn lpad_reaches_window(values: &[Emitted]) -> bool {
    let [text, length, ..] = values else {
        return false;
    };
    let safe = match &length.literal {
        Some(Literal::Number(number)) => number
            .parse::<i64>()
            .is_ok_and(|length| length <= LPAD_SAFE_LENGTH),
        _ => false,
    };
    text.data_type == DatabricksType::String && !safe
}

/// `LPAD` or `RPAD(b, n)` of a BINARY: its first `n` bytes, padded with zero bytes to `n`, empty for `n` of zero or less.
fn padded_bytes(bytes: &Emitted, length: &Emitted, function: &str) -> Option<Emitted> {
    Some(typed(
        format!(
            "CASE WHEN {b} IS NULL OR {n} IS NULL THEN NULL WHEN {n} <= 0 THEN unhex('') \
             ELSE unhex({function}(hex({b}), CAST(2 * CAST({n} AS BIGINT) AS INTEGER), '0')) END",
            b = bytes.sql,
            n = length.sql
        ),
        DatabricksType::Binary,
    ))
}

/// `value` unless the string it builds would have more bytes than `bytes`, a BIGINT, allows: past INT's range Spark's exact length arithmetic raises an overflow, and past the JVM's limit the allocation is rejected.
pub(crate) fn jvm_bounded(bytes: &str, value: &str) -> String {
    format!(
        "(CASE WHEN {bytes} > {int_max} THEN CAST(error('{JVM_LENGTH_OVERFLOW_ERROR}') AS VARCHAR) \
         WHEN {bytes} > {JVM_ARRAY_LIMIT} THEN CAST(error('{ARGUMENT_REJECTED}: {JVM_ARRAY_ERROR}') AS VARCHAR) \
         ELSE {value} END)",
        int_max = i32::MAX
    )
}

/// `SPACE(n)`: `n` spaces, '' for zero or less, as `repeat` gives; more spaces than the JVM allocates raise.
fn space(values: &[Emitted]) -> Option<Emitted> {
    let [count] = values else { return None };
    let count = &int_count(count)?;
    small_integer(count.data_type).then(|| {
        typed(
            jvm_bounded(
                &format!("CAST({} AS BIGINT)", count.sql),
                &format!("repeat({DEFAULT_PAD}, {})", count.sql),
            ),
            DatabricksType::String,
        )
    })
}

/// `CHR(n)`: '' for a negative `n`, else the character of `n` modulo 256.
fn chr(values: &[Emitted]) -> Option<Emitted> {
    let [code] = values else { return None };
    code.data_type.is_integral().then(|| {
        typed(
            format!(
                "CASE WHEN {n} < 0 THEN '' ELSE chr(CAST({n} % {CHR_MODULUS} AS INTEGER)) END",
                n = code.sql
            ),
            DatabricksType::String,
        )
    })
}

/// `REPLACE(s, search[, by])`: every `search` replaced, `s` unchanged for an empty `search`.
fn replace(values: &[Emitted]) -> Option<Emitted> {
    let (text, search, by) = match values {
        [text, search] => (text, search, "''".to_owned()),
        [text, search, by] if by.data_type == DatabricksType::String => {
            (text, search, by.sql.clone())
        }
        _ => return None,
    };
    strings::<2>(&[text.clone(), search.clone()])?;
    Some(typed(
        format!("replace({}, {}, {by})", text.sql, search.sql),
        DatabricksType::String,
    ))
}

/// `TRANSLATE(s, from, to)`: the first mapping of a repeated character wins in both engines.
fn translate(values: &[Emitted]) -> Option<Emitted> {
    let [text, from, to] = strings::<3>(values)?;
    Some(typed(
        format!("translate({}, {}, {})", text.sql, from.sql, to.sql),
        DatabricksType::String,
    ))
}

/// `BTRIM(s)`: spaces trimmed from both ends.
fn btrim(values: &[Emitted]) -> Option<Emitted> {
    let [text] = strings::<1>(values)?;
    Some(typed(
        format!("trim({}, {DEFAULT_PAD})", text.sql),
        DatabricksType::String,
    ))
}

/// `CONCAT_WS(sep, s, ...)` of scalars, each cast to STRING as CAST writes it: NULLs skipped, '' with no strings, NULL for a NULL `sep`.
fn concat_ws(values: &[Emitted]) -> Option<Emitted> {
    let texts: Vec<Emitted> = values
        .iter()
        .map(|value| match value.data_type {
            DatabricksType::String | DatabricksType::Null => Some(value.clone()),
            DatabricksType::Array(_)
            | DatabricksType::Map(..)
            | DatabricksType::Struct(_)
            | DatabricksType::StructArray(_)
            | DatabricksType::Variant => None,
            _ => cast_value(value, DatabricksType::String),
        })
        .collect::<Option<_>>()?;
    let [separator, ..] = texts.as_slice() else {
        return None;
    };
    let sql = match texts.as_slice() {
        [_] => format!("CASE WHEN {} IS NULL THEN NULL ELSE '' END", separator.sql),
        _ => {
            let parts: Vec<&str> = texts.iter().map(|value| value.sql.as_str()).collect();
            format!("concat_ws({})", parts.join(", "))
        }
    };
    Some(typed(sql, DatabricksType::String))
}

/// `FIND_IN_SET(s, list)`: the 1-based place of `s` among `list`'s comma-separated items, 0 if absent or `s` has a comma.
fn find_in_set(values: &[Emitted]) -> Option<Emitted> {
    let [item, items] = strings::<2>(values)?;
    Some(typed(
        format!(
            "CASE WHEN {s} IS NULL OR {list} IS NULL THEN NULL WHEN contains({s}, ',') THEN 0 \
             ELSE CAST(coalesce(list_position(string_split({list}, ','), {s}), 0) AS INTEGER) END",
            s = item.sql,
            list = items.sql
        ),
        DatabricksType::Int,
    ))
}

/// Exactly `N` arguments, all strings.
pub(crate) fn strings<const N: usize>(values: &[Emitted]) -> Option<[&Emitted; N]> {
    let strings = values.len() == N
        && values
            .iter()
            .all(|value| value.data_type == DatabricksType::String);
    strings.then(|| std::array::from_fn(|index| &values[index]))
}

/// `LOWER` or `UPPER` of a string, raising for a character whose mapping DuckDB was not seen to share with Java.
fn case_function(values: &[Emitted], function: &str, characters: &str) -> Option<Emitted> {
    let [text] = values else { return None };
    (text.data_type == DatabricksType::String).then(|| {
        typed(
            case_mapped(text, function, characters),
            DatabricksType::String,
        )
    })
}

/// `INITCAP(s)`: `s` lowered, then its first character and each after a space in title case, raising where Java's title case is not DuckDB's `upper`.
fn initcap(values: &[Emitted]) -> Option<Emitted> {
    let [text] = strings::<1>(values)?;
    let (t, e) = (&text.sql, LAMBDA_ELEMENT);
    let lowered = case_mapped(text, "lower", LOWERED_CHARACTERS);
    Some(typed(
        format!(
            "(CASE WHEN regexp_matches(lower({t}), '(^| )[{UNTITLED_CHARACTERS}]') THEN error('{CASE_MAPPING_ERROR}') \
             ELSE array_to_string(list_transform(string_split({lowered}, ' '), \
             lambda {e}: upper(left({e}, 1)) || substr({e}, 2)), ' ') END)"
        ),
        DatabricksType::String,
    ))
}

/// `MASK(s[, upper[, lower[, digit[, other]]]])`: each character as the one-character mask of its kind, raising for one whose kind RE2 may read otherwise.
fn mask(values: &[Emitted]) -> Option<Emitted> {
    let (text, given) = values.split_first()?;
    if text.data_type != DatabricksType::String || given.len() > DEFAULT_MASKS.len() {
        return None;
    }
    let mut masks: Vec<Option<String>> = DEFAULT_MASKS
        .iter()
        .map(|mask| mask.map(quoted_text))
        .collect();
    for (slot, value) in masks.iter_mut().zip(given) {
        match &value.literal {
            Some(Literal::Text(mask)) if mask.chars().count() == 1 => {
                *slot = Some(quoted_text(mask))
            }
            _ => return None,
        }
    }
    let e = LAMBDA_ELEMENT;
    let mut kinds = String::new();
    for (kind, mask) in MASKED_KINDS.iter().zip(&masks) {
        if let Some(mask) = mask {
            kinds.push_str(&format!("WHEN regexp_matches({e}, '{kind}') THEN {mask} "));
        }
    }
    let other = masks
        .last()
        .cloned()
        .flatten()
        .unwrap_or_else(|| e.to_owned());
    let t = &text.sql;
    Some(typed(
        format!(
            "(CASE WHEN regexp_matches({t}, '[^{KINDED_CHARACTERS}]') THEN error('{CHARACTER_KIND_ERROR}') \
             WHEN {t} = '' THEN '' ELSE array_to_string(list_transform(string_split({t}, ''), \
             lambda {e}: CASE {kinds}ELSE {other} END), '') END)"
        ),
        DatabricksType::String,
    ))
}

/// `LUHN_CHECK(s)`: whether `s` is ASCII digits whose Luhn sum ends in 0, false for other text; raising for another script's digit, which no rule reads.
fn luhn_check(values: &[Emitted]) -> Option<Emitted> {
    let [text] = strings::<1>(values)?;
    let (t, c, i) = (&text.sql, LAMBDA_ELEMENT, LAMBDA_INDEX);
    Some(typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN NULL \
             WHEN regexp_matches(regexp_replace({t}, '[0-9]', '', 'g'), '\\p{{Nd}}') THEN error('{CHARACTER_KIND_ERROR}') \
             WHEN NOT regexp_full_match({t}, '[0-9]+') THEN FALSE \
             ELSE list_sum(list_transform(string_split(reverse({t}), ''), lambda {c}, {i}: \
             CASE WHEN {i} % 2 = 0 THEN (CAST({c} AS INTEGER) * 2) % 10 + (CAST({c} AS INTEGER) * 2) // 10 \
             ELSE CAST({c} AS INTEGER) END)) % 10 = 0 END)"
        ),
        DatabricksType::Boolean,
    ))
}

/// `LEVENSHTEIN(a, b)`: DuckDB's byte distance once each distinct character is one ASCII byte, raising for more than ASCII holds.
fn levenshtein(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = strings::<2>(values)?;
    let (a, b) = (&left.sql, &right.sql);
    let (characters, encoded) = ascii_encoded(a, b);
    Some(typed(
        format!(
            "(CASE WHEN {a} IS NULL OR {b} IS NULL THEN NULL \
             WHEN len({characters}) > {ASCII_ALPHABET} THEN CAST(error('{ALPHABET_ERROR}') AS INTEGER) \
             ELSE CAST(levenshtein(left({encoded}, length({a})), substr({encoded}, length({a}) + 1)) AS INTEGER) END)"
        ),
        DatabricksType::Int,
    ))
}

/// The distinct characters of `a || b`, sorted, and `a || b` with each written as the ASCII character of its place from U+0001, so DuckDB's byte functions count characters.
fn ascii_encoded(a: &str, b: &str) -> (String, String) {
    let e = LAMBDA_ELEMENT;
    let characters = format!("list_sort(list_distinct(string_split({a} || {b}, '')))");
    let encoded = format!(
        "translate({a} || {b}, array_to_string({characters}, ''), \
         array_to_string(list_transform(range(1, {}), lambda {e}: chr(CAST({e} AS INTEGER))), ''))",
        ASCII_ALPHABET + 1
    );
    (characters, encoded)
}

/// `s` as the list of its UTF-16 code units, a character above U+FFFF as its high and low surrogates, as Java counts it.
pub(crate) fn utf16_units(s: &str) -> String {
    let (c, plane) = (JARO_UNIT, UTF16_SUPPLEMENTARY);
    format!(
        "flatten(list_transform(string_split({s}, ''), lambda {c}: CASE WHEN unicode({c}) < {plane} THEN [unicode({c})] \
         ELSE [{HIGH_SURROGATE} + ((unicode({c}) - {plane}) >> 10), {LOW_SURROGATE} + ((unicode({c}) - {plane}) & 1023)] END))"
    )
}

/// `JARO_WINKLER_SIMILARITY(a, b)` as Databricks computes it over UTF-16 units, as recorded: Jaro's matches in a window of half the longer text less one, transpositions halved without rounding, and 0.1 per common leading unit, at most 4, added at any score; below 2/3 with a common prefix no recording shows the boost, so it raises.
fn jaro_winkler(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = strings::<2>(values)?;
    if captured(&left.sql) || captured(&right.sql) {
        return None;
    }
    let (a, b) = (&left.sql, &right.sql);
    let (a16, b16) = (utf16_units(a), utf16_units(b));
    let [pair, acc, i, hit, x, run, counts, j, k, z] = JARO_PARAMETERS;
    let window = format!("greatest(len({pair}[1]) // 2 - 1, 0)");
    let matching = format!(
        "list_reduce(range(len({pair}[2])), lambda {acc}, {i}: \
         list_transform([list_filter(range(greatest({i} - {window}, 0), least({i} + {window} + 1, len({pair}[1]))), \
         lambda {x}: NOT struct_extract({acc}, 'f')[{x} + 1] AND {pair}[1][{x} + 1] = {pair}[2][{i} + 1])], lambda {hit}: \
         CASE WHEN len({hit}) = 0 THEN {acc} \
         ELSE {{'f': struct_extract({acc}, 'f')[1:{hit}[1]] || [true] || struct_extract({acc}, 'f')[{hit}[1] + 2:], 'c': struct_extract({acc}, 'c') || [{pair}[2][{i} + 1]]}} END)[1], \
         {{'f': list_transform(range(len({pair}[1])), lambda {x}: false), 'c': CAST([] AS INTEGER[])}})"
    );
    let transpositions = format!(
        "len(list_filter(list_zip(struct_extract({run}, 'c'), list_transform(list_filter(range(len({pair}[1])), lambda {x}: struct_extract({run}, 'f')[{x} + 1]), \
         lambda {x}: {pair}[1][{x} + 1])), lambda {z}: {z}[1] != {z}[2]))"
    );
    let prefix = format!(
        "least({JARO_WINKLER_PREFIX}, coalesce(list_position(list_transform(range(len({pair}[2])), \
         lambda {k}: {pair}[1][{k} + 1] = {pair}[2][{k} + 1]), false) - 1, len({pair}[2])))"
    );
    let (m, t) = (format!("{counts}[1]"), format!("{counts}[2]"));
    let jaro = format!(
        "(CAST({m} AS DOUBLE) / len({pair}[1]) + CAST({m} AS DOUBLE) / len({pair}[2]) \
         + ({m} - CAST({t} AS DOUBLE) / 2) / {m}) / 3"
    );
    let scored = format!(
        "list_transform([{jaro}], lambda {j}: CASE WHEN {j} < CAST(2 AS DOUBLE) / 3 AND {prefix} > 0 \
         THEN CAST(error('{JARO_BOOST_ERROR}') AS DOUBLE) \
         ELSE {j} + CAST(0.1 AS DOUBLE) * {prefix} * (CAST(1 AS DOUBLE) - {j}) END)[1]"
    );
    let jaro_winkler = format!(
        "list_transform([CASE WHEN len({a16}) > len({b16}) THEN [{a16}, {b16}] ELSE [{b16}, {a16}] END], lambda {pair}: \
         list_transform([{matching}], lambda {run}: list_transform([[len(struct_extract({run}, 'c')), {transpositions}]], lambda {counts}: \
         CASE WHEN {m} = 0 THEN CAST(0 AS DOUBLE) ELSE {scored} END)[1])[1])[1]"
    );
    Some(typed(
        format!(
            "(CASE WHEN {a} IS NULL OR {b} IS NULL THEN NULL WHEN {a} = {b} THEN CAST(1 AS DOUBLE) \
             WHEN {a} = '' OR {b} = '' THEN CAST(0 AS DOUBLE) ELSE {jaro_winkler} END)"
        ),
        DatabricksType::Double,
    ))
}

/// A string argument, or a BINARY one read as STRING as Databricks casts it: DuckDB raises for bytes that are not UTF-8.
fn text_or_bytes(value: &Emitted) -> Option<String> {
    match value.data_type {
        DatabricksType::String => Some(value.sql.clone()),
        DatabricksType::Binary => Some(format!("decode({})", value.sql)),
        _ => None,
    }
}

/// `SUBSTRING_INDEX(s, delimiter, count)` as Spark's subStringIndex: the text before the count-th match from the left, or after the count-th from the right for a negative count, matches overlapping; the whole text with fewer matches; empty for a count of 0 or an empty delimiter; INT's least count raises, as Spark's negation overflows.
fn substring_index(values: &[Emitted]) -> Option<Emitted> {
    let [text, delimiter, count] = values else {
        return None;
    };
    if captured(&text.sql) || captured(&delimiter.sql) {
        return None;
    }
    let (s, d) = (text_or_bytes(text)?, text_or_bytes(delimiter)?);
    let n = int_count(count)?.sql;
    let slot = LAMBDA_INDEX;
    let matches = format!(
        "list_filter(range(1, length({s}) - length({d}) + 2), lambda {slot}: substr({s}, {slot}, length({d})) = {d})"
    );
    Some(typed(
        format!(
            "(CASE WHEN {raw} IS NULL OR {raw_delimiter} IS NULL OR {n} IS NULL THEN NULL \
             WHEN {n} = 0 OR {empty} THEN '' \
             WHEN {n} = {least} THEN CAST(error('{SUBSTRING_INDEX_COUNT_ERROR}') AS VARCHAR) \
             WHEN len({matches}) < abs({n}) THEN {s} \
             WHEN {n} > 0 THEN left({s}, {matches}[{n}] - 1) \
             ELSE substr({s}, {matches}[len({matches}) + {n} + 1] + length({d})) END)",
            raw = text.sql,
            raw_delimiter = delimiter.sql,
            empty = match delimiter.data_type {
                DatabricksType::Binary => format!("octet_length({}) = 0", delimiter.sql),
                _ => format!("{} = ''", delimiter.sql),
            },
            least = i32::MIN,
        ),
        DatabricksType::String,
    ))
}

/// `COLLATION(s)` of a string: the default collation's name, as no rule converts a COLLATE clause.
fn collation(values: &[Emitted]) -> Option<Emitted> {
    let [text] = strings::<1>(values)?;
    Some(typed(
        format!(
            "(CASE WHEN {} IS NULL THEN {name} ELSE {name} END)",
            text.sql,
            name = quoted_text(DEFAULT_COLLATION)
        ),
        DatabricksType::String,
    ))
}

/// `FORMAT_STRING(f, ...)` or `PRINTF` as Java's Formatter writes it: a constant `f` of text, `%%`, `%s` of a string or an integer and `%d` of an integer, a NULL argument written `null`, and extra arguments ignored where they are columns or literals, which cannot raise; a column `f` without arguments is itself, raising where it holds a `%`.
fn format_string(values: &[Emitted]) -> Option<Emitted> {
    let (format, arguments) = values.split_first()?;
    if format.data_type != DatabricksType::String {
        return None;
    }
    let Some(Literal::Text(pattern)) = &format.literal else {
        return arguments.is_empty().then(|| {
            typed(
                format!(
                    "(CASE WHEN {f} IS NULL THEN NULL WHEN contains({f}, '%') \
                     THEN error('{FORMAT_SPECIFIER_ERROR}') ELSE {f} END)",
                    f = format.sql
                ),
                DatabricksType::String,
            )
        });
    };
    let mut pieces: Vec<String> = Vec::new();
    let mut text = String::new();
    let mut remaining = arguments.iter();
    let mut characters = pattern.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            text.push(character);
            continue;
        }
        let conversion = characters.next()?;
        if conversion == '%' {
            text.push('%');
            continue;
        }
        let written = formatted_argument(conversion, remaining.next()?)?;
        pieces.push(quoted_text(&std::mem::take(&mut text)));
        pieces.push(written);
    }
    if !remaining.all(|extra| extra.literal.is_some() || plain_column(&extra.sql)) {
        return None;
    }
    pieces.push(quoted_text(&text));
    Some(typed(
        format!("({})", pieces.join(" || ")),
        DatabricksType::String,
    ))
}

/// Whether `sql` is a quoted column name alone.
fn plain_column(sql: &str) -> bool {
    sql.len() > 1
        && sql.starts_with('"')
        && sql.ends_with('"')
        && !sql[1..sql.len() - 1].contains('"')
}

/// The text `%s` or `%d` writes for `argument`, `null` for NULL, `None` for a conversion or type no rule writes as Java does.
fn formatted_argument(conversion: char, argument: &Emitted) -> Option<String> {
    let written = match (conversion, argument.data_type) {
        (_, DatabricksType::Null) => return Some("'null'".to_owned()),
        ('s', DatabricksType::String) => argument.sql.clone(),
        ('s', data_type) if data_type.is_integral() => {
            cast_value(argument, DatabricksType::String)?.sql
        }
        ('d', data_type) if data_type.is_integral() => {
            cast_value(argument, DatabricksType::String)?.sql
        }
        _ => return None,
    };
    Some(format!("coalesce({written}, 'null')"))
}

/// `IS_VALID_UTF8(s)` with `test`, else `VALIDATE_UTF8`, `TRY_VALIDATE_UTF8` or `MAKE_VALID_UTF8`: DuckDB holds only valid UTF-8 in a string, so each converted string is valid and kept.
fn valid_text(values: &[Emitted], test: bool) -> Option<Emitted> {
    let [text] = strings::<1>(values)?;
    Some(match test {
        true => typed(
            format!("({} IS NOT NULL OR NULL)", text.sql),
            DatabricksType::Boolean,
        ),
        false => typed(text.sql.clone(), DatabricksType::String),
    })
}

/// `SOUNDEX(s)` of text starting with an ASCII letter, read byte by byte with H and W skipped after the first, and other text as it is.
fn soundex(values: &[Emitted]) -> Option<Emitted> {
    let [text] = strings::<1>(values)?;
    if captured(&text.sql) {
        return None;
    }
    let (t, e, i) = (&text.sql, LAMBDA_ELEMENT, LAMBDA_INDEX);
    let mapped = format!(
        "translate(regexp_replace(translate({t}, '{ASCII_LOWER}', '{ASCII_UPPER}'), '[^A-Z]', '0', 'g'), \
         '{ASCII_UPPER}', '{SOUNDEX_CODES}')"
    );
    let codes = format!(
        "string_split(translate(left({mapped}, 1), '7', 'x') || replace(substr({mapped}, 2), '7', ''), '')"
    );
    Some(typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN NULL WHEN NOT regexp_matches({t}, '^[A-Za-z]') THEN {t} \
             ELSE upper(left({t}, 1)) || rpad(left(replace(array_to_string(\
             list_filter({codes}, lambda {e}, {i}: {i} = 1 OR {e} <> {codes}[{i} - 1])[2:], ''), '0', ''), 3), 3, '0') END)"
        ),
        DatabricksType::String,
    ))
}
