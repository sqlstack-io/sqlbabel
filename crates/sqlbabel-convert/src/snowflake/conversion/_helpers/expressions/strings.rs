//! UPPER, LOWER, INITCAP, TRIM, CHR, HEX_ENCODE and concatenation.

use crate::snowflake::conversion::_helpers::support::steps::varchar_of_variant;
use serde_json::Value;
use sqlbabel_blocks::blocks::main::full_case_lower::full_case_lower;
use sqlbabel_blocks::blocks::main::full_case_upper::full_case_upper;
use sqlbabel_blocks::blocks::main::null_propagating_concat::null_propagating_concat;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::floats::main::float_to_text::float_to_text;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_blocks::steps::constants::{
    CODE_POINT_ID, CONCAT_TEXT_ID, EDIT_DISTANCE_ID, HEX_TEXT_ID,
};
use sqlbabel_blocks::steps::main::marked::marked;
use sqlbabel_blocks::text::constants::TEXT_SIMILARITY;
use sqlbabel_blocks::text::constants::{
    HEX_LOWER_CASE, HEX_UPPER_CASE, INITCAP_DEFAULT_DELIMITERS, INITCAP_TEXT,
};
use sqlbabel_blocks::text::main::base64_bytes::base64_bytes;
use sqlbabel_blocks::text::main::bytes_substring::bytes_substring;
use sqlbabel_blocks::text::main::bytes_text::bytes_text;
use sqlbabel_blocks::text::main::character_edit_distance::character_edit_distance;
use sqlbabel_blocks::text::main::character_similarity::character_similarity;
use sqlbabel_blocks::text::main::hex_decoded_text::hex_decoded_text;
use sqlbabel_blocks::text::main::title_case::title_case;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{
    ARGUMENT_OUT_OF_RANGE, HEX_DECODE_FAILED, INVALID_PARAMETER_VALUE,
};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::{
    number_literal_text, number_text,
};
use crate::snowflake::conversion::_helpers::expressions::encodings::binary_digits;
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::structured::plain_cast;
use crate::snowflake::conversion::_helpers::expressions::text_functions::integer_operand;
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    field, function_construct, integer_literal, list, node_construct, node_kind, payload_object,
    require_understood,
};
use crate::snowflake::conversion::constants::{
    BASE64_BINARY, BASE64_DECODER, CASE_MAPPING, CONCAT, CONCAT_WS, EDIT_DISTANCE,
    HEX_DECODE_MESSAGE, JARO_WINKLER, LITERAL_KIND, NULL_KIND, SHA2_DEFAULT_BITS, TEXT_AFFIX,
    TEXT_CHR, TEXT_CONTAINS, TEXT_HEX, TEXT_HEX_DECODE, TEXT_INITCAP, TEXT_MD5,
    TEXT_POSITION_LIMIT, TEXT_REPEAT, TEXT_SHA2, TRIM, TRYING_HEX_DECODE, VARIANT_TO_VARCHAR,
};

/// What TRIM removes without a character list: spaces only, as in Snowflake.
const SPACE_ONLY: &str = "' '";

/// A VARCHAR (or NULL) operand's SQL.
pub(crate) fn text_operand(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    as_text(convert_expression(node, site)?, construct, site)
}

pub(super) fn as_text(
    emitted: Emitted,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    match emitted.data_type {
        SnowflakeType::Varchar | SnowflakeType::Null => Ok(emitted.sql),
        SnowflakeType::Date => Ok(format!("CAST({} AS VARCHAR)", emitted.sql)),
        SnowflakeType::SemiStructured if !emitted.is_variant_held() => {
            variant_as_text(&emitted, site)
        }
        other => Err(outside_conditions(
            construct.clone(),
            format!("a {other} operand needs an implicit conversion to text"),
        )),
    }
}

