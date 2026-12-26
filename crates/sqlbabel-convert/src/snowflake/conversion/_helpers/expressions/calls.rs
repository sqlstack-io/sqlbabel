//! Generic function calls and aggregates.

use serde_json::Value;
use sqlbabel_blocks::aggregates::constants::EXTREME_KEY_TIES;
use sqlbabel_blocks::aggregates::main::json_variant_extreme::json_variant_extreme;
use sqlbabel_blocks::arrays::constants::ARRAY_SORT_ORDER;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::exact_decimal_divide::exact_decimal_divide;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_blocks::blocks::models::Divisor;
use sqlbabel_blocks::floats::constants::FLOAT_SUM_ORDER;
use sqlbabel_blocks::floats::main::exact_float_average::exact_float_average;
use sqlbabel_blocks::floats::main::exact_float_sum::exact_float_sum;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::INVALID_PARAMETER_VALUE;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::constants::{
    COUNT_PRECISION, MAX_PRECISION, SUM_EXTRA_DIGITS,
};
use sqlbabel_semantics::snowflake::typing::main::average::average;
use sqlbabel_semantics::snowflake::typing::main::count::count;
use sqlbabel_semantics::snowflake::typing::main::framed_average::framed_average;
use sqlbabel_semantics::snowflake::typing::main::sum::sum;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::arrays::array_function;
use crate::snowflake::conversion::_helpers::expressions::atoms::lateral_sequence;
use crate::snowflake::conversion::_helpers::expressions::casts::zoned_text;
use crate::snowflake::conversion::_helpers::expressions::casts::{
    cast_to, to_boolean_call, to_double_call, to_number_call, to_varchar_call,
};
use crate::snowflake::conversion::_helpers::expressions::conditionals::{
    decode, div0, null_if_zero, nvl2, zero_if_null,
};
use crate::snowflake::conversion::_helpers::expressions::conditionals::{
    unified, unified_reading_text,
};
use crate::snowflake::conversion::_helpers::expressions::encodings::encoding;
use crate::snowflake::conversion::_helpers::expressions::geometry::{
    geometry_reader, spatial_relation,
};
use crate::snowflake::conversion::_helpers::expressions::hashing::hash_call;
use crate::snowflake::conversion::_helpers::expressions::lambdas::{lambda_call, reduce_call};
use crate::snowflake::conversion::_helpers::expressions::numeric_functions::{
    absolute, bit_position, bitwise, boolean_scalar, factorial, float_math, logarithm, power,
    rounding, sign, vector_aggregate, vector_metric, width_bucket,
};
use crate::snowflake::conversion::_helpers::expressions::objects::{
    object_construct, object_delete, object_insert,
};
use crate::snowflake::conversion::_helpers::expressions::operators::{
    comparable, equal_null, mod_call,
};
use crate::snowflake::conversion::_helpers::expressions::periods::period_call;
use crate::snowflake::conversion::_helpers::expressions::project_functions::{
    override_call, project_call,
};
use crate::snowflake::conversion::_helpers::expressions::scalar::{
    calls_volatile, convert_expression,
};
use crate::snowflake::conversion::_helpers::expressions::semi_structured::{
    parse_json, variant_get, variant_inspect,
};
use crate::snowflake::conversion::_helpers::expressions::statistics::regression_value;
use crate::snowflake::conversion::_helpers::expressions::strings::{
    bytes_as_text, chr, concatenate, concatenate_with_separator, edit_distance, hex_encode,
    initcap, jaro_winkler, repeat, text_contains, text_md5, text_operand, text_sha2, trim_call,
    try_hex_decode,
};
use crate::snowflake::conversion::_helpers::expressions::temporal::temporal_cast;
use crate::snowflake::conversion::_helpers::expressions::temporal::{current_time, weekday};
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::{
    add_months, calendar_name, convert_timezone, date_add, date_diff_call, date_from_parts_call,
    date_part, date_trunc, last_day, months_between, temporal_text, time_from_parts, time_slice,
    timestamp_from_parts_call, to_time, to_timestamp, to_timestamp_tz, variant_clock,
};
use crate::snowflake::conversion::_helpers::expressions::text_functions::{
    left_right, like_call, pad, regexp, replace, split_part, stripped_type_name, suffixed_column,
    system_typeof_call, translate, type_name,
};
use crate::snowflake::conversion::_helpers::expressions::text_scalars::text_scalar;
use crate::snowflake::conversion::_helpers::expressions::text_search::charindex_call;
use crate::snowflake::conversion::_helpers::expressions::variants::variant_function;
use crate::snowflake::conversion::_helpers::support::divergence::{allows, diverge};
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted, SequenceInput};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::steps::float_sum;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, field, flag, function_construct, integer_literal, list, node_construct, node_kind,
    payload_object, require_understood,
};
use crate::snowflake::conversion::_helpers::support::typed_leaves::compared_by_text;
use crate::snowflake::conversion::constants::MAX_KIND;
use crate::snowflake::conversion::constants::{
    AS_TIMESTAMP_TZ, AVERAGE, AVG_NAME, COUNT, ENCODING_RULE, GENERATOR_RULE,
    GENERATOR_SEQUENCE_COLUMN, LATERAL_INPUT_ID, LEAST_GREATEST, LOCAL_ZONE_SUFFIX, MIN_MAX,
    MIN_MAX_FLOAT, NOT_SNOWFLAKE_FUNCTIONS, NULLIF, PART_FUNCTIONS_PAIR, PERIOD_BEGIN,
    PERIOD_CONTAINS, REGEXP_LIKE_NAME, RLIKE_PAIR, SORTED_ARRAY_FUNCTION, STAR_KIND,
    STATEMENT_CLOCKS, SUM, SUM_FLOAT, TEXT_SCALAR, TIMESTAMPDIFF_PAIR, TO_DATE_NAME,
    TO_TIMESTAMP_NTZ_NAME, TRIM, TRY_PREFIX, VARIANT_MAX,
};
use sqlbabel_policy::policy::constants::NUMERIC_RANGE;

/// The suffix of LEAST and GREATEST forms that skip NULL arguments.
const IGNORE_NULLS_SUFFIX: &str = "_IGNORE_NULLS";

