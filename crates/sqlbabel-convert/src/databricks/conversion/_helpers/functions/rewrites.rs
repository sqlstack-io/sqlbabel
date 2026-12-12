//! Functions DuckDB names or bounds differently, rewritten to give Databricks's results exactly.

use sqlbabel_diagnostics::failures::constants::USER_RAISED;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::DATABRICKS_SESSION_ZONE;

use crate::databricks::conversion::_helpers::expressions::literals::{
    cast_value, quoted_text, typed,
};
use crate::databricks::conversion::_helpers::expressions::operators::{
    as_type, common_type, comparable,
};
use crate::databricks::conversion::_helpers::functions::arrays::{
    array_length_rewrite, array_rewrite,
};
use crate::databricks::conversion::_helpers::functions::dates::{
    date_plus_days, date_rewrite, epoch_bounded,
};
use crate::databricks::conversion::_helpers::functions::digests::digest_rewrite;
use crate::databricks::conversion::_helpers::functions::encodings::encoding_rewrite;
use crate::databricks::conversion::_helpers::functions::formats::{
    format_rewrite, number_format_rewrite,
};
use crate::databricks::conversion::_helpers::functions::geometries::geometry_rewrite;
use crate::databricks::conversion::_helpers::functions::indexes::index_rewrite;
use crate::databricks::conversion::_helpers::functions::intervals::{
    interval_product, interval_quotient, interval_rewrite,
};
use crate::databricks::conversion::_helpers::functions::ips::ip_rewrite;
use crate::databricks::conversion::_helpers::functions::jsons::json_rewrite;
use crate::databricks::conversion::_helpers::functions::maps::map_rewrite;
use crate::databricks::conversion::_helpers::functions::maths::math_rewrite;
use crate::databricks::conversion::_helpers::functions::numbers::{
    decimal_arithmetic, decimal_quotient, number_rewrite, remainder,
};
use crate::databricks::conversion::_helpers::functions::randoms::random_rewrite;
use crate::databricks::conversion::_helpers::functions::regexes::regex_rewrite;
use crate::databricks::conversion::_helpers::functions::strings::{
    digest, jvm_bounded, lpad_reaches_window, string_rewrite,
};
use crate::databricks::conversion::_helpers::functions::structs::struct_rewrite;
use crate::databricks::conversion::_helpers::functions::urls::url_rewrite;
use crate::databricks::conversion::_helpers::functions::vectors::vector_rewrite;
use crate::databricks::conversion::_helpers::functions::zones::{
    reads_session_zone, reads_zone_rules, zone_rewrite,
};
use crate::databricks::conversion::_helpers::support::guards::log_added_guards;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::databricks::conversion::_helpers::support::typing::{recorded_rejection, wider_integer};
use crate::databricks::conversion::constants::{
    ARRAY_LENGTH_RULE, ASSERTION_MESSAGE, COLUMN_PATTERN, DATE_FUNCTION_RULE, DIGEST_ERROR,
    EPOCH_FUNCTIONS, EPOCH_RANGE, FLOAT_ELEMENT_FUNCTIONS, FLOAT_ELEMENTS, FUNCTION_DIVERGENCES,
    GEOMETRY_RULE, INDEX_RULE, INT_COUNT_ERROR, IP_RULE, JAVA_DOUBLE_DIGITS, JAVA_DOUBLE_FUNCTIONS,
    LPAD_FUNCTION, LPAD_WINDOW, MAP_RULE, NULL_TYPED_FUNCTIONS, NUMBER_FUNCTION_RULE, RAISE_RULE,
    RANDOM_RULE, REGEX_RULE, REWRITE_RULE, SHA2_DEFAULT_BITS, SHA2_MISSING_BITS, SHA2_SHA256_BITS,
    STRING_FUNCTION_RULE, STRUCT_RULE, UNIX_DATE_FUNCTION,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, Literal};
use crate::databricks::maths::main::_last_place_divergence::last_place_divergence;
use crate::databricks::zones::constants::ZONE_RULES_DIVERGENCE;

/// A rewrite: the DuckDB expression for the converted arguments, `None` when they are outside it.
pub(crate) type Rewrite = fn(&[Emitted]) -> Option<Emitted>;

/// The rewrites of one family of functions, by name.
type Family = fn(&str) -> Option<Rewrite>;