/// Map each byte to one private-use character so offsets always count whole bytes.
pub(super) fn sequence(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<(String, bool), Refusal> {
    let value = convert_expression(node, site)?;
    if value.data_type == SnowflakeType::Binary {
        Ok((
            format!(
                "array_to_string(list_transform(regexp_extract_all(hex({}), '..'), lambda b: chr(57344 + CAST('0x' || b AS INTEGER))), '')",
                value.sql
            ),
            true,
        ))
    } else {
        Ok((as_text(value, construct, site)?, false))
    }
}

pub(super) fn same_sequence(
    node: &Value,
    binary: bool,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let (sql, other) = sequence(node, construct, site)?;
    if binary != other {
        return Err(outside_conditions(
            construct.clone(),
            "mixed binary and text operands".to_owned(),
        ));
    }
    Ok(sql)
}

pub(super) fn sequence_result(sql: String, binary: bool) -> Emitted {
    if binary {
        Emitted::new(
            format!(
                "unhex(array_to_string(list_transform(regexp_extract_all({sql}, '.'), lambda c: lpad(hex(unicode(c) - 57344), 2, '0')), ''))"
            ),
            SnowflakeType::Binary,
        )
    } else {
        Emitted::new(sql, SnowflakeType::Varchar)
    }
}

/// A JSON-held VARIANT where text is expected, read as `::VARCHAR` reads it.
fn variant_as_text(emitted: &Emitted, site: Site<'_>) -> Result<String, Refusal> {
    let _rule = site.context.log.rule(VARIANT_TO_VARCHAR);
    diverge(site.context, JSON_FIDELITY, &node_construct("cast"))?;
    varchar_of_variant(&emitted.sql, &node_construct("cast"), site.context.log)
}

/// STARTSWITH or ENDSWITH on VARCHAR operands.
pub(crate) fn text_affix(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let _rule = site.context.log.rule(TEXT_AFFIX);
    let payload = payload_object(payload, &construct)?;
    require_understood(
        payload,
        &["this", "expression", "original_name"],
        &construct,
    )?;
    let text = text_operand(field(payload, "this", &construct)?, &construct, site)?;
    let affix = text_operand(field(payload, "expression", &construct)?, &construct, site)?;
    let function = match kind {
        "starts_with" => "starts_with",
        _ => "suffix",
    };
    Ok(Emitted::new(
        format!("{function}({text}, {affix})"),
        SnowflakeType::Boolean,
    ))
}

/// CONTAINS of VARCHAR operands, compared bytewise.
pub(crate) fn text_contains(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_CONTAINS);
    let [text, part] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "CONTAINS takes two arguments".to_owned(),
        ));
    };
    let text = text_operand(text, construct, site)?;
    let part = text_operand(part, construct, site)?;
    Ok(Emitted::new(
        format!("contains({text}, {part})"),
        SnowflakeType::Boolean,
    ))
}

/// MD5(text): the lower-case hex MD5 digest of the text's UTF-8 bytes.
pub(crate) fn text_md5(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_MD5);
    let [text] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "MD5 takes one argument".to_owned(),
        ));
    };
    let text = text_operand(text, construct, site)?;
    Ok(Emitted::new(format!("md5({text})"), SnowflakeType::Varchar))
}

/// JAROWINKLER_SIMILARITY(a, b): Jaro-Winkler similarity of the characters ignoring case, 0 to 100.
pub(crate) fn jaro_winkler(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(JARO_WINKLER);
    let [left, right] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "JAROWINKLER_SIMILARITY takes two arguments".to_owned(),
        ));
    };
    let left = text_operand(left, construct, site)?;
    let right = text_operand(right, construct, site)?;
    diverge(site.context, TEXT_SIMILARITY, construct)?;
    Ok(Emitted::new(
        character_similarity(&left, &right, site.context.log),
        SnowflakeType::Number {
            precision: 4,
            scale: 0,
        },
    ))
}

/// EDITDISTANCE(a, b): Levenshtein distance in characters, as Snowflake's NUMBER(9,0).
pub(crate) fn edit_distance(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(EDIT_DISTANCE);
    let [left, right, rest @ ..] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "EDITDISTANCE needs two strings".to_owned(),
        ));
    };
    let left = text_operand(left, construct, site)?;
    let right = text_operand(right, construct, site)?;
    let sql = match rest {
        [] => marked(EDIT_DISTANCE_ID, &[&left, &right], &[], site.context.log)
            .map_err(|reason| outside_conditions(construct.clone(), reason))?,
        [limit] => {
            let distance = character_edit_distance(&left, &right, site.context.log);
            let limit = convert_expression(limit, site)?;
            if !matches!(
                limit.data_type,
                SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null
            ) {
                return Err(outside_conditions(
                    construct.clone(),
                    "EDITDISTANCE requires a whole maximum".to_owned(),
                ));
            }
            format!(
                "CAST(list_transform([row({distance}, {})], lambda p: CASE WHEN p[1] IS NOT NULL AND p[2] IS NOT NULL THEN least(p[1], greatest(0, p[2])) END)[1] AS DECIMAL(9,0))",
                limit.sql
            )
        }
        _ => {
            return Err(outside_conditions(
                construct.clone(),
                "EDITDISTANCE takes at most three arguments".to_owned(),
            ));
        }
    };
    Ok(Emitted::new(
        sql,
        SnowflakeType::Number {
            precision: 9,
            scale: 0,
        },
    ))
}

