//! String functions over UTF-8, counting bytes or code points rather than grapheme clusters.

use serde_json::Value;
use sqlbabel_blocks::steps::models::{ElementKind, ScalarOperand, SplitOption, TextColumn};
use sqlbabel_diagnostics::refusals::models::Refusal;
use unicode_normalization::UnicodeNormalization;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::expressions::literals::predicate;
use crate::clickhouse::conversion::_helpers::functions::json::json_call;
use crate::clickhouse::conversion::_helpers::functions::search::{
    ascii_text, byte_position, search,
};
use crate::clickhouse::conversion::_helpers::functions::urls::url_call;
use crate::clickhouse::conversion::_helpers::support::integers::integer_literal;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{list,node_kind, outside_function, quoted,understood};
use crate::clickhouse::conversion::constants::{MAX_REPEAT, STRING_RULE};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// Bind facts only to a direct physical column in a single projection.
pub(crate) fn column_text(
    name: &str,
    inputs: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let form = name.strip_prefix("normalizeUTF8");
    let formatting = matches!(name, "format" | "printf");
    let similarity = matches!(name,"jaroSimilarity"|"jaroWinklerSimilarity");
    let outside = || {
        let requirement = if form.is_some() {
            "proven input range and canonical order after decomposition"
        } else if similarity {
            "bounded ASCII and unique ordered window matches against a literal"
        } else if name=="multiMatchAny" {
            "bounded ASCII and a nonempty list of alphanumeric literal patterns"
        } else if formatting {
            "bounded text and a literal template with one placeholder per field"
        } else if name.starts_with("JSONExtract") {
            "flat unsigned JSON and distinct unescaped keys"
        } else {
            "a verified HTTP authority and unescaped, distinct query fields"
        };
        outside_function(
            name,
            format!("{name} requires a direct String column with {requirement}"),
        )
    };
    let (template, args) = if formatting {
        let Some((arg, args)) = inputs.split_first() else {
            return Err(outside());
        };
        if !matches!(node_kind(arg), Some(("literal", _))) {
            return Err(outside());
        }
        let Some(Literal::Text(text)) = expression(arg, site)?.literal else {
            return Err(outside());
        };
        (Some(text), args)
    } else {
        (None, inputs)
    };
    let [input, options @ ..] = args else {
        return Err(outside());
    };
    if !matches!(node_kind(input), Some(("column", _))) {
        return Err(outside());
    }
    let value = expression(input, site)?;
    let column = site
        .scope
        .columns
        .iter()
        .find(|c| c.data_type == ClickHouseType::String && quoted(&c.name) == value.sql)
        .ok_or_else(outside)?;
    let ty = ScalarOperand {
        kind: ElementKind::String,
        nullable: column.nullable,
    };
    let facts = TextColumn {
        sql: &value.sql,
        values: &column.texts,
        rows: site.scope.rows,
    };
    if let Some(form) = form {
        if !options.is_empty() {
            return Err(outside());
        }
        let sql = ty
            .normalize_text(
                form,
                facts,
                |s, compat| {
                    if compat {
                        s.nfkd().collect()
                    } else {
                        s.nfd().collect()
                    }
                },
                site.log,
            )
            .ok_or_else(outside)?;
        return Ok(Emitted::typed(sql, ClickHouseType::String, column.nullable));
    }
    if name=="multiMatchAny" {
        let [array] = options else {return Err(outside());};
        let Some(("array", payload))=node_kind(array) else {return Err(outside());};
        let mut patterns=Vec::new();
        for arg in list(understood(payload,"array", &["expressions"])?,"expressions") {
            if !matches!(node_kind(arg),Some(("literal",_))) {return Err(outside());}
            let Some(Literal::Text(text))=expression(arg,site)?.literal else {return Err(outside());};
            patterns.push(text);
        }
        let sql=ty.text_match(facts,&patterns,site.log).ok_or_else(outside)?;
        return Ok(Emitted::typed(sql,ClickHouseType::integer(false,8),column.nullable));
    }
    let key = match options {
        [] => None,
        [arg] if matches!(node_kind(arg), Some(("literal", _))) => {
            let Some(Literal::Text(text)) = expression(arg, site)?.literal else {
                return Err(outside());
            };
            Some(text)
        }
        _ => return Err(outside()),
    };
    if similarity {
        let sql=ty.text_similarity(name,facts,key.as_deref().ok_or_else(outside)?,site.log).ok_or_else(outside)?;
        return Ok(Emitted::typed(sql,ClickHouseType::Float64,column.nullable));
    }
    if let Some(template) = template {
        let sql = ty
            .text_format(name, facts, (&template, key.as_deref()), site.log)
            .ok_or_else(outside)?;
        return Ok(Emitted::typed(sql, ClickHouseType::String, column.nullable));
    }
    if name.starts_with("JSONExtract") {
        if name.starts_with("JSONExtractKeysAndValues") {
            return Err(outside_function(
                name,
                "ordered arrays of key-value tuples have no verified type equality".to_owned(),
            ));
        }
        if key.is_some() {
            return Err(outside());
        }
        let sql = ty.json_fields(name, facts, site.log).ok_or_else(outside)?;
        return Ok(Emitted::typed(
            sql,
            ClickHouseType::Array {
                element: "String",
                nullable: false,
                target: "VARCHAR",
            },
            false,
        ));
    }
    let (sql, array) = ty
        .url_component(name, facts, key.as_deref(), site.log)
        .ok_or_else(outside)?;
    Ok(text_result(sql, array, column.nullable))
}