/// The rule and rewrite of the function `name`, `None` when no rewrite handles it.
pub(crate) fn rewrite(name: &str) -> Option<(&'static str, Rewrite)> {
    let families: [(&str, Family); 24] = [
        (REWRITE_RULE, own_rewrite),
        (REWRITE_RULE, array_rewrite),
        (DATE_FUNCTION_RULE, date_rewrite),
        (DATE_FUNCTION_RULE, format_rewrite),
        (DATE_FUNCTION_RULE, interval_rewrite),
        (DATE_FUNCTION_RULE, zone_rewrite),
        (REGEX_RULE, regex_rewrite),
        (STRING_FUNCTION_RULE, string_rewrite),
        (STRING_FUNCTION_RULE, encoding_rewrite),
        (STRING_FUNCTION_RULE, digest_rewrite),
        (STRING_FUNCTION_RULE, json_rewrite),
        (STRING_FUNCTION_RULE, url_rewrite),
        (NUMBER_FUNCTION_RULE, number_rewrite),
        (NUMBER_FUNCTION_RULE, math_rewrite),
        (NUMBER_FUNCTION_RULE, number_format_rewrite),
        (NUMBER_FUNCTION_RULE, vector_rewrite),
        (INDEX_RULE, index_rewrite),
        (MAP_RULE, map_rewrite),
        (STRUCT_RULE, struct_rewrite),
        (ARRAY_LENGTH_RULE, array_length_rewrite),
        (RAISE_RULE, raise_rewrite),
        (IP_RULE, ip_rewrite),
        (GEOMETRY_RULE, geometry_rewrite),
        (RANDOM_RULE, random_rewrite),
    ];
    for (rule, family) in families {
        if let Some(rewrite) = family(name) {
            return Some((rule, rewrite));
        }
    }
    None
}

/// The rewrites of this module: NULL handling, string bounds and the TRY_ arithmetic.
fn own_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "NVL" | "IFNULL" => first_not_null,
        "NVL2" => nvl2,
        "NULLIF" => null_if,
        "LEFT" => left,
        "REPEAT" => repeat,
        "HEX" => hex,
        "SHA2" => sha2,
        "TRY_ADD" | "TRY_SUBTRACT" | "TRY_MULTIPLY" => match name {
            "TRY_ADD" => try_add,
            "TRY_SUBTRACT" => try_subtract,
            _ => try_multiply,
        },
        "TRY_DIVIDE" => try_divide,
        "TRY_MOD" => try_mod,
        "TYPEOF" => type_name,
        _ => return None,
    };
    Some(rewrite)
}