/// `trim`, `ltrim` or `rtrim`; without characters only spaces are removed.
pub(crate) fn trim_call(function: &str, text: &str, characters: Option<&str>) -> String {
    format!("{function}({text}, {})", characters.unwrap_or(SPACE_ONLY))
}

/// UPPER and LOWER with full Unicode case mapping.
pub(crate) fn case_mapping(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let log = site.context.log;
    let _rule = log.rule(CASE_MAPPING);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this"], &construct)?;
    let input = field(payload, "this", &construct)?;
    let inner = if matches!(kind, "upper")
        && let Some(collated) = input.get("collation").and_then(Value::as_object)
        && matches!(
            collated.get("collation").and_then(Value::as_str),
            Some("tr")
        )
        && matches!(collated.get("quoted"), Some(Value::Bool(true)))
    {
        require_understood(
            collated,
            &["this", "collation", "quoted", "double_quoted"],
            &construct,
        )?;
        let text = text_operand(field(collated, "this", &construct)?, &construct, site)?;
        format!("replace({text}, 'i', 'İ')")
    } else {
        text_operand(input, &construct, site)?
    };
    let sql = match kind {
        "upper" => full_case_upper(&inner, log),
        _ => full_case_lower(&inner, log),
    };
    Ok(Emitted::new(sql, SnowflakeType::Varchar))
}

/// A direct COLLATION read observes the declared locale even on a NULL value.
pub(super) fn collation(
    input: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(CASE_MAPPING);
    if let Some([text, spec]) = super::temporal_functions::builtin(input, "COLLATE", site)
        && let Some(Literal::Text(locale)) = convert_expression(spec, site)?.literal
        && matches!(locale.as_str(), "de" | "de-ci" | "en")
        && text.get("column").is_some()
        && convert_expression(text, site)?.data_type == SnowflakeType::Varchar
    {
        return Ok(Emitted::new(
            string_literal(&locale, site.context.log),
            SnowflakeType::Varchar,
        ));
    }
    Err(outside_conditions(
        construct.clone(),
        "COLLATION needs a text column with a recorded literal locale".to_owned(),
    ))
}

fn english<'a>(input: &'a Value, site: Site<'_>) -> Option<(&'a Value, &'a str)> {
    let node = input.pointer("/paren/this").unwrap_or(input);
    let (text, locale) =
        if let Some([text, spec]) = super::temporal_functions::builtin(node, "COLLATE", site) {
            (text, spec.pointer("/literal/value")?.as_str()?)
        } else {
            let fields = node.get("collation")?.as_object()?;
            if !super::super::support::tree::unexpected_fields(
                fields,
                &["this", "collation", "quoted", "double_quoted"],
            )
            .is_empty()
            {
                return None;
            }
            (fields.get("this")?, fields.get("collation")?.as_str()?)
        };
    matches!(locale, "en" | "en-ci" | "en-ci-rtrim").then_some((text, locale))
}

/// A returned string retains its spelling. Do not erase a collation another clause could use.
pub(crate) fn returned_collation(
    input: &Value,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    use crate::snowflake::conversion::_helpers::support::tree::{
        column, identifier_name, unexpected_fields,
    };
    let (text, _) = english(input, site)?;
    let select = site.context.locator.tree().get("select")?.as_object()?;
    let [item] = list(select, "expressions") else {
        return None;
    };
    if !std::ptr::eq(input, item.pointer("/alias/this")?)
        || !unexpected_fields(select, &["expressions", "from", "order_by", "with"]).is_empty()
    {
        return None;
    }
    if let Some(order) = select.get("order_by").and_then(Value::as_object) {
        let alias = identifier_name(item.pointer("/alias/alias")?)?;
        for key in list(order, "expressions") {
            if column(key.get("this")?)? == alias {
                return None;
            }
        }
    }
    let _rule = site.context.log.rule(CASE_MAPPING);
    Some(english_text(text, site))
}

