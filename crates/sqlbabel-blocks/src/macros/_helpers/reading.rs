//! The read check's bodies: the full check, and the fast check falling back to it.

use crate::macros::_helpers::guards::{
    bound, keys_repeated, keys_repeated_below_root, long_decimal_pattern, quoted,
    site_fidelity_error, unreadable, zero_fractions_whole,
};
use crate::macros::constants::{
    DATABRICKS_JSON_READ_V1, DATABRICKS_JSON_READ_V2, JSON_CHECKED_V2, JSON_CHECKED_V4,
    JSON_CHECKED_V6, JSON_READ_V1, JSON_READ_V2, OBJECTS_PARAMETER, SITE_PARAMETER, TEXT_PARAMETER,
    TRYING_PARAMETER, VALUES_PARAMETER,
};
use crate::macros::main::helper_call::helper_call;
use crate::macros::models::{BracketCount, JsonReader};
use crate::semi_structured::constants::{
    DOUBLE_LEAST_NORMAL, JSON_EXPONENT_NUMBER_PATTERN, JSON_NONZERO_MANTISSA_PATTERN,
    JSON_NUMBER_PATTERN, JSON_STRING_PATTERN, JSON_SURROGATE_PATTERN, JSON_UNSAFE_TOKEN_PATTERN,
    JSON_WORD_PATTERN, JSON_ZERO_FRACTION_NUMBER_PATTERN,
};

/// JSON whitespace.
const WHITESPACE: &str = r"[ \t\n\r]*";
const BARE_KEY_INTEGER: &str =
    r"^\s*\{\s*([A-Za-z_][A-Za-z_0-9]*)\s*:\s*(0|-?[1-9][0-9]{0,17})\s*\}\s*$";

/// A string without a raw control character or a UTF-16 surrogate escape.
const PLAIN_STRING: &str = r#""(?:[^"\\\x00-\x1f]|\\["/bfnrt]|\\u(?:[0-9a-cA-CefEF][0-9a-fA-F]{3}|[dD][0-7][0-9a-fA-F]{2}))*""#;
/// An integer of up to 18 digits but -0, or a decimal of up to 9 + 5 digits not all zero after the point.
const PLAIN_NUMBER: &str = r"-?[1-9][0-9]{0,17}|0|-?(?:0|[1-9][0-9]{0,8})\.(?:[0-9]{0,4}[1-9]|[0-9]{0,3}[1-9]0|[0-9]{0,2}[1-9]00|[0-9]?[1-9]000|[1-9]0000)";

/// Identify a FLOAT token before JSON storage loses the exponent spelling.
pub(crate) fn exponent_body() -> String {
    format!(
        "regexp_full_match({TEXT_PARAMETER}, '{JSON_EXPONENT_NUMBER_PATTERN}') AND abs(try_cast({TEXT_PARAMETER} AS DOUBLE)) BETWEEN {DOUBLE_LEAST_NORMAL} AND 1.7976931348623157e308"
    )
}

/// `json_read_v1`'s body.
pub(crate) fn read_body() -> String {
    full_read(BracketCount::FirstBracket, JsonReader::Snowflake)
}

/// `json_read_v2`'s body: `json_read_v1`'s, counting brackets from an initial value.
pub(crate) fn read_body_v2() -> String {
    full_read(BracketCount::InitialValue, JsonReader::Snowflake)
}

/// `databricks_json_read_v1`'s body: `json_read_v2`'s for Databricks's reader.
pub(crate) fn databricks_read_body() -> String {
    full_read(BracketCount::InitialValue, JsonReader::Databricks)
}

/// `databricks_json_read_v2`'s body: `databricks_json_read_v1`'s, but admitting a key the top-level object repeats.
pub(crate) fn databricks_array_read_body() -> String {
    full_read(BracketCount::InitialValue, JsonReader::DatabricksArray)
}

/// `json_checked_v1`'s body, falling back to `json_read_v1`.
pub(crate) fn checked_body() -> String {
    fast_read(JSON_READ_V1)
}

/// `json_checked_v2`'s body, falling back to `json_read_v2`.
pub(crate) fn checked_body_v2() -> String {
    fast_read(JSON_READ_V2)
}

