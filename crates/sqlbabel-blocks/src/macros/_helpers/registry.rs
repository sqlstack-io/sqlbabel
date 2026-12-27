//! Every helper macro, each before the macros calling it, and the statement defining one.

use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::blocks::models::TextFailure;

use crate::macros::_helpers::ordering::order_body;
use crate::macros::_helpers::reading::{
    checked_body, checked_body_v2, checked_body_v3, checked_body_v4, checked_body_v5,
    checked_body_v6, checked_body_v7, databricks_array_checked_body, databricks_array_read_body,
    databricks_checked_body, databricks_read_body, exponent_body, read_body, read_body_v2,
};
use crate::macros::_helpers::scalars::{
    number_body, quotient_body, quotient_body_v2, released_float_body, scalar_body,
};
use crate::macros::_helpers::temporal::date_body;
use crate::macros::_helpers::temporal::{
    timestamp_body, utc_zoned_body, zone_name_body, zoned_body,
};
use crate::macros::_helpers::writing::{
    escaped_body, held_written_body, json_text_body, json_text_body_v2, text_body, text_body_v2,
};
use crate::macros::constants::{
    COMPARE_PARAMETER, DATABRICKS_JSON_CHECKED_V1, DATABRICKS_JSON_CHECKED_V2,
    DATABRICKS_JSON_READ_V1, DATABRICKS_JSON_READ_V2, DATE_TEXT_V1, DECIMAL_QUOTIENT_V1,
    DECIMAL_QUOTIENT_V2, DIVIDEND_PARAMETER, DIVISOR_PARAMETER, HELPER_CALL_PREFIX,
    JSON_CHECKED_V1, JSON_CHECKED_V2, JSON_CHECKED_V3, JSON_CHECKED_V4, JSON_CHECKED_V5,
    JSON_CHECKED_V6, JSON_CHECKED_V7, JSON_ESCAPED_V1, JSON_EXPONENT_V1, JSON_READ_V1,
    JSON_READ_V2, LIMIT_PARAMETER, NUMBER_LARGEST_PARAMETER, NUMBER_TYPE_PARAMETER,
    OBJECTS_PARAMETER, POWER_PARAMETER, ROUNDED_PARAMETER, SHIFT_PARAMETER, SITE_PARAMETER,
    TEXT_PARAMETER, TIME_ZONE_V1, TIMESTAMP_TEXT_V1, TRY_DATE_TEXT_V1, TRY_TIMESTAMP_TEXT_V1,
    TRY_UTC_ZONED_TEXT_V1, TRY_ZONED_TEXT_V1, TRYING_PARAMETER, UTC_ZONED_TEXT_V1, VALUE_PARAMETER,
    VALUES_PARAMETER, VARIANT_BOOLEAN_V1, VARIANT_DATE_V1, VARIANT_FLOAT_V1, VARIANT_FLOAT_V2,
    VARIANT_JSON_TEXT_V1, VARIANT_JSON_TEXT_V2, VARIANT_NUMBER_V1, VARIANT_ORDER_V1,
    VARIANT_TEXT_V1, VARIANT_TEXT_V2, VARIANT_TIMESTAMP_NTZ_V1, VARIANT_WRITTEN_V1, ZONED_TEXT_V1,
};
use crate::macros::constants::{DATE_TEXT_V2, TRY_DATE_TEXT_V2};
use crate::macros::models::HelperMacro;