fn english_text(input: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let value = convert_expression(input, site)?;
    if value.data_type != SnowflakeType::Varchar {
        return Err(outside_conditions(
            function_construct("COLLATE"),
            "expected VARCHAR operands".to_owned(),
        ));
    }
    Ok(value)
}

/// Compare whole words before breaking ties by case, with lowercase first.
pub(super) fn english_keys(
    left: &Value,
    right: &Value,
    site: Site<'_>,
) -> Option<Result<(Emitted, Emitted), Refusal>> {
    let (text, locale) = english(left, site)?;
    let _rule = site.context.log.rule(CASE_MAPPING);
    let key = |value| {
        let operand = english_text(value, site)?;
        let (pattern, sql) = match locale {
            "en" => (
                "[a-zA-Z]*",
                "lower(x) || '!' || regexp_replace(x, '[A-Z]', '~', 'g')",
            ),
            "en-ci-rtrim" => ("[a-zA-Z ]*", "lower(rtrim(x, ' '))"),
            _ => ("[a-zA-Z ]*", "lower(x)"),
        };
        let error = raised("English comparison requires simple ASCII text");
        Ok(Emitted::new(
            format!(
                "list_transform([{}], lambda x: CASE WHEN x IS NULL THEN NULL WHEN regexp_full_match(x, '{pattern}') THEN {sql} ELSE {error} END)[1]",
                operand.sql
            ),
            SnowflakeType::Varchar,
        ))
    };
    Some(key(text).and_then(|a| key(right).map(|b| (a, b))))
}

/// TRIM, with an optional side and character list.
pub(crate) fn trim(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("trim");
    let _rule = site.context.log.rule(TRIM);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "characters", "position"], &construct)?;
    let function = match payload.get("position").and_then(Value::as_str) {
        Some("Both") | None => "trim",
        Some("Leading") => "ltrim",
        Some("Trailing") => "rtrim",
        Some(other) => {
            return Err(missing(construct, format!("TRIM position {other}")));
        }
    };
    let text = text_operand(field(payload, "this", &construct)?, &construct, site)?;
    let characters = match payload.get("characters").filter(|value| !value.is_null()) {
        Some(characters) => Some(text_operand(characters, &construct, site)?),
        None => None,
    };
    Ok(Emitted::new(
        trim_call(function, &text, characters.as_deref()),
        SnowflakeType::Varchar,
    ))
}

/// `||`.
pub(crate) fn concat_operator(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("concat");
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["left", "right"], &construct)?;
    let parts = [
        field(payload, "left", &construct)?,
        field(payload, "right", &construct)?,
    ];
    for mut part in parts {
        while let Some(inner) = part.pointer("/paren/this") {
            part = inner;
        }
        let rejected = match node_kind(part) {
            Some(("eq" | "neq" | "lt" | "lte" | "gt" | "gte", _)) => true,
            Some(("is_null", test)) => test.get("not") == Some(&Value::Bool(false)),
            _ => false,
        };
        if rejected {
            return Err(outside_conditions(
                construct,
                "a comparison or IS NULL result used directly with ||".to_owned(),
            ));
        }
    }
    concatenate(&parts, &construct, site)
}

/// CONCAT_WS: the parts joined by the separator, NULL when the separator or any part is NULL.
pub(crate) fn concatenate_with_separator(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(CONCAT_WS);
    let [separator, first, rest @ ..] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "CONCAT_WS without a part to join".to_owned(),
        ));
    };
    let mut interleaved: Vec<Value> = vec![first.clone()];
    for part in rest {
        interleaved.push(separator.clone());
        interleaved.push(part.clone());
    }
    if rest.is_empty() {
        interleaved.push(separator.clone());
        let texts = operand_texts(&interleaved, construct, site)?;
        return Ok(Emitted::new(
            format!("CAST({} AS VARCHAR)", texts[0]),
            SnowflakeType::Varchar,
        ));
    }
    let values = interleaved
        .iter()
        .map(|part| convert_expression(part, site))
        .collect::<Result<Vec<_>, _>>()?;
    if values.iter().all(|v| v.data_type == SnowflakeType::Binary) {
        let bytes = values.into_iter().map(|v| v.sql).collect::<Vec<_>>();
        return Ok(Emitted::new(
            null_propagating_concat(&bytes, site.context.log),
            SnowflakeType::Binary,
        ));
    }
    let texts = values
        .iter()
        .map(|v| emitted_text(v, construct, site))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Emitted::new(
        format!(
            "CAST({} AS VARCHAR)",
            null_propagating_concat(&texts, site.context.log)
        ),
        SnowflakeType::Varchar,
    ))
}

