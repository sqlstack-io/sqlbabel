//! Text operations that propagate NULL from any operand.

use crate::blocks::constants::{FULL_CASE_MAPPING, NULL_PROPAGATING_CONCAT, SPLIT_TEXT_PART};
use crate::blocks::main::full_case_lower::full_case_lower;
use crate::blocks::main::full_case_upper::full_case_upper;
use crate::blocks::main::null_propagating_concat::null_propagating_concat;
use crate::blocks::main::split_text_part::split_text_part;
use crate::raises::main::raised::raised;
use crate::steps::constants::DECIMAL38_FAMILY;
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};
use crate::text::constants::{BASE64_BYTES, CHARACTER_EDIT_DISTANCE, CODE_POINT_TEXT, HEX_TEXT};
use crate::text::constants::{HEX_DECODE_MESSAGE, HEX_DECODED_TEXT};
use crate::text::main::base64_bytes::base64_bytes;
use crate::text::main::character_edit_distance::character_edit_distance;
use crate::text::main::code_point_text::code_point_text;
use crate::text::main::hex_decoded_text::hex_decoded_text;
use crate::text::main::hex_text::hex_text;
use sqlbabel_diagnostics::failures::constants::HEX_DECODE_FAILED;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

pub(crate) const CONCAT: Step = Step {
    id: "snowflake.concat_text",
    meaning: "CONCAT of two strings, NULL if either string is NULL",
    operands: &[
        Operand {
            name: "a",
            ty: OperandType::Scalar("text"),
        },
        Operand {
            name: "b",
            ty: OperandType::Scalar("text"),
        },
    ],
    types: StepTypes::Fixed,
    block: NULL_PROPAGATING_CONCAT,
    lowering: |args, _, log| Ok(null_propagating_concat(args, log)),
    result: |_| Ok(SnowflakeType::Varchar),
    guards: &[],
    properties: &[Property::NullPropagating, Property::Deterministic],
};

pub(crate) const HEX: Step = Step {
    id: "snowflake.hex_text",
    meaning: "HEX_ENCODE of UTF-8 text with uppercase digits",
    block: HEX_TEXT,
    operands: &[Operand {
        name: "text",
        ty: OperandType::Scalar("text"),
    }],
    lowering: |args, _, log| {
        let [value] = args else {
            return Err("HEX_ENCODE requires one text operand".to_owned());
        };
        Ok(hex_text(value, false, log))
    },
    ..CONCAT
};

pub(crate) const UPPER: Step = Step {
    id: "snowflake.full_case_upper",
    meaning: "Uppercase text with multi-character expansions",
    block: FULL_CASE_MAPPING,
    lowering: |args, _, log| {
        let [text] = args else {
            return Err("UPPER requires one text operand".to_owned());
        };
        Ok(full_case_upper(text, log))
    },
    ..HEX
};

pub(crate) const LOWER: Step = Step {
    id: "snowflake.full_case_lower",
    meaning: "Lowercase text without context-sensitive final sigma",
    block: FULL_CASE_MAPPING,
    lowering: |args, _, log| {
        let [text] = args else {
            return Err("LOWER requires one text operand".to_owned());
        };
        Ok(full_case_lower(text, log))
    },
    ..HEX
};

pub(crate) const BASE64: Step = Step {
    id: "snowflake.base64_bytes",
    meaning: "Decode padded base64 as uppercase hex bytes, ignoring LF and returning NULL for malformed input",
    block: BASE64_BYTES,
    lowering: |args, _, log| {
        let [text] = args else {
            return Err("Base64 decoding requires one text operand".to_owned());
        };
        Ok(base64_bytes(text, log))
    },
    ..HEX
};

pub(crate) const TRY_HEX_DECODE: Step = Step {
    id: "snowflake.try_hex_decoded_text",
    meaning: "Decode paired hexadecimal digits as UTF-8, returning NULL for malformed input",
    block: HEX_DECODED_TEXT,
    lowering: |args, _, log| {
        let [text] = args else {
            return Err("TRY_HEX_DECODE_STRING requires one text operand".to_owned());
        };
        Ok(hex_decoded_text(text, log))
    },
    ..HEX
};