/// The helper macros, dependencies first.
pub(crate) fn helper_macros() -> [HelperMacro; 40] {
    [
        HelperMacro {
            name: VARIANT_ORDER_V1,
            parameters: &[SITE_PARAMETER, VALUE_PARAMETER, COMPARE_PARAMETER],
            body: order_body,
            explain: "Sort a VARIANT by kind and value. When the third argument is true, compare flat arrays by their elements and single-key integer objects by descending key then value. Raises array_sort_order for unsupported comparisons.",
        },
        HelperMacro {
            name: JSON_EXPONENT_V1,
            parameters: &[TEXT_PARAMETER],
            body: exponent_body,
            explain: "Whether the entire JSON text is an exponent number in the normal DOUBLE range. Snowflake stores such a number as FLOAT rather than a fixed decimal.",
        },
        HelperMacro {
            name: TIME_ZONE_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: zone_name_body,
            explain: "A time zone name passed through when NULL or a name Snowflake was recorded \
                      accepting, matched exactly, case included. Raises time_zone_spelling for \
                      any other name.",
        },
        HelperMacro {
            name: JSON_READ_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER, TRYING_PARAMETER],
            body: read_body,
            explain: "JSON text read as a VARIANT, blank text as NULL. Raises json_fidelity where \
                      DuckDB might read the text differently from Snowflake: text that is not \
                      strict JSON, an exponent, -0.0, a word other than true, false or null, a \
                      trailing comma, a decimal longer than a double keeps, a UTF-16 surrogate \
                      escape or a key repeated in one object. When trying, as TRY_PARSE_JSON, \
                      unfinished text is NULL instead.",
        },
        HelperMacro {
            name: JSON_CHECKED_V1,
            parameters: &[
                SITE_PARAMETER,
                TEXT_PARAMETER,
                TRYING_PARAMETER,
                OBJECTS_PARAMETER,
                VALUES_PARAMETER,
            ],
            body: checked_body,
            explain: "JSON text read as json_read_v1 reads it, faster: text holding only plain \
                      strings, short numbers, true, false and null, where no object at a path \
                      in the fourth argument and no value at a path in the fifth repeats a key, \
                      is read as it is. Any other text goes through json_read_v1.",
        },
        HelperMacro {
            name: JSON_READ_V2,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER, TRYING_PARAMETER],
            body: read_body_v2,
            explain: "json_read_v1's result, counting the brackets of unfinished text from an \
                      initial value, so text holding none never raises DuckDB's list_reduce \
                      error.",
        },
        HelperMacro {
            name: JSON_CHECKED_V2,
            parameters: &[
                SITE_PARAMETER,
                TEXT_PARAMETER,
                TRYING_PARAMETER,
                OBJECTS_PARAMETER,
                VALUES_PARAMETER,
            ],
            body: checked_body_v2,
            explain: "json_checked_v1's fast read, falling back to json_read_v2.",
        },
        HelperMacro {
            name: JSON_CHECKED_V3,
            parameters: &[
                SITE_PARAMETER,
                TEXT_PARAMETER,
                TRYING_PARAMETER,
                OBJECTS_PARAMETER,
                VALUES_PARAMETER,
            ],
            body: checked_body_v3,
            explain: "Like json_checked_v2, returning NULL for bare words such as broken that cannot be JSON values when trying.",
        },
        HelperMacro {
            name: JSON_CHECKED_V4,
            parameters: &[
                SITE_PARAMETER,
                TEXT_PARAMETER,
                TRYING_PARAMETER,
                OBJECTS_PARAMETER,
                VALUES_PARAMETER,
            ],
            body: checked_body_v4,
            explain: "When trying, read simple single-quoted strings and return NULL for malformed tokens such as truex and 123abc. Otherwise use json_checked_v2.",
        },
        HelperMacro {
            name: JSON_CHECKED_V5,
            parameters: &[
                SITE_PARAMETER,
                TEXT_PARAMETER,
                TRYING_PARAMETER,
                OBJECTS_PARAMETER,
                VALUES_PARAMETER,
            ],
            body: checked_body_v5,
            explain: "When trying, read a single unquoted identifier key with an integer value. Otherwise use json_checked_v4.",
        },
        HelperMacro {
            name: JSON_CHECKED_V6,
            parameters: &[
                SITE_PARAMETER,
                TEXT_PARAMETER,
                TRYING_PARAMETER,
                OBJECTS_PARAMETER,
                VALUES_PARAMETER,
            ],
            body: checked_body_v6,
            explain: "Read whole boolean and null tokens without regard to case, undefined as SQL NULL, simple numbers and single-entry objects. Other text goes through json_checked_v4.",
        },
        HelperMacro {
            name: JSON_CHECKED_V7,
            parameters: &[
                SITE_PARAMETER,
                TEXT_PARAMETER,
                TRYING_PARAMETER,
                OBJECTS_PARAMETER,
                VALUES_PARAMETER,
            ],
            body: checked_body_v7,
            explain: "Read leading-zero and hexadecimal integers and simple object members. Reject malformed whole tokens before calling json_checked_v6.",
        },
        HelperMacro {
            name: DATABRICKS_JSON_READ_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER, TRYING_PARAMETER],
            body: databricks_read_body,
            explain: "JSON text read as json_read_v2 reads it, for Databricks's JSON reader: a \
                      number with an exponent or an all-zero fraction is read as DuckDB reads \
                      it, -0.0 keeping its sign and an exponent past the largest double reading \
                      as infinity, instead of raising. Raises json_fidelity for an exponent \
                      below the least normal double, and as json_read_v2 does for everything \
                      else.",
        },
        HelperMacro {
            name: DATABRICKS_JSON_CHECKED_V1,
            parameters: &[
                SITE_PARAMETER,
                TEXT_PARAMETER,
                TRYING_PARAMETER,
                OBJECTS_PARAMETER,
                VALUES_PARAMETER,
            ],
            body: databricks_checked_body,
            explain: "json_checked_v2's fast read, falling back to databricks_json_read_v1.",
        },
        HelperMacro {
            name: DATABRICKS_JSON_READ_V2,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER, TRYING_PARAMETER],
            body: databricks_array_read_body,
            explain: "JSON text read as databricks_json_read_v1 reads it, for Databricks's \
                      FROM_JSON into an ARRAY: a key the top-level object repeats is admitted, \
                      as Databricks reads that object as NULL into an ARRAY. A key repeated in \
                      any object below the top level still raises json_fidelity.",
        },
        HelperMacro {
            name: DATABRICKS_JSON_CHECKED_V2,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER, TRYING_PARAMETER],
            body: databricks_array_checked_body,
            explain: "databricks_json_read_v2's result, faster: plain JSON repeating no key \
                      below the top level is read as it is, anything else goes through \
                      databricks_json_read_v2.",
        },
        HelperMacro {
            name: JSON_ESCAPED_V1,
            parameters: &[TEXT_PARAMETER],
            body: escaped_body,
            explain: "DuckDB's JSON text with Snowflake's escapes: DEL written as \\u007f and the \
                      hex digits of \\u escapes in lower case.",
        },
        HelperMacro {
            name: TIMESTAMP_TEXT_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: || timestamp_body(TextFailure::Text, false),
            explain: "Text read as TIMESTAMP_NTZ(9) as Snowflake reads it in the recorded AUTO \
                      spellings: ISO dates and times, a fraction cut to nine digits and an offset \
                      dropped; unpadded dates and times; MM/DD/YYYY HH:MM:SS; RFC 2822 times at \
                      +0000; and epoch integer text, read as seconds, milliseconds, microseconds or \
                      nanoseconds by size. Leading and trailing spaces, tabs and line feeds are \
                      ignored. Raises Snowflake's error for impossible values in a read spelling, \
                      date_text_spelling for text in a spelling no recording shows, and \
                      timestamp_range beyond DuckDB's nanosecond range.",
        },
        HelperMacro {
            name: TRY_TIMESTAMP_TEXT_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: || timestamp_body(TextFailure::Null, false),
            explain: "Text read as timestamp_text_v1 reads it, as TRY_ forms do: impossible values \
                      in a read spelling, empty text, text without a digit and the spellings \
                      recorded reading as NULL are NULL. Text in a spelling no recording shows still \
                      raises date_text_spelling.",
        },
        HelperMacro {
            name: DATE_TEXT_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: || timestamp_body(TextFailure::Text, true),
            explain: "Text read as DATE as Snowflake reads it in the recorded AUTO spellings: ISO \
                      dates and timestamps, MM/DD/YYYY, D-Mon-YY and D-Mon-YYYY, unpadded dates, RFC \
                      2822 times at +0000 and epoch integer text. Leading and trailing spaces, tabs \
                      and line feeds are ignored. Raises Snowflake's error for impossible values in \
                      a read spelling and date_text_spelling for text in a spelling no recording \
                      shows.",
        },
        HelperMacro {
            name: TRY_DATE_TEXT_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: || timestamp_body(TextFailure::Null, true),
            explain: "Text read as date_text_v1 reads it, as TRY_ forms do: impossible values in a \
                      read spelling, empty text, text without a digit and the spellings recorded \
                      reading as NULL are NULL. Text in a spelling no recording shows still raises \
                      date_text_spelling.",
        },
        HelperMacro {
            name: DATE_TEXT_V2,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: || date_body(TextFailure::Text),
            explain: "Read AUTO dates as date_text_v1 does, including microsecond and nanosecond epoch counts without overflowing the day divisor.",
        },
        HelperMacro {
            name: TRY_DATE_TEXT_V2,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: || date_body(TextFailure::Null),
            explain: "Read AUTO dates as date_text_v2 does, returning NULL for impossible dates and known rejections.",
        },
        HelperMacro {
            name: ZONED_TEXT_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: || zoned_body(TextFailure::Text),
            explain: "Text read as the instant it names, as the UTC wall time of a TIMESTAMP_NS: its \
                      wall time as timestamp_text_v1 reads it, less its offset (Z, +HH:MM or +HHMM); \
                      text without an offset is UTC. Raises as timestamp_text_v1 does, and \
                      date_text_spelling for an offset beyond the recorded ones.",
        },
        HelperMacro {
            name: TRY_ZONED_TEXT_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: || zoned_body(TextFailure::Null),
            explain: "Text read as zoned_text_v1 reads it, with try_timestamp_text_v1's NULLs. An \
                      offset beyond the recorded ones still raises date_text_spelling.",
        },
        HelperMacro {
            name: UTC_ZONED_TEXT_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: || utc_zoned_body(TextFailure::Text),
            explain: "Text read as zoned_text_v1 reads it, for a TIMESTAMP_TZ whose offset DuckDB \
                      does not keep: raises timestamp_tz_offset where the text's offset is not \
                      +00:00, so its wall time is UTC's.",
        },
        HelperMacro {
            name: TRY_UTC_ZONED_TEXT_V1,
            parameters: &[SITE_PARAMETER, TEXT_PARAMETER],
            body: || utc_zoned_body(TextFailure::Null),
            explain: "Text read as utc_zoned_text_v1 reads it, with try_timestamp_text_v1's NULLs. \
                      An offset other than +00:00 still raises timestamp_tz_offset.",
        },
        HelperMacro {
            name: VARIANT_TEXT_V1,
            parameters: &[SITE_PARAMETER, VALUE_PARAMETER],
            body: text_body,
            explain: "A VARIANT cast to VARCHAR as Snowflake writes it: a string unquoted, JSON \
                      null as SQL NULL, and other values as JSON text with every object's keys \
                      in byte order. Raises json_fidelity where DuckDB could sort the keys only \
                      by rewriting a number.",
        },
        HelperMacro {
            name: VARIANT_JSON_TEXT_V1,
            parameters: &[SITE_PARAMETER, VALUE_PARAMETER],
            body: json_text_body,
            explain: "A VARIANT as Snowflake writes it as JSON text, as TO_JSON does: every \
                      object's keys in byte order at every depth. Raises json_fidelity where \
                      DuckDB could sort the keys only by rewriting a number.",
        },
        HelperMacro {
            name: VARIANT_TEXT_V2,
            parameters: &[SITE_PARAMETER, VALUE_PARAMETER],
            body: text_body_v2,
            explain: "variant_text_v1's result. A number or boolean is written as it is, and \
                      the text chosen takes Snowflake's escapes once, so DuckDB binds the escape \
                      once a call, not twice.",
        },
        HelperMacro {
            name: VARIANT_JSON_TEXT_V2,
            parameters: &[SITE_PARAMETER, VALUE_PARAMETER],
            body: json_text_body_v2,
            explain: "variant_json_text_v1's result. A number, boolean or null is written as it \
                      is, and the text chosen takes Snowflake's escapes once, so DuckDB binds \
                      the escape once a call, not twice.",
        },
        HelperMacro {
            name: VARIANT_NUMBER_V1,
            parameters: &[
                SITE_PARAMETER,
                VALUE_PARAMETER,
                NUMBER_TYPE_PARAMETER,
                NUMBER_LARGEST_PARAMETER,
            ],
            body: number_body,
            explain: "A VARIANT cast to NUMBER(p, s), the type of the typed NULL passed third: \
                      a number cast directly, a string read as Snowflake reads number text, a \
                      boolean as 1 or 0, JSON null as NULL. Raises Snowflake's errors for text it \
                      does not read (100071) and values out of range (100046), and json_fidelity \
                      for an object or array.",
        },
        HelperMacro {
            name: VARIANT_FLOAT_V1,
            parameters: &[SITE_PARAMETER, VALUE_PARAMETER],
            body: released_float_body,
            explain: "A VARIANT cast to FLOAT: a number as a double, a string read as Snowflake \
                      reads number text, JSON null as NULL. Raises Snowflake's error for text it \
                      does not read (100071), and json_fidelity for a boolean, object or array.",
        },
        HelperMacro {
            name: VARIANT_FLOAT_V2,
            parameters: &[SITE_PARAMETER, VALUE_PARAMETER],
            body: || scalar_body(SnowflakeType::Float),
            explain: "variant_float_v1's result, except that hexadecimal text, which Snowflake \
                      reads as a hexadecimal FLOAT, raises a named error instead of 100071.",
        },
        HelperMacro {
            name: VARIANT_BOOLEAN_V1,
            parameters: &[SITE_PARAMETER, VALUE_PARAMETER],
            body: || scalar_body(SnowflakeType::Boolean),
            explain: "A VARIANT cast to BOOLEAN: a boolean as it is, a string read as Snowflake \
                      reads boolean text, JSON null as NULL. Raises Snowflake's error for text it \
                      does not read, and json_fidelity for a number, object or array.",
        },
        HelperMacro {
            name: VARIANT_DATE_V1,
            parameters: &[SITE_PARAMETER, VALUE_PARAMETER],
            body: || scalar_body(SnowflakeType::Date),
            explain: "A VARIANT cast to DATE: a string read as Snowflake reads date text, JSON \
                      null as NULL. Raises Snowflake's error for text it does not read, and \
                      json_fidelity for a number, boolean, object or array.",
        },
        HelperMacro {
            name: VARIANT_TIMESTAMP_NTZ_V1,
            parameters: &[SITE_PARAMETER, VALUE_PARAMETER],
            body: || scalar_body(SnowflakeType::TimestampNtz { precision: 9 }),
            explain: "A VARIANT cast to TIMESTAMP_NTZ: a string read as Snowflake reads timestamp \
                      text, an integer as seconds since 1970, JSON null as NULL. Raises \
                      Snowflake's error for text it does not read, and json_fidelity for a \
                      number with a fraction, a boolean, an object or an array.",
        },
        HelperMacro {
            name: DECIMAL_QUOTIENT_V1,
            parameters: &[
                SITE_PARAMETER,
                DIVIDEND_PARAMETER,
                DIVISOR_PARAMETER,
                POWER_PARAMETER,
                LIMIT_PARAMETER,
                ROUNDED_PARAMETER,
            ],
            body: quotient_body,
            explain: "The exact quotient of two unscaled decimals, the dividend first shifted by \
                      the power of ten in the fourth argument, rounded half away from zero when \
                      the last argument is true and truncated otherwise; NULL when either is \
                      NULL. Raises Snowflake's division by zero error for a zero divisor, and \
                      numeric_range for a divisor at or beyond the fifth argument, where the \
                      exact quotient needs more than DuckDB's 128 bits.",
        },
        HelperMacro {
            name: DECIMAL_QUOTIENT_V2,
            parameters: &[
                SITE_PARAMETER,
                DIVIDEND_PARAMETER,
                DIVISOR_PARAMETER,
                SHIFT_PARAMETER,
                ROUNDED_PARAMETER,
            ],
            body: quotient_body_v2,
            explain: "Divide unscaled integers digit by digit to the requested scale shift, rounding half away from zero when requested and truncating otherwise. NULL propagates. A zero divisor raises Snowflake's division by zero error.",
        },
        HelperMacro {
            name: VARIANT_WRITTEN_V1,
            parameters: &[VALUE_PARAMETER],
            body: held_written_body,
            explain: "A value DuckDB holds as a VARIANT, written as Snowflake writes it as JSON: \
                      every object's keys in byte order, a number with a point or an exponent \
                      as %.15e, as Snowflake writes a FLOAT, and Snowflake's escapes.",
        },
    ]
}

/// The statement creating `helper` in the `sqlbabel` schema.
pub(crate) fn definition(helper: &HelperMacro) -> String {
    format!(
        "CREATE OR REPLACE MACRO {HELPER_CALL_PREFIX}{}({}) AS {}",
        helper.name,
        helper.parameters.join(", "),
        (helper.body)()
    )
}