/// A generator's zero-based sequence, wrapping to zero or the signed minimum.
fn generator_sequence(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(GENERATOR_RULE);
    let signed = match arguments {
        [] => Some(false),
        [sign] if sign.get("null").is_some() => None,
        [sign] if integer_literal(sign) == Some(0) => Some(false),
        [sign] if integer_literal(sign) == Some(1) => Some(true),
        _ => {
            return Err(outside_conditions(
                construct.clone(),
                format!("{name} needs a literal sign of 0, 1 or NULL"),
            ));
        }
    };
    let [relation] = site.scope.relations.as_slice() else {
        return Err(outside_conditions(
            construct.clone(),
            format!("{name} in a query level not reading only a generator"),
        ));
    };
    if site.context.sequence_input != Some(SequenceInput::Generator) {
        return Err(outside_conditions(
            construct.clone(),
            format!("{name} over a relation other than a generator"),
        ));
    }
    let (precision, wrap) = match name {
        "SEQ1" => (3, Some(i32::from(i8::MAX) + 1)),
        "SEQ2" => (5, Some(i32::from(i16::MAX) + 1)),
        "SEQ4" => (10, None),
        _ => (19, None),
    };
    let data_type = SnowflakeType::Number {
        precision,
        scale: 0,
    };
    let read = format!(
        "{}.{}",
        quoted_identifier(&relation.alias, log),
        quoted_identifier(GENERATOR_SEQUENCE_COLUMN, log)
    );
    let read = match (signed, wrap) {
        (None, _) => raised(&tagged_message(
            INVALID_PARAMETER_VALUE,
            "Invalid parameter value: NULL. Reason: sign must not be NULL",
        )),
        (Some(true), Some(bound)) => format!("(({read} + {bound}) % {} - {bound})", bound * 2),
        (_, Some(bound)) => format!("({read} % {bound})"),
        (_, None) => read,
    };
    Ok(Emitted::new(
        cast(&read, data_type, log)
            .map_err(|reason| outside_conditions(construct.clone(), reason))?,
        data_type,
    ))
}

fn identifier_column(
    args: &[Value],
    construct: Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let column = super::super::support::tree::literal_identifier(args).ok_or_else(|| {
        outside_conditions(construct, "expected one unquoted column name".to_owned())
    })?;
    super::atoms::column(&column, site)
}

