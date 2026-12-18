//! Text digests, byte encodings and binary conversions.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::text::constants::HEX_PAIRS_PATTERN;
use sqlbabel_blocks::text::main::base64_bytes::base64_bytes;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{BASE64_DECODE_FAILED, HEX_DECODE_FAILED};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::strings::{
    binary_operand, text_md5, text_operand, text_sha2,
};
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::integer_literal;
use crate::snowflake::conversion::constants::{ENCODING_RULE, HEX_DECODE_MESSAGE};

const STANDARD: &str = "+/=";

/// Eliminate a matching codec pair only when no compressed bytes are observable.
pub(super) fn decompress(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(ENCODING_RULE);
    let unsupported = || {
        outside_conditions(
            construct.clone(),
            format!("{name} needs a direct COMPRESS of text with a matching recorded method"),
        )
    };
    let [compressed, method] = arguments else {
        return Err(unsupported());
    };
    let Some([input, codec]) = super::temporal_functions::builtin(compressed, "COMPRESS", site)
    else {
        return Err(unsupported());
    };
    let literal = |node| match convert_expression(node, site)?.literal {
        Some(Literal::Text(text)) => Ok(text.to_ascii_uppercase()),
        _ => Err(unsupported()),
    };
    match (literal(codec)?.as_str(), literal(method)?.as_str()) {
        ("ZLIB" | "ZLIB(1)", "ZLIB") | ("ZSTD", "ZSTD") | ("BZ2", "BZ2") => {}
        _ => return Err(unsupported()),
    }
    let text = convert_expression(input, site)?;
    if text.data_type != SnowflakeType::Varchar {
        return Err(unsupported());
    }
    Ok(if matches!(name, "DECOMPRESS_BINARY") {
        Emitted::new(format!("encode({})", text.sql), SnowflakeType::Binary)
    } else {
        Emitted::new(text.sql, SnowflakeType::Varchar)
    })
}

/// Encodings with a text or numeric result. Never expose binary as a text column.
pub(crate) fn encoding(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let invalid = || outside_conditions(construct.clone(), format!("unsupported {name} arguments"));
    let [input, rest @ ..] = arguments else {
        return Err(invalid());
    };
    let digits = match name {
        "MD5_HEX" | "MD5_NUMBER_LOWER64" | "MD5_NUMBER_UPPER64" => {
            text_md5(arguments, construct, site)?
        }
        "SHA1" | "SHA1_HEX" if rest.is_empty() => {
            let text = text_operand(input, construct, site)?;
            Emitted::new(format!("sha1({text})"), SnowflakeType::Varchar)
        }
        "SHA2_HEX" => text_sha2(arguments, construct, site)?,
        "BASE64_ENCODE" => return base64_encode(input, rest, construct, site),
        "BASE64_DECODE_STRING" | "TRY_BASE64_DECODE_STRING" => {
            let text = text_operand(input, construct, site)?;
            let digits = decode(name, &text, rest, (construct, site))?;
            let sql = if name.starts_with("TRY_") {
                format!("list_transform([{digits}], lambda d: try(decode(unhex(d))))[1]")
            } else {
                format!("decode(unhex({digits}))")
            };
            return Ok(Emitted::new(sql, SnowflakeType::Varchar));
        }
        _ => return Err(invalid()),
    };
    match name {
        "MD5_NUMBER_LOWER64" | "MD5_NUMBER_UPPER64" => {
            let half = if matches!(name, "MD5_NUMBER_LOWER64") {
                "right"
            } else {
                "left"
            };
            Ok(Emitted::new(
                format!(
                    "CAST(CAST(('0x' || {half}({}, 16)) AS UBIGINT) AS DECIMAL(38,0))",
                    digits.sql
                ),
                SnowflakeType::Number {
                    precision: MAX_PRECISION,
                    scale: 0,
                },
            ))
        }
        _ => Ok(digits),
    }
}

/// Materialize validated hexadecimal pairs as bytes, including embedded zeroes.
pub(super) fn binary_value(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let digits = binary_digits(name, arguments, construct, site)?;
    Ok(Emitted::new(
        format!("unhex({digits})"),
        SnowflakeType::Binary,
    ))
}

/// Internal byte representation for encoding and decoding.
pub(super) fn binary_digits(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let _rule = site.context.log.rule(ENCODING_RULE);
    match name {
        "MD5_BINARY" | "SHA1_BINARY" | "SHA2_BINARY" => {
            let alias = name.replace("_BINARY", "_HEX");
            let digits = encoding(&alias, arguments, construct, site)?;
            Ok(format!("upper({})", digits.sql))
        }
        _ => {
            let [input, rest @ ..] = arguments else {
                return Err(outside_conditions(
                    construct.clone(),
                    format!("{name} needs an argument"),
                ));
            };
            let text = text_operand(input, construct, site)?;
            decode(name, &text, rest, (construct, site))
        }
    }
}

