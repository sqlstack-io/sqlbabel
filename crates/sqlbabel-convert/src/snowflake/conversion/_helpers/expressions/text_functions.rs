//! LEFT, RIGHT, SUBSTR, LENGTH, REPLACE, TRANSLATE, SPLIT_PART, LIKE and the REGEXP functions.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::split_text_part::split_text_part;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::floats::main::float_to_text::float_to_text;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::text::constants::{
    CASE_FOLDING, LONG_S, REGEXP_PATTERN_SYNTAX, UNFOLDED_LETTERS,
};
use sqlbabel_blocks::text::main::folded_text::folded_text;
use sqlbabel_blocks::text::main::guarded_pattern::guarded_pattern;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{INVALID_PARAMETER_VALUE, STRING_TOO_LONG};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;
use sqlbabel_semantics::snowflake::typing::main::literal_digits::literal_digits;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::named_aggregates::is_named_aggregate;
use crate::snowflake::conversion::_helpers::expressions::result_types::result_type;
use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::expressions::statistics::is_statistic;
use crate::snowflake::conversion::_helpers::expressions::strings::{
    as_text, same_sequence, sequence, sequence_result, text_operand,
};
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal, resolve};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    field, flag, function_construct, identifier_name, list, node_construct, node_kind,
    payload_object, require_understood,
};
use crate::snowflake::conversion::constants::{
    AGGREGATE_CALL_KIND, AGGREGATE_NODE_KINDS, COMPUTED_SUBSTR_LENGTH, FUNCTION_KIND,
    ILIKE_FOLDING, INFIX_NEGATION, LENGTH_TYPE, LIKE, LIKE_WILDCARDS, NEGATED_FACET, NO_QUANTIFIER,
    NULL_KIND, POSIX_SPACE_CLASS, QUANTIFIER_FACET, REGEXP, REGEXP_COLUMN_PATTERN,
    REGEXP_CONTROL_ESCAPES, REGEXP_COUNT_TYPE, REGEXP_COUNTING, REGEXP_EXTRACTING_FUNCTIONS,
    REGEXP_LIKE_NAME, REGEXP_PARAMETERS, REGEXP_POSIX_SPACE, REGEXP_REPLACE_NAME,
    REGEXP_SHORTHANDS, STORAGE_SUFFIX_PATTERN, SYSTEM_TYPE_NAME, SYSTEM_TYPEOF_NAME, TEXT_PAD,
    TEXT_POSITION, TEXT_POSITION_LIMIT, TEXT_REPLACE, TEXT_TRANSLATE, TUPLE_KIND,
    UNAGGREGATING_KINDS, WIDENING_DATE_ADDS,
};

/// The quantifier LIKE ANY is written with.
const LIKE_ANY: &str = "ANY";
/// The node kind of ILIKE.
const ILIKE_KIND: &str = "i_like";
/// `\b`, an ASCII word boundary in both engines, as REGEXP_SUBSTR and REGEXP_LIKE were recorded.
const WORD_BOUNDARY_ESCAPE: char = 'b';
/// `\b` as written in a pattern.
const WORD_BOUNDARY: &str = "\\b";
/// Where REGEXP_SUBSTR's parameters and group sit among the arguments after its pattern.
const PARAMETERS_INDEX: usize = 2;
const GROUP_INDEX: usize = 3;
/// The start of Snowflake's message for a REGEXP_SUBSTR argument out of range.
const INVALID_PARAMETER_MESSAGE: &str = "Invalid parameter value. Reason:";

/// LPAD or RPAD: padded or cut to the length; an empty pad only cuts, as Snowflake documents.
pub(crate) fn pad(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_PAD);
    let (text, length, filler) = match arguments {
        [text, length] => (text, length, None),
        [text, length, filler] => (text, length, Some(filler)),
        _ => {
            return Err(outside_conditions(
                construct.clone(),
                format!("{name} with these arguments"),
            ));
        }
    };
    let (text, binary) = sequence(text, construct, site)?;
    let length = format!(
        "CAST({} AS INTEGER)",
        integer_operand(length, construct, site)?
    );
    let filler = match filler {
        Some(filler) => same_sequence(filler, binary, construct, site)?,
        None if binary => {
            return Err(outside_conditions(
                construct.clone(),
                "binary padding needs a filler".to_owned(),
            ));
        }
        None => "' '".to_owned(),
    };
    let function = name.to_ascii_lowercase();
    Ok(sequence_result(
        format!(
            "(CASE WHEN {length} <= 0 THEN (CASE WHEN {text} IS NULL OR {filler} IS NULL THEN NULL \
             ELSE '' END) WHEN {filler} = '' THEN left({text}, {length}) \
             ELSE {function}({text}, {length}, {filler}) END)"
        ),
        binary,
    ))
}

/// LEFT or RIGHT; a negative length gives the empty string, as in Snowflake.
pub(crate) fn left_right(
    name: &str,
    (text, length): (&Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_POSITION);
    let (text, binary) = sequence(text, construct, site)?;
    let length = integer_operand(length, construct, site)?;
    Ok(sequence_result(
        format!(
            "list_transform([struct_pack(t := {text}, n := {length})], lambda p: {}(p['t'], \
             (CASE WHEN p['n'] < 0 THEN 0 WHEN p['n'] > {TEXT_POSITION_LIMIT} \
             THEN {TEXT_POSITION_LIMIT} ELSE p['n'] END)))[1]",
            name.to_ascii_lowercase()
        ),
        binary,
    ))
}

/// SUBSTR or SUBSTRING; start 0 counts as 1, and a negative length as 0.
pub(crate) fn substring(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("substring");
    let _rule = site.context.log.rule(TEXT_POSITION);
    let payload = payload_object(payload, &construct)?;
    require_understood(
        payload,
        &["this", "start", "length", "from_for_syntax"],
        &construct,
    )?;
    let (text, binary) = sequence(field(payload, "this", &construct)?, &construct, site)?;
    let start = integer_operand(field(payload, "start", &construct)?, &construct, site)?;
    let length = match payload.get("length").filter(|length| !length.is_null()) {
        None => String::new(),
        Some(length) => {
            let emitted = convert_expression(length, site)?;
            match &emitted.literal {
                Some(Literal::Number(digits))
                    if digits.bytes().all(|byte| byte.is_ascii_digit()) =>
                {
                    format!(", {digits}")
                }
                _ => {
                    let _rule = site.context.log.rule(COMPUTED_SUBSTR_LENGTH);
                    let length = integer_operand(length, &construct, site)?;
                    format!(", (CASE WHEN {length} < 0 THEN 0 ELSE {length} END)")
                }
            }
        }
    };
    Ok(sequence_result(
        format!(
            "list_transform([struct_pack(t := {text}, s := {start})], lambda p: \
             list_transform([struct_pack(t := p['t'], s := (CASE WHEN p['s'] < -{TEXT_POSITION_LIMIT} \
             THEN -{TEXT_POSITION_LIMIT} WHEN p['s'] > {TEXT_POSITION_LIMIT} THEN {TEXT_POSITION_LIMIT} \
             ELSE p['s'] END))], lambda q: CASE WHEN q['s'] < 0 AND -q['s'] > length(q['t']) THEN '' \
             ELSE substring(q['t'], (CASE WHEN q['s'] = 0 THEN 1 ELSE q['s'] END){length}) END)[1])[1]"
        ),
        binary,
    ))
}

/// LENGTH in characters, typed NUMBER(18,0).
pub(crate) fn length(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("length");
    let _rule = site.context.log.rule(TEXT_POSITION);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "original_name"], &construct)?;
    let node = field(payload, "this", &construct)?;
    let value = convert_expression(node, site)?;
    let count = if value.data_type == SnowflakeType::Binary {
        format!("octet_length({})", value.sql)
    } else {
        format!(
            "length({})",
            super::strings::as_text(value, &construct, site)?
        )
    };
    Ok(Emitted::new(
        format!("CAST({count} AS DECIMAL(18,0))"),
        LENGTH_TYPE,
    ))
}

/// REPLACE; without a replacement the matches are removed, and an empty search changes nothing.
pub(crate) fn replace(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_REPLACE);
    let mut texts: Vec<String> = Vec::with_capacity(arguments.len());
    for argument in arguments {
        let value = convert_expression(argument, site)?;
        texts.push(
            if texts.is_empty() && value.data_type == SnowflakeType::Float {
                float_to_text(&value.sql, site.context.log)
            } else {
                as_text(value, construct, site)?
            },
        );
    }
    let replacement = texts.get(2).cloned().unwrap_or_else(|| "''".to_owned());
    Ok(Emitted::new(
        format!("replace({}, {}, {replacement})", texts[0], texts[1]),
        SnowflakeType::Varchar,
    ))
}

