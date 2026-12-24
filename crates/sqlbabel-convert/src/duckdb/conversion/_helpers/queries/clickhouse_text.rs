//! DuckDB text functions over a ClickHouse input.

use std::num::IntErrorKind;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::patterns::regex_groups;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, compared, literal, scalar, unsupported,
};
use crate::duckdb::conversion::_helpers::support::tree::{field, flag, node_kind, understood};
use crate::duckdb::conversion::models::{Constant, DuckdbType};
use unicode_segmentation::UnicodeSegmentation;

/// The largest count RE2 accepts in a counted repetition such as `a{1000}`.
const RE2_REPEAT_LIMIT: u32 = 1000;

/// The longest result the writer lets repeat, lpad or rpad build, so neither engine runs out of memory first.
const LENGTH_LIMIT: i128 = 10_000;

/// The largest start or length a substring may take, so its arithmetic stays inside Int64.
const SPAN_LIMIT: i128 = 1 << 31;

/// The UTF-16 surrogates, which are no Unicode scalar value and DuckDB's chr rejects.
const SURROGATES: std::ops::RangeInclusive<i128> = 0xD800..=0xDFFF;

/// The last Unicode code point.
const LAST_CODE_POINT: i128 = 0x10_FFFF;

/// The binary units DuckDB's format_bytes writes past bytes, each 1024 times the one before, with its power of two.
const BYTE_UNITS: [(&str, u32); 5] = [
    ("KiB", 10),
    ("MiB", 20),
    ("GiB", 30),
    ("TiB", 40),
    ("PiB", 50),
];

/// A known text literal, refused when it is not text or holds NUL.
pub(crate) fn known_text(node: &Value, log: &ProvenanceLog) -> Result<String, Refusal> {
    match literal(node, log)?.constant {
        Some(Constant::Text(text)) if !text.contains('\0') => Ok(text),
        _ => Err(unsupported("text argument")),
    }
}