/// Text from VARCHAR, NUMBER, FLOAT, BOOLEAN or DATE operands, formatted as Snowflake formats them.
pub(crate) fn concatenate(
    parts: &[&Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(CONCAT);
    let emitted = parts
        .iter()
        .map(|part| convert_expression(part, site))
        .collect::<Result<Vec<Emitted>, Refusal>>()?;
    if !emitted.is_empty() && emitted.iter().all(|v| v.data_type == SnowflakeType::Binary) {
        let bytes = emitted.into_iter().map(|v| v.sql).collect::<Vec<_>>();
        return Ok(Emitted::new(
            null_propagating_concat(&bytes, site.context.log),
            SnowflakeType::Binary,
        ));
    }
    let mut folded = String::new();
    for part in &emitted {
        match &part.literal {
            Some(Literal::Text(text)) => folded.push_str(text),
            _ => {
                let mut texts: Vec<String> = Vec::with_capacity(emitted.len());
                for part in &emitted {
                    texts.push(emitted_text(part, construct, site)?);
                }
                let sql = match texts.as_slice() {
                    [left, right] => marked(CONCAT_TEXT_ID, &[left, right], &[], site.context.log)
                        .map_err(|reason| outside_conditions(construct.clone(), reason))?,
                    _ => null_propagating_concat(&texts, site.context.log),
                };
                return Ok(Emitted::new(sql, SnowflakeType::Varchar));
            }
        }
    }
    let width = parts
        .iter()
        .zip(&emitted)
        .all(|(node, part)| node.get(LITERAL_KIND).is_some() && part.varchar_name.is_some())
        .then(|| format!("VARCHAR({})", folded.len()));
    Ok(Emitted {
        varchar_name: width,
        ..text_constant(folded, site)
    })
}

/// A constant text, carried as a literal so arguments that must be literals accept it.
fn text_constant(text: String, site: Site<'_>) -> Emitted {
    Emitted {
        literal: Some(Literal::Text(text.clone())),
        ..Emitted::new(
            string_literal(&text, site.context.log),
            SnowflakeType::Varchar,
        )
    }
}

/// Each operand as text: VARCHAR as it is, others as Snowflake's `::VARCHAR` writes them.
fn operand_texts(
    parts: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Vec<String>, Refusal> {
    let mut texts: Vec<String> = Vec::with_capacity(parts.len());
    for part in parts {
        texts.push(emitted_text(
            &convert_expression(part, site)?,
            construct,
            site,
        )?);
    }
    Ok(texts)
}

/// An operand as text: VARCHAR as it is, others as Snowflake's `::VARCHAR` writes them.
fn emitted_text(
    emitted: &Emitted,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    match emitted.data_type {
        SnowflakeType::Varchar | SnowflakeType::Null => Ok(emitted.sql.clone()),
        SnowflakeType::Number { .. } => {
            number_text(&emitted.sql, emitted.data_type, site.context.log)
                .map_err(|reason| outside_conditions(construct.clone(), reason))
        }
        SnowflakeType::Boolean | SnowflakeType::Date => {
            Ok(format!("CAST({} AS VARCHAR)", emitted.sql))
        }
        SnowflakeType::Float => Ok(float_to_text(&emitted.sql, site.context.log)),
        SnowflakeType::SemiStructured if !emitted.is_variant_held() => {
            variant_as_text(emitted, site)
        }
        other => Err(outside_conditions(
            construct.clone(),
            format!("concatenating {other} needs Snowflake's text formatting for it"),
        )),
    }
}

/// INITCAP(s) and INITCAP(s, delimiters) with literal delimiters among space, `_` and `-`.
pub(crate) fn initcap(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_INITCAP);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let (text, delimiters) = match arguments {
        [text] => (text, INITCAP_DEFAULT_DELIMITERS.to_owned()),
        [text, delimiters] if node_kind(delimiters).is_some_and(|(kind, _)| kind == NULL_KIND) => {
            let text = text_operand(text, construct, site)?;
            return Ok(Emitted::new(
                format!("({text} || CAST(NULL AS VARCHAR))"),
                SnowflakeType::Varchar,
            ));
        }
        [text, delimiters] => match convert_expression(delimiters, site)?.literal {
            Some(Literal::Text(delimiters))
                if delimiters
                    .chars()
                    .all(|character| " _-".contains(character)) =>
            {
                (text, delimiters)
            }
            _ => {
                return Err(refuse(
                    "INITCAP delimiters other than literal space, _ and -",
                ));
            }
        },
        _ => return Err(refuse("INITCAP takes one or two arguments")),
    };
    let text = text_operand(text, construct, site)?;
    diverge(site.context, INITCAP_TEXT, construct)?;
    Ok(Emitted::new(
        title_case(&text, &delimiters, site.context.log),
        SnowflakeType::Varchar,
    ))
}

/// CHR(n) of an integer NUMBER.
pub(crate) fn chr(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_CHR);
    let [code] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "CHR takes one argument".to_owned(),
        ));
    };
    let code = convert_expression(code, site)?;
    if let Some(Literal::Number(digits)) = &code.literal
        && let Ok(point) = digits.parse::<u32>()
        && point > 0
        && let Some(character) = char::from_u32(point)
    {
        return Ok(text_constant(character.to_string(), site));
    }
    match code.data_type {
        SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null => Ok(Emitted::new(
            marked(CODE_POINT_ID, &[&code.sql], &[], site.context.log)
                .map_err(|reason| outside_conditions(construct.clone(), reason))?,
            SnowflakeType::Varchar,
        )),
        other => Err(outside_conditions(
            construct.clone(),
            format!("CHR of {other}"),
        )),
    }
}