/// TRANSLATE uses the last mapping of a repeated character, where DuckDB uses the first.
pub(crate) fn translate(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_TRANSLATE);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let [text, from, to] = arguments else {
        return Err(refuse("TRANSLATE takes three arguments"));
    };
    let text = text_operand(text, construct, site)?;
    let from = convert_expression(from, site)?;
    let to = convert_expression(to, site)?;
    if [&from, &to].iter().any(|alphabet| {
        !matches!(
            alphabet.data_type,
            SnowflakeType::Varchar | SnowflakeType::Null
        )
    }) {
        return Err(refuse("a non-text TRANSLATE alphabet"));
    }
    if let (Some(Literal::Text(source)), Some(Literal::Text(target))) = (&from.literal, &to.literal)
    {
        let distinct: std::collections::HashSet<_> = source.chars().collect();
        if distinct.len() == source.chars().count() && target.chars().count() <= distinct.len() {
            return Ok(Emitted::new(
                format!("translate({text}, {}, {})", from.sql, to.sql),
                SnowflakeType::Varchar,
            ));
        }
    }
    let (from, to) = (from.sql, to.sql);
    let too_long = raised(&tagged_message(
        STRING_TOO_LONG,
        "String '(target alphabet)' is too long and would be truncated",
    ));
    Ok(Emitted::new(
        format!(
            "list_transform([struct_pack(s := {text}, f := {from}, t := {to})], lambda a: CASE \
             WHEN a['s'] IS NULL OR a['f'] IS NULL OR a['t'] IS NULL THEN NULL \
             WHEN length(a['t']) > length(a['f']) THEN CAST({too_long} AS VARCHAR) \
             WHEN list_unique(string_split(a['f'], '')) = length(a['f']) \
             THEN translate(a['s'], a['f'], a['t']) \
             ELSE array_to_string(list_transform(string_split(a['s'], ''), lambda ch: \
             coalesce(substr(a['t'], length(a['f']) + 1 - \
             list_position(list_reverse(string_split(a['f'], '')), ch), 1), ch)), '') END)[1]"
        ),
        SnowflakeType::Varchar,
    ))
}

/// SPLIT_PART; part 0 counts as 1, and an empty delimiter keeps the text.
pub(crate) fn split_part(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_REPLACE);
    let [text, delimiter, part] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "SPLIT_PART takes three arguments".to_owned(),
        ));
    };
    let text = text_operand(text, construct, site)?;
    let delimiter = match convert_expression(delimiter, site)?.literal {
        Some(Literal::Text(delimiter)) => delimiter,
        _ => return split_part_by_column((&text, delimiter, part), construct, site),
    };
    if delimiter.is_empty() {
        return match convert_expression(part, site)?.literal {
            Some(Literal::Number(number))
                if positive_integer(&number) && number.parse() == Ok(1_u8) =>
            {
                Ok(Emitted::new(text, SnowflakeType::Varchar))
            }
            _ => Err(outside_conditions(
                construct.clone(),
                "an empty SPLIT_PART delimiter with a part other than 1".to_owned(),
            )),
        };
    }
    let literal = convert_expression(part, site)?.literal;
    let part = match literal.as_ref().map(literal_index) {
        Some(Ok(index)) => index.to_string(),
        _ => integer_operand(part, construct, site)?,
    };
    let delimiter = string_literal(&delimiter, site.context.log);
    Ok(Emitted::new(
        split_text_part(&text, (&delimiter, &part), site.context.log),
        SnowflakeType::Varchar,
    ))
}

/// The integer a SPLIT_PART part literal spells, or why it is not one.
fn literal_index(literal: &Literal) -> Result<i64, String> {
    match literal {
        Literal::Number(number) => number.parse::<i64>().map_err(|error| error.to_string()),
        Literal::Text(_) => Err("a text part".to_owned()),
    }
}

