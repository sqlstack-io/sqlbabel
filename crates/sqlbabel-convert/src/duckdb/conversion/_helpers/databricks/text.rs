//! DuckDB character positions and patterns in Databricks SQL.

use serde_json::Value;
use sqlbabel_blocks::text::constants::UNFOLDED_LETTERS;
use sqlbabel_blocks::text::main::folded_text::folded_text;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::collections::list_slice;
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    binary_literal, bound_column, expression, guard_failure, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::inline_text::{map_text, similarity, texts};
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::patterns::regex_call;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::expressions::patterns::like_pattern;
use crate::duckdb::conversion::_helpers::support::tree::{
    bare_column, field, flag, identifier, list, outside, understood,
};
use crate::duckdb::conversion::constants::{
    QUOTIENT_SITE_DIGITS, SUBSTRING_HIGH, SUBSTRING_LOW, TEXT_RULE,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

type Scalar = (String, DuckdbType);

pub(super) fn literal(node: &Value) -> Result<&str, Refusal> {
    node["literal"]["value"]
        .as_str()
        .filter(|_| matches!(node["literal"]["literal_type"].as_str(), Some("string")))
        .ok_or_else(|| outside("pattern", "expected a constant string".to_owned()))
}

fn escaped(pattern: &Value, escape: &Value) -> Result<String, Refusal> {
    let escape = literal(escape)?;
    if escape.len() != 1 {
        return Err(outside("like", "expected a single ASCII escape".to_owned()));
    }
    let pattern = like_pattern(literal(pattern)?, escape.chars().next())
        .ok_or_else(|| outside("like", "trailing escape".to_owned()))?;
    Ok(format!(
        "DECODE({}, 'UTF-8')",
        binary_literal(pattern.as_bytes())
    ))
}

/// Convert known patterns only when the guard returns every input unchanged.
fn guarded_pattern(
    node: &Value,
    escape: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let invalid = || {
        outside(
            "like",
            "expected a guarded pattern with a valid escape".to_owned(),
        )
    };
    let marker = literal(escape)?;
    let [byte] = marker.as_bytes() else {
        return Err(invalid());
    };
    let sub = understood(&node["subscript"], "subscript", &["this", "index"])?;
    if integer(field(sub, "index")) != Some(1) {
        return Err(invalid());
    }
    let (op, [items, lambda]) = scalar(&field(sub, "this")["function"])? else {
        return Err(invalid());
    };
    let [item] = list(
        understood(&items["array"], "array", &["expressions"])?,
        "expressions",
    ) else {
        return Err(invalid());
    };
    let fields = understood(
        &lambda["lambda"],
        "lambda",
        &["parameters", "parameter_types", "body", "colon"],
    )?;
    let [param] = list(fields, "parameters") else {
        return Err(invalid());
    };
    let key = identifier(param)?;
    let local =
        |expr: &Value| bare_column(expr).is_some_and(|name| name.eq_ignore_ascii_case(&key));
    let case = understood(&field(fields, "body")["case"], "case", &["whens", "else_"])?;
    let [pair] = list(case, "whens") else {
        return Err(invalid());
    };
    let either = understood(&pair[0]["or"], "or", &["left", "right"])?;
    let null = understood(&field(either, "left")["is_null"], "is_null", &["this"])?;
    let (test, [arg, pattern]) = scalar(&field(either, "right")["function"])? else {
        return Err(invalid());
    };
    let code = format!(r"\x{byte:02x}");
    let fallback = understood(&field(case, "else_")["cast"], "cast", &["this", "to"])?;
    if !matches!(op.as_str(), "list_transform")
        || list(fields, "parameter_types")
            .iter()
            .any(|ty| !ty.is_null())
        || !local(field(null, "this"))
        || !local(arg)
        || !local(&pair[1])
        || !matches!(test.as_str(), "regexp_full_match")
        || literal(pattern)? != format!("([^{code}]|{code}[{code}%_])*")
        || target_type(field(fallback, "to"))? != DuckdbType::Varchar
        || guard_failure(field(fallback, "this"))?.is_none()
    {
        return Err(invalid());
    }
    let values = texts(item, input).ok_or_else(invalid)?;
    let (sql, _) = expression(item, input, log)?;
    if values.is_empty() {
        return Ok("CAST(NULL AS STRING)".to_owned());
    }
    let mut result = format!("CASE {sql}");
    for value in values {
        let mut chars = value.chars();
        while let Some(c) = chars.next() {
            if c == char::from(*byte)
                && !chars
                    .next()
                    .is_some_and(|n| n == c || matches!(n, '%' | '_'))
            {
                return Err(invalid());
            }
        }
        let converted = like_pattern(value, marker.chars().next()).ok_or_else(invalid)?;
        result.push_str(&format!(
            " WHEN {} THEN {}",
            string_literal(value),
            string_literal(&converted)
        ));
    }
    Ok(format!("{result} END"))
}

fn unsupported_fold(c: char) -> bool {
    matches!(c, 'ſ')
        || UNFOLDED_LETTERS
            .iter()
            .any(|&(a, b)| (a..=b).contains(&u32::from(c)))
}

fn folded_operand(
    node: &Value,
    escape: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let invalid = || outside("like", "expected a checked fold over known text".to_owned());
    let (op, [fold]) = scalar(&node["function"])? else {
        return Err(invalid());
    };
    let args = &fold["subscript"]["this"]["function"]["args"];
    let arg = &args[0]["array"]["expressions"][0];
    let failure = &args[1]["lambda"]["body"]["case"]["whens"][0][1]["cast"]["this"];
    let message = literal(guard_failure(failure)?.ok_or_else(invalid)?)?;
    let tag = message
        .strip_prefix("case_folding#")
        .and_then(|s| s.split_once(':'))
        .ok_or_else(invalid)?
        .0;
    if !matches!(op.as_str(), "lower")
        || tag.len() != QUOTIENT_SITE_DIGITS
        || !tag.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(invalid());
    }
    let item = if escape.is_null() {
        arg
    } else {
        &arg["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0]
    };
    let source = qualified(&item["column"])?;
    let mut template = fold.clone();
    template["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0] = item.clone();
    let expected =
        folded_text(&source, &ProvenanceLog::default()).replace("#?", &format!("#{tag}"));
    let values = texts(item, input).ok_or_else(invalid)?;
    if !matches_formula(&template, &expected)?
        || values.iter().flat_map(|s| s.chars()).any(unsupported_fold)
    {
        return Err(invalid());
    }
    if !escape.is_null() {
        if !literal(escape)?.bytes().all(|b| b.is_ascii_punctuation())
            || !values.iter().all(|s| s.is_ascii())
        {
            return Err(invalid());
        }
        return Ok(format!(
            "LOWER({})",
            guarded_pattern(arg, escape, input, log)?
        ));
    }
    let (sql, _) = expression(item, input, log)?;
    map_text("lower", &sql, item, input).ok_or_else(invalid)
}

fn folded_like(
    payload: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let fields = understood(payload, "like", &["left", "right", "negated", "escape"])?;
    let escape = field(fields, "escape");
    let value = folded_operand(field(fields, "left"), &Value::Null, input, log)?;
    let mut pattern = folded_operand(field(fields, "right"), escape, input, log)?;
    if escape.is_null() {
        pattern = format!("REPLACE({pattern}, CHR(92), REPEAT(CHR(92), 2))");
    }
    let not = if flag(fields, "negated") { "NOT " } else { "" };
    Ok((
        format!("({value} {not}LIKE {pattern})"),
        DuckdbType::Boolean,
    ))
}

fn position((sql, ty): &Scalar) -> Result<&str, Refusal> {
    if !matches!(ty, DuckdbType::Signed { .. }) {
        return Err(outside(
            "substring",
            "expected an integer position".to_owned(),
        ));
    }
    Ok(sql)
}

pub(super) fn text_index(text: &str, index: &Scalar) -> Result<Scalar, Refusal> {
    let n = position(index)?;
    Ok((
        format!(
            "IF({text} IS NULL, NULL, IF({n} = 0 OR {n} NOT BETWEEN -2147483647 AND 2147483647, '', SUBSTRING({text}, CAST({n} AS INT), 1)))"
        ),
        DuckdbType::Varchar,
    ))
}

fn slice(text: &str, start: &str, end: &str) -> String {
    let left = format!("IF({start} < 0, LENGTH({text}) + {start}, {start} - 1L)");
    let right = format!("IF({end} < 0, LENGTH({text}) + {end} + 1L, {end})");
    format!(
        "IF({start} IS NULL OR {end} IS NULL, NULL, SUBSTRING({text}, CAST(LEAST(LENGTH({text}), GREATEST(0L, {left})) + 1 AS INT), CAST(GREATEST(0L, LEAST(LENGTH({text}), {right}) - GREATEST(0L, {left})) AS INT)))"
    )
}

pub(super) fn text_operator(
    kind: &str,
    payload: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Scalar, Refusal> {
    let _rule = log.rule(TEXT_RULE);
    let emit = |node: &Value| expression(node, input, log);
    let text = |node: &Value| {
        let (sql, ty) = emit(node)?;
        if ty != DuckdbType::Varchar {
            return Err(outside(kind, "expected text".to_owned()));
        }
        Ok(sql)
    };
    let ascii = |node: &Value| {
        let value = text(node)?;
        let safe =
            |s: &str| s.is_ascii() || (matches!(kind, "operator") && !s.contains(['K', 'ſ']));
        let proven = if let Some(key) = node.get("column") {
            let (name, _) = bound_column(key, input)?;
            matches!(input.text_values.iter().find(|(alias, _)| *alias == name), Some((_, values)) if values.iter().all(|v| safe(v)))
        } else {
            safe(literal(node)?)
        };
        if !proven {
            return Err(outside(
                kind,
                "case folding requires known ASCII input".to_owned(),
            ));
        }
        Ok(value)
    };
    let sql = match kind {
        "similar_to" => {
            let fields = understood(payload, kind, &["this", "pattern", "not", "escape"])?;
            if !field(fields, "escape").is_null() {
                return Err(outside(kind, "unsupported pattern escape".to_owned()));
            }
            let args = [
                field(fields, "this").clone(),
                field(fields, "pattern").clone(),
            ];
            let (matched, _) = regex_call("regexp_full_match", &args, input, log)?;
            if flag(fields, "not") {
                format!("(NOT {matched})")
            } else {
                matched
            }
        }
        "array_slice" => {
            let fields = understood(payload, kind, &["this", "start", "end"])?;
            let (value, ty) = emit(field(fields, "this"))?;
            let bound = |name, default| match field(fields, name) {
                Value::Null => Ok(default),
                node => position(&emit(node)?).map(str::to_owned),
            };
            let start = bound("start", "1L".to_owned())?;
            if matches!(ty, DuckdbType::List(_)) {
                let end = bound("end", "-1L".to_owned())?;
                return Ok((list_slice(&value, &start, &end, None), ty));
            }
            if ty != DuckdbType::Varchar {
                return Err(outside(kind, "expected text or a list".to_owned()));
            }
            let end = bound("end", format!("LENGTH({value})"))?;
            return Ok((slice(&value, &start, &end), DuckdbType::Varchar));
        }
        "operator" => {
            let fields = understood(payload, kind, &["this", "operator", "expression"])?;
            if matches!(
                field(fields, "operator")["var"]["this"].as_str(),
                Some("~*")
            ) {
                let value = ascii(field(fields, "this"))?;
                let pattern = literal(field(fields, "expression"))?;
                if !pattern
                    .replacen(".*", "", 1)
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'_' | b'-'))
                {
                    return Err(outside(kind, "expected text separated by .*".to_owned()));
                }
                return Ok((
                    format!("({value} RLIKE '(?id){pattern}')"),
                    DuckdbType::Boolean,
                ));
            }
            if !matches!(
                field(fields, "operator")["var"]["this"].as_str(),
                Some("^@")
            ) {
                return Err(outside(kind, "expected a prefix comparison".to_owned()));
            }
            format!(
                "STARTSWITH({}, {})",
                text(field(fields, "this"))?,
                text(field(fields, "expression"))?
            )
        }
        "i_like" => {
            let fields = understood(payload, kind, &["left", "right", "negated"])?;
            let left = field(fields, "left");
            let folded = match ascii(left) {
                Ok(value) => format!("LOWER({value})"),
                Err(reason) => map_text("ilike", &text(left)?, left, input).ok_or(reason)?,
            };
            let pattern = literal(field(fields, "right"))?;
            if !pattern.is_ascii() || pattern.contains(['\\', '\0']) {
                return Err(outside(
                    kind,
                    "expected an unescaped ASCII pattern".to_owned(),
                ));
            }
            let not = if flag(fields, "negated") { "NOT " } else { "" };
            format!(
                "({folded} {not}LIKE {})",
                string_literal(&pattern.to_ascii_lowercase())
            )
        }
        "glob" => {
            let fields = understood(payload, kind, &["left", "right"])?;
            let value = text(field(fields, "left"))?;
            let mut pattern = String::new();
            for byte in literal(field(fields, "right"))?.bytes() {
                match byte {
                    b'*' => pattern.push_str("(?:..)*"),
                    b'?' => pattern.push_str(".."),
                    b'[' | b'\\' => {
                        return Err(outside(kind, "unsupported glob class or escape".to_owned()));
                    }
                    _ => pattern.push_str(&format!("{byte:02X}")),
                }
            }
            format!("(HEX({value}) RLIKE '^{pattern}$')")
        }
        "like"
            if payload["right"]["function"]["args"][0]["subscript"].is_object()
                && payload["left"]["function"]["args"][0]["subscript"].is_object() =>
        {
            return folded_like(payload, input, log);
        }
        _ => {
            let fields = understood(payload, kind, &["left", "right", "negated", "escape"])?;
            let right = field(fields, "right");
            let left = field(fields, "left");
            let value = if let Some(cast) = left.get("cast")
                && let Some(call) = cast["this"].get("function")
                && let (op, []) = scalar(call)?
                && matches!(op.as_str(), "uuid" | "uuidv4" | "gen_random_uuid")
                && target_type(&cast["to"])? == DuckdbType::Varchar
                && field(fields, "escape").is_null()
                && uuid_shape(literal(right)?)
            {
                understood(cast, "cast", &["this", "to"])?;
                "UUID()".to_owned()
            } else {
                text(left)?
            };
            let pattern = match field(fields, "escape") {
                Value::Null => format!("REPLACE({}, CHR(92), REPEAT(CHR(92), 2))", text(right)?),
                escape
                    if escape.get("null").is_some()
                        && left.get("column").is_some()
                        && right.get("column").is_some() =>
                {
                    text(right)?;
                    return Ok(("CAST(NULL AS BOOLEAN)".to_owned(), DuckdbType::Boolean));
                }
                escape if right.get("subscript").is_some() => {
                    guarded_pattern(right, escape, input, log)?
                }
                escape => escaped(right, escape)?,
            };
            let not = if flag(fields, "negated") { "NOT " } else { "" };
            format!("({value} {not}LIKE {pattern})")
        }
    };
    Ok((sql, DuckdbType::Boolean))
}

/// Only separators and the version digit are fixed across random UUIDs.
fn uuid_shape(pattern: &str) -> bool {
    const VERSION_POSITION: usize = 14;
    pattern.bytes().enumerate().all(|(index, byte)| match byte {
        b'_' | b'%' => true,
        b'-' => matches!(index, 8 | 13 | 18 | 23) && !pattern.contains('%'),
        b'4' => index == VERSION_POSITION && !pattern.contains('%'),
        _ => false,
    })
}

fn path_part(name: &str, text: &str, args: &[Value]) -> Result<String, Refusal> {
    let (trim, mode) = match (name, args) {
        ("parse_filename", [flag, rest @ ..]) if flag.get("boolean").is_some() => {
            (flag["boolean"]["value"].as_bool().unwrap_or_default(), rest)
        }
        (_, rest) => (false, rest),
    };
    let separator = match mode {
        [] => r"/\\",
        [mode] => match literal(mode)? {
            "both_slash" => r"/\\",
            "backslash" => r"\\",
            "slash" | "forward_slash" => "/",
            _ => return Err(outside(name, "unsupported path separator".to_owned())),
        },
        _ => return Err(outside(name, "expected one path separator".to_owned())),
    };
    Ok(match name {
        "parse_path" => format!("REGEXP_EXTRACT_ALL({text}, r'^[{separator}]|[^{separator}]+', 0)"),
        "parse_dirname" => format!(
            "REGEXP_EXTRACT({text}, r'^([{separator}]|[^{separator}]+(?=[{separator}]))', 0)"
        ),
        "parse_dirpath" => {
            format!("REGEXP_EXTRACT({text}, r'(?s)^([{separator}]\\z|.*(?=[{separator}]))', 0)")
        }
        _ => {
            let base = format!("REGEXP_EXTRACT({text}, r'[^{separator}]*\\z', 0)");
            if trim {
                format!("REGEXP_REPLACE({base}, r'\\.[^.]*\\z', '')")
            } else {
                base
            }
        }
    })
}

/// Each code point forms its own grapheme and lowercasing preserves length.
fn simple_text(node: &Value, input: &DatabricksInput) -> Result<bool, Refusal> {
    let simple = |s: &str| {
        !s.contains("\r\n")
            && s.chars()
                .all(|c| matches!(c, '\0'..='\u{ff}' | '\u{1f600}'..='\u{1f64f}'))
    };
    if let Some(col) = node.get("column") {
        let (key, _) = bound_column(col, input)?;
        Ok(input
            .text_values
            .iter()
            .find(|(k, _)| *k == key)
            .is_some_and(|(_, values)| values.iter().all(|v| simple(v))))
    } else {
        Ok(literal(node).is_ok_and(simple))
    }
}

pub(super) fn text_call(
    name: &str,
    (text, args, nodes): (&str, &[Scalar], &[Value]),
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    use DuckdbType::{Boolean, Varchar};
    let raw = &nodes[1..];
    let name = match name {
        "reverse" | "length_grapheme" | "left_grapheme" | "right_grapheme"
        | "substring_grapheme"
            if simple_text(&nodes[0], input)? =>
        {
            name.trim_end_matches("_grapheme")
        }
        "reverse" => "reverse_graphemes",
        _ => name,
    };
    let result = match (name, args) {
        ("reverse", []) => (format!("REVERSE({text})"), Varchar),
        ("upper", []) if matches!(scalar(&nodes[0]["function"]), Ok((op, [_])) if matches!(op.as_str(), "md5" | "sha1" | "sha256")) => {
            (format!("UPPER({text})"), Varchar)
        }
        (
            "lower" | "upper" | "ucase" | "lcase" | "nfc_normalize" | "strip_accents"
            | "reverse_graphemes" | "url_decode",
            [],
        ) => {
            let Some(sql) = map_text(name, text, &nodes[0], input) else {
                return Ok(None);
            };
            (sql, Varchar)
        }
        ("lpad" | "rpad", [(width, DuckdbType::INTEGER), (fill, Varchar)]) => {
            let function = name.to_ascii_uppercase();
            let pad = format!("{function}({text}, {width}, {fill})");
            if raw[1].get("column").is_none() && !literal(&raw[1])?.is_empty() {
                (pad, Varchar)
            } else {
                (
                    format!(
                        "IF({fill} = '' AND {width} > LENGTH({text}), RAISE_ERROR('Insufficient padding'), {pad})"
                    ),
                    Varchar,
                )
            }
        }
        (
            "hamming"
            | "mismatches"
            | "levenshtein"
            | "editdist3"
            | "damerau_levenshtein"
            | "jaccard"
            | "jaro_similarity"
            | "jaro_winkler_similarity",
            [(right, Varchar), rest @ ..],
        ) => {
            let Some((sql, ty)) = similarity(name, (text, right), nodes, input) else {
                return Ok(None);
            };
            match rest {
                [] => (sql, ty),
                [
                    (
                        cutoff,
                        DuckdbType::Double
                        | DuckdbType::Decimal {
                            precision: 1..=15, ..
                        },
                    ),
                ] if matches!(name, "jaro_similarity" | "jaro_winkler_similarity") => (
                    format!(
                        "CASE WHEN {cutoff} IS NULL THEN NULL WHEN {sql} < CAST({cutoff} AS DOUBLE) THEN 0D ELSE {sql} END"
                    ),
                    ty,
                ),
                _ => return Ok(None),
            }
        }
        ("length", []) => (
            format!("CAST(LENGTH({text}) AS BIGINT)"),
            DuckdbType::BIGINT,
        ),
        ("parse_path", _) => (path_part(name, text, raw)?, DuckdbType::list_of(Varchar)),
        ("split" | "str_split" | "string_split" | "string_to_array", [(_, Varchar)]) => {
            let delimiter = literal(&raw[0])?;
            let pattern = if delimiter.is_empty() {
                "''".to_owned()
            } else {
                string_literal(&format!(r"\Q{}\E", delimiter.replace(r"\E", r"\E\\E\Q")))
            };
            let sql = match delimiter.is_empty() {
                true => format!(
                    "IF({text} = '', CAST(ARRAY() AS ARRAY<STRING>), SPLIT({text}, '', -1))"
                ),
                false => format!("SPLIT({text}, {pattern}, -1)"),
            };
            (sql, DuckdbType::list_of(Varchar))
        }
        ("ilike_escape" | "not_ilike_escape", [(_, Varchar), (_, Varchar)])
            if simple_text(&nodes[0], input)? && literal(&raw[0])?.is_ascii() =>
        {
            let pattern = escaped(&raw[0], &raw[1])?;
            let not = if name.starts_with("not_") { "NOT " } else { "" };
            (
                format!("(LOWER({text}) {not}LIKE LOWER({pattern}))"),
                Boolean,
            )
        }
        ("regexp_escape", []) => {
            let pattern = string_literal(r"([^0-9A-Za-z_\x80-\x{10FFFF}\x00])");
            let replacement = string_literal(r"\\$1");
            let nul = string_literal(r"\x00");
            (
                format!("REPLACE(REGEXP_REPLACE({text}, {pattern}, {replacement}), CHR(0), {nul})"),
                Varchar,
            )
        }
        ("parse_dirname" | "parse_dirpath" | "parse_filename", _) => {
            (path_part(name, text, raw)?, Varchar)
        }
        ("unhex" | "from_hex", []) => (
            format!(
                "TO_BINARY(IF({text} RLIKE '[^0-9a-fA-F]', '??', CONCAT(REPEAT('0', LENGTH({text}) % 2), {text})), 'HEX')"
            ),
            DuckdbType::Blob,
        ),
        ("from_base64", []) => (
            format!(
                "TO_BINARY(IF(LENGTH({text}) % 4 <> 0 OR {text} RLIKE '[^A-Za-z0-9+/=]', '????', REGEXP_REPLACE({text}, r'=[A-Za-z0-9+/]\\z', '==')), 'BASE64')"
            ),
            DuckdbType::Blob,
        ),
        ("unbin" | "from_binary", []) => {
            let padded = format!("CONCAT(REPEAT('0', PMOD(-LENGTH({text}), 8)), {text})");
            let digits = format!(
                "TRANSFORM(REGEXP_EXTRACT_ALL({padded}, r'(?s).{{4}}', 0), bits -> IF(bits RLIKE '^[01]{{4}}$', CONV(bits, 2, 16), '?'))"
            );
            (
                format!("TO_BINARY(ARRAY_JOIN({digits}, ''), 'HEX')"),
                DuckdbType::Blob,
            )
        }
        ("url_encode", []) => (
            format!(
                "REPLACE(REPLACE(REPLACE(URL_ENCODE({text}), '+', '%20'), '*', '%2A'), '%7E', '~')"
            ),
            Varchar,
        ),
        ("bin" | "to_binary", []) => (
            format!(
                "ARRAY_JOIN(TRANSFORM(REGEXP_EXTRACT_ALL(HEX({text}), '..', 0), octet -> LPAD(CONV(octet, 16, 2), 8, '0')), '')"
            ),
            Varchar,
        ),
        ("ascii" | "unicode" | "ord", []) => {
            let empty = if matches!(name, "ascii") { 0 } else { -1 };
            let first = format!("SUBSTRING({text}, 1, 1)");
            let bytes = format!(
                "TRANSFORM(REGEXP_EXTRACT_ALL(HEX({first}), '..', 0), octet -> CAST(CONV(octet, 16, 10) AS INT))"
            );
            let code = format!(
                "AGGREGATE({bytes}, 0, (cp, b) -> cp * 64 + (b & CASE WHEN b < 128 THEN 127 WHEN b < 192 THEN 63 WHEN b < 224 THEN 31 WHEN b < 240 THEN 15 ELSE 7 END))"
            );
            (
                format!("IF({text} = '', {empty}, {code})"),
                DuckdbType::INTEGER,
            )
        }
        (
            "overlay",
            [(replacement, Varchar), (_, DuckdbType::INTEGER)]
            | [
                (replacement, Varchar),
                (_, DuckdbType::INTEGER),
                (_, DuckdbType::INTEGER),
            ],
        ) => {
            let start = raw[1]["literal"]["value"].as_str().unwrap_or_default();
            if !start.parse::<i32>().is_ok_and(|n| n > 0) {
                return Err(outside(
                    name,
                    "expected a positive constant position".to_owned(),
                ));
            }
            let count = args
                .get(2)
                .map_or(String::new(), |(n, _)| format!(" FOR {n}"));
            (
                format!("OVERLAY({text} PLACING {replacement} FROM {start}{count})"),
                Varchar,
            )
        }
        ("array_extract", [index]) => text_index(text, index)?,
        ("array_slice" | "list_slice", [start, end]) => {
            (slice(text, position(start)?, position(end)?), Varchar)
        }
        ("substring" | "substr", [start] | [start, _]) => {
            let start = position(start)?;
            let width = args
                .get(1)
                .map(position)
                .transpose()?
                .unwrap_or("4294967295L");
            let origin = format!("IF({start} < 0, LENGTH({text}) + {start}, {start} - 1L)");
            let left = format!("GREATEST(0L, {origin} + LEAST(0L, {width}))");
            let right = format!("LEAST(LENGTH({text}), {origin} + GREATEST(0L, {width}))");
            (
                format!(
                    "CASE WHEN {text} IS NULL OR {start} IS NULL OR {width} IS NULL THEN NULL WHEN {start} NOT BETWEEN {SUBSTRING_LOW} AND {SUBSTRING_HIGH} OR {width} NOT BETWEEN {SUBSTRING_LOW} AND {SUBSTRING_HIGH} THEN RAISE_ERROR('substring argument out of range') ELSE SUBSTRING({text}, CAST(LEAST(LENGTH({text}), {left}) + 1 AS INT), CAST(GREATEST(0L, {right} - {left}) AS INT)) END"
                ),
                Varchar,
            )
        }
        ("left" | "right", [count]) => {
            let n = position(count)?;
            let function = name.to_ascii_uppercase();
            (
                format!(
                    "IF({n} IS NULL, NULL, {function}({text}, CAST(IF({n} < 0, GREATEST(0L, LENGTH({text}) + {n}), LEAST(LENGTH({text}), {n})) AS INT)))"
                ),
                Varchar,
            )
        }
        ("split_part", [(_, Varchar), index]) if !literal(&raw[0])?.is_empty() => {
            let n = position(index)?;
            let separator = &args[0].0;
            (
                format!(
                    "IF({text} IS NULL, NULL, IF({n} = 0 OR {n} NOT BETWEEN -2147483647 AND 2147483647, '', SPLIT_PART({text}, {separator}, CAST({n} AS INT))))"
                ),
                Varchar,
            )
        }
        ("like_escape" | "not_like_escape", [(_, Varchar), (_, Varchar)]) => {
            let pattern = escaped(&raw[0], &raw[1])?;
            let not = if matches!(name, "not_like_escape") {
                "NOT "
            } else {
                ""
            };
            (format!("({text} {not}LIKE {pattern})"), Boolean)
        }
        _ => return Ok(None),
    };
    let _rule = log.rule(TEXT_RULE);
    Ok(Some(result))
}
