//! The schema helper macros live in and the statement creating it.

/// The schema of every helper macro; converted SQL names it unquoted, as nothing else is printed.
pub const HELPER_SCHEMA: &str = "sqlbabel";
/// What opens a call of a helper macro.
pub const HELPER_CALL_PREFIX: &str = "sqlbabel.";
/// The parameter holding a raising helper's raise site, its first.
pub const SITE_PARAMETER: &str = "babel_site";
/// A JSON-held VARIANT's ordering key.
pub const VARIANT_ORDER_V1: &str = "variant_order_v1";
/// Whether values of this container kind need comparison within their kind.
pub const COMPARE_PARAMETER: &str = "babel_compare";
/// JSON text with Snowflake's escapes.
pub const JSON_ESCAPED_V1: &str = "json_escaped_v1";
/// A VARIANT cast to VARCHAR, as Snowflake writes it.
pub const VARIANT_TEXT_V1: &str = "variant_text_v1";
/// A VARIANT as JSON text, as Snowflake writes it.
pub const VARIANT_JSON_TEXT_V1: &str = "variant_json_text_v1";
/// A VARIANT cast to VARCHAR as variant_text_v1 writes it, with one escape a call.
pub const VARIANT_TEXT_V2: &str = "variant_text_v2";
/// A VARIANT as JSON text as variant_json_text_v1 writes it, with one escape a call.
pub const VARIANT_JSON_TEXT_V2: &str = "variant_json_text_v2";
/// A VARIANT cast to a NUMBER.
pub const VARIANT_NUMBER_V1: &str = "variant_number_v1";
/// A VARIANT cast to FLOAT.
pub const VARIANT_FLOAT_V1: &str = "variant_float_v1";
/// A VARIANT cast to FLOAT as variant_float_v1 casts it, raising a named error for hexadecimal text.
pub const VARIANT_FLOAT_V2: &str = "variant_float_v2";
/// A VARIANT cast to BOOLEAN.
pub const VARIANT_BOOLEAN_V1: &str = "variant_boolean_v1";
/// A VARIANT cast to DATE.
pub const VARIANT_DATE_V1: &str = "variant_date_v1";
/// A VARIANT cast to TIMESTAMP_NTZ.
pub const VARIANT_TIMESTAMP_NTZ_V1: &str = "variant_timestamp_ntz_v1";
/// Text read as a timestamp, raising Snowflake's error for text it does not read.
pub const TIMESTAMP_TEXT_V1: &str = "timestamp_text_v1";
/// Text read as a timestamp, NULL for text Snowflake does not read, as TRY_ forms.
pub const TRY_TIMESTAMP_TEXT_V1: &str = "try_timestamp_text_v1";
/// Text read as a date, raising Snowflake's error for text it does not read.
pub const DATE_TEXT_V1: &str = "date_text_v1";
/// Text read as a date, NULL for text Snowflake does not read, as TRY_ forms.
pub const TRY_DATE_TEXT_V1: &str = "try_date_text_v1";
/// AUTO dates with whole-day divisors wide enough for microseconds and nanoseconds.
pub const DATE_TEXT_V2: &str = "date_text_v2";
/// The nullable AUTO date parser with wide whole-day divisors.
pub const TRY_DATE_TEXT_V2: &str = "try_date_text_v2";
/// Text read as the UTC wall time of the instant it names.
pub const ZONED_TEXT_V1: &str = "zoned_text_v1";
/// Text read as the UTC wall time of the instant it names, NULL where Snowflake reads none.
pub const TRY_ZONED_TEXT_V1: &str = "try_zoned_text_v1";
/// Text read as an instant whose offset must be +00:00.
pub const UTC_ZONED_TEXT_V1: &str = "utc_zoned_text_v1";
/// Text read as an instant whose offset must be +00:00, NULL where Snowflake reads none.
pub const TRY_UTC_ZONED_TEXT_V1: &str = "try_utc_zoned_text_v1";
/// A time zone name Snowflake was recorded accepting, raising time_zone_spelling for others.
pub const TIME_ZONE_V1: &str = "time_zone_v1";
/// Exact decimal division of unscaled integers, rounded half away from zero or truncated.
pub const DECIMAL_QUOTIENT_V1: &str = "decimal_quotient_v1";
/// Decimal long division when scaling the remainder can overflow HUGEINT.
pub const DECIMAL_QUOTIENT_V2: &str = "decimal_quotient_v2";
/// Number of decimal digits to append to the integer quotient.
pub const SHIFT_PARAMETER: &str = "babel_shift";
/// A VARIANT-held value as Snowflake writes it as JSON, doubles as `%.15e`.
pub const VARIANT_WRITTEN_V1: &str = "variant_written_v1";
/// A complete JSON exponent number in the normal DOUBLE range.
pub const JSON_EXPONENT_V1: &str = "json_exponent_v1";
/// The full read check of JSON text.
pub const JSON_READ_V1: &str = "json_read_v1";
/// The fast read check of JSON text, falling back to the full one.
pub const JSON_CHECKED_V1: &str = "json_checked_v1";
/// The full read check of JSON text, counting brackets from an initial value.
pub const JSON_READ_V2: &str = "json_read_v2";
/// The fast read check of JSON text, falling back to `json_read_v2`.
pub const JSON_CHECKED_V2: &str = "json_checked_v2";
/// The fast read check with bare invalid tokens handled by TRY_PARSE_JSON.
pub const JSON_CHECKED_V3: &str = "json_checked_v3";
/// The fast read check for simple single-quoted strings and malformed tokens.
pub const JSON_CHECKED_V4: &str = "json_checked_v4";
/// The fast read check for a single bare key with an integer value.
pub const JSON_CHECKED_V5: &str = "json_checked_v5";
/// A guarded read after normalizing whole Snowflake tokens and single-entry objects.
pub const JSON_CHECKED_V6: &str = "json_checked_v6";
/// Whole numeric tokens, simple object members and malformed documents.
pub const JSON_CHECKED_V7: &str = "json_checked_v7";
/// The full read check of JSON text for Databricks's reader.
pub const DATABRICKS_JSON_READ_V1: &str = "databricks_json_read_v1";
/// The fast read check of JSON text, falling back to `databricks_json_read_v1`.
pub const DATABRICKS_JSON_CHECKED_V1: &str = "databricks_json_checked_v1";
/// The full read check of JSON text for Databricks's reader into a top-level MAP, admitting repeated top-level keys.
pub const DATABRICKS_JSON_READ_V2: &str = "databricks_json_read_v2";
/// The fast read check of JSON text into a top-level MAP, falling back to `databricks_json_read_v2`.
pub const DATABRICKS_JSON_CHECKED_V2: &str = "databricks_json_checked_v2";
/// The statement creating the schema, before any helper macro.
pub const CREATE_HELPER_SCHEMA: &str = "CREATE SCHEMA IF NOT EXISTS sqlbabel";
/// The parameter holding the VARIANT a writing or casting macro reads.
pub const VALUE_PARAMETER: &str = "babel_value";
/// The parameter holding the JSON text a reading or escaping macro reads.
pub const TEXT_PARAMETER: &str = "babel_text";
/// The parameter holding a NULL of the NUMBER type the number macro casts to.
pub const NUMBER_TYPE_PARAMETER: &str = "babel_type";
/// The parameter holding the largest value of that type.
pub const NUMBER_LARGEST_PARAMETER: &str = "babel_largest";
/// The parameter holding whether the read check makes unfinished text NULL, as TRY_PARSE_JSON.
pub const TRYING_PARAMETER: &str = "babel_trying";
/// The parameter listing the paths of objects whose keys the fast read check checks.
pub const OBJECTS_PARAMETER: &str = "babel_objects";
/// The parameter listing the paths of values the fast read check checks at every depth.
pub const VALUES_PARAMETER: &str = "babel_values";
/// The parameter holding the unscaled dividend of the quotient macro.
pub const DIVIDEND_PARAMETER: &str = "babel_dividend";
/// The parameter holding the unscaled divisor of the quotient macro.
pub const DIVISOR_PARAMETER: &str = "babel_divisor";
/// The parameter holding 10 to the places the quotient macro shifts the dividend.
pub const POWER_PARAMETER: &str = "babel_power";
/// The parameter holding the divisor magnitude from which the quotient needs more than 128 bits.
pub const LIMIT_PARAMETER: &str = "babel_limit";
/// The parameter holding whether the quotient macro rounds, half away from zero, or truncates.
pub const ROUNDED_PARAMETER: &str = "babel_rounded";