/// NULLIF, LTRIM, RTRIM and CONCAT, which the parser keeps as generic calls.
pub(crate) fn convert_function(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let payload = payload_object(payload, &node_construct("function"))?;
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase();
    let construct = function_construct(&name);
    if let Some((resolved, spec)) = site.context.schema.functions.get_key_value(&name) {
        require_understood(payload, &["name", "args"], &construct)?;
        return project_call((resolved, spec), list(payload, "args"), &construct, site);
    }
    if let Some(replacement) = site.context.options.overrides.get(&name) {
        require_understood(payload, &["name", "args"], &construct)?;
        return override_call(replacement, list(payload, "args"), &construct, site);
    }
    if NOT_SNOWFLAKE_FUNCTIONS.contains(&name.as_str()) {
        return Err(missing(
            construct,
            format!("not in Snowflake's function reference: {name}"),
        ));
    }
    let understood: &[&str] = match name.as_str() {
        "CURRENT_DATE" | "CURRENT_TIMESTAMP" | "CURRENT_TIME" | "LOCALTIME" | "LOCALTIMESTAMP" => {
            &["name", "args", "no_parens"]
        }
        "DATE_PART" => &["name", "args", "from_separator"],
        _ => &["name", "args"],
    };
    require_understood(payload, understood, &construct)?;
    let arguments = list(payload, "args");
    if matches!(name.as_str(), "BITMAP_COUNT" | "BITMAP_TO_ARRAY") {
        return super::bitmaps::read(&name, arguments, site);
    }
    if let Some(result) = super::h3::read(&name, arguments, site)? {
        return Ok(result);
    }
    if let ("ARRAY_SIZE", [value]) = (name.as_str(), arguments)
        && let Some(result) = super::structured::constructor(value, true, site)
    {
        return result;
    }
    if let ("ARRAY_SIZE" | "MAP_SIZE", [value]) = (name.as_str(), arguments)
        && let Some(result) =
            super::structured::read(value, super::structured::Read::Size(&name), site)
    {
        return result;
    }
    if (name != SORTED_ARRAY_FUNCTION || arguments.len() != 1)
        && let Some(converted) = array_function(&name, arguments, &construct, site)
    {
        return converted;
    }
    if let ("TYPEOF" | AS_TIMESTAMP_TZ, [value]) = (name.as_str(), arguments)
        && let Some(clock) = variant_clock(value, site)
    {
        let _rule = site
            .context
            .log
            .rule(crate::snowflake::conversion::constants::TO_VARIANT_RULE);
        let operand = convert_expression(clock, site)?;
        if name == AS_TIMESTAMP_TZ {
            return Ok(operand);
        }
        let _inspect = site
            .context
            .log
            .rule(crate::snowflake::conversion::constants::VARIANT_TYPE_NAME);
        return Ok(Emitted::new(
            format!(
                "CASE WHEN {} IS NOT NULL THEN 'TIMESTAMP_TZ' END",
                operand.clock_text.unwrap_or(operand.sql)
            ),
            SnowflakeType::Varchar,
        ));
    }
    if let [value] = arguments
        && let Some(result) = super::variants::direct_kind(&name, value, site)?
    {
        return Ok(result);
    }
    match (name.as_str(), arguments) {
        ("IDENTIFIER", args) => identifier_column(args, construct, site),
        ("NULLIF", [left, right]) => nullif(left, right, site),
        ("LTRIM" | "RTRIM", [text, rest @ ..]) if rest.len() <= 1 => {
            let _rule = site.context.log.rule(TRIM);
            let text = text_operand(text, &construct, site)?;
            let characters = match rest.first() {
                Some(characters) => Some(text_operand(characters, &construct, site)?),
                None => None,
            };
            Ok(Emitted::new(
                trim_call(&name.to_ascii_lowercase(), &text, characters.as_deref()),
                SnowflakeType::Varchar,
            ))
        }
        ("CONCAT", parts) if !parts.is_empty() => {
            concatenate(&parts.iter().collect::<Vec<_>>(), &construct, site)
        }
        ("CONCAT_WS", parts) => concatenate_with_separator(parts, &construct, site),
        ("CONTAINS", parts) => text_contains(parts, &construct, site),
        ("LIKE" | "ILIKE", parts) => like_call(&name, parts, &construct, site),
        (
            "ASCII" | "UNICODE" | "BIT_LENGTH" | "OCTET_LENGTH" | "REVERSE" | "SPACE"
            | "RTRIMMED_LENGTH" | "INSERT" | "STRTOK" | "STRTOK_TO_ARRAY" | "SOUNDEX"
            | "FORMAT_STRING_TEMPLATE" | "SOUNDEX_P123" | "SEARCH_IP" | "SEARCH",
            parts,
        ) => {
            let _rule = site.context.log.rule(TEXT_SCALAR);
            text_scalar(&name, parts, &construct, site)
        }
        ("GROUPING" | "GROUPING_ID", parts) if site.scope.grouped && site.placement.aggregates => {
            grouping_id(parts, &construct, site)
        }
        ("EDITDISTANCE", parts) => edit_distance(parts, &construct, site),
        ("COLLATION", [input]) => super::strings::collation(input, &construct, site),
        ("JAROWINKLER_SIMILARITY", parts) => jaro_winkler(parts, &construct, site),
        ("CHARINDEX" | "POSITION", parts) => charindex_call(&name, parts, &construct, site),
        (
            "MD5_HEX"
            | "MD5_NUMBER_LOWER64"
            | "MD5_NUMBER_UPPER64"
            | "SHA1"
            | "SHA1_HEX"
            | "SHA2_HEX"
            | "BASE64_ENCODE"
            | "BASE64_DECODE_STRING"
            | "TRY_BASE64_DECODE_STRING",
            parts,
        ) | ("UUID_STRING", parts @ ([] | [_, _])) => {
            let _rule = site.context.log.rule(ENCODING_RULE);
            encoding(&name, parts, &construct, site)
        }
        ("MD5", parts) => text_md5(parts, &construct, site),
        ("MOD", parts) => mod_call(parts, &construct, site),
        ("FILTER" | "TRANSFORM", parts) => lambda_call(&name, parts, &construct, site),
        ("REDUCE", parts) => reduce_call(parts, &construct, site),
        ("INITCAP", parts) => initcap(parts, &construct, site),
        ("CHR", parts) => chr(parts, &construct, site),
        ("REPEAT", parts) => repeat(parts, &construct, site),
        ("SEQ1" | "SEQ2" | "SEQ4" | "SEQ8", parts) => {
            generator_sequence(&name, parts, &construct, site)
        }
        ("HEX_ENCODE", parts) => hex_encode(parts, &construct, site),
        ("TRY_HEX_DECODE_STRING" | "HEX_DECODE_STRING", parts) => {
            try_hex_decode(&name, parts, &construct, site)
        }
        ("SHA2", parts) => text_sha2(parts, &construct, site),
        ("TO_BOOLEAN" | "TRY_TO_BOOLEAN", parts) => to_boolean_call(&name, parts, &construct, site),
        (
            "TO_NUMBER" | "TO_DECIMAL" | "TO_NUMERIC" | "TRY_TO_NUMBER" | "TRY_TO_DECIMAL"
            | "TRY_TO_NUMERIC",
            parts,
        ) => to_number_call(&name, parts, &construct, site),
        ("TO_DOUBLE" | "TRY_TO_DOUBLE", parts) => to_double_call(&name, parts, &construct, site),
        ("TO_VARCHAR" | "TO_CHAR", [value]) => to_varchar_call(&name, value, &construct, site),
        ("TO_VARCHAR" | "TO_CHAR", [value, format]) => {
            match bytes_as_text((value, format), &construct, site)? {
                Some(text) => Ok(text),
                None => temporal_text((value, format), &construct, site),
            }
        }
        ("COMPRESS", parts) => super::encodings::compress(parts, &construct, site),
        ("DECOMPRESS_BINARY" | "DECOMPRESS_STRING", parts) => {
            super::encodings::decompress(&name, parts, &construct, site)
        }
        (
            "TRY_BASE64_DECODE_BINARY"
            | "BASE64_DECODE_BINARY"
            | "HEX_DECODE_BINARY"
            | "TRY_HEX_DECODE_BINARY"
            | "TO_BINARY"
            | "TRY_TO_BINARY"
            | "MD5_BINARY"
            | "SHA1_BINARY"
            | "SHA2_BINARY",
            parts,
        ) => super::encodings::binary_value(&name, parts, &construct, site),
        ("LPAD" | "RPAD", parts) => pad(&name, parts, &construct, site),
        ("ABS", parts) => absolute(parts, &construct, site),
        ("SIGN", parts) => sign(parts, &construct, site),
        ("DECODE", parts) => decode(parts, &construct, site),
        ("HASH", parts) => hash_call(parts, &construct, site),
        ("REGR_VALX" | "REGR_VALY", [y, x]) => regression_value(
            &name,
            (convert_expression(y, site)?, convert_expression(x, site)?),
            &construct,
            site.context,
        ),
        (
            "ST_ASWKT" | "ST_ASGEOJSON" | "ST_ASTEXT" | "ST_ASEWKT" | "ST_ASWKB" | "ST_ASBINARY"
            | "ST_ASEWKB" | "ST_SRID" | "ST_ISVALID" | "ST_X" | "ST_Y" | "ST_XMIN" | "ST_YMIN"
            | "ST_XMAX" | "ST_YMAX" | "ST_AREA" | "ST_LENGTH" | "ST_PERIMETER" | "ST_NPOINTS" | "ST_DIMENSION",
            [value],
        ) => geometry_reader(&name, value, &construct, site),
        (
            "ST_MAKELINE" | "ST_CONTAINS" | "ST_WITHIN" | "ST_COVERS" | "ST_COVEREDBY" | "ST_DISJOINT"
            | "ST_INTERSECTS" | "ST_DISTANCE" | "ST_AZIMUTH" | "ST_HAUSDORFFDISTANCE",
            [left, right],
        ) => spatial_relation(&name, (left, right), &construct, site),
        ("ST_GEOHASH", parts) => super::spatial_readers::encode_geohash(parts, site)?.ok_or_else(|| {
            outside_conditions(construct.clone(), "expected a point with a literal geohash precision".to_owned())
        }),
        ("ST_DWITHIN", [left, right, radius]) => {
            super::geometry::within_distance((left, right), radius, &construct, site)
        }
        ("ZEROIFNULL", parts) => zero_if_null(parts, &construct, site),
        ("DIV0", parts) => div0(parts, false, &construct, site),
        ("DIV0NULL", parts) => div0(parts, true, &construct, site),
        ("NULLIFZERO", parts) => null_if_zero(parts, &construct, site),
        ("LN" | "EXP" | "SQRT", parts) => logarithm(&name, parts, &construct, site),
        (
            "PI" | "ACOS" | "ACOSH" | "ASIN" | "ASINH" | "ATAN" | "ATANH" | "ATAN2" | "COS"
            | "COSH" | "COT" | "SIN" | "SINH" | "TAN" | "TANH" | "DEGREES" | "RADIANS" | "CBRT"
            | "SQUARE" | "LOG" | "HAVERSINE",
            parts,
        ) => float_math(&name, parts, &construct, site),
        (
            "VECTOR_INNER_PRODUCT"
            | "VECTOR_COSINE_SIMILARITY"
            | "VECTOR_L1_DISTANCE"
            | "VECTOR_L2_DISTANCE",
            [left, right],
        ) => vector_metric(&name, (left, right), &construct, site),
        ("VECTOR_AVG" | "VECTOR_MAX" | "VECTOR_MIN" | "VECTOR_SUM", [arg])
            if site.placement.aggregates =>
        {
            vector_aggregate(&name, arg, &construct, site)
        }
        ("FACTORIAL", [arg]) => factorial(arg, &construct, site),
        ("WIDTH_BUCKET", parts) => width_bucket(parts, &construct, site),
        ("POWER" | "POW", parts) => power(parts, &construct, site),
        ("EQUAL_NULL", parts) => equal_null(parts, &construct, site),
        ("ROUND" | "CEIL" | "FLOOR" | "TRUNC" | "TRUNCATE", parts) => {
            rounding(&name, parts, &construct, site)
        }
        ("BITAND" | "BITOR" | "BITXOR", parts) => bitwise(&name, parts, &construct, site),
        ("BOOLAND" | "BOOLOR" | "BOOLXOR" | "BOOLNOT", parts) => {
            boolean_scalar(&name, parts, &construct, site)
        }
        (
            "BITNOT"
            | "GETBIT"
            | "BITSHIFTLEFT"
            | "BITSHIFTRIGHT"
            | "BITMAP_BUCKET_NUMBER"
            | "BITMAP_BIT_POSITION"
            | "BITMAP_ABSOLUTE_POSITION",
            parts,
        ) => bit_position(&name, parts, &construct, site),
        ("LEFT" | "RIGHT", [text, length]) => left_right(&name, (text, length), &construct, site),
        ("REPLACE", parts) if (2..=3).contains(&parts.len()) => replace(parts, &construct, site),
        ("TRANSLATE", parts) => translate(parts, &construct, site),
        ("SPLIT_PART", parts) => split_part(parts, &construct, site),
        ("REGEXP_REPLACE", [typed, pattern, replacement])
            if system_typeof_call(typed).is_some() || suffixed_column(typed, site) =>
        {
            stripped_type_name((typed, pattern, replacement), site)
        }
        ("SYSTEM$TYPEOF", [operand]) => type_name(operand, false, site),
        ("SYSTEM$TYPEOF", _) => Err(outside_conditions(
            construct,
            "SYSTEM$TYPEOF with these arguments".to_owned(),
        )),
        (
            "REGEXP_LIKE" | "REGEXP_REPLACE" | "REGEXP_SUBSTR" | "REGEXP_SUBSTR_ALL"
            | "REGEXP_COUNT" | "REGEXP_INSTR",
            parts,
        ) => regexp(&name, parts, &construct, site),
        ("RLIKE", parts) => {
            site.context.log.equivalence(RLIKE_PAIR);
            regexp(REGEXP_LIKE_NAME, parts, &construct, site)
        }
        ("DATE_PART" | "EXTRACT", [unit, value]) => date_part(unit, value, &construct, site),
        (
            "DAYOFMONTH" | "DAYOFWEEK" | "DAYOFYEAR" | "WEEK" | "WEEKISO" | "WEEKOFYEAR"
            | "YEAROFWEEK" | "YEAROFWEEKISO",
            [value],
        ) => date_part(&Value::String(name), value, &construct, site),
        ("DAYOFWEEKISO", [value]) => {
            site.context.log.equivalence(PART_FUNCTIONS_PAIR);
            let unit = serde_json::json!({ "var": { "this": "DAYOFWEEKISO" } });
            date_part(&unit, value, &construct, site)
        }
        ("DATEDIFF", parts) => date_diff_call(parts, &construct, site),
        ("TIMESTAMPDIFF", parts) => {
            site.context.log.equivalence(TIMESTAMPDIFF_PAIR);
            date_diff_call(parts, &construct, site)
        }
        ("TO_TIME" | "TRY_TO_TIME" | "TIME", parts) => to_time(&name, parts, &construct, site),
        ("DATE_FROM_PARTS", parts) => date_from_parts_call(parts, &construct, site),
        ("TIME_FROM_PARTS", parts) => time_from_parts(parts, &construct, site),
        (
            "TIMESTAMP_FROM_PARTS"
            | "TIMESTAMP_NTZ_FROM_PARTS"
            | "TIMESTAMP_LTZ_FROM_PARTS"
            | "TIMESTAMP_TZ_FROM_PARTS",
            parts,
        ) => timestamp_from_parts_call(&name, parts, &construct, site),
        (_, parts) if STATEMENT_CLOCKS.iter().any(|id| id.strip_prefix("fn:") == Some(name.as_str())) => {
            current_time(&name, parts, &construct, site)
        }
        ("DATE_TRUNC", [unit, value]) => date_trunc(unit, value, &construct, site),
        ("TIME_SLICE", parts) => time_slice(parts, &construct, site),
        ("DAYNAME", [value]) => calendar_name(value, "%a", &construct, site),
        ("MONTHNAME", [value]) => calendar_name(value, "%b", &construct, site),
        (PERIOD_BEGIN | "PERIOD_END", [_])
        | (
            PERIOD_CONTAINS
            | "PERIOD_EQUALS"
            | "PERIOD_MEETS"
            | "PERIOD_OVERLAPS"
            | "PERIOD_PRECEDES"
            | "PERIOD_SUCCEEDS"
            | "PERIOD_IMMEDIATELY_PRECEDES"
            | "PERIOD_IMMEDIATELY_SUCCEEDS",
            [_, _],
        ) => period_call(&name, arguments, &construct, site),
        ("NEXT_DAY", [value, day]) => weekday((value, day), "snowflake.next_day", &construct, site),
        ("PREVIOUS_DAY", [value, day]) => weekday((value, day), "snowflake.previous_day", &construct, site),
        ("LAST_DAY", parts) => last_day(parts, &construct, site),
        ("ADD_MONTHS", parts) => add_months(parts, &construct, site),
        ("MONTHS_BETWEEN", parts) => months_between(parts, &construct, site),
        ("DATEADD" | "TIMEADD" | "TIMESTAMPADD", [unit, amount, value]) => {
            date_add((unit, amount, value), &construct, site)
        }
        ("CONVERT_TIMEZONE", parts) => convert_timezone(parts, &construct, site),
        ("PARSE_XML" | "CHECK_XML" | "XMLGET" | "TO_XML", parts) => {
            super::xml::xml_call(parts, &construct, site)
        }
        ("PARSE_JSON" | "TRY_PARSE_JSON", parts) => parse_json(parts, &construct, site),
        ("TO_OBJECT", [value]) => super::semi_structured::to_object(value, &construct, site),
        ("GET" | "GET_PATH" | "GET_IGNORE_CASE" | "JSON_EXTRACT_PATH_TEXT", parts) => {
            variant_get(&name, parts, &construct, site)
        }
        ("MAP_SIZE" | "MAP_ENTRIES" | "MAP_KEYS" | "MAP_CONTAINS_KEY", parts) => {
            super::maps::read(&name, parts, &construct, site)
        }
        ("OBJECT_DELETE", parts) => object_delete(parts, &construct, site),
        (
            "OBJECT_PICK"
            | "OBJECT_KEYS"
            | "ARRAY_CONSTRUCT"
            | "ARRAY_EXCEPT"
            | "ARRAY_POSITION"
            | "ARRAY_CAT"
            | "ARRAY_COMPACT"
            | "ARRAY_SIZE"
            | "ARRAY_SORT"
            | "ARRAY_CONTAINS"
            | "ARRAY_CONSTRUCT_COMPACT"
            | "ARRAY_TO_STRING"
            | "SPLIT"
            | "PARSE_IP"
            | "PARSE_URL"
            | "TO_VARIANT"
            | "AS_ARRAY"
            | "AS_OBJECT"
            | "AS_BOOLEAN"
            | "AS_CHAR"
            | "AS_VARCHAR"
            | "AS_DOUBLE"
            | "AS_REAL"
            | "AS_INTEGER"
            | "AS_DECIMAL"
            | "AS_NUMBER"
            | "IS_DOUBLE"
            | "IS_REAL"
            | "IS_CHAR"
            | "IS_VARCHAR"
            | "IS_OBJECT"
            | "IS_ARRAY"
            | "IS_BOOLEAN"
            | "IS_DATE_VALUE"
            | "IS_DATE"
            | "IS_TIME"
            | "IS_TIMESTAMP_NTZ"
            | "IS_TIMESTAMP_LTZ"
            | "IS_TIMESTAMP_TZ"
            | "IS_BINARY",
            parts,
        ) => variant_function(&name, parts, &construct, site),
        ("OBJECT_INSERT", parts) => object_insert(parts, &construct, site),
        ("OBJECT_CONSTRUCT" | "OBJECT_CONSTRUCT_KEEP_NULL", parts) => {
            object_construct(&name, parts, &construct, site)
        }
        (
            "TYPEOF" | "IS_NULL_VALUE" | "STRIP_NULL_VALUE" | "TO_JSON" | "IS_DECIMAL"
            | "IS_INTEGER",
            parts,
        ) => variant_inspect(&name, parts, &construct, site),
        (
            "TO_TIMESTAMP"
            | "TO_TIMESTAMP_NTZ"
            | "TRY_TO_TIMESTAMP"
            | "TRY_TO_TIMESTAMP_NTZ"
            | "TO_DATE"
            | "TRY_TO_DATE",
            parts,
        ) => to_timestamp(&name, parts, &construct, site),
        ("DATE", parts) => to_timestamp(TO_DATE_NAME, parts, &construct, site),
        ("TRY_TO_TIMESTAMP_TZ", parts) => to_timestamp_tz(parts, &construct, site),
        ("TO_TIMESTAMP_LTZ", parts) => local_timestamp(parts, &construct, site),
        ("TO_TIMESTAMP_TZ" | "TRY_TO_TIMESTAMP_LTZ", [value]) => {
            zoned_text_call(&name, value, &construct, site)
        }
        ("NVL2", [tested, when_set, otherwise]) => {
            nvl2((tested, when_set, otherwise), &construct, site)
        }
        ("LEAST" | "GREATEST" | "LEAST_IGNORE_NULLS" | "GREATEST_IGNORE_NULLS", parts)
            if !parts.is_empty() =>
        {
            least_greatest(&name, parts, &construct, site)
        }
        ("MINHASH", _) => Err(outside_conditions(
            construct,
            "MINHASH requires a supported similarity reader and non-null inputs; nullable tuples need Snowflake's hash functions".to_owned(),
        )),
        ("CURRENT_DATABASE" | "CURRENT_SCHEMA" | "CURRENT_SCHEMAS", _) => Err(missing(
            construct,
            format!("{name} needs the active Snowflake namespace or search path; an unknown session does not imply an empty one"),
        )),
        ("GETVARIABLE", _) => Err(missing(
            construct,
            "GETVARIABLE needs a known session binding; a name missing from the script may still be set in Snowflake".to_owned(),
        )),
        ("ARRAY_SUM", _) => Err(missing(
            construct,
            "ARRAY_SUM needs equal-length structured arrays and preserves undefined slots where every input element is NULL".to_owned(),
        )),
        ("NORMAL" | "RANDOM" | "RANDSTR" | "UNIFORM" | "ZIPF", _) => Err(missing(
            construct,
            format!("{name} needs Snowflake's generator semantics; DuckDB cannot reproduce the same sequence"),
        )),
        ("ENCRYPT_RAW" | "DECRYPT_RAW" | "TRY_DECRYPT_RAW", _) => Err(missing(
            construct,
            format!("{name} needs compatible encryption and authentication tags, which DuckDB does not provide as scalar functions"),
        )),
        ("TO_DECFLOAT" | "TRY_TO_DECFLOAT", _) => Err(missing(
            construct,
            format!("{name} needs a decimal floating-point type; DuckDB DOUBLE loses significant digits"),
        )),
        ("HLL_ESTIMATE", [state]) => super::windows::hll_estimate(state, site),
        ("HLL_ESTIMATE" | "HLL_ACCUMULATE" | "HLL_COMBINE" | "HLL_EXPORT" | "HLL_IMPORT", _) => Err(missing(
            construct,
            format!("{name} needs Snowflake's sketch format and estimator; a distinct count cannot reproduce them"),
        )),
        ("DATASKETCHES_HLL_ESTIMATE" | "DATASKETCHES_HLL_ACCUMULATE" | "DATASKETCHES_HLL_COMBINE", _) => Err(missing(
            construct,
            format!("{name} needs a compatible DataSketches HLL state and estimator"),
        )),
        _ => Err(missing(construct, format!("no rule converts fn:{name}"))),
    }
}

