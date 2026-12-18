//! Character codes, lengths, editing, tokenization and phonetic keys on text.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::objects::semi_structured;
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::strings::trim_call;
use crate::snowflake::conversion::_helpers::expressions::text_functions::integer_operand;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::identifier_name;

fn literal(node: &Value, construct: &Construct, site: Site<'_>) -> Result<String, Refusal> {
    match convert_expression(node, site)?.literal {
        Some(Literal::Text(value)) => Ok(value),
        _ => Err(outside_conditions(
            construct.clone(),
            "expected a text literal".to_owned(),
        )),
    }
}

fn search(
    (input, query): (&str, &str),
    options: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let refuse = || {
        outside_conditions(
            construct.clone(),
            "expected ASCII search words and a supported literal mode or analyzer".to_owned(),
        )
    };
    let mode = match options {
        [] => "OR".to_owned(),
        [option] => {
            let named = option.get("named_argument").ok_or_else(refuse)?;
            let value = literal(&named["value"], construct, site)?;
            match identifier_name(&named["name"]).as_deref() {
                Some("SEARCH_MODE") => value,
                Some("ANALYZER") if matches!(value.as_str(), "NO_OP_ANALYZER") => {
                    return Ok(format!(
                        "({input} = {})",
                        string_literal(query, site.context.log)
                    ));
                }
                _ => return Err(refuse()),
            }
        }
        _ => return Err(refuse()),
    };
    if query.split(' ').any(str::is_empty)
        || !query
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b' ')
    {
        return Err(refuse());
    }
    let words = query.to_ascii_lowercase();
    let test = match mode.as_str() {
        "OR" | "AND" => words
            .split(' ')
            .map(|word| format!("contains(' ' || lower(s) || ' ', ' {word} ')"))
            .collect::<Vec<_>>()
            .join(&format!(" {mode} ")),
        "PHRASE" | "EXACT" => format!("contains(' ' || lower(s) || ' ', ' {words} ')"),
        _ => return Err(refuse()),
    };
    let unsupported = raised("SEARCH requires ASCII words separated by single spaces");
    Ok(format!(
        "list_transform([{input}], lambda s: CASE WHEN s IS NULL THEN NULL WHEN regexp_full_match(s, '([A-Za-z0-9]+( [A-Za-z0-9]+)*)?') THEN {test} ELSE {unsupported} END)[1]"
    ))
}