/// SPLIT_PART with a delimiter from a column: an empty delimiter leaves the text as its one part.
fn split_part_by_column(
    (text, delimiter, part): (&str, &Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let delimiter = text_operand(delimiter, construct, site)?;
    let part = integer_operand(part, construct, site)?;
    let split = split_text_part("s['t']", ("s['d']", "s['n']"), site.context.log);
    Ok(Emitted::new(
        format!(
            "list_transform([struct_pack(t := {text}, d := {delimiter}, n := {part})], lambda s: \
             CASE WHEN s['d'] IS NULL THEN NULL WHEN s['d'] <> '' THEN {split} WHEN s['n'] IN (0, 1, -1) THEN s['t'] \
             WHEN s['t'] IS NOT NULL AND s['n'] IS NOT NULL THEN '' END)[1]"
        ),
        SnowflakeType::Varchar,
    ))
}

/// The function spellings take the same operands as the corresponding infix predicates.
pub(crate) fn like_call(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (left, right, escape) = match arguments {
        [left, right] => (left, right, None),
        [left, right, escape] => (left, right, Some(escape)),
        _ => {
            return Err(outside_conditions(
                construct.clone(),
                format!("{name} takes two or three arguments"),
            ));
        }
    };
    let kind = if matches!(name, "ILIKE") {
        ILIKE_KIND
    } else {
        "like"
    };
    let payload = serde_json::json!({"left": left, "right": right, "escape": escape});
    let _adoption = site.context.locator.adopt(&payload, arguments);
    like(kind, &payload, site)
}

/// LIKE, NOT LIKE and ILIKE, with an optional one-character literal ESCAPE.
pub(crate) fn like(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let _rule = site.context.log.rule(LIKE);
    let payload = payload_object(payload, &construct)?;
    require_understood(
        payload,
        &[
            "negated",
            "left",
            "right",
            "escape",
            "quantifier",
            "inferred_type",
        ],
        &construct,
    )?;
    let right = field(payload, "right", &construct)?;
    let quantifier = payload.get("quantifier").and_then(Value::as_str);
    let patterns: Vec<&Value> = match quantifier {
        None => vec![right],
        Some(LIKE_ANY | "ALL") if flag(payload, "negated") => {
            return Err(outside_conditions(
                construct,
                "a negated LIKE or ILIKE pattern list written infix".to_owned(),
            ));
        }
        Some(LIKE_ANY | "ALL") if kind != ILIKE_KIND || quantifier == Some(LIKE_ANY) => {
            match node_kind(right) {
                Some((TUPLE_KIND, tuple)) => tuple
                    .get("expressions")
                    .and_then(Value::as_array)
                    .map(|items| items.iter().collect())
                    .unwrap_or_default(),
                _ => vec![right],
            }
        }
        Some(_) => {
            return Err(outside_conditions(
                construct,
                "a quantifier other than LIKE ANY, LIKE ALL or ILIKE ANY".to_owned(),
            ));
        }
    };
    let log = site.context.log;
    log.facet(
        QUANTIFIER_FACET,
        &payload
            .get("quantifier")
            .and_then(Value::as_str)
            .unwrap_or(NO_QUANTIFIER)
            .to_ascii_lowercase(),
    );
    if flag(payload, "negated") {
        log.facet(NEGATED_FACET, INFIX_NEGATION);
    }
    if patterns.is_empty() {
        return Err(outside_conditions(
            construct,
            "LIKE ANY of no patterns".to_owned(),
        ));
    }
    let text = text_operand(field(payload, "left", &construct)?, &construct, site)?;
    let text = match kind {
        ILIKE_KIND => {
            diverge(site.context, CASE_FOLDING, &construct)?;
            folded_text(&text, site.context.log)
        }
        _ => text,
    };
    let escape_node = payload.get("escape").filter(|escape| !escape.is_null());
    let null_escape = escape_node
        .and_then(node_kind)
        .is_some_and(|(kind, _)| kind == NULL_KIND);
    let null_pattern = quantifier.is_none()
        && (escape_node.is_none() || kind != ILIKE_KIND)
        && node_kind(right).is_some_and(|(kind, _)| kind == NULL_KIND);
    let escape_character = match escape_node.filter(|_| !null_escape) {
        Some(escape) => Some(like_escape(escape, &construct, site)?),
        None => None,
    };
    if (null_escape || null_pattern) && kind == ILIKE_KIND {
        return Ok(Emitted::new(
            "CAST(NULL AS VARCHAR)".to_owned(),
            SnowflakeType::Varchar,
        ));
    }
    if null_pattern {
        return Ok(Emitted::new(
            "CAST(NULL AS BOOLEAN)".to_owned(),
            SnowflakeType::Boolean,
        ));
    }
    let escape = match escape_character {
        Some(character) => format!(" ESCAPE {}", string_literal(&character.to_string(), log)),
        None if null_escape => " ESCAPE NULL".to_owned(),
        None => String::new(),
    };
    let mut matches: Vec<String> = Vec::with_capacity(patterns.len());
    let mut checked_escape = false;
    for pattern_node in patterns {
        let mut pattern = convert_expression(pattern_node, site)?;
        if let Some(character) = escape_character {
            match &pattern.literal {
                Some(Literal::Text(text)) => escaped_pattern(text, character, &construct)?,
                _ if pattern.data_type == SnowflakeType::Varchar && character.is_ascii_punctuation() => {
                    checked_escape = true;
                    let code = format!("\\x{:02x}", u32::from(character));
                    let invalid = raised("LIKE escape must precede a wildcard or itself");
                    pattern.sql = format!(
                        "list_transform([{}], lambda p: CASE WHEN p IS NULL OR regexp_full_match(p, '([^{code}]|{code}[{code}%_])*') THEN p ELSE CAST({invalid} AS VARCHAR) END)[1]",
                        pattern.sql
                    );
                }
                _ => return Err(outside_conditions(construct, "an escaped pattern other than literal text or VARCHAR with an ASCII punctuation escape".to_owned())),
            }
        }
        let matched = if kind == ILIKE_KIND {
            let pattern = match pattern.literal {
                Some(Literal::Text(literal)) => {
                    escape_kept(&literal, escape_character, &construct)?;
                    let pattern = string_literal(&folded_pattern(&literal, &construct)?, log);
                    if literal.is_ascii() {
                        matches.push(format!("({text} ILIKE {pattern}{escape})"));
                        continue;
                    }
                    pattern
                }
                _ if pattern.data_type == SnowflakeType::Varchar => folded_text(&pattern.sql, log),
                _ => {
                    return Err(outside_conditions(
                        construct,
                        "a non-text ILIKE pattern".to_owned(),
                    ));
                }
            };
            let _folding = log.rule(ILIKE_FOLDING);
            format!("(lower({text}) LIKE lower({pattern}){escape})")
        } else {
            let pattern = as_text(pattern, &construct, site)?;
            format!("({text} LIKE {pattern}{escape})")
        };
        matches.push(matched);
    }
    let negation = match flag(payload, "negated") {
        true => "NOT ",
        false => "",
    };
    let joiner = if matches!(quantifier, Some("ALL")) {
        " AND "
    } else {
        " OR "
    };
    let result = if checked_escape && matches.len() > 1 {
        format!(
            "list_reduce([{}], lambda a, b: a{joiner}b)",
            matches.join(", ")
        )
    } else {
        matches.join(joiner)
    };
    Ok(Emitted::new(
        format!("({negation}({result}))"),
        SnowflakeType::Boolean,
    ))
}

/// A LIKE escape: one literal character other than a wildcard, as Snowflake accepts.
fn like_escape(node: &Value, construct: &Construct, site: Site<'_>) -> Result<char, Refusal> {
    let text = text_literal(node, construct, site)?;
    let mut characters = text.chars();
    match (characters.next(), characters.next()) {
        (Some(character), None) if !LIKE_WILDCARDS.contains(&character) => Ok(character),
        _ => Err(outside_conditions(
            construct.clone(),
            format!("the LIKE escape '{text}', which is not one character other than a wildcard"),
        )),
    }
}

/// Refuses a pattern whose escape character precedes anything but a wildcard or itself.
fn escaped_pattern(pattern: &str, escape: char, construct: &Construct) -> Result<(), Refusal> {
    let mut characters = pattern.chars();
    while let Some(character) = characters.next() {
        if character != escape {
            continue;
        }
        match characters.next() {
            Some(next) if next == escape || LIKE_WILDCARDS.contains(&next) => {}
            _ => {
                return Err(outside_conditions(
                    construct.clone(),
                    "a LIKE pattern whose escape character precedes neither a wildcard nor \
                     itself"
                        .to_owned(),
                ));
            }
        }
    }
    Ok(())
}

/// REGEXP_LIKE, REGEXP_REPLACE and REGEXP_SUBSTR with a literal pattern in the shared syntax.
pub(crate) fn regexp(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(REGEXP);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let [subject, pattern, rest @ ..] = arguments else {
        return Err(refuse("a REGEXP function without a pattern"));
    };
    let text = text_operand(subject, construct, site)?;
    let pattern = convert_expression(pattern, site)?;
    let pattern_text = match (&pattern.literal, name) {
        (Some(Literal::Text(text)), _) => text.clone(),
        (_, "REGEXP_LIKE") if pattern.data_type == SnowflakeType::Varchar => {
            return regexp_like_column(&text, &pattern.sql, rest, (construct, site));
        }
        (_, "REGEXP_SUBSTR_ALL")
            if pattern.data_type == SnowflakeType::Varchar && rest.is_empty() =>
        {
            let log = site.context.log;
            let _column = log.rule(REGEXP_COLUMN_PATTERN);
            let pattern = guarded_pattern(&pattern.sql, "", log);
            let empty = empty_match_guard(name, "q", (construct, site))?;
            return Ok(Emitted::new(
                format!(
                    "list_transform([{pattern}], lambda q: CASE WHEN {empty} THEN NULL ELSE to_json(regexp_extract_all({text}, q)) END)[1]"
                ),
                SnowflakeType::SemiStructured,
            ));
        }
        (_, "REGEXP_COUNT" | "REGEXP_INSTR") if pattern.data_type == SnowflakeType::Varchar => {
            let log = site.context.log;
            let _column = log.rule(REGEXP_COLUMN_PATTERN);
            let pattern = guarded_pattern(&pattern.sql, "", log);
            return regexp_number(name, (&text, &pattern, false), rest, (construct, site));
        }
        (_, "REGEXP_REPLACE" | "REGEXP_SUBSTR") if pattern.data_type == SnowflakeType::Varchar => {
            return regexp_column(name, (&text, &pattern.sql), rest, (construct, site));
        }
        _ => return Err(refuse("an argument that must be a string literal")),
    };
    regexp_literal(name, (&text, &pattern_text), rest, (construct, site))
}

fn needs_span(name: &str, emitted: &[Emitted], computed: bool) -> bool {
    match (name, emitted) {
        ("REGEXP_REPLACE", [_, position, options @ ..]) => {
            computed
                || matches!(&position.literal, Some(Literal::Number(n)) if n != "1")
                || matches!(options.first().and_then(|o| o.literal.as_ref()), Some(Literal::Number(n)) if positive_integer(n) && n != "1")
        }
        ("REGEXP_INSTR", [_, occurrence, ..]) => {
            computed
                || matches!(&occurrence.literal, Some(Literal::Number(n)) if positive_integer(n) && n != "1")
        }
        ("REGEXP_INSTR", [_]) => computed,
        _ => false,
    }
}

fn regexp_literal(
    name: &str,
    (text, pattern_text): (&str, &str),
    rest: &[Value],
    (construct, site): (&Construct, Site<'_>),
) -> Result<Emitted, Refusal> {
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let log = site.context.log;
    let extracting = REGEXP_EXTRACTING_FUNCTIONS.contains(&name);
    let boundary = extracting || name == REGEXP_LIKE_NAME;
    let greedy_span;
    let pattern_text = if name == REGEXP_REPLACE_NAME
        && matches!(pattern_text.as_bytes(), [b'\\', a, b'.', b'*', b'?', b'\\', b] if a.is_ascii_punctuation() && b.is_ascii_punctuation())
    {
        greedy_span = greedy(pattern_text);
        &greedy_span
    } else {
        pattern_text
    };
    let plain_replace = name == REGEXP_REPLACE_NAME && rest.len() <= 1;
    let _posix = shared_pattern(pattern_text, (extracting, boundary), plain_replace)
        .map_err(|reason| refuse(&reason))?
        .then(|| log.rule(REGEXP_POSIX_SPACE));
    if matches!(name, "REGEXP_COUNT") {
        return regexp_number(name, (text, pattern_text, true), rest, (construct, site));
    }
    let pattern = string_literal(pattern_text, log);
    let mut emitted: Vec<Emitted> = Vec::with_capacity(rest.len());
    for argument in rest {
        emitted.push(convert_expression(argument, site)?);
    }
    if name == REGEXP_LIKE_NAME
        && let [flags] = emitted.as_slice()
        && flags.literal.is_none()
    {
        return regexp_like_parameters(text, &pattern, flags, (construct, site));
    }
    let computed = emitted.iter().any(|value| value.literal.is_none());
    if needs_span(name, &emitted, computed) {
        return regexp_span(name, (text, pattern_text), &emitted, (construct, site));
    }
    if computed && matches!(name, "REGEXP_SUBSTR" | "REGEXP_SUBSTR_ALL") {
        return regexp_substr_computed(name, (text, pattern_text), &emitted, (construct, site));
    }
    let replace = |replacement: &str, flags: &str| match pattern_text.is_empty() {
        true => format!("replace({text}, '', {replacement})"),
        false => format!("regexp_replace({text}, {pattern}, {replacement}, '{flags}')"),
    };
    if computed
        && name == REGEXP_REPLACE_NAME
        && let [replacement] = emitted.as_slice()
    {
        let replacement = checked_replacement(replacement, construct, site)?;
        return Ok(Emitted::new(
            replace(&replacement, "g"),
            SnowflakeType::Varchar,
        ));
    }
    let mut literals: Vec<String> = Vec::with_capacity(rest.len());
    for argument in emitted {
        match argument.literal {
            Some(Literal::Text(text) | Literal::Number(text)) => literals.push(text),
            None => return Err(refuse("a REGEXP argument other than a literal")),
        }
    }
    let literals: Vec<&str> = literals.iter().map(String::as_str).collect();
    let (sql, data_type) = match (name, literals.as_slice()) {
        ("REGEXP_LIKE", []) => (
            format!("regexp_full_match({text}, {pattern})"),
            SnowflakeType::Boolean,
        ),
        ("REGEXP_LIKE", [parameters]) => {
            let _parameters = log.rule(REGEXP_PARAMETERS);
            let flags = inline_flags(parameters)
                .ok_or_else(|| refuse("REGEXP_LIKE parameters other than c, i and s"))?;
            (
                format!(
                    "regexp_full_match({text}, {})",
                    string_literal(&format!("{flags}{pattern_text}"), log)
                ),
                SnowflakeType::Boolean,
            )
        }
        ("REGEXP_REPLACE", [replacement, options @ ..]) => {
            shared_replacement(replacement).map_err(|reason| refuse(&reason))?;
            let flags = match options {
                [] | ["1"] | ["1", "0"] | ["1", "0", "c"] => "g",
                ["1", "0", "i"] => "gi",
                ["1", "1"] | ["1", "1", "c"] => "",
                ["1", "1", "i"] => "i",
                _ => {
                    return Err(refuse(
                        "REGEXP_REPLACE from a position other than 1 or of an occurrence other than 1",
                    ));
                }
            };
            (
                replace(&string_literal(replacement, log), flags),
                SnowflakeType::Varchar,
            )
        }
        ("REGEXP_REPLACE", []) => (replace("''", "g"), SnowflakeType::Varchar),
        ("REGEXP_SUBSTR", options) => {
            let (occurrence, parameters, group) = match options {
                [] | ["1"] => ("1", "", None),
                ["1", occurrence] => (*occurrence, "", None),
                ["1", occurrence, parameters] => (*occurrence, *parameters, None),
                ["1", occurrence, parameters, group] => (*occurrence, *parameters, Some(*group)),
                _ => return Err(refuse("REGEXP_SUBSTR with these parameters")),
            };
            let extract = parameters.contains('e');
            let group = group.unwrap_or(if extract { "1" } else { "0" });
            let flags = extracting_flags(parameters)
                .ok_or_else(|| refuse("REGEXP_SUBSTR parameters other than c, e, i, m and s"))?;
            if !positive_integer(occurrence) || !group.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(refuse(
                    "REGEXP_SUBSTR with a non-literal occurrence or group",
                ));
            }
            let _parameters = (!flags.is_empty()).then(|| log.rule(REGEXP_PARAMETERS));
            (
                format!(
                    "regexp_extract_all({text}, {}, {group})[{occurrence}]",
                    string_literal(&format!("{flags}{}", greedy(pattern_text)), log)
                ),
                SnowflakeType::Varchar,
            )
        }
        ("REGEXP_SUBSTR_ALL", options) => {
            let (parameters, group) = match options {
                [] | ["1"] | ["1", "1"] => ("", None),
                ["1", "1", parameters] => (*parameters, None),
                ["1", "1", parameters, group] => (*parameters, Some(*group)),
                _ => return Err(refuse("REGEXP_SUBSTR_ALL with these parameters")),
            };
            let group = group.unwrap_or(if parameters.contains('e') { "1" } else { "0" });
            let flags = extracting_flags(parameters).ok_or_else(|| {
                refuse("REGEXP_SUBSTR_ALL parameters other than c, e, i, m and s")
            })?;
            if !group.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(refuse("REGEXP_SUBSTR_ALL with a non-literal group"));
            }
            let _parameters = (!flags.is_empty()).then(|| log.rule(REGEXP_PARAMETERS));
            (
                format!(
                    "CAST(to_json(regexp_extract_all({text}, {}, {group})) AS JSON)",
                    string_literal(&format!("{flags}{}", greedy(pattern_text)), log)
                ),
                SnowflakeType::SemiStructured,
            )
        }
        ("REGEXP_INSTR", options) => {
            let _counted = log.rule(REGEXP_COUNTING);
            let parameters = match options {
                [] | ["1"] | ["1", "1"] | ["1", "1", "0"] => "",
                ["1", "1", "0", parameters] => *parameters,
                _ => return Err(refuse("REGEXP_INSTR with these parameters")),
            };
            let flags = inline_flags(parameters)
                .ok_or_else(|| refuse("REGEXP_INSTR parameters other than c, i and s"))?;
            let read = format!("{flags}{}", greedy(pattern_text));
            let pattern = string_literal(&read, log);
            let prefixed = string_literal(&format!("^((?s:.*?))(?:{read})"), log);
            let empty = match read.as_bytes() {
                b"$" => "t = '' THEN 0".to_owned(),
                [c, b'*' | b'?'] if c.is_ascii_alphanumeric() => "t = '' THEN 0".to_owned(),
                _ => format!(
                    "{} THEN CAST(NULL AS BIGINT)",
                    empty_match_guard(name, &pattern, (construct, site))?
                ),
            };
            (
                format!(
                    "list_transform([{text}], lambda t: CASE WHEN {empty} \
                     WHEN t IS NULL THEN NULL WHEN regexp_matches(t, {pattern}) \
                     THEN length(regexp_extract(t, {prefixed}, 1)) + 1 ELSE 0 END)[1]"
                ),
                REGEXP_COUNT_TYPE,
            )
        }
        _ => return Err(refuse("a REGEXP function with these arguments")),
    };
    let sql = match data_type {
        REGEXP_COUNT_TYPE => cast(&sql, data_type, log).map_err(|reason| refuse(&reason))?,
        _ => sql,
    };
    Ok(Emitted::new(sql, data_type))
}