/// Both spellings yield the same subtotal mask, including repeated arguments.
fn grouping_id(parts: &[Value], construct: &Construct, site: Site<'_>) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(crate::snowflake::conversion::constants::GROUP_BY);
    let columns = crate::snowflake::conversion::_helpers::queries::clauses::grouping_columns(
        parts, construct, site,
    )?;
    let data_type = count(log);
    let sql = cast(&format!("grouping_id({columns})"), data_type, log)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    Ok(Emitted::new(sql, data_type))
}

/// LEAST or GREATEST, NULL when any argument is NULL; the _IGNORE_NULLS forms skip NULLs.
fn least_greatest(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(LEAST_GREATEST);
    let mut converted: Vec<Emitted> = Vec::with_capacity(arguments.len());
    for argument in arguments {
        converted.push(convert_expression(argument, site)?);
    }
    let (branches, target) = match converted.as_slice() {
        [text, number]
            if text.data_type == SnowflakeType::Varchar
                && text.literal.is_none()
                && matches!(
                    number.data_type,
                    SnowflakeType::Number {
                        precision: MAX_PRECISION,
                        scale: 0
                    }
                ) =>
        {
            unified_reading_text(&converted, construct, site.context)?
        }
        _ => {
            for other in converted.iter().skip(1) {
                comparable(converted[0].clone(), other.clone(), construct, site.context)?;
            }
            unified(&converted, construct, site.context)?
        }
    };
    let (function, ignoring) = match name.strip_suffix(IGNORE_NULLS_SUFFIX) {
        Some(function) => (function.to_ascii_lowercase(), true),
        None => (name.to_ascii_lowercase(), false),
    };
    let call = format!("{function}({})", branches.join(", "));
    let any_null: Vec<String> = branches
        .iter()
        .map(|branch| format!("{branch} IS NULL"))
        .collect();
    let sql = match ignoring {
        true => call,
        false => format!(
            "(CASE WHEN {} THEN NULL ELSE {call} END)",
            any_null.join(" OR ")
        ),
    };
    Ok(Emitted::new(sql, target))
}