/// Bind literal options without accepting a folded expression or a cast in their place.
pub(crate) fn text_split(
    name: &str,
    args: &[Value],
    values: &[Emitted],
    site: Site<'_>,
) -> Option<Emitted> {
    let (input, option) = match (name, values) {
        ("splitByChar" | "splitByString", [delimiter, input]) => (input, Some((0, delimiter))),
        ("ngrams" | "tokens", [input, mode]) => (input, Some((1, mode))),
        (
            "alphaTokens" | "splitByAlpha" | "splitByNonAlpha" | "splitByWhitespace"
            | "reverseBySeparator",
            [input],
        ) => (input, None),
        _ => return None,
    };
    if input.data_type != ClickHouseType::String {
        return None;
    }
    let option = match option {
        None => SplitOption::Omitted,
        Some((index, value))
            if !value.nullable && matches!(node_kind(&args[index]), Some(("literal", _))) =>
        {
            match &value.literal {
                Some(Literal::Text(text)) => SplitOption::Text(text),
                Some(Literal::Integer(n)) => SplitOption::Size(*n),
                _ => return None,
            }
        }
        _ => return None,
    };
    let ty = ScalarOperand {
        kind: ElementKind::String,
        nullable: input.nullable,
    };
    let (sql, scalar) = ty.text_split(name, &input.sql, option, site.log)?;
    Some(text_result(sql, !scalar, input.nullable))
}

/// Array-producing operations require non-null inputs and never insert NULL elements.
fn text_result(sql: String, array: bool, nullable: bool) -> Emitted {
    let result = if !array {
        ClickHouseType::String
    } else {
        ClickHouseType::Array {
            element: "String",
            nullable: false,
            target: "VARCHAR",
        }
    };
    Emitted::typed(sql, result, nullable)
}

/// A constant count whose value and nullability survive insertion into the target SQL.
fn size_literal(value: &Emitted) -> Option<i128> {
    integer_literal(value).filter(|n| !value.nullable && (0..=i128::from(i32::MAX)).contains(n))
}

/// FirstIndex follows needle order; FirstPosition follows the earliest match in the input.
pub(crate) fn multi_search(
    name: &str,
    input: &Emitted,
    patterns: &[Emitted],
    site: Site<'_>,
) -> Option<Emitted> {
    if input.data_type != ClickHouseType::String || !(1..=255).contains(&patterns.len()) {
        return None;
    }
    let utf8 = name.ends_with("UTF8");
    let base = name.strip_suffix("UTF8").unwrap_or(name);
    let insensitive = base.ends_with("CaseInsensitive");
    let op = base.strip_suffix("CaseInsensitive").unwrap_or(base);
    let x = if insensitive {
        format!("lower({})", ascii_text(&input.sql))
    } else {
        input.sql.clone()
    };
    let mut matches: Vec<String> = Vec::new();
    for pattern in patterns {
        let Some(Literal::Text(text)) = &pattern.literal else {
            return None;
        };
        if pattern.nullable || text.is_empty() || !text.is_ascii() {
            return None;
        }
        let y = if insensitive {
            format!("lower({})", pattern.sql)
        } else {
            pattern.sql.clone()
        };
        matches.push(match op {
            "multiSearchAny" | "multiSearchFirstIndex" => format!("contains({x}, {y})"),
            "multiSearchFirstPosition" if utf8 => format!("nullif(instr({x}, {y}), 0)"),
            "multiSearchFirstPosition" => format!("nullif({}, 0)", byte_position(&x, &y)),
            _ => return None,
        });
    }
    let _rule = site.log.rule(STRING_RULE);
    let items = matches.join(", ");
    let result = match op {
        "multiSearchAny" => {
            return Some(predicate(
                format!("({})", matches.join(" OR ")),
                input.nullable,
            ));
        }
        "multiSearchFirstIndex" => format!("list_position([{items}], true)"),
        _ => format!("list_min([{items}])"),
    };
    Some(Emitted::typed(
        format!("CASE WHEN {x} IS NULL THEN NULL ELSE CAST(coalesce({result}, 0) AS UBIGINT) END"),
        ClickHouseType::integer(false, 64),
        input.nullable,
    ))
}