/// With a known pattern and start, neither a substring nor a runtime position check is needed.
fn count_from_start(
    text: &str,
    read: &str,
    (construct, site): (&Construct, Site<'_>),
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let pattern = string_literal(read, log);
    let guard = match read.as_bytes() {
        [c, b'*'] if c.is_ascii_alphanumeric() => String::new(),
        _ => format!(
            "WHEN {} THEN NULL ",
            empty_match_guard("REGEXP_COUNT", &pattern, (construct, site))?
        ),
    };
    let sql = format!(
        "list_transform([{text}], lambda t: CASE WHEN t IS NULL THEN NULL {guard}\
        ELSE len(regexp_extract_all(t, {pattern}, 0)) END)[1]"
    );
    let sql = cast(&sql, REGEXP_COUNT_TYPE, log).map_err(|reason| refuse(&reason))?;
    Ok(Emitted::new(sql, REGEXP_COUNT_TYPE))
}

/// Count non-overlapping matches from a character position, or locate the first column-pattern match.
fn regexp_number(
    name: &str,
    (text, pattern, literal): (&str, &str, bool),
    rest: &[Value],
    (construct, site): (&Construct, Site<'_>),
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _counted = log.rule(REGEXP_COUNTING);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let mut result_type = REGEXP_COUNT_TYPE;
    let mut computed_prefix = None;
    let (position, parameters, from_start) = match (name, rest) {
        (_, []) => ("1".to_owned(), String::new(), true),
        ("REGEXP_COUNT", [position] | [position, _]) => {
            let flags = match rest.get(1) {
                None => String::new(),
                Some(parameters) => {
                    let value = convert_expression(parameters, site)?;
                    if let Some(Literal::Text(flags)) = &value.literal {
                        extracting_flags(flags).ok_or_else(|| {
                            refuse("REGEXP_COUNT parameters other than c, i, m and s")
                        })?
                    } else {
                        let _parameters = log.rule(REGEXP_PARAMETERS);
                        computed_prefix = Some(parameter_prefix(&value, (construct, site))?);
                        String::new()
                    }
                }
            };
            let position = convert_expression(position, site)?;
            if !matches!(
                position.data_type,
                SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null
            ) {
                return Err(refuse("a REGEXP_COUNT position other than an integer"));
            }
            if let (
                SnowflakeType::Number { precision, .. },
                SnowflakeType::Number {
                    precision: minimum, ..
                },
            ) = (position.data_type, REGEXP_COUNT_TYPE)
            {
                result_type = SnowflakeType::Number {
                    precision: precision.max(minimum),
                    scale: 0,
                };
            }
            let first = matches!(position.literal, Some(Literal::Number(one)) if one == "1");
            (
                position.sql,
                flags,
                first && result_type == REGEXP_COUNT_TYPE,
            )
        }
        _ => return Err(refuse("a REGEXP function with these arguments")),
    };
    let pattern = if literal {
        if from_start && computed_prefix.is_none() {
            return count_from_start(
                text,
                &format!("{parameters}{}", greedy(pattern)),
                (construct, site),
            );
        }
        if pattern.contains(WORD_BOUNDARY) {
            return Err(refuse("a word boundary after a start position"));
        }
        string_literal(&greedy(pattern), log)
    } else {
        pattern.to_owned()
    };
    let empty = empty_match_guard(name, "r['q']", (construct, site))?;
    let result = if matches!(name, "REGEXP_COUNT") {
        let invalid = raised(&tagged_message(
            INVALID_PARAMETER_VALUE,
            &format!("{INVALID_PARAMETER_MESSAGE} Position must be positive"),
        ));
        format!(
            "WHEN r['p'] < 1 THEN CAST({invalid} AS BIGINT) \
             WHEN r['p'] = 1 AND regexp_full_match(r['q'], '[a-zA-Z0-9][*]') AND NOT contains(r['t'], left(r['q'], 1)) THEN length(r['t']) + 1 \
             WHEN {empty} THEN CAST(NULL AS BIGINT) \
             WHEN r['p'] > length(r['t']) THEN 0 \
             ELSE len(regexp_extract_all(substr(r['t'], CAST(least(r['p'], length(r['t'])) AS BIGINT)), r['q'], 0))"
        )
    } else {
        format!(
            "WHEN {empty} THEN CAST(NULL AS BIGINT) WHEN regexp_matches(r['t'], r['q']) THEN length(regexp_extract(r['t'], \
         '^((?s:.*?))(?:' || r['q'] || ')', 1)) + 1 ELSE 0"
        )
    };
    let prefix = computed_prefix.unwrap_or_else(|| format!("'{parameters}'"));
    let sql = format!(
        "list_transform([struct_pack(t := {text}, q := {prefix} || {pattern}, \
         p := {position})], lambda r: CASE \
         WHEN r['t'] IS NULL OR r['q'] IS NULL OR r['p'] IS NULL THEN NULL {result} END)[1]"
    );
    let sql = cast(&sql, result_type, log).map_err(|reason| refuse(&reason))?;
    Ok(Emitted::new(sql, result_type))
}

/// SUBSTR indexes one match; SUBSTR_ALL slices the same list from that occurrence onward.
fn regexp_substr_computed(
    name: &str,
    (text, pattern_text): (&str, &str),
    arguments: &[Emitted],
    (construct, site): (&Construct, Site<'_>),
) -> Result<Emitted, Refusal> {
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let log = site.context.log;
    let integer = |argument: Option<&Emitted>| match argument {
        None => Ok("1".to_owned()),
        Some(argument) => match argument.data_type {
            SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null => {
                Ok(argument.sql.clone())
            }
            other => Err(refuse(&format!(
                "a REGEXP_SUBSTR position, occurrence or group of {other}"
            ))),
        },
    };
    let position = integer(arguments.first())?;
    let occurrence = integer(arguments.get(1))?;
    let all = matches!(name, "REGEXP_SUBSTR_ALL");
    let mut prefix = String::new();
    let parameters = match arguments
        .get(PARAMETERS_INDEX)
        .map(|argument| &argument.literal)
    {
        None => String::new(),
        Some(Some(Literal::Text(parameters))) => parameters.clone(),
        Some(None) => {
            prefix = format!(
                "{} || ",
                parameter_prefix(&arguments[PARAMETERS_INDEX], (construct, site))?
            );
            String::new()
        }
        Some(_) => return Err(refuse("REGEXP_SUBSTR parameters other than a text literal")),
    };
    let flags = extracting_flags(&parameters)
        .ok_or_else(|| refuse("REGEXP_SUBSTR parameters other than c, e, i, m and s"))?;
    let group = match arguments.get(GROUP_INDEX) {
        Some(group) => integer(Some(group))?,
        None if parameters.contains('e') => "1".to_owned(),
        None => "0".to_owned(),
    };
    let starts_later = arguments.first().is_some_and(
        |position| !matches!(&position.literal, Some(Literal::Number(one)) if one == "1"),
    );
    if starts_later && pattern_text.contains(WORD_BOUNDARY) {
        return Err(refuse(
            "a word boundary after a start position, which no recording shows",
        ));
    }
    let _parameters =
        (!flags.is_empty() || !prefix.is_empty()).then(|| log.rule(REGEXP_PARAMETERS));
    let literal = string_literal(&format!("{flags}{}", greedy(pattern_text)), log);
    let pattern = format!("{prefix}{literal}");
    let groups = capture_groups(pattern_text);
    let slice = if all { ":" } else { "" };
    let extracted: Vec<String> = (0..=groups)
        .map(|index| {
            let matches = format!("regexp_extract_all(u, {pattern}, {index})[CAST(least(r['o'], length(u) + 2) AS BIGINT){slice}]");
            if all { format!("WHEN {index} THEN CAST(to_json({matches}) AS VARCHAR)") } else { format!("WHEN {index} THEN {matches}") }
        })
        .collect();
    let raise = |reason: &str| {
        raised(&tagged_message(
            INVALID_PARAMETER_VALUE,
            &format!("{INVALID_PARAMETER_MESSAGE} {reason}"),
        ))
    };
    let empty_match = empty_match_guard(name, &pattern, (construct, site))?;
    let guard = if all {
        empty_match
    } else {
        format!("CASE WHEN r['o'] = 1 AND r['g'] = 0 THEN FALSE ELSE {empty_match} END")
    };
    let past_end = if all { "'[]'" } else { "NULL" };
    let null_flags = if prefix.is_empty() {
        String::new()
    } else {
        format!(" OR ({pattern}) IS NULL")
    };
    let sql = format!(
        "list_transform([struct_pack(t := {text}, p := {position}, o := {occurrence}, \
             g := {group})], lambda r: CASE WHEN r['t'] IS NULL OR r['p'] IS NULL \
             OR r['o'] IS NULL OR r['g'] IS NULL{null_flags} THEN CAST(NULL AS VARCHAR) \
             WHEN {guard} THEN NULL \
             WHEN r['p'] < 1 THEN CAST({} AS VARCHAR) WHEN r['o'] < 1 THEN CAST({} AS VARCHAR) \
             WHEN r['g'] < 0 THEN CAST({} AS VARCHAR) WHEN r['g'] > {groups} THEN NULL \
             WHEN r['p'] > length(r['t']) + 1 THEN {past_end} \
             ELSE list_transform([substr(r['t'], CAST(least(r['p'], length(r['t']) + 1) AS BIGINT))], \
             lambda u: CASE CAST(least(r['g'], {}) AS BIGINT) {} ELSE NULL END)[1] END)[1]",
        raise("Position must be positive"),
        raise("Occurrence must be positive"),
        raise("Capture group must be non-negative"),
        groups + 1,
        extracted.join(" ")
    );
    if all {
        return Ok(Emitted::new(
            format!("CAST({sql} AS JSON)"),
            SnowflakeType::SemiStructured,
        ));
    }
    Ok(Emitted::new(sql, SnowflakeType::Varchar))
}

/// The capturing groups of a pattern `shared_pattern` accepted, which has no group modifiers.
fn capture_groups(pattern: &str) -> usize {
    let mut characters = pattern.chars().peekable();
    let (mut groups, mut in_bracket) = (0, false);
    while let Some(character) = characters.next() {
        match character {
            '\\' => {
                characters.next();
            }
            '[' if !in_bracket => {
                in_bracket = true;
                characters.next_if_eq(&'^');
                characters.next_if_eq(&']');
            }
            '[' if characters.peek() == Some(&':') => {
                while let Some(class) = characters.next() {
                    if class == ':' && characters.next_if_eq(&']').is_some() {
                        break;
                    }
                }
            }
            ']' => in_bracket = false,
            '(' if !in_bracket => groups += 1,
            _ => {}
        }
    }
    groups
}

/// A condition raising regexp_pattern_syntax where the pattern matches empty text; FALSE otherwise.
fn empty_match_guard(
    name: &str,
    pattern: &str,
    (construct, site): (&Construct, Site<'_>),
) -> Result<String, Refusal> {
    diverge(site.context, REGEXP_PATTERN_SYNTAX, construct)?;
    let raise = raised(&format!(
        "{REGEXP_PATTERN_SYNTAX}: {name} pattern matches empty text"
    ));
    Ok(format!(
        "if(regexp_matches('', {pattern}), CAST({raise} AS BOOLEAN), FALSE)"
    ))
}

/// RE2 inline flags for Snowflake's c, i and s parameters, the last of c and i winning.
fn inline_flags(parameters: &str) -> Option<String> {
    let mut insensitive = false;
    let mut dot_all = false;
    for parameter in parameters.chars() {
        match parameter {
            'c' => insensitive = false,
            'i' => insensitive = true,
            's' => dot_all = true,
            _ => return None,
        }
    }
    let flags: String = [(insensitive, 'i'), (dot_all, 's')]
        .iter()
        .filter(|(set, _)| *set)
        .map(|(_, flag)| *flag)
        .collect();
    Some(match flags.is_empty() {
        true => String::new(),
        false => format!("(?{flags})"),
    })
}

/// RE2 inline flags for REGEXP_SUBSTR's parameters: those of [`inline_flags`], e, and m for multi-line.
fn extracting_flags(parameters: &str) -> Option<String> {
    let flags = inline_flags(&parameters.replace(['e', 'm'], ""))?;
    Some(match (parameters.contains('m'), flags.strip_suffix(')')) {
        (false, _) => flags,
        (true, Some(open)) => format!("{open}m)"),
        (true, None) => "(?m)".to_owned(),
    })
}

fn positive_integer(text: &str) -> bool {
    !text.is_empty()
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && !text.trim_start_matches('0').is_empty()
}

/// A NUMBER operand of scale 0, as a BIGINT expression.
pub(crate) fn integer_operand(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let emitted = convert_expression(node, site)?;
    match emitted.data_type {
        SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null => {
            Ok(format!("CAST({} AS BIGINT)", emitted.sql))
        }
        other => Err(outside_conditions(
            construct.clone(),
            format!("a {other} position or length needs an implicit conversion"),
        )),
    }
}

/// The last case flag wins even when dot-all flags intervene.
fn parameter_prefix(
    flags: &Emitted,
    (construct, site): (&Construct, Site<'_>),
) -> Result<String, Refusal> {
    if !matches!(
        flags.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) {
        return Err(outside_conditions(
            construct.clone(),
            "non-text REGEXP parameters".to_owned(),
        ));
    }
    diverge(site.context, REGEXP_PATTERN_SYNTAX, construct)?;
    let invalid = raised(&format!(
        "{REGEXP_PATTERN_SYNTAX}: REGEXP parameters outside c, i and s"
    ));
    Ok(format!(
        "list_transform([CAST({} AS VARCHAR)], lambda opts: CASE WHEN opts IS NULL THEN NULL \
        WHEN regexp_full_match(opts, '[cis]*') THEN if(regexp_matches(opts, 'is*$'), '(?i)', '') || \
        if(contains(opts, 's'), '(?s)', '') ELSE CAST({invalid} AS VARCHAR) END)[1]",
        flags.sql
    ))
}

fn regexp_like_parameters(
    text: &str,
    pattern: &str,
    flags: &Emitted,
    (construct, site): (&Construct, Site<'_>),
) -> Result<Emitted, Refusal> {
    let _parameters = site.context.log.rule(REGEXP_PARAMETERS);
    let prefix = parameter_prefix(flags, (construct, site))?;
    Ok(Emitted::new(
        format!("regexp_full_match({text}, {prefix} || {pattern})"),
        SnowflakeType::Boolean,
    ))
}

/// Capture the prefix rather than searching for a group's text, which may occur earlier.
fn group_offset(pattern: &str, site: Site<'_>) -> Option<String> {
    if pattern.contains(['\\', '|', '*', '?', '{']) || pattern.contains(")+") {
        return None;
    }
    let mut offsets: Vec<String> = Vec::new();
    let mut open = None;
    for (at, c) in pattern.char_indices() {
        match c {
            '(' if open.is_some() => return None,
            '(' => open = Some(at),
            ')' => {
                let start = open.take()?;
                let prefix = |end| {
                    let (before, after) = pattern.split_at(end);
                    string_literal(&format!("^({before}){after}$"), site.context.log)
                };
                offsets.push(format!(
                    "WHEN {} THEN length(regexp_extract(m[o], if(r['e'] = 0, {}, {}), 1))",
                    offsets.len() + 1,
                    prefix(start),
                    prefix(at + 1)
                ));
            }
            _ => {}
        }
    }
    if open.is_some() || offsets.is_empty() || offsets.len() != capture_groups(pattern) {
        return None;
    }
    let invalid = raised(&format!(
        "{REGEXP_PATTERN_SYNTAX}: group outside the pattern's captures"
    ));
    Some(format!(
        "CASE r['g'] {} ELSE CAST({invalid} AS BIGINT) END",
        offsets.join(" ")
    ))
}

/// Count characters in gaps and earlier matches to locate a non-overlapping occurrence.
fn regexp_span(
    name: &str,
    (text, pattern): (&str, &str),
    args: &[Emitted],
    (construct, site): (&Construct, Site<'_>),
) -> Result<Emitted, Refusal> {
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let log = site.context.log;
    let (replacement, options) = match (name, args) {
        ("REGEXP_REPLACE", [value, rest @ ..]) => {
            let Some(Literal::Text(value)) = &value.literal else {
                return Err(refuse("a computed replacement with position options"));
            };
            if value.contains('\\') {
                return Err(refuse("a replacement escape with computed positions"));
            }
            (Some(string_literal(value, log)), rest)
        }
        _ => (None, args),
    };
    let mut group = None;
    let (numbers, flags) = match (replacement.is_some(), options) {
        (false, [_, _, _, flags, index]) if matches!(&flags.literal, Some(Literal::Text(s)) if matches!(s.as_str(), "e")) =>
        {
            group = Some(index);
            (&options[..options.len() - 2], "''".to_owned())
        }
        (true, [_, _, flags]) | (false, [_, _, _, flags]) => (
            &options[..options.len() - 1],
            parameter_prefix(flags, (construct, site))?,
        ),
        (_, [_] | [_, _]) | (false, [_, _, _]) => (options, "''".to_owned()),
        _ => return Err(refuse("a capture group with a computed REGEXP span")),
    };
    if numbers.iter().chain(group).any(|arg| {
        !matches!(
            arg.data_type,
            SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null
        )
    }) {
        return Err(refuse(
            "a REGEXP position, occurrence or return option other than an integer",
        ));
    }
    let position = &numbers[0].sql;
    let occurrence = numbers
        .get(1)
        .map_or(if replacement.is_some() { "0" } else { "1" }, |arg| {
            arg.sql.as_str()
        });
    let end = numbers.get(2).map_or("0", |arg| arg.sql.as_str());
    let (group_field, null_group, offset) = match group {
        Some(index) => (
            format!(", g := {}", index.sql),
            " OR r['g'] IS NULL",
            group_offset(pattern, site)
                .ok_or_else(|| refuse("REGEXP_INSTR needs flat, required capture groups"))?,
        ),
        None => (
            String::new(),
            "",
            "CAST(r['e'] AS BIGINT) * length(m[o])".to_owned(),
        ),
    };
    let pattern = string_literal(&greedy(pattern), log);
    let empty = empty_match_guard(name, "r['q']", (construct, site))?;
    let invalid = raised(&tagged_message(
        INVALID_PARAMETER_VALUE,
        INVALID_PARAMETER_MESSAGE,
    ));
    let (minimum, missing, matched, ty, sql_type) = match replacement {
        Some(value) => (
            0,
            "r['t']",
            format!(
                "CASE WHEN r['o'] = 0 THEN left(r['t'], p - 1) || regexp_replace(u, r['q'], {value}, 'g') ELSE left(r['t'], i - 1) || {value} || substr(r['t'], i + length(m[o])) END"
            ),
            SnowflakeType::Varchar,
            "VARCHAR",
        ),
        None => (1, "0", format!("i + {offset}"), REGEXP_COUNT_TYPE, "BIGINT"),
    };
    let sql = format!(
        "list_transform([struct_pack(t := {text}, q := {flags} || {pattern}, p := {position}, o := {occurrence}, e := {end}{group_field})], lambda r: CASE \
        WHEN r['t'] IS NULL OR r['q'] IS NULL OR r['p'] IS NULL OR r['o'] IS NULL OR r['e'] IS NULL{null_group} THEN NULL \
        WHEN r['p'] < 1 OR r['o'] < {minimum} OR r['e'] NOT IN (0,1) THEN CAST({invalid} AS {sql_type}) \
        WHEN {empty} THEN NULL WHEN r['p'] > length(r['t']) OR r['o'] > length(r['t']) THEN {missing} ELSE \
        list_transform([CAST(least(r['p'], length(r['t']) + 1) AS BIGINT)], lambda p: \
        list_transform([CAST(least(r['o'], length(r['t']) + 1) AS BIGINT)], lambda o: \
        list_transform([substr(r['t'], p)], lambda u: list_transform([regexp_extract_all(u, r['q'])], lambda m: \
        CASE WHEN o > len(m) THEN {missing} ELSE list_transform([p + length(array_to_string(regexp_split_to_array(u, r['q'])[1:o], '')) + \
        coalesce(length(array_to_string(m[1:o-1], '')), 0)], lambda i: {matched})[1] END)[1])[1])[1])[1] END)[1]"
    );
    if let SnowflakeType::Number { precision, scale } = ty {
        let _counted = log.rule(REGEXP_COUNTING);
        let precision =
            numbers
                .iter()
                .chain(group)
                .fold(precision, |width, arg| match arg.data_type {
                    SnowflakeType::Number { precision, .. } => width.max(precision),
                    _ => width,
                });
        let ty = SnowflakeType::Number { precision, scale };
        return Ok(Emitted::new(
            cast(&sql, ty, log).map_err(|reason| refuse(&reason))?,
            ty,
        ));
    }
    Ok(Emitted::new(sql, ty))
}

/// REGEXP_LIKE with a pattern from a column, raising for syntax no recording shows read alike.
fn regexp_like_column(
    text: &str,
    pattern: &str,
    rest: &[Value],
    (construct, site): (&Construct, Site<'_>),
) -> Result<Emitted, Refusal> {
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let log = site.context.log;
    let flags = match rest {
        [] => String::new(),
        [parameters] => {
            let _parameters = log.rule(REGEXP_PARAMETERS);
            let value = convert_expression(parameters, site)?;
            match value.literal {
                Some(Literal::Text(parameters)) => inline_flags(&parameters)
                    .ok_or_else(|| refuse("REGEXP_LIKE parameters other than c, i and s"))?,
                None => {
                    return regexp_like_parameters(
                        text,
                        &guarded_pattern(pattern, "", log),
                        &value,
                        (construct, site),
                    );
                }
                _ => return Err(refuse("a REGEXP argument other than a literal")),
            }
        }
        _ => return Err(refuse("REGEXP_LIKE takes two or three arguments")),
    };
    diverge(site.context, REGEXP_PATTERN_SYNTAX, construct)?;
    Ok(Emitted::new(
        format!(
            "regexp_full_match({text}, {})",
            guarded_pattern(pattern, &flags, log)
        ),
        SnowflakeType::Boolean,
    ))
}

/// A computed replacement may contain ordinary text and single-digit group references only.
fn checked_replacement(
    value: &Emitted,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    if !matches!(
        value.data_type,
        SnowflakeType::Varchar | SnowflakeType::Null
    ) {
        return Err(outside_conditions(
            construct.clone(),
            "a replacement other than text".to_owned(),
        ));
    }
    diverge(site.context, REGEXP_PATTERN_SYNTAX, construct)?;
    let error = raised(&format!(
        "{REGEXP_PATTERN_SYNTAX}: a replacement escape other than a group reference"
    ));
    Ok(format!(
        r"list_transform([CAST({} AS VARCHAR)], lambda repl: CASE WHEN repl IS NULL OR regexp_full_match(repl, '([^\\]|\\[0-9])*') THEN repl ELSE CAST({error} AS VARCHAR) END)[1]",
        value.sql
    ))
}

/// REGEXP_REPLACE and two-argument REGEXP_SUBSTR with a column pattern, checked as REGEXP_LIKE's is.
fn regexp_column(
    name: &str,
    (text, pattern): (&str, &str),
    rest: &[Value],
    (construct, site): (&Construct, Site<'_>),
) -> Result<Emitted, Refusal> {
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let log = site.context.log;
    let _rule = log.rule(REGEXP_COLUMN_PATTERN);
    let mut literals: Vec<String> = Vec::with_capacity(rest.len());
    let mut replacement_field = String::new();
    for argument in rest {
        let value = convert_expression(argument, site)?;
        match value.literal {
            Some(Literal::Text(text) | Literal::Number(text)) => literals.push(text),
            None if name == REGEXP_REPLACE_NAME && rest.len() == 1 => {
                replacement_field = format!(
                    ", replacement := {}",
                    checked_replacement(&value, construct, site)?
                );
            }
            None => return Err(refuse("a REGEXP argument other than a literal")),
        }
    }
    let literals: Vec<&str> = literals.iter().map(String::as_str).collect();
    let (call, flags) = match (name, literals.as_slice()) {
        ("REGEXP_REPLACE", []) if !replacement_field.is_empty() => (
            "regexp_replace(r['t'], r['q'], r['replacement'], 'g')".to_owned(),
            String::new(),
        ),
        ("REGEXP_REPLACE", []) => (
            "regexp_replace(r['t'], r['q'], '', 'g')".to_owned(),
            String::new(),
        ),
        ("REGEXP_REPLACE", [replacement]) => {
            shared_replacement(replacement).map_err(|reason| refuse(&reason))?;
            (
                format!(
                    "regexp_replace(r['t'], r['q'], {}, 'g')",
                    string_literal(replacement, log)
                ),
                String::new(),
            )
        }
        ("REGEXP_SUBSTR", options) => {
            let (occurrence, parameters, group) = match options {
                [] | ["1"] => ("1", "", None),
                ["1", occurrence] => (*occurrence, "", None),
                ["1", occurrence, parameters] => (*occurrence, *parameters, None),
                ["1", occurrence, parameters, group] => (*occurrence, *parameters, Some(*group)),
                _ => return Err(refuse("REGEXP_SUBSTR with these parameters")),
            };
            let group = group.unwrap_or(if parameters.contains('e') { "1" } else { "0" });
            let flags = extracting_flags(parameters)
                .ok_or_else(|| refuse("REGEXP_SUBSTR parameters other than c, e, i, m and s"))?;
            if !positive_integer(occurrence) || !group.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(refuse(
                    "REGEXP_SUBSTR with a non-literal occurrence or group",
                ));
            }
            let _parameters = (!flags.is_empty()).then(|| log.rule(REGEXP_PARAMETERS));
            (
                format!("regexp_extract_all(r['t'], r['q'], {group})[{occurrence}]"),
                flags,
            )
        }
        _ => {
            return Err(refuse(
                "a REGEXP function of a column pattern with these arguments",
            ));
        }
    };
    diverge(site.context, REGEXP_PATTERN_SYNTAX, construct)?;
    let empty = raised(&format!(
        "{REGEXP_PATTERN_SYNTAX}: a {name} pattern from a column matching empty text, whose \
         matches no recording shows"
    ));
    Ok(Emitted::new(
        format!(
            "list_transform([struct_pack(t := {text}, q := {}{replacement_field})], lambda r: CASE WHEN r['q'] IS NULL \
             THEN NULL WHEN regexp_matches('', r['q']) THEN CAST({empty} AS VARCHAR) ELSE {call} END)[1]",
            guarded_pattern(pattern, &flags, log)
        ),
        SnowflakeType::Varchar,
    ))
}

/// The value of a string literal argument.
fn text_literal(node: &Value, construct: &Construct, site: Site<'_>) -> Result<String, Refusal> {
    match convert_expression(node, site)?.literal {
        Some(Literal::Text(text)) => Ok(text),
        _ => Err(outside_conditions(
            construct.clone(),
            "an argument that must be a string literal".to_owned(),
        )),
    }
}

/// Checks a pattern Snowflake and RE2 read alike, as REGEXP_SUBSTR if `extracting`; true for a supported POSIX class.
fn shared_pattern(
    pattern: &str,
    (extracting, boundary): (bool, bool),
    plain_replace: bool,
) -> Result<bool, String> {
    let mut characters = pattern.chars().peekable();
    let mut previous_quantifier = false;
    let mut in_bracket = false;
    let mut posix = false;
    let mut previous = ' ';
    let mut lazy = false;
    while let Some(character) = characters.next() {
        let quantifier = matches!(character, '*' | '+' | '?' | '}');
        let follows_lazy = std::mem::take(&mut lazy);
        match character {
            '\\' => match characters.next() {
                Some(escaped) if REGEXP_SHORTHANDS.contains(escaped) => {}
                Some(escaped) if extracting && REGEXP_CONTROL_ESCAPES.contains(escaped) => {}
                Some(escaped) if escaped.is_ascii_punctuation() => {}
                Some(WORD_BOUNDARY_ESCAPE) if boundary && !in_bracket => {}
                Some(escaped) => return Err(format!("the regular expression escape \\{escaped}")),
                None => return Err("a pattern ending in a backslash".to_owned()),
            },
            '*' | '+' | '?' | '{' if follows_lazy && !in_bracket => {
                return Err("a quantifier directly after a lazy quantifier".to_owned());
            }
            '?' if previous_quantifier && extracting && previous != '}' => lazy = !in_bracket,
            '?' if previous_quantifier => {
                return Err("a lazy quantifier".to_owned());
            }
            '(' if characters.peek() == Some(&'?') => {
                return Err("a group modifier such as a lookaround".to_owned());
            }
            '[' if in_bracket && characters.peek() == Some(&':') => {
                let class: String = characters.by_ref().take(POSIX_SPACE_CLASS.len()).collect();
                if class != POSIX_SPACE_CLASS
                    && !(plain_replace
                        && matches!(class.as_str(), ":digit:]" | ":alpha:]" | ":punct:]"))
                {
                    return Err("an unsupported POSIX character class".to_owned());
                }
                posix = true;
            }
            '[' if !in_bracket => {
                in_bracket = true;
                if characters.peek() == Some(&'^') {
                    characters.next();
                }
                if characters.peek() == Some(&']') {
                    characters.next();
                }
            }
            ']' => in_bracket = false,
            _ => {}
        }
        previous_quantifier = quantifier && !(character == '?' && previous_quantifier);
        previous = character;
    }
    Ok(posix)
}

/// The pattern with `+?`, `*?` and `??` as the optional repetitions REGEXP_SUBSTR was recorded reading.
fn greedy(pattern: &str) -> String {
    let mut written = String::with_capacity(pattern.len());
    let mut characters = pattern.chars().peekable();
    let (mut previous_quantifier, mut in_bracket) = (false, false);
    while let Some(character) = characters.next() {
        if character == '[' && !in_bracket {
            written.push(character);
            written.extend(characters.next_if_eq(&'^'));
            written.extend(characters.next_if_eq(&']'));
            (in_bracket, previous_quantifier) = (true, false);
            continue;
        }
        if character == '[' && in_bracket && characters.peek() == Some(&':') {
            written.push(character);
            while let Some(class) = characters.next() {
                written.push(class);
                if class == ':' && characters.peek() == Some(&']') {
                    written.extend(characters.next());
                    break;
                }
            }
            continue;
        }
        if character == '?' && previous_quantifier && !in_bracket {
            if written.ends_with('+') {
                written.pop();
                written.push('*');
            }
            previous_quantifier = false;
            continue;
        }
        written.push(character);
        match character {
            '\\' => {
                written.extend(characters.next());
                previous_quantifier = false;
                continue;
            }
            '[' => in_bracket = true,
            ']' => in_bracket = false,
            _ => {}
        }
        previous_quantifier = !in_bracket && matches!(character, '*' | '+' | '?' | '}');
    }
    written
}

/// A doubled backslash writes one literal backslash in both engines.
fn shared_replacement(replacement: &str) -> Result<(), String> {
    let mut characters = replacement.chars();
    while let Some(character) = characters.next() {
        if character == '\\'
            && !characters
                .next()
                .is_some_and(|next| next == '\\' || next.is_ascii_digit())
        {
            return Err(
                "a replacement escape other than a backslash or group reference".to_owned(),
            );
        }
    }
    Ok(())
}

/// An ILIKE pattern with the long s as s; a letter whose folding no recording shows is refused.
fn folded_pattern(pattern: &str, construct: &Construct) -> Result<String, Refusal> {
    match pattern.chars().any(unfolded) {
        true => Err(outside_conditions(
            construct.clone(),
            "an ILIKE pattern holding a letter whose case folding no recording shows".to_owned(),
        )),
        false => Ok(pattern.replace(LONG_S, "s")),
    }
}

/// Whether `character` is a letter whose case folding no recording shows.
fn unfolded(character: char) -> bool {
    let point = u32::from(character);
    UNFOLDED_LETTERS
        .iter()
        .any(|(first, last)| (*first..=*last).contains(&point))
}

/// Refuses an ILIKE escape that folding or lower-casing the pattern could create or remove.
fn escape_kept(pattern: &str, escape: Option<char>, construct: &Construct) -> Result<(), Refusal> {
    let Some(escape) = escape else {
        return Ok(());
    };
    let folded = pattern.contains(LONG_S);
    let lowered = !pattern.is_ascii() && !escape.to_lowercase().eq([escape]);
    match folded || lowered {
        true => Err(outside_conditions(
            construct.clone(),
            "an ILIKE pattern with an ESCAPE that folding or lower-casing the pattern changes"
                .to_owned(),
        )),
        false => Ok(()),
    }
}

/// The SYSTEM$TYPEOF call `node` reads, if it is one.
pub(crate) fn system_typeof_call(node: &Value) -> Option<&Value> {
    let (kind, payload) = node_kind(node)?;
    (kind == FUNCTION_KIND && call_name(payload) == SYSTEM_TYPEOF_NAME).then_some(payload)
}

/// REGEXP_REPLACE(t, '\\[.*\\]$', '') of SYSTEM$TYPEOF text: the type name without its suffix.
pub(crate) fn stripped_type_name(
    (typed, pattern, replacement): (&Value, &Value, &Value),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(SYSTEM_TYPE_NAME);
    let construct = function_construct(SYSTEM_TYPEOF_NAME);
    let literal = |node: &Value| -> Result<Option<String>, Refusal> {
        Ok(match convert_expression(node, site)?.literal {
            Some(Literal::Text(text)) => Some(text),
            _ => None,
        })
    };
    if literal(pattern)?.as_deref() != Some(STORAGE_SUFFIX_PATTERN)
        || literal(replacement)?.as_deref() != Some("")
    {
        return Err(outside_conditions(
            construct,
            format!(
                "SYSTEM$TYPEOF other than with its storage suffix removed by REGEXP_REPLACE(..., \
                 '{STORAGE_SUFFIX_PATTERN}', '')"
            ),
        ));
    }
    let named = match system_typeof_call(typed) {
        Some(call) => {
            let payload = payload_object(call, &construct)?;
            require_understood(payload, &["name", "args"], &construct)?;
            let [operand] = list(payload, "args") else {
                return Err(outside_conditions(
                    construct,
                    "SYSTEM$TYPEOF with these arguments".to_owned(),
                ));
            };
            return type_name(operand, true, site);
        }
        None => convert_expression(typed, site.suffix_free(true))?,
    };
    Ok(Emitted {
        sql: format!(
            "regexp_replace({}, {}, '')",
            named.sql,
            string_literal(STORAGE_SUFFIX_PATTERN, site.context.log)
        ),
        suffixed: false,
        ..named
    })
}

/// Whether `node` reads a column of SYSTEM$TYPEOF text whose storage suffix is still on.
pub(crate) fn suffixed_column(node: &Value, site: Site<'_>) -> bool {
    let Some(("column", column)) = node_kind(node) else {
        return false;
    };
    let qualifier = column.get("table").and_then(identifier_name);
    let log = site.context.log;
    let _muted = log.muted();
    column
        .get("name")
        .and_then(identifier_name)
        .is_some_and(|name| {
            resolve(site.scope, qualifier.as_deref(), &name, log).is_ok_and(|read| read.suffixed)
        })
}

/// Whether `node` is `x ILIKE NULL`, the predicate with a NULL operand Snowflake was recorded typing.
fn null_pattern(node: &Value) -> bool {
    node_kind(node).is_some_and(|(kind, payload)| {
        kind == ILIKE_KIND
            && payload.get("quantifier").is_none_or(Value::is_null)
            && payload
                .get("right")
                .and_then(node_kind)
                .is_some_and(|(right, _)| right == NULL_KIND)
    })
}

/// Whether `node` holds an aggregate of the query it sits in: windows, whose rows stay apart, and subqueries, which aggregate their own rows, are not searched.
pub(crate) fn holds_aggregate(node: &Value) -> bool {
    if let Some((kind, payload)) = node_kind(node) {
        if UNAGGREGATING_KINDS.contains(&kind) {
            return false;
        }
        if AGGREGATE_NODE_KINDS.contains(&kind)
            || (kind == FUNCTION_KIND && {
                let name = call_name(payload);
                is_named_aggregate(&name) || is_statistic(&name)
            })
        {
            return true;
        }
    }
    match node {
        Value::Object(object) => object.values().any(holds_aggregate),
        Value::Array(items) => items.iter().any(holds_aggregate),
        _ => false,
    }
}

/// A positive integer literal has a known magnitude, unlike a column with the same precision.
fn integer_suffix(operand: &Value) -> Option<&'static str> {
    let text = operand.pointer("/literal/value")?.as_str()?;
    let Ok(digits) = literal_digits(text) else {
        return None;
    };
    let Ok(value) = digits.parse::<i64>() else {
        return None;
    };
    if value <= i64::from(i8::MAX) {
        Some("[SB1]")
    } else if value <= i64::from(i16::MAX) {
        Some("[SB2]")
    } else if value > i64::from(i32::MAX) {
        Some("[SB8]")
    } else {
        None
    }
}

/// SYSTEM$TYPEOF with recorded storage suffixes; other suffixes must be stripped before reading the result.
pub(crate) fn type_name(
    operand: &Value,
    strip_suffix: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(SYSTEM_TYPE_NAME);
    let construct = function_construct(SYSTEM_TYPEOF_NAME);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let aggregated = holds_aggregate(operand);
    if aggregated && !site.placement.aggregates {
        return Err(refuse(
            "SYSTEM$TYPEOF of an aggregate where none may appear".to_owned(),
        ));
    }
    let (data_type, varchar_name) = match convert_expression(operand, site) {
        Ok(converted) => (converted.data_type, converted.varchar_name),
        Err(refusal) => (result_type(operand).ok_or(refusal)?, None),
    };
    let widened = node_kind(operand).is_some_and(|(kind, call)| {
        kind == FUNCTION_KIND && WIDENING_DATE_ADDS.contains(&call_name(call).as_str())
    }) && matches!(data_type, SnowflakeType::TimestampNtz { precision } | SnowflakeType::TimestampLtz { precision } | SnowflakeType::TimestampTz { precision } if precision < 9);
    let null_operand = node_kind(operand)
        .and_then(|(_, payload)| payload.as_object())
        .is_some_and(|payload| {
            payload
                .values()
                .any(|child| node_kind(child).is_some_and(|(kind, _)| kind == NULL_KIND))
        });
    let mut name = match data_type {
        SnowflakeType::Varchar | SnowflakeType::Boolean if null_pattern(operand) => {
            SnowflakeType::Null.to_string()
        }
        SnowflakeType::Varchar => varchar_name.ok_or_else(|| {
            refuse("SYSTEM$TYPEOF of VARCHAR, whose length or kind is not tracked".to_owned())
        })?,
        SnowflakeType::SemiStructured => {
            return Err(refuse(format!(
                "SYSTEM$TYPEOF of {data_type}, whose length or kind is not tracked"
            )));
        }
        _ if widened => {
            return Err(refuse(format!(
                "SYSTEM$TYPEOF of DATEADD of a {data_type}, which Snowflake was recorded widening \
                 to nanoseconds"
            )));
        }
        SnowflakeType::Boolean if null_operand => {
            return Err(refuse(
                "SYSTEM$TYPEOF of a predicate other than ILIKE with a NULL operand, which \
                 Snowflake was recorded typing NULL for ILIKE"
                    .to_owned(),
            ));
        }
        _ => data_type.to_string(),
    };
    let statistic = node_kind(operand).is_some_and(|(kind, payload)| {
        matches!(kind, FUNCTION_KIND | AGGREGATE_CALL_KIND) && is_statistic(&call_name(payload))
    });
    let clock = operand.get("function").map(call_name).filter(|name| {
        !site.context.options.overrides.contains_key(name)
            && !site.context.schema.functions.contains_key(name)
    });
    let suffix = match data_type {
        SnowflakeType::Date if clock.as_deref() == Some("CURRENT_DATE") => Some("[SB4]"),
        SnowflakeType::TimestampLtz { precision: 9 }
            if clock.as_deref() == Some("CURRENT_TIMESTAMP") =>
        {
            Some("[SB16]")
        }
        SnowflakeType::Time { precision: 9 } if operand.pointer("/cast/this/column").is_some() => {
            Some("[SB8]")
        }
        SnowflakeType::Number { .. }
            if operand.pointer("/sub/right/null").is_some()
                && operand.pointer("/sub/left/column").is_some() =>
        {
            Some("[SB1]")
        }
        SnowflakeType::Varchar | SnowflakeType::Null => Some("[LOB]"),
        SnowflakeType::Float if !aggregated || statistic => Some("[DOUBLE]"),
        SnowflakeType::Number { scale: 0, .. } if !statistic => integer_suffix(operand),
        SnowflakeType::Number {
            precision: MAX_PRECISION,
            ..
        } if statistic => Some("[SB16]"),
        _ => None,
    };
    if !strip_suffix && let Some(suffix) = suffix {
        name.push_str(suffix);
    }
    let text = string_literal(&name, log);
    let sql = match aggregated {
        true => format!("(CASE WHEN count(*) >= 0 THEN {text} END)"),
        false if data_type == SnowflakeType::Null => format!("CAST({text} AS VARCHAR)"),
        false => text,
    };
    Ok(Emitted {
        suffixed: !strip_suffix && suffix.is_none(),
        ..Emitted::new(sql, SnowflakeType::Varchar)
    })
}