/// `rewrite` applied to the converted arguments of `name`, or the refusal of arguments outside it.
pub(crate) fn applied(
    name: &str,
    (rule, rewrite): (&'static str, Rewrite),
    values: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(rule);
    let untyped = values
        .iter()
        .any(|value| value.data_type == DatabricksType::Null);
    if untyped && rule != REWRITE_RULE && !NULL_TYPED_FUNCTIONS.contains(&name) {
        return Err(refused_function(
            name,
            format!("no rule types {name} of a bare NULL"),
        ));
    }
    let float_elements = values.iter().any(
        |value| matches!(value.data_type, DatabricksType::Array(element) if element.is_float()),
    );
    if float_elements && FLOAT_ELEMENT_FUNCTIONS.contains(&name) {
        return Err(outside_function(name, FLOAT_ELEMENTS.to_owned()));
    }
    let converted = rewrite(values).ok_or_else(|| {
        let names: Vec<String> = values.iter().map(|value| value.data_type.name()).collect();
        let names = names.join(", ");
        let reason =
            format!("no rule converts {name} of ({names}): the arguments are outside its rewrite");
        match recorded_rejection(name, &names) {
            true => outside_function(name, reason),
            false => refused_function(name, reason),
        }
    })?;
    if let Some(divergence) = FUNCTION_DIVERGENCES
        .iter()
        .find(|(function, _)| *function == name)
        .map(|(_, divergence)| *divergence)
        .or_else(|| last_place_divergence(name))
    {
        site.log.divergence(divergence, &format!("fn:{name}"));
    }
    if reads_zone_rules(name, values) {
        site.log
            .divergence(ZONE_RULES_DIVERGENCE, &format!("fn:{name}"));
    }
    if reads_session_zone(name, values) {
        site.log
            .divergence(DATABRICKS_SESSION_ZONE, &format!("fn:{name}"));
    }
    let inputs: Vec<&str> = values.iter().map(|value| value.sql.as_str()).collect();
    log_added_guards(&converted.sql, &inputs, (&format!("fn:{name}"), site.log));
    if EPOCH_FUNCTIONS.contains(&name) && epoch_bounded(values)
        || name == UNIX_DATE_FUNCTION
            && !values.iter().all(|value| {
                matches!(
                    value.data_type,
                    DatabricksType::TinyInt | DatabricksType::SmallInt
                )
            })
    {
        site.log.divergence(EPOCH_RANGE, &format!("fn:{name}"));
    }
    if name == LPAD_FUNCTION && lpad_reaches_window(values) {
        site.log.divergence(LPAD_WINDOW, "fn:LPAD");
    }
    if JAVA_DOUBLE_FUNCTIONS.contains(&name)
        && values
            .first()
            .is_some_and(|number| number.data_type == DatabricksType::Double)
    {
        site.log
            .divergence(JAVA_DOUBLE_DIGITS, &format!("fn:{name}"));
    }
    if rule == REGEX_RULE
        && values
            .get(1)
            .is_some_and(|pattern| pattern.literal.is_none())
    {
        site.log.divergence(COLUMN_PATTERN, &format!("fn:{name}"));
    }
    Ok(converted)
}

/// `NVL(a, b)` and `IFNULL(a, b)`: `coalesce` over one type.
fn first_not_null(values: &[Emitted]) -> Option<Emitted> {
    let [_, _] = values else { return None };
    let common = known(common_type(values)?)?;
    let sqls: Vec<String> = values.iter().map(|value| as_type(value, common)).collect();
    Some(typed(format!("coalesce({})", sqls.join(", ")), common))
}

/// `NULLIF(a, b)`: NULL when `a` equals `b` as Databricks compares them, else `a` with its own type.
fn null_if(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = values else { return None };
    let result = known(left.data_type)?;
    let (a, b) = comparable(left, right)?;
    Some(typed(
        format!("(CASE WHEN {a} = {b} THEN NULL ELSE {} END)", left.sql),
        result,
    ))
}

/// `NVL2(a, b, c)`: `b` when `a` is not NULL, else `c`.
fn nvl2(values: &[Emitted]) -> Option<Emitted> {
    let [test, present, absent] = values else {
        return None;
    };
    let common = known(common_type(&values[1..])?)?;
    Some(typed(
        format!(
            "CASE WHEN {} IS NOT NULL THEN {} ELSE {} END",
            test.sql,
            as_type(present, common),
            as_type(absent, common)
        ),
        common,
    ))
}

/// `LEFT(s, n)`: '' when `n` is zero or negative, where DuckDB would count from the end.
fn left(values: &[Emitted]) -> Option<Emitted> {
    let [text, length] = values else { return None };
    let length = &int_count(length)?;
    match (text.data_type, small_integer(length.data_type)) {
        (DatabricksType::String, true) => Some(typed(
            format!(
                "CASE WHEN {text} IS NULL THEN NULL WHEN {length} <= 0 THEN '' ELSE left({text}, {length}) END",
                text = text.sql,
                length = length.sql
            ),
            DatabricksType::String,
        )),
        _ => None,
    }
}

/// `REPEAT(s, n)`, '' for a zero or negative count in both engines, raising as Spark does where the repeated string has more bytes than the JVM allocates.
fn repeat(values: &[Emitted]) -> Option<Emitted> {
    let [text, count] = values else { return None };
    let count = &int_count(count)?;
    match (text.data_type, small_integer(count.data_type)) {
        (DatabricksType::String, true) => {
            let (s, n) = (&text.sql, &count.sql);
            Some(typed(
                format!(
                    "(CASE WHEN {n} <= 1 THEN repeat({s}, {n}) ELSE {} END)",
                    jvm_bounded(
                        &format!("CAST(strlen({s}) AS BIGINT) * {n}"),
                        &format!("repeat({s}, {n})")
                    ),
                ),
                DatabricksType::String,
            ))
        }
        _ => None,
    }
}

/// `HEX` of a string's UTF-8 bytes or a byte string, or of an integer as 64-bit two's complement, upper case.
fn hex(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    let sql = match value.data_type {
        DatabricksType::String | DatabricksType::Binary => value.sql.clone(),
        data_type if data_type.is_integral() => as_type(value, DatabricksType::BigInt),
        _ => return None,
    };
    Some(typed(format!("hex({sql})"), DatabricksType::String))
}

/// `SHA2(s, n)`: SHA-256 for 256 or 0, NULL for a length Databricks does not name, raising for 224, 384 and 512, which DuckDB lacks.
fn sha2(values: &[Emitted]) -> Option<Emitted> {
    let [text, bits] = values else { return None };
    let hashed = digest(std::slice::from_ref(text), "sha256")?;
    let sql = match &bits.literal {
        Some(Literal::Number(bits))
            if [SHA2_SHA256_BITS, SHA2_DEFAULT_BITS].contains(&bits.as_str()) =>
        {
            hashed.sql
        }
        Some(Literal::Number(_)) => return None,
        _ if bits.data_type.is_integral() => format!(
            "CASE WHEN {n} IS NULL THEN NULL WHEN {n} IN ({SHA2_SHA256_BITS}, {SHA2_DEFAULT_BITS}) THEN {h} \
             WHEN {n} IN ({SHA2_MISSING_BITS}) THEN error('{DIGEST_ERROR}') END",
            n = bits.sql,
            h = hashed.sql
        ),
        _ => return None,
    };
    Some(typed(sql, DatabricksType::String))
}

fn try_add(values: &[Emitted]) -> Option<Emitted> {
    try_number(values, "+")
}

fn try_subtract(values: &[Emitted]) -> Option<Emitted> {
    try_number(values, "-")
}

fn try_multiply(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = values else { return None };
    try_number(values, "*").or_else(|| interval_product(left, right, true))
}

/// `TRY_ADD`, `TRY_SUBTRACT` or `TRY_MULTIPLY` of integers, of a decimal and a decimal or an integer, or of a date and a number of days.
fn try_number(values: &[Emitted], symbol: &str) -> Option<Emitted> {
    let [left, right] = values else { return None };
    try_integer(values, symbol)
        .or_else(|| decimal_arithmetic(symbol, left, right))
        .or_else(|| date_plus_days(symbol, left, right))
}

/// `TRY_ADD`, `TRY_SUBTRACT` or `TRY_MULTIPLY` of integers: NULL when the exact result leaves the type, and an argument's own error still raised.
fn try_integer(values: &[Emitted], symbol: &str) -> Option<Emitted> {
    let [left, right] = values else { return None };
    let wider = wider_integer(left.data_type, right.data_type)?;
    let (low, high) = integer_bounds(wider)?;
    let exact = format!(
        "(CAST({} AS HUGEINT) {symbol} CAST({} AS HUGEINT))",
        as_type(left, wider),
        as_type(right, wider)
    );
    Some(typed(
        format!(
            "(CASE WHEN {exact} BETWEEN {low} AND {high} THEN CAST({exact} AS {}) END)",
            wider.duckdb_name()
        ),
        wider,
    ))
}

/// The smallest and largest value of an integer type.
fn integer_bounds(data_type: DatabricksType) -> Option<(i128, i128)> {
    let bits: u32 = match data_type {
        DatabricksType::TinyInt => 8,
        DatabricksType::SmallInt => 16,
        DatabricksType::Int => 32,
        DatabricksType::BigInt => 64,
        _ => return None,
    };
    let half: i128 = 1_i128 << (bits - 1);
    Some((-half, half - 1))
}

/// `TRY_DIVIDE` of integers: a DOUBLE quotient, NULL for a zero divisor where DuckDB gives NaN or infinity.
fn try_divide(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = values else { return None };
    if left.data_type.is_ansi_interval() {
        return interval_quotient(left, right, true);
    }
    if let Some(decimal) = decimal_quotient(left, right, true) {
        return Some(decimal);
    }
    wider_integer(left.data_type, right.data_type)?;
    let divisor = as_type(right, DatabricksType::Double);
    Some(typed(
        format!(
            "CASE WHEN {divisor} = 0 THEN NULL ELSE {} / {divisor} END",
            as_type(left, DatabricksType::Double)
        ),
        DatabricksType::Double,
    ))
}

/// `TRY_MOD`: NULL for a zero divisor, and 0 by -1, where DuckDB overflows on the minimum; an argument's own error still raises.
fn try_mod(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = values else { return None };
    let Some(wider) = wider_integer(left.data_type, right.data_type) else {
        let rest = remainder(left, right)?;
        return Some(typed(
            format!(
                "(CASE WHEN {} = 0 THEN NULL ELSE {} END)",
                right.sql, rest.sql
            ),
            rest.data_type,
        ));
    };
    let (dividend, divisor) = (as_type(left, wider), as_type(right, wider));
    Some(typed(
        format!(
            "CASE WHEN {divisor} = 0 THEN NULL WHEN {divisor} = -1 THEN {dividend} * 0 \
             ELSE {dividend} % {divisor} END"
        ),
        wider,
    ))
}

/// `TYPEOF(x)`: the argument's type in Databricks's lower-case spelling, whatever its value; `None` for a map or struct, whose result-metadata spelling adds spaces and lower-cases field names Databricks keeps.
fn type_name(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    if matches!(
        value.data_type,
        DatabricksType::Map(..) | DatabricksType::Struct(_) | DatabricksType::StructArray(_)
    ) {
        return None;
    }
    let name = value.data_type.name().to_ascii_lowercase();
    Some(typed(format!("'{name}'"), DatabricksType::String))
}

/// A count argument as Databricks reads it: an INT as it is, a BIGINT as INT inside INT's range, raising outside it.
pub(crate) fn int_count(value: &Emitted) -> Option<Emitted> {
    match value.data_type {
        data_type if small_integer(data_type) => Some(value.clone()),
        DatabricksType::BigInt => Some(typed(
            format!(
                "(CASE WHEN {n} IS NULL OR {n} BETWEEN {min} AND {max} THEN CAST({n} AS INTEGER) \
                 ELSE CAST(error({error}) AS INTEGER) END)",
                n = value.sql,
                min = i32::MIN,
                max = i32::MAX,
                error = quoted_text(INT_COUNT_ERROR),
            ),
            DatabricksType::Int,
        )),
        _ => None,
    }
}

/// A count argument Databricks takes as INT without a cast.
pub(crate) fn small_integer(data_type: DatabricksType) -> bool {
    matches!(
        data_type,
        DatabricksType::TinyInt | DatabricksType::SmallInt | DatabricksType::Int
    )
}

/// A type other than the bare NULL's.
fn known(data_type: DatabricksType) -> Option<DatabricksType> {
    match data_type {
        DatabricksType::Null => None,
        data_type => Some(data_type),
    }
}

/// The rewrites of the functions that raise the query's own error: `RAISE_ERROR` and `ASSERT_TRUE`.
pub(crate) fn raise_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "RAISE_ERROR" => raise_error,
        "ASSERT_TRUE" => assert_true,
        _ => return None,
    };
    Some(rewrite)
}