/// Array constructors write an empty array exactly as `[]`, so testing for it compares no elements.
fn nullif(left: &Value, right: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = function_construct("NULLIF");
    let _rule = site.context.log.rule(NULLIF);
    let array = |node: &Value| {
        let call = node.get("function")?.as_object()?;
        let name = call.get("name")?.as_str()?.to_ascii_uppercase();
        (matches!(name.as_str(), "ARRAY_CONSTRUCT" | "ARRAY_CONSTRUCT_COMPACT")
            && !site.context.schema.functions.contains_key(&name)
            && !site.context.options.overrides.contains_key(&name))
        .then(|| list(call, "args").len())
    };
    let empty_test =
        array(right) == Some(0) && array(left).is_some() && !calls_volatile(left, site.context);
    let column_test = array(right) == Some(0) && left.get("column").is_some();
    let left = convert_expression(left, site)?;
    let right = convert_expression(right, site)?;
    if column_test && left.data_type == SnowflakeType::SemiStructured {
        return Ok(Emitted {
            sql: format!(
                r"CASE WHEN regexp_full_match(CAST({0} AS VARCHAR), '\s*\[\s*\]\s*') THEN NULL ELSE {0} END",
                left.sql
            ),
            not_null: false,
            ..left
        });
    }
    if empty_test {
        return Ok(Emitted {
            sql: format!("NULLIF({}, {})", left.sql, right.sql),
            not_null: false,
            ..left
        });
    }
    comparable(left.clone(), right.clone(), &construct, site.context)?;
    let (branches, target) = unified(&[left, right], &construct, site.context)?;
    Ok(Emitted::new(
        format!("NULLIF({}, {})", branches[0], branches[1]),
        target,
    ))
}