pub(crate) const HEX_DECODE: Step = Step {
    id: "snowflake.hex_decoded_text",
    meaning: "Decode paired hexadecimal digits as UTF-8, raising on malformed input",
    lowering: |args, _, log| {
        let [text] = args else {
            return Err("HEX_DECODE_STRING requires one text operand".to_owned());
        };
        Ok(strict_hex_decoded(text, &hex_decoded_text(text, log)))
    },
    guards: &[Guard {
        name: "invalid hex text",
        raises: "sqlbabel:100115#?: The following string is not a legal hex-encoded value",
        discharge: Discharge::Never,
    }],
    ..TRY_HEX_DECODE
};

pub(crate) const CHR: Step = Step {
    id: "snowflake.code_point_text",
    meaning: "CHR of an integer Unicode scalar, raising on surrogates and out-of-range values",
    block: CODE_POINT_TEXT,
    operands: &[Operand {
        name: "code",
        ty: OperandType::Scalar(DECIMAL38_FAMILY),
    }],
    lowering: |args, _, log| {
        let [code] = args else {
            return Err("CHR requires one code point".to_owned());
        };
        Ok(code_point_text(code, log))
    },
    guards: &[Guard {
        name: "invalid Unicode scalar",
        raises: "sqlbabel:100062#?: Invalid character code in the CHR input",
        discharge: Discharge::Never,
    }],
    ..CONCAT
};

pub(crate) const SPLIT: Step = Step {
    id: "snowflake.split_part",
    meaning: "SPLIT_PART with zero counting as first and negatives from the end",
    block: SPLIT_TEXT_PART,
    operands: &[
        Operand {
            name: "text",
            ty: OperandType::Scalar("text"),
        },
        Operand {
            name: "delimiter",
            ty: OperandType::Scalar("text"),
        },
        Operand {
            name: "part",
            ty: OperandType::Scalar("bigint"),
        },
    ],
    lowering: |args, _, log| {
        let [text, delimiter, part] = args else {
            return Err("SPLIT_PART requires a string, a delimiter and a position".to_owned());
        };
        let (plain, _) = crate::steps::main::sites::sites(delimiter, log)?;
        if let Some(value) = plain.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))
            && !value.is_empty()
            && !value.replace("''", "").contains('\'')
        {
            return Ok(split_text_part(text, (delimiter, part), log));
        }
        let split = split_text_part("s['t']", ("s['d']", "s['n']"), log);
        Ok(format!(
            "list_transform([struct_pack(t := {text}, d := {delimiter}, n := {part})], lambda s: \
             CASE WHEN s['d'] IS NULL THEN NULL WHEN s['d'] <> '' THEN {split} WHEN s['n'] IN (0, 1, -1) THEN s['t'] \
             WHEN s['t'] IS NOT NULL AND s['n'] IS NOT NULL THEN '' END)[1]"
        ))
    },
    ..CONCAT
};

pub(crate) const DISTANCE: Step = Step {
    id: "snowflake.edit_distance",
    meaning: "EDITDISTANCE over Unicode code points as NUMBER(9,0), without a maximum",
    block: CHARACTER_EDIT_DISTANCE,
    lowering: |args, _, log| {
        let [left, right] = args else {
            return Err("EDITDISTANCE requires two strings".to_owned());
        };
        let distance = character_edit_distance(left, right, log);
        Ok(format!("CAST({distance} AS DECIMAL(9,0))"))
    },
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 9,
            scale: 0,
        })
    },
    ..CONCAT
};

/// HEX_DECODE_STRING: the decoded text, failing with error 100115 where TRY_ gives NULL.
fn strict_hex_decoded(text: &str, decoded: &str) -> String {
    format!(
        "list_transform([struct_pack(t := {text}, d := {decoded})], lambda h: CASE \
         WHEN h['t'] IS NOT NULL AND h['d'] IS NULL THEN CAST({} AS VARCHAR) ELSE h['d'] END)[1]",
        raised(&tagged_message(HEX_DECODE_FAILED, HEX_DECODE_MESSAGE))
    )
}