/// Bare words starting with F, I, N or T can be booleans, null, Infinity or NaN.
pub(crate) fn checked_body_v3() -> String {
    let text = format!(
        r"CASE WHEN {TRYING_PARAMETER} THEN regexp_replace({TEXT_PARAMETER}, '(?i)^\s*[a-eghj-mo-su-z][a-z0-9_-]*\s*$', '') ELSE {TEXT_PARAMETER} END"
    );
    helper_call(
        JSON_CHECKED_V2,
        &[
            SITE_PARAMETER,
            &text,
            TRYING_PARAMETER,
            OBJECTS_PARAMETER,
            VALUES_PARAMETER,
        ],
    )
}

/// Only classify whole inputs. In particular, leave exponents and hexadecimal prefixes guarded.
pub(crate) fn checked_body_v4() -> String {
    let invalid = r"[a-eghj-mo-su-z][a-z0-9_-]*(?: +[a-z][a-z0-9_-]*)*|(?:true|false|null)[a-z]+|[1-9][0-9]*[a-df-z][a-z]*|[0-9]{4}-[0-9]{2}-[0-9]{2}|\{[a-z_][a-z0-9_]*:\}";
    let text = bound(
        TEXT_PARAMETER,
        "token",
        &format!(
            "CASE WHEN NOT {TRYING_PARAMETER} THEN token \
             WHEN regexp_full_match(token, '(?i)^{WHITESPACE}({invalid}){WHITESPACE}$') THEN '' \
             WHEN regexp_full_match(token, '''[a-zA-Z0-9_ ]*''') THEN to_json(token[2:-2])::VARCHAR \
             ELSE token END"
        ),
    );
    helper_call(
        JSON_CHECKED_V2,
        &[
            SITE_PARAMETER,
            &text,
            TRYING_PARAMETER,
            OBJECTS_PARAMETER,
            VALUES_PARAMETER,
        ],
    )
}

/// Quote only a complete single-key object, never a substring inside a JSON string.
pub(crate) fn checked_body_v5() -> String {
    let text = format!(
        r#"CASE WHEN {TRYING_PARAMETER} THEN regexp_replace({TEXT_PARAMETER}, '{BARE_KEY_INTEGER}', '{{"\1":\2}}') ELSE {TEXT_PARAMETER} END"#
    );
    checked_token(&text)
}