/// COUNT, SUM, AVG, MIN and MAX; `window` is the OVER clause and whether it is not running.
pub(crate) fn convert_aggregate(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
    window: Option<(&str, bool)>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "star", "distinct", "name"], &construct)?;
    let placement = match window.is_some() && site.scope.grouped {
        true => Placement::GROUPED,
        false => Placement::ROW,
    };
    let call = AggregateCall {
        payload,
        site: site.placed(placement),
        over: window.map_or_else(String::new, |(window, _)| format!(" OVER ({window})")),
        framed: window.is_some_and(|(_, framed)| framed),
    };
    match kind {
        "count" => call.count(),
        "sum" => call.sum(),
        "avg" => call.average(),
        _ => call.min_max(kind),
    }
}

struct AggregateCall<'a> {
    payload: &'a Payload,
    site: Site<'a>,
    over: String,
    /// Whether the OVER clause has an explicit frame or no order, rather than a running frame.
    framed: bool,
}

impl AggregateCall<'_> {
    fn distinct(&self) -> &'static str {
        match flag(self.payload, "distinct") {
            true => "DISTINCT ",
            false => "",
        }
    }

    fn argument(&self, kind: &str) -> Result<Emitted, Refusal> {
        convert_expression(
            field(self.payload, "this", &node_construct(kind))?,
            self.site,
        )
    }

    fn count(&self) -> Result<Emitted, Refusal> {
        let log = self.site.context.log;
        let _rule = log.rule(COUNT);
        let starred = self
            .payload
            .get("this")
            .and_then(node_kind)
            .filter(|(kind, _)| *kind == STAR_KIND);
        if let Some((_, star)) = starred
            && self.over.is_empty()
            && self.distinct().is_empty()
            && star["rename"].is_null()
            && star["replace"].is_null()
            && (star["table"].is_null() || (star["except"].is_null() && star["ilike"].is_null()))
        {
            let selected = crate::snowflake::conversion::_helpers::queries::query::star(
                star, self.site, true,
            )?;
            if !selected.is_empty()
                && selected.iter().all(|(_, col)| {
                    !col.is_variant_held() && col.data_type != SnowflakeType::SemiStructured
                })
            {
                let present = selected
                    .iter()
                    .map(|(_, col)| format!("{} IS NOT NULL", col.sql))
                    .collect::<Vec<_>>()
                    .join(" AND ");
                let data_type = count(log);
                let sql = cast(
                    &format!("count(*) FILTER (WHERE {present})"),
                    data_type,
                    log,
                )
                .map_err(|reason| outside_conditions(node_construct("count"), reason))?;
                return Ok(Emitted::new(sql, data_type));
            }
        }
        if starred.is_some() || (flag(self.payload, "star") && flag(self.payload, "distinct")) {
            return Err(outside_conditions(
                node_construct("count"),
                "COUNT over a qualified star or a star with EXCLUDE, ILIKE, RENAME, REPLACE or DISTINCT, which counts other rows than COUNT(*)".to_owned(),
            ));
        }
        let inner = match flag(self.payload, "star") {
            true => "*".to_owned(),
            false
                if self
                    .payload
                    .get("this")
                    .is_some_and(|value| lateral_sequence(value, self.site)) =>
            {
                let input = quoted_identifier(&self.site.scope.relations[0].alias, log);
                format!("{}{input}.\"{LATERAL_INPUT_ID}\"", self.distinct())
            }
            false => {
                let argument = self.argument("count")?;
                match argument.data_type {
                    SnowflakeType::SemiStructured if flag(self.payload, "distinct") => {
                        return Err(outside_conditions(
                            node_construct("count"),
                            "COUNT(DISTINCT) of a VARIANT".to_owned(),
                        ));
                    }
                    SnowflakeType::SemiStructured => {
                        format!("CASE WHEN json_type({}) <> 'NULL' THEN 1 END", argument.sql)
                    }
                    _ => format!("{}{}", self.distinct(), argument.sql),
                }
            }
        };
        let data_type = count(log);
        let sql = cast(&format!("count({inner}){}", self.over), data_type, log)
            .map_err(|reason| outside_conditions(node_construct("count"), reason))?;
        Ok(Emitted::new(sql, data_type))
    }

    fn float_aggregate(&self, argument: &str, name: &str) -> Result<String, Refusal> {
        let context = self.site.context;
        let construct = function_construct(name);
        if allows(
            context,
            crate::snowflake::conversion::constants::FLOAT_SUM_ANY_ORDER,
            &construct,
        ) {
            return Ok(format!(
                "{name}({}{argument}){}",
                self.distinct(),
                self.over
            ));
        }
        diverge(context, FLOAT_SUM_ORDER, &construct)?;
        if name == AVG_NAME {
            return Ok(exact_float_average(argument, &self.over, context.log));
        }
        if self.distinct().is_empty() {
            return Ok(float_sum(argument, &self.over, context.log));
        }
        Ok(exact_float_sum(
            argument,
            self.distinct(),
            &self.over,
            context.log,
        ))
    }

    fn numeric_argument(&self, kind: &str) -> Result<Emitted, Refusal> {
        let argument = self.argument(kind)?;
        if argument.data_type != SnowflakeType::Varchar {
            return Ok(argument);
        }
        let construct = node_construct(kind);
        let sql = cast_to(&argument, "FLOAT", false, (self.site.context, &construct))
            .map_err(|reason| outside_conditions(construct, reason))?;
        Ok(Emitted::new(sql, SnowflakeType::Float))
    }

    fn sum(&self) -> Result<Emitted, Refusal> {
        let log = self.site.context.log;
        let refuse = |reason: String| outside_conditions(node_construct("sum"), reason);
        let argument = self.numeric_argument("sum")?;
        if argument.data_type == SnowflakeType::Float {
            let _float = log.rule(SUM_FLOAT);
            return Ok(Emitted::new(
                self.float_aggregate(&argument.sql, "SUM")?,
                SnowflakeType::Float,
            ));
        }
        let _rule = log.rule(SUM);
        let data_type = sum_type(argument.data_type, self.site.context, "sum").map_err(refuse)?;
        let sql = cast(
            &format!("sum({}{}){}", self.distinct(), argument.sql, self.over),
            data_type,
            log,
        )
        .map_err(refuse)?;
        Ok(Emitted::new(sql, data_type))
    }

    /// Bind SUM and COUNT outside quotient lambdas so their arguments can contain lambdas.
    fn average(&self) -> Result<Emitted, Refusal> {
        let log = self.site.context.log;
        let _rule = log.rule(AVERAGE);
        let refuse = |reason: String| outside_conditions(node_construct("avg"), reason);
        let argument = self.numeric_argument("avg")?;
        let distinct_integer = self.over.is_empty()
            && flag(self.payload, "distinct")
            && matches!(
                argument.data_type,
                SnowflakeType::Number {
                    precision: 38,
                    scale: 0
                }
            );
        if !self.framed
            && !distinct_integer
            && flag(self.payload, "distinct")
            && matches!(argument.data_type, SnowflakeType::Number { .. })
        {
            return Err(refuse(
                "AVG(DISTINCT) of a NUMBER, which Snowflake types with 3 more decimal places, not 6, and no recording shows how it rounds".to_owned(),
            ));
        }
        let data_type = match self.framed || distinct_integer {
            true => framed_average(argument.data_type, log),
            false => average(argument.data_type, log),
        }
        .map_err(refuse)?;
        if argument.data_type == SnowflakeType::Float {
            if flag(self.payload, "distinct") {
                return Err(refuse(
                    "AVG(DISTINCT) of a FLOAT has no proven conversion".to_owned(),
                ));
            }
            return Ok(Emitted::new(
                self.float_aggregate(&argument.sql, AVG_NAME)?,
                data_type,
            ));
        }
        let total = sum_type(argument.data_type, self.site.context, "avg").map_err(refuse)?;
        let SnowflakeType::Number { precision, scale } = total else {
            return Err(refuse(format!(
                "AVG of {} has no exact conversion",
                argument.data_type
            )));
        };
        let distinct = self.distinct();
        let counted = cast(
            &format!("count({distinct}{}){}", argument.sql, self.over),
            count(log),
            log,
        )
        .map_err(refuse)?;
        let total_sql = cast(
            &format!("sum({distinct}{}){}", argument.sql, self.over),
            total,
            log,
        )
        .map_err(refuse)?;
        let (divided, guarded) = exact_decimal_divide(
            ("a['n']", precision, scale),
            ("a['d']", COUNT_PRECISION, 0),
            (data_type, self.framed, Divisor::Guarded),
            log,
        )
        .map_err(refuse)?;
        if guarded {
            diverge(
                self.site.context,
                NUMERIC_RANGE,
                &function_construct(AVG_NAME),
            )?;
        }
        let divided = if distinct_integer {
            let inexact = raised("AVG(DISTINCT) requires an exact result at scale three");
            format!(
                "CASE WHEN (a['n'] % a['d']) * 1000 % a['d'] <> 0 THEN {inexact} ELSE {divided} END"
            )
        } else {
            divided
        };
        Ok(Emitted::new(
            format!(
                "list_transform([struct_pack(n := {total_sql}, d := {counted})], \
                 lambda a: CASE WHEN a['d'] = 0 THEN NULL ELSE {divided} END)[1]"
            ),
            data_type,
        ))
    }

    fn min_max(&self, kind: &str) -> Result<Emitted, Refusal> {
        let _rule = self.site.context.log.rule(MIN_MAX);
        let argument = self.argument(kind)?;
        match argument.data_type {
            SnowflakeType::Number { .. }
            | SnowflakeType::Varchar
            | SnowflakeType::Boolean
            | SnowflakeType::Date
            | SnowflakeType::Time { .. }
            | SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::TimestampTz { .. }
            | SnowflakeType::TimestampLtz { .. } => Ok(Emitted {
                utc_offset: argument.utc_offset,
                declared: argument.declared.clone(),
                ..Emitted::new(
                    format!("{kind}({}{}){}", self.distinct(), argument.sql, self.over),
                    argument.data_type,
                )
            }),
            SnowflakeType::SemiStructured
                if self.over.is_empty()
                    && self.distinct().is_empty()
                    && !argument.is_variant_held() =>
            {
                let context = self.site.context;
                let construct = node_construct(kind);
                let _variant = context.log.rule(VARIANT_MAX);
                diverge(context, EXTREME_KEY_TIES, &construct)?;
                diverge(context, ARRAY_SORT_ORDER, &construct)?;
                compared_by_text((argument.untainted, argument.sourced), &construct, context)?;
                Ok(Emitted::new(
                    json_variant_extreme(&argument.sql, kind == MAX_KIND, context.log),
                    SnowflakeType::SemiStructured,
                ))
            }
            SnowflakeType::Float => {
                let _float = self.site.context.log.rule(MIN_MAX_FLOAT);
                Ok(Emitted::new(
                    format!("{kind}({}{}){}", self.distinct(), argument.sql, self.over),
                    SnowflakeType::Float,
                ))
            }
            other => Err(outside_conditions(
                node_construct(kind),
                format!("{} of {other}", kind.to_ascii_uppercase()),
            )),
        }
    }
}