/// REPEAT of text by a whole count: empty for a count below one.
pub(crate) fn repeat(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_REPEAT);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [text, count_node] = arguments else {
        return Err(refuse("REPEAT takes two arguments".to_owned()));
    };
    let text = convert_expression(text, site)?;
    let count = convert_expression(count_node, site)?;
    let whole = match count.data_type {
        SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null => true,
        SnowflakeType::Number { .. } => plain_cast(count_node)
            .and_then(|(input, _)| number_literal_text(input))
            .is_some_and(|digits| {
                digits
                    .trim_start_matches('-')
                    .bytes()
                    .all(|byte| byte.is_ascii_digit())
            }),
        _ => false,
    };
    if !whole || !matches!(text.data_type, SnowflakeType::Varchar | SnowflakeType::Null) {
        return Err(refuse(format!(
            "REPEAT of {} by {}",
            text.data_type, count.data_type
        )));
    }
    Ok(Emitted::new(
        format!(
            "repeat(CAST({} AS VARCHAR), CAST({} AS BIGINT))",
            text.sql, count.sql
        ),
        SnowflakeType::Varchar,
    ))
}

/// HEX_ENCODE of text or bytes, with a whole-number case selector.
pub(crate) fn hex_encode(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let rule = match arguments.first().is_some_and(decodes_bytes) {
        true => BASE64_BINARY,
        false => TEXT_HEX,
    };
    let _rule = site.context.log.rule(rule);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let [text, rest @ ..] = arguments else {
        return Err(refuse("HEX_ENCODE takes one or two arguments"));
    };
    let digits = match binary_operand(text, site)? {
        Some(bytes) => bytes,
        None => marked(
            HEX_TEXT_ID,
            &[&text_operand(text, construct, site)?],
            &[],
            site.context.log,
        )
        .map_err(|reason| refuse(&reason))?,
    };
    let sql = match rest {
        [] => digits,
        [case] => {
            let case = convert_expression(case, site)?;
            match (&case.literal, case.data_type) {
                (Some(Literal::Number(n)), _) if n == HEX_LOWER_CASE => format!("lower({digits})"),
                (Some(Literal::Number(n)), _) if n == HEX_UPPER_CASE => digits,
                (_, SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null) => format!(
                    "list_transform([struct_pack(d := {digits}, c := {})], lambda h: CASE \
                     WHEN h['d'] IS NULL OR h['c'] IS NULL THEN NULL WHEN h['c'] = 0 THEN lower(h['d']) \
                     WHEN h['c'] = 1 THEN h['d'] ELSE CAST({} AS VARCHAR) END)[1]",
                    case.sql,
                    raised(&tagged_message(
                        ARGUMENT_OUT_OF_RANGE,
                        "Numeric value is out of range"
                    ))
                ),
                _ => return Err(refuse("HEX_ENCODE requires a whole-number case")),
            }
        }
        _ => return Err(refuse("HEX_ENCODE takes one or two arguments")),
    };
    Ok(Emitted::new(sql, SnowflakeType::Varchar))
}