/// Character functions on text, with an implicit DATE conversion for REVERSE.
pub(crate) fn text_scalar(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let text = |node: &Value| {
        let value = convert_expression(node, site)?;
        match value.data_type {
            SnowflakeType::Varchar => Ok(value.sql),
            SnowflakeType::Null => Ok(format!("CAST({} AS VARCHAR)", value.sql)),
            SnowflakeType::Date if matches!(name, "REVERSE") => {
                Ok(format!("CAST({} AS VARCHAR)", value.sql))
            }
            other => Err(refuse(format!("{name} of {other}"))),
        }
    };
    let varchar = |sql| Emitted::new(sql, SnowflakeType::Varchar);
    let integer = |node| integer_operand(node, construct, site);
    let result = match (name, arguments) {
        ("SEARCH_IP", [input, query]) => Emitted::new(
            super::ip_addresses::search_ip(&text(input)?, &literal(query, construct, site)?)
                .ok_or_else(|| refuse("expected a literal IP address or network".to_owned()))?,
            SnowflakeType::Boolean,
        ),
        ("SEARCH", [input, query, options @ ..]) => Emitted::new(
            search(
                (&text(input)?, &literal(query, construct, site)?),
                options,
                construct,
                site,
            )?,
            SnowflakeType::Boolean,
        ),
        ("ASCII" | "UNICODE" | "BIT_LENGTH" | "OCTET_LENGTH" | "RTRIMMED_LENGTH", [arg]) => {
            let value = convert_expression(arg, site)?;
            let binary = value.data_type == SnowflakeType::Binary;
            let s = match value.data_type {
                SnowflakeType::Binary if matches!(name, "BIT_LENGTH" | "OCTET_LENGTH") => value.sql,
                SnowflakeType::Varchar => value.sql,
                SnowflakeType::Null => format!("CAST({} AS VARCHAR)", value.sql),
                other => return Err(refuse(format!("{name} of {other}"))),
            };
            let (sql, precision) = match name {
                "ASCII" => (
                    format!("CAST('0x' || rpad(hex(left({s}, 1)), 2, '0') AS INTEGER)"),
                    4,
                ),
                "UNICODE" => (
                    format!(
                        "list_transform([unicode({s})], lambda u: CASE WHEN u = -1 THEN 0 ELSE u END)[1]"
                    ),
                    18,
                ),
                "BIT_LENGTH" if binary => (format!("octet_length({s}) * 8"), 19),
                "OCTET_LENGTH" if binary => (format!("octet_length({s})"), 18),
                "BIT_LENGTH" => (format!("bit_length({s})"), 19),
                "OCTET_LENGTH" => (format!("octet_length(encode({s}))"), 18),
                _ => (format!("length({})", trim_call("rtrim", &s, None)), 18),
            };
            Emitted::new(
                format!("CAST({sql} AS DECIMAL({precision},0))"),
                SnowflakeType::Number {
                    precision,
                    scale: 0,
                },
            )
        }
        ("REVERSE", [arg]) => {
            let s = text(arg)?;
            varchar(format!(
                "array_to_string(list_reverse(string_split({s}, '')), '')"
            ))
        }
        ("SPACE", [arg]) => {
            let count = convert_expression(arg, site)?;
            if !matches!(
                count.data_type,
                SnowflakeType::Number { .. } | SnowflakeType::Null
            ) {
                return Err(refuse(format!("SPACE of {}", count.data_type)));
            }
            let too_long = raised("SPACE exceeds the maximum VARCHAR length");
            varchar(format!(
                "list_transform([CAST({} AS BIGINT)], lambda n: CASE WHEN n > 134217728 \
                 THEN {too_long} ELSE repeat(' ', n) END)[1]",
                count.sql
            ))
        }
        ("INSERT", [base, position, length, replacement]) => {
            let (base, binary) = super::strings::sequence(base, construct, site)?;
            let position = integer(position)?;
            let length = integer(length)?;
            let replacement = super::strings::same_sequence(replacement, binary, construct, site)?;
            let invalid = raised("INSERT position or length outside the recorded range");
            super::strings::sequence_result(
                format!(
                    "list_transform([row({base}, {position}, {length}, {replacement})], lambda p: CASE \
                 WHEN p[1] IS NULL OR p[2] IS NULL OR p[3] IS NULL OR p[4] IS NULL THEN NULL \
                 WHEN p[2] < 1 OR p[2] > length(p[1]) + 1 OR p[3] < 0 THEN {invalid} \
                 ELSE left(p[1], p[2] - 1) || p[4] || substr(p[1], p[2] + least(p[3], length(p[1]))) END)[1]"
                ),
                binary,
            )
        }
        ("STRTOK" | "STRTOK_TO_ARRAY", [arg, rest @ ..])
            if rest.len() <= 1 || (matches!(name, "STRTOK") && matches!(rest, [_, _])) =>
        {
            let s = text(arg)?;
            let delimiters = rest
                .first()
                .map(text)
                .transpose()?
                .unwrap_or_else(|| "' '".to_owned());
            let tokens = split_tokens(&s, &delimiters);
            if matches!(name, "STRTOK_TO_ARRAY") {
                semi_structured(format!("to_json({tokens})"))
            } else {
                let part = rest
                    .get(1)
                    .map(integer)
                    .transpose()?
                    .unwrap_or_else(|| "1".to_owned());
                varchar(format!("list_extract({tokens}, greatest(0, {part}))"))
            }
        }
        ("SOUNDEX" | "SOUNDEX_P123", [arg]) => varchar(soundex(name, &text(arg)?)),
        _ => return Err(refuse(format!("{name} with these arguments"))),
    };
    Ok(result)
}

/// STRTOK's delimiter is a character set, with no empty token between adjacent delimiters.
pub(crate) fn split_tokens(s: &str, delimiters: &str) -> String {
    format!(
        "list_transform([row({s}, {delimiters})], lambda p: list_filter(CASE \
         WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL WHEN p[2] = '' THEN [p[1]] \
         ELSE string_split_regex(p[1], '[' || regexp_escape(p[2]) || ']') END, \
         lambda t: t <> ''))[1]"
    )
}

/// P123 skips the initial letter before merging runs; H and W do not separate adjacent codes.
fn soundex(name: &str, text: &str) -> String {
    let initial = if matches!(name, "SOUNDEX_P123") {
        "'0'"
    } else {
        "translate(upper(left(s, 1)), 'HW', '00')"
    };
    let unsupported = raised("SOUNDEX outside recorded ASCII letters and digits");
    format!(
        "list_transform([{text}], lambda s: CASE \
         WHEN NOT regexp_full_match(s, '[A-Za-z0-9]*') THEN {unsupported} ELSE \
         rpad(upper(left(s, 1)) || list_transform([string_split(translate(\
             upper({initial} || substr(s, 2)), 'BFPVCGJKQSXZDTLMNRAEIOUY0123456789HW', \
             '1111222222223345560000000000000000'), '')], lambda codes: \
             array_to_string(list_filter(codes, lambda c, i: i > 1 AND c <> '0' AND c <> codes[i-1]), '')\
         )[1], 4, '0') END)[1]"
    )
}