/// The SUM type; above precision 26 a total may exceed 38 digits, which relies on `numeric_range`.
fn sum_type(
    argument: SnowflakeType,
    context: &Context<'_>,
    kind: &str,
) -> Result<SnowflakeType, String> {
    let safe_precision = MAX_PRECISION - SUM_EXTRA_DIGITS;
    match argument {
        SnowflakeType::Number { precision, .. } if precision <= safe_precision => {
            sum(argument, context.log)
        }
        SnowflakeType::Number { .. } => {
            diverge(
                context,
                NUMERIC_RANGE,
                &function_construct(&kind.to_ascii_uppercase()),
            )
            .map_err(|refusal| refusal.reason)?;
            sum(argument, context.log)
        }
        other => sum(other, context.log),
    }
}

/// TO_TIMESTAMP_LTZ: of text alone, read as a cast of it is; of a DATE, cast as one is; of a number, a TIMESTAMP_NTZ or text with a format, the wall time TO_TIMESTAMP_NTZ reads, cast to TIMESTAMP_LTZ in the session's time zone, which the conversion holds as UTC.
fn local_timestamp(
    parts: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let local = |from: &Emitted, precision| {
        let to = SnowflakeType::TimestampLtz { precision };
        temporal_cast(&from.sql, (from.data_type, to), (site.context, construct))
            .map(|sql| Emitted::new(sql, to))
            .map_err(|reason| outside_conditions(construct.clone(), reason))
    };
    if let [value] = parts {
        let operand = convert_expression(value, site)?;
        match operand.data_type {
            SnowflakeType::Varchar => {
                return zoned_text(
                    &operand,
                    SnowflakeType::TimestampLtz { precision: 9 },
                    false,
                    (site.context, construct),
                )
                .map_err(|reason| outside_conditions(construct.clone(), reason));
            }
            SnowflakeType::Date => return local(&operand, 9),
            SnowflakeType::Number { .. } | SnowflakeType::TimestampNtz { .. } => {}
            other => {
                return Err(outside_conditions(
                    construct.clone(),
                    format!("TO_TIMESTAMP_LTZ of {other}"),
                ));
            }
        }
    }
    let wall = to_timestamp(TO_TIMESTAMP_NTZ_NAME, parts, construct, site)?;
    let SnowflakeType::TimestampNtz { precision } = wall.data_type else {
        return Err(outside_conditions(
            construct.clone(),
            format!("TO_TIMESTAMP_LTZ read as {}", wall.data_type),
        ));
    };
    local(&wall, precision)
}