/// The characters for 62, 63 and padding. A two-character alphabet retains '='.
fn alphabet(
    args: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Option<String>, Refusal> {
    match args {
        [] => return Ok(Some(STANDARD.to_owned())),
        [arg] => {
            let value = convert_expression(arg, site)?;
            if value.data_type == SnowflakeType::Null {
                return Ok(None);
            }
            if let Some(Literal::Text(mut symbols)) = value.literal {
                if symbols.len() == STANDARD.len() - 1 {
                    symbols.push('=');
                }
                if symbols.len() == STANDARD.len()
                    && symbols.bytes().all(|b| b.is_ascii_punctuation())
                {
                    let bytes = symbols.as_bytes();
                    if bytes[0] != bytes[1] && !bytes[..2].contains(&bytes[2]) {
                        return Ok(Some(symbols));
                    }
                }
            }
        }
        _ => {}
    }
    Err(outside_conditions(
        construct.clone(),
        "expected a literal Base64 alphabet of two or three distinct punctuation characters"
            .to_owned(),
    ))
}

fn base64_encode(
    input: &Value,
    rest: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let bytes = match binary_operand(input, site)? {
        Some(digits) => format!("unhex({digits})"),
        None => format!("encode({})", text_operand(input, construct, site)?),
    };
    let null = || Emitted::new("NULL::VARCHAR".to_owned(), SnowflakeType::Varchar);
    let (width, custom) = match rest {
        [] => (0, rest),
        [length, custom @ ..] if custom.len() <= 1 => match integer_literal(length) {
            Some(width @ 0..=1000) => (width, custom),
            None if convert_expression(length, site)?.data_type == SnowflakeType::Null => {
                return Ok(null());
            }
            _ => {
                return Err(outside_conditions(
                    construct.clone(),
                    "BASE64_ENCODE requires a literal line length from 0 to 1000".to_owned(),
                ));
            }
        },
        _ => {
            return Err(outside_conditions(
                construct.clone(),
                "BASE64_ENCODE takes one to three arguments".to_owned(),
            ));
        }
    };
    let Some(symbols) = alphabet(custom, construct, site)? else {
        return Ok(null());
    };
    let mut sql = format!("to_base64({bytes})");
    if symbols != STANDARD {
        let custom = string_literal(&symbols, site.context.log);
        sql = format!("translate({sql}, '{STANDARD}', {custom})");
    }
    if width != 0 {
        sql = format!("array_to_string(regexp_extract_all({sql}, '.{{1,{width}}}'), chr(10))");
    }
    Ok(Emitted::new(sql, SnowflakeType::Varchar))
}

pub(super) fn decode(
    name: &str,
    text: &str,
    rest: &[Value],
    (construct, site): (&Construct, Site<'_>),
) -> Result<String, Refusal> {
    let trying = name.starts_with("TRY_");
    let invalid = || {
        outside_conditions(
            construct.clone(),
            format!("unsupported {name} format or arguments"),
        )
    };
    let symbols = match (name.strip_prefix("TRY_").unwrap_or(name), rest) {
        ("TO_BINARY" | "HEX_DECODE_BINARY", []) => None,
        ("TO_BINARY", [arg]) => {
            let Some(Literal::Text(format)) = convert_expression(arg, site)?.literal else {
                return Err(invalid());
            };
            match format.to_ascii_uppercase().as_str() {
                "HEX" => None,
                "BASE64" => Some(STANDARD.to_owned()),
                "UTF-8" => return Ok(format!("hex({text})")),
                "OCTAL" if trying => return Ok("NULL::VARCHAR".to_owned()),
                _ => return Err(invalid()),
            }
        }
        ("BASE64_DECODE_STRING" | "BASE64_DECODE_BINARY", _) => {
            let Some(symbols) = alphabet(rest, construct, site)? else {
                return Ok("NULL::VARCHAR".to_owned());
            };
            Some(symbols)
        }
        _ => return Err(invalid()),
    };
    let (digits, code, message) = match symbols {
        None => (
            format!("CASE WHEN regexp_full_match(src, '{HEX_PAIRS_PATTERN}') THEN upper(src) END"),
            HEX_DECODE_FAILED,
            HEX_DECODE_MESSAGE,
        ),
        Some(symbols) => {
            let normalized = if symbols == STANDARD {
                "src".to_owned()
            } else {
                let custom = string_literal(&format!("{symbols}{STANDARD}"), site.context.log);
                format!("translate(src, {custom}, '{STANDARD}!!!')")
            };
            (
                base64_bytes(&normalized, site.context.log),
                BASE64_DECODE_FAILED,
                "The following string is not a legal base64-encoded value",
            )
        }
    };
    let checked = if trying {
        digits
    } else {
        let error = raised(&tagged_message(code, message));
        format!("CASE WHEN src IS NOT NULL THEN coalesce({digits}, CAST({error} AS VARCHAR)) END")
    };
    Ok(format!(
        "list_transform([{text}], lambda src: {checked})[1]"
    ))
}