/// Text from a single integer. Wider JSON integers may be quoted by the output settings.
fn integer_text(name: &str, arguments: &[Emitted], site: Site<'_>) -> Option<Emitted> {
    let [value] = arguments else { return None };
    let sql = match (name, &value.data_type) {
        (
            "toJSONString",
            ClickHouseType::Integer {
                bits: 8 | 16 | 32, ..
            },
        ) => {
            format!("CAST({} AS VARCHAR)", value.sql)
        }
        (
            "space",
            ClickHouseType::Integer {
                signed: false,
                bits: 8,
            },
        ) => {
            format!("repeat(' ', CAST({} AS BIGINT))", value.sql)
        }
        _ => return None,
    };
    let _rule = site.log.rule(STRING_RULE);
    Some(Emitted::typed(sql, ClickHouseType::String, value.nullable))
}

/// A string function with a supported argument list, or `None` to continue dispatch.
pub(crate) fn string_call(name: &str, arguments: &[Emitted], site: Site<'_>) -> Option<Emitted> {
    let (value, rest) = arguments.split_first()?;
    if value.data_type != ClickHouseType::String {
        return integer_text(name, arguments, site);
    }
    if name.starts_with("JSON")
        || name.starts_with("simpleJSON")
        || name.starts_with("visitParam")
        || matches!(name, "isValidJSON")
    {
        let result = json_call(name, value, rest)?;
        let _rule = site.log.rule(STRING_RULE);
        return Some(result);
    }
    let x = &value.sql;
    let slice_input = || {
        if name.ends_with("UTF8") {
            x.clone()
        } else {
            ascii_text(x)
        }
    };
    let nullable = arguments.iter().any(|arg| arg.nullable);
    let text = |sql| Emitted::typed(sql, ClickHouseType::String, nullable);
    let count = |sql: String| {
        Emitted::typed(
            format!("CAST(({sql}) AS UBIGINT)"),
            ClickHouseType::integer(false, 64),
            nullable,
        )
    };
    let bytes = |input: &str| format!("regexp_extract_all(hex({input}), '..')");
    let converted = match (name, rest) {
        ("halfMD5", []) => count(format!("'0x' || left(md5({x}), 16)")),
        ("compareSubstrings", [other, start, offset, size])
            if other.data_type == ClickHouseType::String =>
        {
            let limit = size_literal(size)?;
            let left = format!(
                "substring({}, {}, {limit})",
                ascii_text(x),
                size_literal(start)? + 1
            );
            let right = format!(
                "substring({}, {}, {limit})",
                ascii_text(&other.sql),
                size_literal(offset)? + 1
            );
            Emitted::typed(
                format!(
                    "CASE WHEN {left} < {right} THEN -1::TINYINT WHEN {left} > {right} THEN 1::TINYINT WHEN {left} = {right} THEN 0::TINYINT END"
                ),
                ClickHouseType::integer(true, 8),
                nullable,
            )
        }
        ("stringBytesUniq", []) => Emitted::typed(
            format!("CAST(list_unique({}) AS USMALLINT)", bytes(x)),
            ClickHouseType::integer(false, 16),
            nullable,
        ),
        ("length" | "OCTET_LENGTH", []) => count(format!("octet_length(encode({x}))")),
        ("lengthUTF8" | "CHAR_LENGTH" | "CHARACTER_LENGTH", []) => count(format!("length({x})")),
        ("empty", []) => predicate(format!("({x} = '')"), nullable),
        ("notEmpty", []) => predicate(format!("({x} <> '')"), nullable),
        ("ascii", []) => Emitted::typed(
            format!(
                "CASE WHEN {x} = '' THEN 0 ELSE CAST(('0x' || left(hex({x}), 2)) AS INTEGER) END"
            ),
            ClickHouseType::integer(true, 32),
            nullable,
        ),
        ("isValidUTF8", []) => predicate(format!("({x} IS NOT NULL OR NULL)"), nullable),
        ("toValidUTF8", []) => value.clone(),
        ("lower" | "lcase", []) => text(format!(
            "translate({x}, 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz')"
        )),
        ("upper" | "ucase", []) => text(format!(
            "translate({x}, 'abcdefghijklmnopqrstuvwxyz', 'ABCDEFGHIJKLMNOPQRSTUVWXYZ')"
        )),
        ("trim" | "trimBoth", []) => text(format!("trim({x}, ' ')")),
        ("ltrim" | "trimLeft", []) => text(format!("ltrim({x}, ' ')")),
        ("rtrim" | "trimRight", []) => text(format!("rtrim({x}, ' ')")),
        ("encodeXMLComponent", []) => text(format!(
            r#"replace(replace(replace(replace(replace({x}, '&', '&amp;'), '<', '&lt;'), '>', '&gt;'), '"', '&quot;'), '''', '&apos;')"#
        )),
        ("regexpQuoteMeta", []) => text(format!(
            r"regexp_replace({x}, '([-\\.^$|?*+()\[\]{{:])', '\\\1', 'g')"
        )),
        ("base64Encode" | "TO_BASE64", []) => text(format!("to_base64(encode({x}))")),
        ("base64URLEncode", []) => text(format!(
            "rtrim(translate(to_base64(encode({x})), '+/', '-_'), '=')"
        )),
        (
            "base64Decode" | "FROM_BASE64" | "tryBase64Decode" | "base64URLDecode"
            | "tryBase64URLDecode",
            [],
        ) => {
            let encoded = if name.ends_with("URLDecode") {
                format!("(translate({x}, '-_', '+/') || repeat('=', (4 - length({x}) % 4) % 4))")
            } else {
                x.clone()
            };
            let decoded = format!("decode(from_base64({encoded}))");
            if name.starts_with("try") {
                text(format!(
                    "CASE WHEN length({encoded}) % 4 <> 0 OR NOT regexp_full_match({encoded}, '[A-Za-z0-9+/]*={{0,2}}') THEN '' ELSE {decoded} END"
                ))
            } else {
                text(decoded)
            }
        }
        ("firstLine", []) => text(format!(
            "split_part(split_part({x}, chr(10), 1), chr(13), 1)"
        )),
        ("reverseUTF8", []) => text(format!(
            "array_to_string(list_reverse(string_split({x}, '')), '')"
        )),
        ("basename", []) => text(format!(
            "list_last(string_split(replace({x}, chr(92), '/'), '/'))"
        )),
        ("lowerUTF8", []) => text(format!("lower({})", ascii_text(x))),
        ("upperUTF8", []) => text(format!("upper({})", ascii_text(x))),
        ("initcap" | "initcapUTF8", []) => {
            let parts = format!(
                "regexp_extract_all({}, '[A-Za-z0-9]+|[^A-Za-z0-9]+')",
                ascii_text(x)
            );
            text(format!(
                "array_to_string(list_transform({parts}, lambda part: upper(left(part, 1)) || lower(substring(part, 2))), '')"
            ))
        }
        ("leftUTF8" | "rightUTF8" | "left" | "right", [size]) => {
            let op = name.trim_end_matches("UTF8");
            let input = slice_input();
            text(format!("{op}({input}, {})", size_literal(size)?))
        }
        ("repeat", [size]) => {
            let n = size_literal(size).filter(|n| *n <= MAX_REPEAT)?;
            text(format!("repeat({x}, {n})"))
        }
        ("substringUTF8" | "substring" | "substr" | "mid" | "byteSlice", [offset, size]) => {
            let start = size_literal(offset)?;
            let n = size_literal(size)?;
            if start == 0 {
                return None;
            }
            let input = slice_input();
            text(format!("substring({input}, {start}, {n})"))
        }
        ("overlay" | "overlayUTF8", [replacement, offset, size])
            if replacement.data_type == ClickHouseType::String =>
        {
            let start = size_literal(offset).filter(|n| *n > 0)?;
            let end = start + size_literal(size)?;
            let input = slice_input();
            text(format!(
                "(left({input}, {}) || {} || substring({input}, {end}))",
                start - 1,
                replacement.sql
            ))
        }
        (
            "concatWithSeparator" | "concatWithSeparatorAssumeInjective" | "concat_ws",
            [_, _, ..],
        ) if matches!(value.literal, Some(Literal::Text(_)))
            && rest
                .iter()
                .all(|arg| arg.data_type == ClickHouseType::String) =>
        {
            let parts: Vec<_> = rest.iter().map(|arg| arg.sql.as_str()).collect();
            text(format!("({})", parts.join(&format!(" || {x} || "))))
        }
        (
            "leftPadUTF8" | "rightPadUTF8" | "leftPad" | "rightPad" | "lpad" | "rpad",
            [size, pad],
        ) if matches!(&pad.literal,Some(Literal::Text(s)) if !s.is_empty() && (name.ends_with("UTF8") || s.is_ascii())) =>
        {
            let n = size_literal(size).filter(|n| *n <= MAX_REPEAT)?;
            let op = match name {
                "leftPadUTF8" | "leftPad" | "lpad" => "lpad",
                _ => "rpad",
            };
            let input = slice_input();
            text(format!("{op}({input}, {n}, {})", pad.sql))
        }
        ("substringIndex" | "substringIndexUTF8" | "SUBSTRING_INDEX", [delimiter, size]) if matches!(&delimiter.literal,Some(Literal::Text(s)) if s.len()==1 || matches!(name,"substringIndexUTF8") && s.chars().count()==1) =>
        {
            let n = size_literal(size).filter(|n| *n > 0)?;
            let sep = &delimiter.sql;
            text(format!(
                "array_to_string(list_slice(string_split({x}, {sep}), 1, {n}), {sep})"
            ))
        }
        (_, [needle]) if needle.data_type == ClickHouseType::String => {
            let y = &needle.sql;
            match name {
                "startsWith" | "startsWithUTF8" => {
                    predicate(format!("starts_with({x}, {y})"), nullable)
                }
                "endsWith" | "endsWithUTF8" => predicate(format!("ends_with({x}, {y})"), nullable),
                "positionUTF8" => count(format!("instr({x}, {y})")),
                "position" => count(byte_position(x, y)),
                "locate" => count(byte_position(y, x)),
                "byteHammingDistance" | "mismatches" => count(format!(
                    "CASE WHEN {x} IS NULL OR {y} IS NULL THEN NULL ELSE len(list_filter(list_zip({}, {}), lambda pair: pair[1] IS DISTINCT FROM pair[2])) END",
                    bytes(x),
                    bytes(y)
                )),
                "stringJaccardIndex" | "stringJaccardIndexUTF8" => {
                    let units = |input: &str| {
                        if name.ends_with("UTF8") {
                            format!("string_split({input}, '')")
                        } else {
                            bytes(input)
                        }
                    };
                    let (a, b) = (units(x), units(y));
                    Emitted::typed(
                        format!(
                            "CASE WHEN {x} IS NULL OR {y} IS NULL THEN NULL WHEN {x} = '' OR {y} = '' THEN 0.0 ELSE len(list_intersect({a}, {b})) / list_unique({a} || {b}) END"
                        ),
                        ClickHouseType::Float64,
                        nullable,
                    )
                }
                "editDistance" | "levenshteinDistance" => {
                    count(format!("levenshtein({}, {})", ascii_text(x), ascii_text(y)))
                }
                "editDistanceUTF8" | "levenshteinDistanceUTF8" => count(format!(
                    "CASE WHEN {x} = '' THEN octet_length(encode({y})) WHEN {y} = '' THEN octet_length(encode({x})) ELSE levenshtein({x}, {y}) END"
                )),
                "appendTrailingCharIfAbsent" if matches!(&needle.literal,Some(Literal::Text(s)) if s.len()==1) => {
                    text(format!(
                        "CASE WHEN {x} = '' OR ends_with({x}, {y}) THEN {x} ELSE {x} || {y} END"
                    ))
                }
                "countSubstrings" if matches!(&needle.literal,Some(Literal::Text(s)) if !s.is_empty()) => {
                    count(format!("len(string_split({x}, {y})) - 1"))
                }
                _ => search(name, value, needle, None)?,
            }
        }
        (_, [from, to]) => {
            let (Some(Literal::Text(source)), Some(Literal::Text(target))) =
                (&from.literal, &to.literal)
            else {
                return None;
            };
            if source.is_empty() {
                return None;
            }
            let (y, z) = (&from.sql, &to.sql);
            match name {
                "replace" | "replaceAll" => text(format!("replace({x}, {y}, {z})")),
                "replaceOne" => text(format!(
                    "CASE WHEN instr({x}, {y}) = 0 THEN {x} ELSE left({x}, instr({x}, {y}) - 1) || {z} || substring({x}, instr({x}, {y}) + length({y})) END"
                )),
                "translate" | "translateUTF8"
                    if source.is_ascii()
                        && target.is_ascii()
                        && source.len() == target.len()
                        && source
                            .bytes()
                            .enumerate()
                            .all(|(i, b)| !source.as_bytes()[..i].contains(&b)) =>
                {
                    text(format!("translate({x}, {y}, {z})"))
                }
                _ => search(name, value, from, Some(to))?,
            }
        }
        (_, []) => url_call(name, value)?,
        _ => return None,
    };
    let _rule = site.log.rule(STRING_RULE);
    Some(converted)
}