/// TO_TIMESTAMP_TZ, TO_TIMESTAMP_LTZ and TRY_TO_TIMESTAMP_LTZ of text, read as a cast of it is.
fn zoned_text_call(
    name: &str,
    value: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let operand = convert_expression(value, site)?;
    if matches!(name, "TO_TIMESTAMP_TZ")
        && matches!(operand.data_type, SnowflakeType::Number { scale: 0, .. })
    {
        let wall = to_timestamp(
            TO_TIMESTAMP_NTZ_NAME,
            std::slice::from_ref(value),
            construct,
            site,
        )?;
        let to = SnowflakeType::TimestampTz { precision: 0 };
        let sql = temporal_cast(&wall.sql, (wall.data_type, to), (site.context, construct))
            .map_err(|reason| outside_conditions(construct.clone(), reason))?;
        return Ok(Emitted {
            utc_offset: true,
            ..Emitted::new(sql, to)
        });
    }
    if operand.data_type != SnowflakeType::Varchar {
        return Err(outside_conditions(
            construct.clone(),
            format!("{name} of {}", operand.data_type),
        ));
    }
    let to = match name.ends_with(LOCAL_ZONE_SUFFIX) {
        true => SnowflakeType::TimestampLtz { precision: 9 },
        false => SnowflakeType::TimestampTz { precision: 9 },
    };
    zoned_text(
        &operand,
        to,
        name.starts_with(TRY_PREFIX),
        (site.context, construct),
    )
    .map_err(|reason| outside_conditions(construct.clone(), reason))
}