/// `value` as the text of a raised message, cast to STRING as Databricks casts it, and `null` for NULL.
fn raised_text(value: &Emitted) -> Option<String> {
    let text = match value.data_type {
        DatabricksType::String => value.sql.clone(),
        _ => cast_value(value, DatabricksType::String)?.sql,
    };
    Some(format!("coalesce({text}, 'null')"))
}

/// DuckDB's `error()` raising `message`, a SQL text expression, as the query's own error.
fn user_raised(message: &str) -> String {
    format!(
        "error({} || {message})",
        quoted_text(&format!("{USER_RAISED}: "))
    )
}

/// `RAISE_ERROR(x)`: raises `x` cast to STRING, `null` for NULL, as the query's own error.
fn raise_error(values: &[Emitted]) -> Option<Emitted> {
    let [message] = values else { return None };
    Some(typed(
        user_raised(&raised_text(message)?),
        DatabricksType::Null,
    ))
}

/// `ASSERT_TRUE(c[, m])`: NULL when `c` is true; raises `m`, or a message naming the assertion, when `c` is false or NULL.
fn assert_true(values: &[Emitted]) -> Option<Emitted> {
    let (condition, message) = match values {
        [condition] => (condition, quoted_text(ASSERTION_MESSAGE)),
        [condition, message] => (condition, raised_text(message)?),
        _ => return None,
    };
    if condition.data_type != DatabricksType::Boolean {
        return None;
    }
    Some(typed(
        format!(
            "(CASE WHEN {} THEN NULL ELSE {} END)",
            condition.sql,
            user_raised(&message)
        ),
        DatabricksType::Null,
    ))
}