/// Only rewrite a complete input: an array's undefined slot, for example, is not SQL NULL.
pub(crate) fn checked_body_v6() -> String {
    let text = bound(
        TEXT_PARAMETER,
        "token",
        &format!(
            r#"CASE WHEN token = 'undefined' THEN NULL
            WHEN regexp_full_match(token, '(?i:true|false|null)') THEN lower(token)
            WHEN regexp_full_match(token, '\+[1-9][0-9]{{0,17}}') THEN token[2:]
            WHEN regexp_full_match(token, '[1-9][0-9]{{0,17}}\.') THEN token[:-2]
            WHEN regexp_full_match(token, '\.[0-9]{{0,4}}[1-9]') THEN '0' || token
            WHEN regexp_full_match(token, '\{{''[A-Za-z_][A-Za-z_0-9]*'':''[A-Za-z_0-9 ]*''\}}')
                THEN replace(token, '''', '"')
            ELSE regexp_replace(token, '{BARE_KEY_INTEGER}', '{{"\1":\2}}') END"#
        ),
    );
    checked_token(&text)
}

/// Match complete documents only: undefined is null in an object but a missing slot in an array.
pub(crate) fn checked_body_v7() -> String {
    use sqlbabel_diagnostics::failures::constants::JSON_NOT_PARSED;
    use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
    let failure = crate::raises::main::site_raised::site_raised(
        &tagged_message(JSON_NOT_PARSED, "Error parsing JSON"),
        SITE_PARAMETER,
        None,
    );
    let key = r#""[A-Za-z_][A-Za-z_0-9]*""#;
    let atom = r#"(?:"[A-Za-z0-9 ]*"|-?[0-9]+|true|false|null|\{\}|\[\])"#;
    let invalid = format!(
        r#"-?\d+[eE][+-]?|-|--\d+|\{{,\}}|{atom}\s+{atom}|\["[A-Za-z0-9 ]*"\s*"[A-Za-z0-9 ]*"\]|\{{{key}\s+{atom}\}}|\{{{key}:{atom}\s+{key}:{atom}\}}"#
    );
    let text = bound(
        TEXT_PARAMETER,
        "doc",
        &format!(
            r#"CASE WHEN regexp_full_match(doc, '0[0-9]{{1,17}}|0x[0-9A-Fa-f]{{1,14}}') THEN CAST(CAST(doc AS BIGINT) AS VARCHAR)
        WHEN regexp_full_match(doc, '\{{{key}:undefined\}}') THEN doc[:-11] || 'null}}'
        WHEN regexp_full_match(doc, '\{{{key}:(0|-?[1-9][0-9]{{0,17}}),\}}') THEN doc[:-3] || '}}'
        WHEN regexp_full_match(doc, '{invalid}') THEN CASE WHEN {TRYING_PARAMETER} THEN NULL ELSE CAST({failure} AS VARCHAR) END
        ELSE doc END"#
        ),
    );
    helper_call(
        JSON_CHECKED_V6,
        &[
            SITE_PARAMETER,
            &text,
            TRYING_PARAMETER,
            OBJECTS_PARAMETER,
            VALUES_PARAMETER,
        ],
    )
}

fn checked_token(text: &str) -> String {
    helper_call(
        JSON_CHECKED_V4,
        &[
            SITE_PARAMETER,
            text,
            TRYING_PARAMETER,
            OBJECTS_PARAMETER,
            VALUES_PARAMETER,
        ],
    )
}

/// `databricks_json_checked_v1`'s body, falling back to `databricks_json_read_v1`.
pub(crate) fn databricks_checked_body() -> String {
    fast_read(DATABRICKS_JSON_READ_V1)
}

/// `databricks_json_checked_v2`'s body: plain JSON whose objects below the top level repeat no key read as it is, anything else through `databricks_json_read_v2`.
pub(crate) fn databricks_array_checked_body() -> String {
    let t = "json_text";
    bound(
        TEXT_PARAMETER,
        t,
        &format!(
            "(CASE WHEN regexp_full_match({t}, '{pattern}') AND json_valid({t}) \
             AND NOT {repeated} THEN json({t}) ELSE {full} END)",
            pattern = quoted(&cleared_pattern()),
            repeated = keys_repeated_below_root(&format!(
                "(CASE WHEN json_valid({t}) THEN json({t}) ELSE '[]' END)"
            )),
            full = helper_call(
                DATABRICKS_JSON_READ_V2,
                &[SITE_PARAMETER, t, TRYING_PARAMETER]
            ),
        ),
    )
}

/// The full check: the text as DuckDB `JSON`, blank text NULL, raising where `reader` may differ.
fn full_read(count: BracketCount, reader: JsonReader) -> String {
    let engine = reader.engine();
    let tokens = outside_strings("r['t']");
    let written_numbers = format!(
        "regexp_extract_all({}, '{JSON_NUMBER_PATTERN}')",
        outside_strings("CAST(json(r['t']) AS VARCHAR)")
    );
    let document = "(CASE WHEN json_valid(json_source) THEN json(json_source) ELSE '[]' END)";
    let duplicates = match reader {
        JsonReader::DatabricksArray => keys_repeated_below_root(document),
        JsonReader::Snowflake | JsonReader::Databricks => keys_repeated(document),
    };
    let body = format!(
        "(CASE WHEN r['t'] IS NULL THEN NULL WHEN regexp_full_match(r['t'], ' *') THEN NULL \
         WHEN NOT r['valid'] THEN (CASE WHEN {TRYING_PARAMETER} AND {unreadable} THEN NULL \
         ELSE {invalid} END) \
         {number_checks} \
         WHEN regexp_matches({tokens}, '{long}') \
         AND regexp_extract_all({tokens}, '{JSON_NUMBER_PATTERN}') <> {written_numbers} \
         THEN {rewritten} \
         WHEN regexp_matches(r['t'], '{surrogate}') THEN {surrogates} \
         WHEN r['repeated'] THEN {repeated} \
         ELSE json(r['t']) END)",
        unreadable = unreadable("json_source", count),
        invalid = site_fidelity_error(&format!(
            "text DuckDB does not read as JSON, which {engine} may read"
        )),
        number_checks = number_checks(&tokens, reader),
        long = long_decimal_pattern(),
        rewritten = site_fidelity_error(
            "JSON with a long decimal DuckDB's double does not write back as written"
        ),
        surrogate = quoted(JSON_SURROGATE_PATTERN),
        surrogates = site_fidelity_error("JSON with a UTF-16 surrogate escape"),
        repeated = site_fidelity_error("JSON with a key repeated in one object"),
    );
    bound(
        TEXT_PARAMETER,
        "json_source",
        &bound(
            &format!(
                "struct_pack(t := {}, valid := json_valid(json_source), \
                 repeated := {duplicates})",
                match reader {
                    JsonReader::Snowflake => zero_fractions_whole("json_source"),
                    JsonReader::Databricks | JsonReader::DatabricksArray =>
                        "json_source".to_owned(),
                }
            ),
            "r",
            &body,
        ),
    )
}

/// The read check's clauses raising on numbers and words `reader` may read otherwise than DuckDB, over `tokens`, the text outside strings: for Databricks, exponents and zero fractions are admitted, but an exponent below the least normal double raises.
fn number_checks(tokens: &str, reader: JsonReader) -> String {
    let unsafe_tokens = quoted(JSON_UNSAFE_TOKEN_PATTERN);
    let numbers = site_fidelity_error(&format!(
        "JSON with a number, word or comma DuckDB may read differently from {}",
        reader.engine()
    ));
    match reader {
        JsonReader::Snowflake => {
            format!("WHEN regexp_matches({tokens}, '{unsafe_tokens}') THEN {numbers}")
        }
        JsonReader::Databricks | JsonReader::DatabricksArray => {
            let exponent = quoted(JSON_EXPONENT_NUMBER_PATTERN);
            let admitted = format!(
                "regexp_replace(regexp_replace({tokens}, '{exponent}', '0', 'g'), '{}', '0\\1', 'g')",
                quoted(JSON_ZERO_FRACTION_NUMBER_PATTERN)
            );
            let below_normal = format!(
                "coalesce(list_bool_or(list_transform(regexp_extract_all({tokens}, '{exponent}'), \
                 lambda babel_number: abs(CAST(babel_number AS DOUBLE)) < {DOUBLE_LEAST_NORMAL} \
                 AND regexp_matches(babel_number, '{}'))), false)",
                quoted(JSON_NONZERO_MANTISSA_PATTERN)
            );
            format!(
                "WHEN regexp_matches({admitted}, '{unsafe_tokens}') THEN {numbers} \
                 WHEN {below_normal} THEN {}",
                site_fidelity_error(
                    "JSON with a number below the least normal double, which no recording shows Databricks reading"
                )
            )
        }
    }
}

/// The fast check, binding the text as a lambda parameter so DuckDB never folds `json` of it, falling back to the macro `full`.
fn fast_read(full: &str) -> String {
    let t = "json_text";
    let unique_keys = format!(
        "coalesce(len(json_keys({t}, babel_path)) = \
         len(list_distinct(json_keys({t}, babel_path))), true)"
    );
    let unique_within = format!(
        "(coalesce(json_type({t}, babel_path) NOT IN ('OBJECT', 'ARRAY'), true) OR NOT {})",
        keys_repeated(&format!("json_extract({t}, babel_path)"))
    );
    bound(
        TEXT_PARAMETER,
        t,
        &format!(
            "(CASE WHEN regexp_full_match({t}, '{pattern}') AND json_valid({t}) \
             AND len(list_filter({OBJECTS_PARAMETER}, lambda babel_path: ({unique_keys}) IS NOT TRUE)) = 0 \
             AND len(list_filter({VALUES_PARAMETER}, lambda babel_path: {unique_within} IS NOT TRUE)) = 0 \
             THEN json({t}) ELSE {full} END)",
            pattern = quoted(&cleared_pattern()),
            full = helper_call(full, &[SITE_PARAMETER, t, TRYING_PARAMETER]),
        ),
    )
}

/// The text the fast check clears: plain strings, numbers and words between JSON punctuation.
fn cleared_pattern() -> String {
    let w = WHITESPACE;
    let item = format!(
        r"(?:[\[{{]{w})*(?:{PLAIN_STRING}|{PLAIN_NUMBER}|true|false|null|[\[{{]{w}[\]}}])(?:{w}[\]}}])*"
    );
    format!("{w}{item}(?:{w}[,:]{w}{item})*{w}")
}

/// The JSON text `sql` with strings and the words true, false and null made empty strings.
fn outside_strings(sql: &str) -> String {
    format!(
        "regexp_replace(regexp_replace({sql}, '{}', '\"\"', 'g'), '{}', '\"\"', 'g')",
        quoted(JSON_STRING_PATTERN),
        quoted(JSON_WORD_PATTERN)
    )
}