/// TO_VARCHAR or TO_CHAR of decoded bytes with a literal UTF-8 format, or None for other values.
pub(crate) fn bytes_as_text(
    (value, format): (&Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    if !decodes_bytes(value) {
        return Ok(None);
    }
    let _rule = site.context.log.rule(BASE64_BINARY);
    let Some(bytes) = binary_operand(value, site)? else {
        return Ok(None);
    };
    match convert_expression(format, site)?.literal {
        Some(Literal::Text(format))
            if format.eq_ignore_ascii_case("UTF-8") || format.eq_ignore_ascii_case("UTF8") =>
        {
            Ok(Some(Emitted::new(
                bytes_text(&bytes, site.context.log),
                SnowflakeType::Varchar,
            )))
        }
        _ => Err(outside_conditions(
            construct.clone(),
            "decoded bytes written as text in a format other than a literal UTF-8".to_owned(),
        )),
    }
}

/// Whether `node` is TRY_BASE64_DECODE_BINARY, or SUBSTR of it, whose bytes only some calls read.
pub(crate) fn decodes_bytes(node: &Value) -> bool {
    match node_kind(node) {
        Some(("function", payload)) => {
            let name = payload
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_uppercase();
            match (name.as_str(), payload.get("args").and_then(Value::as_array)) {
                (BASE64_DECODER, Some(arguments)) => arguments.len() == 1,
                ("SUBSTR" | "SUBSTRING", Some(arguments)) => {
                    arguments.first().is_some_and(decodes_bytes)
                }
                _ => false,
            }
        }
        Some(("substring", payload)) => payload.get("this").is_some_and(decodes_bytes),
        _ => false,
    }
}

/// Bytes as upper-case hex digits, for byte-aware consumers only.
pub(super) fn binary_operand(node: &Value, site: Site<'_>) -> Result<Option<String>, Refusal> {
    match node_kind(node) {
        Some(("column" | "cast" | "try_cast", _)) => {
            let value = convert_expression(node, site)?;
            Ok((value.data_type == SnowflakeType::Binary).then(|| format!("hex({})", value.sql)))
        }
        Some(("function", payload)) => {
            let name = payload
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_ascii_uppercase();
            let construct = function_construct(&name);
            let payload = payload_object(payload, &construct)?;
            match (name.as_str(), list(payload, "args")) {
                ("COMPRESS", _) => {
                    let value = convert_expression(node, site)?;
                    Ok((value.data_type == SnowflakeType::Binary)
                        .then(|| format!("hex({})", value.sql)))
                }
                (BASE64_DECODER, [text]) => {
                    let _rule = site.context.log.rule(BASE64_BINARY);
                    require_understood(payload, &["name", "args"], &construct)?;
                    let text = text_operand(text, &construct, site)?;
                    Ok(Some(base64_bytes(&text, site.context.log)))
                }
                (
                    "MD5_BINARY"
                    | "SHA1_BINARY"
                    | "SHA2_BINARY"
                    | "TO_BINARY"
                    | "TRY_TO_BINARY"
                    | "HEX_DECODE_BINARY"
                    | "TRY_HEX_DECODE_BINARY"
                    | "BASE64_DECODE_BINARY"
                    | BASE64_DECODER,
                    arguments,
                ) => {
                    require_understood(payload, &["name", "args"], &construct)?;
                    binary_digits(&name, arguments, &construct, site).map(Some)
                }
                ("SUBSTR" | "SUBSTRING", [bytes, start, length @ ..]) if length.len() <= 1 => {
                    bytes_substring_of((bytes, start, length.first()), site)
                }
                _ => Ok(None),
            }
        }
        Some(("substring", payload)) => {
            let construct = node_construct("substring");
            let payload = payload_object(payload, &construct)?;
            require_understood(
                payload,
                &["this", "start", "length", "from_for_syntax"],
                &construct,
            )?;
            let length = payload.get("length").filter(|length| !length.is_null());
            bytes_substring_of(
                (
                    field(payload, "this", &construct)?,
                    field(payload, "start", &construct)?,
                    length,
                ),
                site,
            )
        }
        _ => Ok(None),
    }
}

/// SUBSTR of decoded bytes, counted in bytes; None when `bytes` is not decoded bytes.
fn bytes_substring_of(
    (bytes, start, length): (&Value, &Value, Option<&Value>),
    site: Site<'_>,
) -> Result<Option<String>, Refusal> {
    let Some(bytes) = binary_operand(bytes, site)? else {
        return Ok(None);
    };
    let construct = node_construct("substring");
    let start = integer_operand(start, &construct, site)?;
    let start = format!(
        "(CASE WHEN {start} < -{TEXT_POSITION_LIMIT} THEN -{TEXT_POSITION_LIMIT} \
         WHEN {start} > {TEXT_POSITION_LIMIT} THEN {TEXT_POSITION_LIMIT} ELSE {start} END)"
    );
    let length = match length {
        None => None,
        Some(length) => match convert_expression(length, site)?.literal {
            Some(Literal::Number(digits)) if digits.bytes().all(|byte| byte.is_ascii_digit()) => {
                Some(digits)
            }
            _ => {
                return Err(outside_conditions(
                    construct,
                    "a SUBSTR length other than a non-negative integer literal".to_owned(),
                ));
            }
        },
    };
    Ok(Some(bytes_substring(
        &bytes,
        (&start, length.as_deref()),
        site.context.log,
    )))
}

/// TRY_HEX_DECODE_STRING(s): the text its hexadecimal digits spell, or NULL.
pub(crate) fn try_hex_decode(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_HEX_DECODE);
    let [text] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            format!("{name} takes one argument"),
        ));
    };
    let text = text_operand(text, construct, site)?;
    let decoded = hex_decoded_text(&text, site.context.log);
    let sql = match name {
        TRYING_HEX_DECODE => decoded,
        _ => strict_hex_decoded(&text, &decoded),
    };
    Ok(Emitted::new(sql, SnowflakeType::Varchar))
}