/// `text` as a ClickHouse string literal, whose backslashes escape.
pub(crate) fn quoted_text(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// A known RE2 pattern as ClickHouse must read it: DuckDB's dot stops at a newline where ClickHouse's crosses it, and `i` ignores case; checked by the regex crate without the class set operators RE2 reads as literals or counts past RE2's limit.
pub(crate) fn pattern(
    node: &Value,
    options: Option<&str>,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let pattern = known_text(node, log)?;
    shared_syntax(&pattern)?;
    let options = options.unwrap_or_default();
    if !options.chars().all(|option| matches!(option, 'c' | 'i')) {
        return Err(unsupported("regular-expression options"));
    }
    let insensitive = options.ends_with('i');
    let flags = if insensitive { "(?i-s)" } else { "(?-s)" };
    Ok(format!("{flags}{pattern}"))
}

/// Refuse a pattern unless it means the same to DuckDB's RE2 and ClickHouse's: no class operation or repetition count only Rust's engine reads, and groups the writer can count.
fn shared_syntax(pattern: &str) -> Result<(), Refusal> {
    let rust_only = ["&&", "--", "~~"].iter().any(|set| pattern.contains(set))
        || pattern
            .split(['{', ',', '}'])
            .any(|part| match part.parse::<u32>() {
                Ok(count) => count > RE2_REPEAT_LIMIT,
                Err(error) => matches!(error.kind(), IntErrorKind::PosOverflow),
            });
    if rust_only || regex_groups(pattern).is_none() || regex::Regex::new(pattern).is_err() {
        return Err(unsupported("regular expression"));
    }
    Ok(())
}

/// `regexp_matches` and `regexp_full_match` of a pattern read per row, each known pattern passing the checks a constant one does.
fn row_pattern(
    name: &str,
    (s, column): (&str, &str),
    pattern: &Value,
    (input, log): (&Input, &ProvenanceLog),
) -> Result<(String, DuckdbType), Refusal> {
    for value in input.values(pattern, log)? {
        match value {
            Constant::Text(text) => shared_syntax(&text)?,
            Constant::Null => {}
            _ => return Err(unsupported("regular expression")),
        }
    }
    let (open, close) = match name {
        "regexp_full_match" => (r"(?-s)\A(?:", r")\z"),
        _ => ("(?-s)", ""),
    };
    Ok((
        format!(
            "toBool(match({s}, concat({}, {column}, {})))",
            quoted_text(open),
            quoted_text(close)
        ),
        DuckdbType::Boolean,
    ))
}

/// `concat_ws` of the present `items`: arrayStringConcat with a known separator, and a separator read per row, which arrayStringConcat cannot take, by folding; DuckDB gives NULL for a NULL separator.
fn joined(
    column: &str,
    items: &[String],
    separator: &Value,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let parts = format!(
        "arrayMap(part -> assumeNotNull(part), arrayFilter(part -> part IS NOT NULL, [{}]))",
        items.join(", ")
    );
    if literal(separator, log).is_err() {
        return Ok(format!(
            "if({column} IS NULL, NULL, arrayFold((acc, part) -> concat(acc, assumeNotNull({column}), part), arraySlice({parts}, 2), {parts}[1]))"
        ));
    }
    let separator = quoted_text(&known_text(separator, log)?);
    Ok(format!("arrayStringConcat({parts}, {separator})"))
}

/// DuckDB's text calls the writer converts; `None` for any other.
pub(crate) fn text_call(
    name: &str,
    (args, nodes): (&[(String, DuckdbType)], &[Value]),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    if let Some(call) = plain_text(name, (args, nodes), input, log)? {
        return Ok(Some(call));
    }
    if let Some(call) = coded_text(name, (args, nodes), input, log)? {
        return Ok(Some(call));
    }
    let text = DuckdbType::Varchar;
    Ok(Some(match (name, args, nodes) {
        ("regexp_matches" | "regexp_full_match", [(s, ty), (column, p_ty)], [_, p])
            if *ty == text && *p_ty == text && literal(p, log).is_err() =>
        {
            row_pattern(name, (s, column), p, (input, log))?
        }
        ("regexp_matches" | "regexp_full_match", [(s, ty), _, rest @ ..], [_, p, options @ ..])
            if *ty == text && rest.len() <= 1 =>
        {
            let options = options
                .first()
                .map(|node| known_text(node, log))
                .transpose()?;
            let mut regex = pattern(p, options.as_deref(), log)?;
            if matches!(name, "regexp_full_match") {
                let (flags, body) = regex.split_at(regex.find(')').map_or(0, |i| i + 1));
                regex = format!(r"{flags}\A(?:{body})\z");
            }
            (
                format!("toBool(match({s}, {}))", quoted_text(&regex)),
                DuckdbType::Boolean,
            )
        }
        ("regexp_replace", [(s, ty), _, _, rest @ ..], [_, p, r, options @ ..])
            if *ty == text && rest.len() <= 1 =>
        {
            let (options, global) = match options.first() {
                Some(node) => {
                    let known = known_text(node, log)?;
                    let global = known.contains('g');
                    let kept: String = known.chars().filter(|c| *c != 'g').collect();
                    (Some(kept), global)
                }
                None => (None, false),
            };
            let regex = pattern(p, options.as_deref(), log)?;
            let groups = regex_groups(&regex).ok_or_else(|| unsupported("regular expression"))?;
            let rewrite = known_text(r, log)?;
            if !rewrite_holds(&rewrite, groups) {
                return Err(unsupported("regexp_replace rewrite"));
            }
            let empty = regex_syntax::parse(&regex)
                .map_or(true, |hir| hir.properties().minimum_len() == Some(0));
            if global && empty {
                return Err(unsupported("regexp_replace of an empty match"));
            }
            let func = if global {
                "replaceRegexpAll"
            } else {
                "replaceRegexpOne"
            };
            (
                format!(
                    "{func}({s}, {}, {})",
                    quoted_text(&regex),
                    quoted_text(&rewrite)
                ),
                text,
            )
        }
        ("regexp_extract", [(s, ty), _, rest @ ..], [_, p, more @ ..])
            if *ty == text && rest.get(2).is_none() =>
        {
            let group = match more.first() {
                None => 0,
                Some(node) => match literal(node, log)?.constant {
                    Some(Constant::Int(n)) => u32::try_from(n).map_err(|_| unsupported("group"))?,
                    _ => return Err(unsupported("regexp_extract group")),
                },
            };
            let options = more.get(1).map(|node| known_text(node, log)).transpose()?;
            let regex = pattern(p, options.as_deref(), log)?;
            let groups = regex_groups(&regex).ok_or_else(|| unsupported("regular expression"))?;
            if usize::try_from(group).map_or(true, |group| group > groups) {
                return Err(unsupported("regexp_extract group"));
            }
            (
                format!("regexpExtract({s}, {}, {group})", quoted_text(&regex)),
                text,
            )
        }
        _ => return Ok(None),
    }))
}

/// Whether a known rewrite holds only `\N` for N up to `groups` and `\\`, the escapes RE2 accepts.
fn rewrite_holds(rewrite: &str, groups: usize) -> bool {
    let mut characters = rewrite.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            continue;
        }
        match characters.next() {
            Some('\\') => {}
            Some(digit) if digit.to_digit(10).is_some_and(|n| n as usize <= groups) => {}
            _ => return false,
        }
    }
    true
}

