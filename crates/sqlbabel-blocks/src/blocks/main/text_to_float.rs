//! `text_to_float`: text to FLOAT, accepting only spellings Snowflake is recorded to read.

use sqlbabel_diagnostics::failures::constants::NUMBER_NOT_RECOGNIZED;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::_helpers::text::{conversion_failure, once_bound, space_trimmed};
use crate::blocks::constants::{
    CONVERSION_WHITESPACE_LITERAL, DECIMAL_TEXT_PATTERN, HEX_FLOAT_MESSAGE, HEX_FLOAT_PATTERN,
    NON_FINITE_FLOAT_WORDS, TEXT_TO_FLOAT,
};
use crate::blocks::models::TextFailure;
use crate::raises::main::raised::raised;

/// Text to a double; special-value words in ASCII only; hexadecimal text raises even when trying; other unrecorded text fails, or is NULL trying.
pub fn text_to_float(sql: &str, failure: TextFailure, log: &ProvenanceLog) -> String {
    log.building_block(TEXT_TO_FLOAT);
    once_bound(sql, "float_text", |sql| match failure {
        TextFailure::Variant => variant_read_float(sql, true),
        TextFailure::Text | TextFailure::Null => read_float(sql, failure),
    })
}

/// A VARIANT string to a double as released variant_float_v1 reads it, hexadecimal text failing as unread.
pub fn released_text_to_float(sql: &str, log: &ProvenanceLog) -> String {
    log.building_block(TEXT_TO_FLOAT);
    once_bound(sql, "float_text", |sql| variant_read_float(sql, false))
}

/// The CASE reading the text `sql` as a double, its trimmed text bound once; numbers tested first.
fn read_float(sql: &str, failure: TextFailure) -> String {
    let trimmed = "float_trimmed";
    let unread = conversion_failure(
        failure,
        (NUMBER_NOT_RECOGNIZED, "Numeric value is not recognized"),
    );
    let hexadecimal = raised(HEX_FLOAT_MESSAGE);
    let infinite = "(?i:[+-]?inf|-?infinity)";
    let finite = match failure {
        TextFailure::Null | TextFailure::Variant => format!(
            "WHEN regexp_full_match({trimmed}, '{DECIMAL_TEXT_PATTERN}') THEN \
             (CASE WHEN isinf(CAST({trimmed} AS DOUBLE)) THEN NULL ELSE CAST({trimmed} AS DOUBLE) END) \
             WHEN regexp_full_match({trimmed}, '{infinite}') THEN CAST({trimmed} AS DOUBLE)"
        ),
        TextFailure::Text => format!(
            "WHEN regexp_full_match({trimmed}, '{DECIMAL_TEXT_PATTERN}|{infinite}') \
             THEN CAST({trimmed} AS DOUBLE)"
        ),
    };
    format!(
        "(CASE WHEN {sql} IS NULL THEN NULL ELSE list_transform([trim({sql}, \
         {CONVERSION_WHITESPACE_LITERAL})], lambda {trimmed}: CASE {finite} \
         WHEN regexp_full_match({trimmed}, '(?i:-?nan)') THEN CAST('nan' AS DOUBLE) \
         WHEN regexp_full_match({trimmed}, '{HEX_FLOAT_PATTERN}') THEN {hexadecimal} \
         ELSE {unread} END)[1] END)"
    )
}

/// The CASE reading the VARIANT string `sql` as a double; without `hexadecimal`, variant_float_v1's pinned body.
fn variant_read_float(sql: &str, hexadecimal: bool) -> String {
    let trimmed = space_trimmed(sql);
    let unread = format!(
        "CAST({} AS DOUBLE)",
        conversion_failure(
            TextFailure::Variant,
            (NUMBER_NOT_RECOGNIZED, "Numeric value is not recognized")
        )
    );
    let words: String = NON_FINITE_FLOAT_WORDS
        .iter()
        .map(|(word, duckdb)| {
            format!(
                " WHEN lower({trimmed}) = '{word}' AND strlen({trimmed}) = length({trimmed}) \
                 THEN CAST('{duckdb}' AS DOUBLE)"
            )
        })
        .collect();
    let hex = if hexadecimal {
        format!(
            " WHEN regexp_full_match({trimmed}, '{HEX_FLOAT_PATTERN}') THEN CAST({} AS DOUBLE)",
            raised(HEX_FLOAT_MESSAGE)
        )
    } else {
        String::new()
    };
    format!(
        "(CASE WHEN {sql} IS NULL THEN NULL{words} \
         WHEN regexp_full_match({trimmed}, '{DECIMAL_TEXT_PATTERN}') THEN CAST({trimmed} AS DOUBLE){hex} \
         ELSE {unread} END)"
    )
}