/// HEX_DECODE_STRING: the decoded text, failing with error 100115 where TRY_ gives NULL.
fn strict_hex_decoded(text: &str, decoded: &str) -> String {
    format!(
        "list_transform([struct_pack(t := {text}, d := {decoded})], lambda h: CASE \
         WHEN h['t'] IS NOT NULL AND h['d'] IS NULL THEN CAST({} AS VARCHAR) ELSE h['d'] END)[1]",
        raised(&tagged_message(HEX_DECODE_FAILED, HEX_DECODE_MESSAGE))
    )
}

/// SHA2 over UTF-8 text. DuckDB supplies the default digest without a runtime.
pub(crate) fn text_sha2(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(TEXT_SHA2);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let [text, rest @ ..] = arguments else {
        return Err(refuse("SHA2 takes one or two arguments"));
    };
    let text = text_operand(text, construct, site)?;
    let bits = match rest {
        [] => SHA2_DEFAULT_BITS,
        [bits] => match integer_literal(bits) {
            Some(bits) => bits,
            None if convert_expression(bits, site)?.data_type == SnowflakeType::Null => 0,
            None => return Err(refuse("SHA2 with a nonliteral digest size")),
        },
        _ => return Err(refuse("SHA2 takes one or two arguments")),
    };
    let sql = match bits {
        SHA2_DEFAULT_BITS => format!("sha256({text})"),
        224 | 384 | 512 => {
            let name = crate::snowflake::conversion::constants::SHA2_HANDLER;
            let context = site.context;
            if context
                .schema
                .functions
                .keys()
                .chain(context.options.overrides.keys())
                .any(|key| key.eq_ignore_ascii_case(name))
            {
                return Err(refuse(&format!("a project function shadows {name}")));
            }
            super::project_functions::rely_on_python(name, construct, context).map_err(
                |error| {
                    refuse(&format!(
                        "{} requests {bits} bits; DuckDB supports SHA2-256 and SHA1; {}",
                        construct.name, error.reason
                    ))
                },
            )?;
            format!("\"{name}\"({text}, {bits})")
        }
        _ => format!(
            "CAST({} AS VARCHAR)",
            raised(&tagged_message(
                INVALID_PARAMETER_VALUE,
                &format!("Invalid parameter value: {bits}. Reason: invalid SHA2 digest size")
            ))
        ),
    };
    Ok(Emitted::new(sql, SnowflakeType::Varchar))
}