/// Every value a known argument holds, refused when it is neither a column nor a literal.
fn known_ints(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Vec<Option<i128>>, Refusal> {
    input
        .values(node, log)?
        .into_iter()
        .map(|value| match value {
            Constant::Int(n) => Ok(Some(n)),
            Constant::Null => Ok(None),
            _ => Err(unsupported("integer argument")),
        })
        .collect()
}

/// Whether every known length lies in 0 to the writer's limit, as lpad, rpad and repeat may build.
fn bounded(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<bool, Refusal> {
    Ok(known_ints(node, input, log)?
        .into_iter()
        .flatten()
        .all(|n| (0..=LENGTH_LIMIT).contains(&n)))
}

/// A DuckDB LIKE pattern with escape `escape`, if any, as a ClickHouse LIKE pattern, which escapes with a backslash; an escaped character reads literally, and `None` stands for the trailing escape DuckDB rejects.
fn like_pattern(pattern: &str, escape: Option<char>) -> Option<String> {
    let mut out = String::new();
    let mut characters = pattern.chars();
    while let Some(character) = characters.next() {
        match character {
            _ if Some(character) == escape => match characters.next()? {
                next @ ('%' | '_' | '\\') => {
                    out.push('\\');
                    out.push(next);
                }
                next => out.push(next),
            },
            '\\' => out.push_str("\\\\"),
            _ => out.push(character),
        }
    }
    Some(out)
}

/// DuckDB's plain text calls: concatenation, which writes an integer's digits, positions, slices, overlay, replacement, padding, trimming, reversal and escaped LIKE.
fn plain_text(
    name: &str,
    (args, nodes): (&[(String, DuckdbType)], &[Value]),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let text = DuckdbType::Varchar;
    let all_text = !args.is_empty() && args.iter().all(|(_, ty)| *ty == text);
    let present = |sql: &str| format!("ifNull({sql}, '')");
    let all_spelled = !args.is_empty()
        && args
            .iter()
            .all(|(_, ty)| matches!(ty, DuckdbType::Varchar | DuckdbType::Signed { .. }));
    let spelled = |(sql, ty): &(String, DuckdbType)| match ty {
        DuckdbType::Varchar => sql.clone(),
        _ => format!("toString({sql})"),
    };
    Ok(Some(match (name, args) {
        ("concat", [_, ..]) if all_spelled => {
            let parts: Vec<String> = args.iter().map(|arg| present(&spelled(arg))).collect();
            match parts.as_slice() {
                [only] => (only.clone(), text),
                _ => (format!("concat({})", parts.join(", ")), text),
            }
        }
        ("concat_ws", [(column, separator), ..]) if all_spelled && *separator == text => {
            let items: Vec<String> = args[1..].iter().map(spelled).collect();
            (joined(column, &items, &nodes[0], log)?, text)
        }
        ("overlay", [(s, a), (r, b), (at, DuckdbType::Signed { .. }), rest @ ..])
            if *a == text && *b == text && rest.len() <= 1 =>
        {
            let mut bounds: Vec<i128> = Vec::new();
            for node in &nodes[2..] {
                bounds.extend(known_ints(node, input, log)?.into_iter().flatten());
            }
            let starts = known_ints(&nodes[2], input, log)?;
            if starts.iter().flatten().any(|n| *n < 0)
                || bounds.iter().any(|n| n.abs() > SPAN_LIMIT)
            {
                return Err(unsupported("overlay range"));
            }
            let span = match rest {
                [(count, DuckdbType::Signed { .. })] => {
                    format!("if({count} < 0, toInt64(lengthUTF8({r})), {count})")
                }
                [] => format!("toInt64(lengthUTF8({r}))"),
                _ => return Ok(None),
            };
            let after = format!("({at} + {span})");
            (
                format!(
                    "concat(substringUTF8({s}, 1, toUInt64(if({at} < 1, 0, {at} - 1))), {r}, if({after} < 1, {s}, substringUTF8({s}, toUInt64({after}))))"
                ),
                text,
            )
        }
        (
            "substr" | "substring",
            [
                (s, a),
                (start, DuckdbType::Signed { .. }),
                (count, DuckdbType::Signed { .. }),
            ],
        ) if *a == text => {
            let reach = |node| -> Result<bool, Refusal> {
                Ok(known_ints(node, input, log)?
                    .into_iter()
                    .flatten()
                    .all(|n| n.abs() <= SPAN_LIMIT))
            };
            if !reach(&nodes[1])? || !reach(&nodes[2])? {
                return Err(unsupported("substring range"));
            }
            (spanned(s, start, count), text)
        }
        ("strpos" | "instr", [(hay, _), (needle, _)]) if all_text => (
            format!("toInt64(positionUTF8({hay}, {needle}))"),
            DuckdbType::BIGINT,
        ),
        ("position", [(needle, _), (hay, _)]) if all_text => (
            format!("toInt64(positionUTF8({hay}, {needle}))"),
            DuckdbType::BIGINT,
        ),
        ("left" | "right", [(s, a), (n, DuckdbType::Signed { .. })]) if *a == text => {
            let func = if matches!(name, "left") {
                "leftUTF8"
            } else {
                "rightUTF8"
            };
            (format!("{func}({s}, {n})"), text)
        }
        ("replace", [(s, _), (from, _), (to, _)]) if all_text => {
            (format!("replaceAll({s}, {from}, {to})"), text)
        }
        ("repeat", [(s, a), (n, DuckdbType::Signed { .. })])
            if matches!(a, DuckdbType::Varchar | DuckdbType::Blob) =>
        {
            let counts = known_ints(&nodes[1], input, log)?;
            if counts.iter().flatten().any(|n| *n > LENGTH_LIMIT) {
                return Err(unsupported("repeat count"));
            }
            (format!("repeat({s}, toUInt64(if({n} < 0, 0, {n})))"), *a)
        }
        ("lpad" | "rpad", [(s, a), (n, DuckdbType::Signed { .. }), (_, b)])
            if *a == text && *b == text =>
        {
            let pad = known_text(&nodes[2], log)?;
            if pad.is_empty() || !bounded(&nodes[1], input, log)? {
                return Err(unsupported(name));
            }
            let func = if matches!(name, "lpad") {
                "leftPadUTF8"
            } else {
                "rightPadUTF8"
            };
            (
                format!("{func}({s}, toUInt64({n}), {})", quoted_text(&pad)),
                text,
            )
        }
        ("trim" | "ltrim" | "rtrim", [(s, a), rest @ ..])
            if *a == text && rest.get(1).is_none() =>
        {
            let side = match name {
                "trim" => "BOTH",
                "ltrim" => "LEADING",
                _ => "TRAILING",
            };
            let set = match nodes.get(1) {
                None => " ".to_owned(),
                Some(node) => known_text(node, log)?,
            };
            if set.is_empty() || !set.is_ascii() {
                return Err(unsupported("trim characters"));
            }
            (format!("trim({side} {} FROM {s})", quoted_text(&set)), text)
        }
        ("reverse", [(s, a)]) if *a == text => {
            let clustered = input.values(&nodes[0], log)?.iter().any(|value| {
                matches!(value, Constant::Text(t) if t.graphemes(true).count() != t.chars().count())
            });
            if clustered {
                return Err(unsupported("reverse of combined characters"));
            }
            (format!("reverseUTF8({s})"), text)
        }
        (
            "like_escape" | "not_like_escape" | "ilike_escape" | "not_ilike_escape",
            [(s, _), _, _],
        ) if all_text => {
            let escape = known_text(&nodes[2], log)?;
            let mut chars = escape.chars();
            let (Some(escape), None) = (chars.next(), chars.next()) else {
                return Err(unsupported("like escape"));
            };
            let pattern = known_text(&nodes[1], log)?;
            let rewritten =
                like_pattern(&pattern, Some(escape)).ok_or_else(|| unsupported("like escape"))?;
            let insensitive = name.contains("ilike");
            let ascii = input
                .values(&nodes[0], log)?
                .iter()
                .all(|value| !matches!(value, Constant::Text(t) if !t.is_ascii()));
            if insensitive && (!ascii || !pattern.is_ascii()) {
                return Err(unsupported("non-ASCII case-insensitive like"));
            }
            let func = if insensitive { "ilike" } else { "like" };
            let test = format!("{func}({s}, {})", quoted_text(&rewritten));
            let test = if name.starts_with("not_") {
                format!("NOT {test}")
            } else {
                test
            };
            (format!("toBool({test})"), DuckdbType::Boolean)
        }
        _ => return Ok(None),
    }))
}

/// The code point of the first character of UTF-8 text `s`, decoded from its bytes since ClickHouse's ascii reads one byte; 0 for empty text.
fn first_code_point(s: &str) -> String {
    let byte = |k: u8| format!("ascii(substring({s}, {k}, 1))");
    let (b1, b2, b3, b4) = (byte(1), byte(2), byte(3), byte(4));
    format!(
        "multiIf({b1} < 128, {b1}, {b1} < 224, ({b1} - 192) * 64 + {b2} - 128, \
         {b1} < 240, ({b1} - 224) * 4096 + ({b2} - 128) * 64 + {b3} - 128, \
         ({b1} - 240) * 262144 + ({b2} - 128) * 4096 + ({b3} - 128) * 64 + {b4} - 128)"
    )
}

/// Code point `n` encoded as UTF-8, since ClickHouse's char writes bytes.
fn encoded(n: &str) -> String {
    format!(
        "multiIf({n} < 128, char({n}), {n} < 2048, char(192 + intDiv({n}, 64), 128 + {n} % 64), \
         {n} < 65536, char(224 + intDiv({n}, 4096), 128 + intDiv({n}, 64) % 64, 128 + {n} % 64), \
         char(240 + intDiv({n}, 262144), 128 + intDiv({n}, 4096) % 64, 128 + intDiv({n}, 64) % 64, 128 + {n} % 64))"
    )
}

/// DuckDB's translate sets as ClickHouse's translateUTF8 needs them: a repeated source character keeps its first mapping, and characters past the replacement's end, which DuckDB deletes, follow every mapped one.
fn translation(from: &str, to: &str) -> (String, String) {
    let targets: Vec<char> = to.chars().collect();
    let (mut seen, mut mapped, mut dropped, mut replacements) =
        (Vec::new(), String::new(), String::new(), String::new());
    for (i, character) in from.chars().enumerate() {
        if seen.contains(&character) {
            continue;
        }
        seen.push(character);
        match targets.get(i) {
            Some(target) => {
                mapped.push(character);
                replacements.push(*target);
            }
            None => dropped.push(character),
        }
    }
    (mapped + &dropped, replacements)
}

/// DuckDB's format_bytes of integer `n`: whole bytes below 1 KiB, else tenths of the largest binary unit up to PiB, truncated toward zero as DuckDB does.
fn byte_size(n: &str) -> String {
    let size = format!("abs(toInt128({n}))");
    let mut arms = vec![
        format!("{size} = 1, concat(toString({n}), ' byte')"),
        format!("{size} < 1024, concat(toString({n}), ' bytes')"),
    ];
    for (i, (unit, power)) in BYTE_UNITS.iter().enumerate() {
        let tenths = format!("intDiv(toInt128({n}) * 10, bitShiftLeft(toInt128(1), {power}))");
        let shown = format!(
            "concat(if({tenths} < 0, '-', ''), toString(intDiv(abs({tenths}), 10)), '.', toString(abs({tenths}) % 10), ' {unit}')"
        );
        match BYTE_UNITS.get(i + 1) {
            Some((_, next)) => arms.push(format!(
                "{size} < bitShiftLeft(toInt128(1), {next}), {shown}"
            )),
            None => arms.push(shown),
        }
    }
    format!("multiIf({})", arms.join(", "))
}

/// DuckDB's text calls over code points and digits: ascii, unicode, chr, hex, bin, translate, split_part, levenshtein, format_bytes, greatest and least; ClickHouse's edit distance from empty text counts the other's bytes, so empty text reads its length in characters; DuckDB writes an integer's hex or bin digits for 64 bits without leading zeros, where ClickHouse writes whole bytes of its width.
fn coded_text(
    name: &str,
    (args, nodes): (&[(String, DuckdbType)], &[Value]),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let text = DuckdbType::Varchar;
    let all_text = !args.is_empty() && args.iter().all(|(_, ty)| *ty == text);
    Ok(Some(match (name, args) {
        ("ascii", [(s, _)]) if all_text => (
            format!("toInt32({})", first_code_point(s)),
            DuckdbType::INTEGER,
        ),
        ("unicode", [(s, _)]) if all_text => (
            format!("toInt32(if({s} = '', -1, {}))", first_code_point(s)),
            DuckdbType::INTEGER,
        ),
        ("chr", [(n, DuckdbType::Signed { .. })]) => {
            let scalar = |n: &i128| (0..=LAST_CODE_POINT).contains(n) && !SURROGATES.contains(n);
            if !known_ints(&nodes[0], input, log)?
                .iter()
                .flatten()
                .all(scalar)
            {
                return Err(unsupported("chr code point"));
            }
            (encoded(n), text)
        }
        ("hex" | "to_hex", [(s, DuckdbType::Blob)]) => (format!("hex({s})"), text),
        ("hex" | "to_hex" | "bin" | "to_binary", [(s, ty)]) => {
            let func = if name.contains("hex") { "hex" } else { "bin" };
            match ty {
                DuckdbType::Varchar => (format!("{func}({s})"), text),
                DuckdbType::Signed { .. } => (
                    format!("if({s} = 0, '0', trimLeft({func}(toInt64({s})), '0'))"),
                    text,
                ),
                _ => return Ok(None),
            }
        }
        ("translate", [(s, _), _, _]) if all_text => {
            let (from, to) =
                translation(&known_text(&nodes[1], log)?, &known_text(&nodes[2], log)?);
            (
                format!(
                    "translateUTF8({s}, {}, {})",
                    quoted_text(&from),
                    quoted_text(&to)
                ),
                text,
            )
        }
        ("split_part", [(s, a), (_, b), (n, DuckdbType::Signed { .. })])
            if *a == text && *b == text =>
        {
            let delimiter = known_text(&nodes[1], log)?;
            if delimiter.is_empty() {
                return Err(unsupported("split_part empty delimiter"));
            }
            (
                format!(
                    "if({s} IS NULL, NULL, splitByString({}, assumeNotNull({s}))[{n}])",
                    quoted_text(&delimiter)
                ),
                text,
            )
        }
        (
            "format_bytes" | "formatreadablesize" | "pg_size_pretty",
            [(n, DuckdbType::Signed { .. })],
        ) => (byte_size(n), text),
        ("levenshtein" | "editdist3", [(a, _), (b, _)]) if all_text => (
            format!(
                "toInt64(multiIf({a} = '', lengthUTF8({b}), {b} = '', lengthUTF8({a}), editDistanceUTF8({a}, {b})))"
            ),
            DuckdbType::BIGINT,
        ),
        ("greatest" | "least", [_, _, ..]) if all_text => {
            let items: Vec<&str> = args.iter().map(|(sql, _)| sql.as_str()).collect();
            (format!("{name}({})", items.join(", ")), text)
        }
        _ => return Ok(None),
    }))
}

/// A known integer literal subscript bound; `None` for an open bound.
fn known_bound(node: &Value, log: &ProvenanceLog) -> Result<Option<i128>, Refusal> {
    if node.is_null() {
        return Ok(None);
    }
    match literal(node, log).map(|value| value.constant) {
        Ok(Some(Constant::Int(n))) if n.abs() <= LENGTH_LIMIT => Ok(Some(n)),
        _ => Err(unsupported("text subscript")),
    }
}

/// DuckDB's 1-based character position `k` of text `s`, counting a negative `k` from the end.
fn position(s: &str, k: i128) -> String {
    if k < 0 {
        format!("(lengthUTF8({s}) + {})", k + 1)
    } else {
        k.to_string()
    }
}

/// DuckDB's subscript `s[i]` or slice `s[a:b]` of text, in characters, counting a negative index from the end; refused unless every bound is an integer literal.
pub(crate) fn text_subscript(
    s: &str,
    index: &Value,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let text = DuckdbType::Varchar;
    if let Some(("slice", slice)) = node_kind(index) {
        let slice = understood(slice, "slice", &["this", "expression", "step", "end_dash"])?;
        if !field(slice, "step").is_null() {
            return Err(unsupported("text subscript"));
        }
        return text_slice(s, (field(slice, "this"), field(slice, "expression")), log);
    }
    let sql = match known_bound(index, log)? {
        Some(0) => format!("if({s} IS NULL, NULL, '')"),
        Some(k) if k > 0 => format!("substringUTF8({s}, {k}, 1)"),
        Some(k) => {
            let at = position(s, k);
            format!("if({at} < 1, '', substringUTF8({s}, {at}, 1))")
        }
        None => return Err(unsupported("text subscript")),
    };
    Ok((sql, text))
}

/// DuckDB's slice `s[a:b]` of text with literal or open bounds, in characters: it keeps both ends, clamps them to the text, and reads an open or zero start as the first character.
fn text_slice(
    s: &str,
    (start, end): (&Value, &Value),
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let start = match known_bound(start, log)? {
        None | Some(0) => "1".to_owned(),
        Some(k) => format!("greatest({}, 1)", position(s, k)),
    };
    let end = match known_bound(end, log)? {
        None => format!("lengthUTF8({s})"),
        Some(k) => position(s, k),
    };
    Ok((
        format!("substringUTF8({s}, {start}, toUInt64(greatest({end} - {start} + 1, 0)))"),
        DuckdbType::Varchar,
    ))
}

/// DuckDB's text operators: `||`, which keeps a NULL operand's NULL and writes an integer operand's digits, SIMILAR TO as a full regular-expression match, GLOB without classes or escapes as LIKE, and the `array_slice` form of a text slice.
pub(crate) fn text_operator(
    kind: &str,
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if matches!(kind, "glob") {
        let node = understood(payload, "glob", &["left", "right"])?;
        let (s, ty) = scalar(field(node, "left"), input, log)?;
        let pattern = known_text(field(node, "right"), log)?;
        if ty != DuckdbType::Varchar || pattern.contains(['[', ']', '\\']) {
            return Err(unsupported("glob"));
        }
        let like: String = pattern
            .chars()
            .map(|character| match character {
                '*' => "%".to_owned(),
                '?' => "_".to_owned(),
                '%' | '_' => format!("\\{character}"),
                _ => character.to_string(),
            })
            .collect();
        return Ok((
            format!("toBool(like({s}, {}))", quoted_text(&like)),
            DuckdbType::Boolean,
        ));
    }
    if matches!(kind, "similar_to") {
        let node = understood(payload, "similar_to", &["this", "pattern", "not"])?;
        let nodes = [field(node, "this").clone(), field(node, "pattern").clone()];
        let args = [
            scalar(&nodes[0], input, log)?,
            scalar(&nodes[1], input, log)?,
        ];
        let (test, ty) = text_call("regexp_full_match", (&args, &nodes), input, log)?
            .ok_or_else(|| unsupported("similar_to"))?;
        return Ok(if flag(node, "not") {
            (format!("NOT {test}"), ty)
        } else {
            (test, ty)
        });
    }
    if matches!(kind, "array_slice") {
        let node = understood(payload, "array_slice", &["this", "start", "end"])?;
        let (s, ty) = scalar(field(node, "this"), input, log)?;
        if ty != DuckdbType::Varchar {
            return Err(unsupported("slice"));
        }
        return text_slice(&s, (field(node, "start"), field(node, "end")), log);
    }
    let node = understood(payload, "concat", &["left", "right"])?;
    let (l, a) = scalar(field(node, "left"), input, log)?;
    let (r, b) = scalar(field(node, "right"), input, log)?;
    if a == DuckdbType::Blob && b == DuckdbType::Blob {
        return Ok((format!("concat({l}, {r})"), DuckdbType::Blob));
    }
    let joinable = |ty: DuckdbType| matches!(ty, DuckdbType::Varchar | DuckdbType::Signed { .. });
    if !joinable(a) || !joinable(b) || (a != DuckdbType::Varchar && b != DuckdbType::Varchar) {
        return Err(unsupported("concat"));
    }
    Ok((format!("concat({l}, {r})"), DuckdbType::Varchar))
}

/// DuckDB's LIKE and ILIKE operators over text, whose pattern has no escape unless ESCAPE names one: a known pattern is rewritten for ClickHouse, which escapes with a backslash, and a column pattern converts only while none of its known values holds one.
pub(crate) fn like_operator(
    kind: &str,
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let node = understood(payload, kind, &["left", "right", "escape", "negated"])?;
    let (s, ty) = scalar(field(node, "left"), input, log)?;
    if ty != DuckdbType::Varchar {
        return Err(unsupported("like"));
    }
    let escape = match field(node, "escape") {
        Value::Null => None,
        escape => {
            let escape = known_text(escape, log)?;
            let mut chars = escape.chars();
            let (Some(escape), None) = (chars.next(), chars.next()) else {
                return Err(unsupported("like escape"));
            };
            Some(escape)
        }
    };
    let right = field(node, "right");
    let (pattern, ascii_pattern) = match literal(right, log) {
        Ok(_) => {
            let pattern = known_text(right, log)?;
            let rewritten =
                like_pattern(&pattern, escape).ok_or_else(|| unsupported("like escape"))?;
            (quoted_text(&rewritten), pattern.is_ascii())
        }
        Err(_) => {
            let (p, ty) = scalar(right, input, log)?;
            let values = input.values(right, log)?;
            let plain = values.iter().all(|value| match value {
                Constant::Text(t) => !t.contains('\\') && escape.is_none_or(|e| !t.contains(e)),
                Constant::Null => true,
                _ => false,
            });
            if ty != DuckdbType::Varchar || !plain {
                return Err(unsupported("like pattern"));
            }
            let ascii = values
                .iter()
                .all(|value| !matches!(value, Constant::Text(t) if !t.is_ascii()));
            (p, ascii)
        }
    };
    let insensitive = matches!(kind, "i_like");
    let ascii = input
        .values(field(node, "left"), log)?
        .iter()
        .all(|value| !matches!(value, Constant::Text(t) if !t.is_ascii()));
    if insensitive && (!ascii || !ascii_pattern) {
        return Err(unsupported("non-ASCII case-insensitive like"));
    }
    let func = if insensitive { "ilike" } else { "like" };
    let test = format!("{func}({s}, {pattern})");
    let test = if flag(node, "negated") {
        format!("NOT {test}")
    } else {
        test
    };
    Ok((format!("toBool({test})"), DuckdbType::Boolean))
}

/// DuckDB's `substring(s, start, count)` in characters: it takes `[start, start + count)`, or `[start + count, start)` for a negative count, counting a negative start from the end and clamping the span to the text; `if` rather than `greatest` keeps a NULL bound NULL.
fn spanned(s: &str, start: &str, count: &str) -> String {
    let length = format!("toInt64(lengthUTF8({s}))");
    let at = format!("multiIf({start} > 0, {start}, {start} = 0, 0, {length} + {start} + 1)");
    let low = format!("if({count} >= 0, {at}, {at} + {count})");
    let high = format!("if({count} >= 0, {at} + {count}, {at})");
    let low = format!("if({low} < 1, 1, {low})");
    let high = format!("if({high} > {length} + 1, {length} + 1, {high})");
    format!("substringUTF8({s}, toUInt64({low}), toUInt64(if({high} < {low}, 0, {high} - {low})))")
}

/// The name of DuckDB's call without its `_grapheme` suffix when no known value of its text argument joins characters into one grapheme, so counting graphemes counts characters.
pub(crate) fn ungraphemed(
    name: String,
    text: Option<&Value>,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let (Some(base), Some(text)) = (name.strip_suffix("_grapheme"), text) else {
        return Ok(name);
    };
    let clustered = input.values(text, log)?.iter().any(|value| {
        matches!(value, Constant::Text(t) if t.graphemes(true).count() != t.chars().count())
    });
    Ok(if clustered {
        name.clone()
    } else {
        base.to_owned()
    })
}

/// `x COLLATE NOCASE op y` over text: both sides lowercased, refused unless every known value is Latin-1 or emoji, where ClickHouse's lowerUTF8 and DuckDB's lower agree character for character.
pub(crate) fn nocase(
    kind: &str,
    (collation, right): (&Value, &Value),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let collation = understood(collation, "collation", &["this", "collation"])?;
    if !field(collation, "collation")
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("nocase"))
    {
        return Err(unsupported("collation"));
    }
    let lowered = |node: &Value| {
        let (sql, ty) = scalar(node, input, log)?;
        let shared = input.values(node, log)?.iter().all(|value| match value {
            Constant::Text(text) => lowercase_shared(text),
            _ => matches!(value, Constant::Null),
        });
        if ty != DuckdbType::Varchar || !shared {
            return Err(unsupported("collation"));
        }
        Ok(format!("lowerUTF8({sql})"))
    };
    let (left, right) = (lowered(field(collation, "this"))?, lowered(right)?);
    Ok(compared(kind, &left, &right))
}

/// Whether every character of `text` is Latin-1 or emoji, whose lowercase both engines give alike.
fn lowercase_shared(text: &str) -> bool {
    text.chars()
        .all(|c| matches!(c, '\0'..='\u{ff}' | '\u{1f300}'..='\u{1faff}'))
}
