//! Scalar calls with a known result type and null behavior in both dialects.

use serde_json::Value;
use sqlbabel_blocks::steps::constants::STEP_CALL;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::arithmetic::{
    arithmetic, common_factor, double_call, rounding,
};
use crate::duckdb::conversion::_helpers::databricks::cells::{h3_call, h3_vertices};
use crate::duckdb::conversion::_helpers::databricks::checked_maps;
use crate::duckdb::conversion::_helpers::databricks::collections::{collection_call, set_consumer};
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    cast_type, column, expression, guard_failure,
};
use crate::duckdb::conversion::_helpers::databricks::formatting::formatted;
use crate::duckdb::conversion::_helpers::databricks::inline_text::texts;
use crate::duckdb::conversion::_helpers::databricks::json::{
    create_json, integer_text_json, json_call,
};
use crate::duckdb::conversion::_helpers::databricks::lambdas::lambda_call;
use crate::duckdb::conversion::_helpers::databricks::lists::{list_call, stable_grade};
use crate::duckdb::conversion::_helpers::databricks::math::{
    exact_result, integer_call, math_call,
};
use crate::duckdb::conversion::_helpers::databricks::patterns::regex_call;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::step_calls::step_call;
use crate::duckdb::conversion::_helpers::databricks::temporal::temporal_call;
use crate::duckdb::conversion::_helpers::databricks::text::text_call;
use crate::duckdb::conversion::_helpers::expressions::lists::integer_bins;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, list, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    CAST_RULE, CONDITIONAL_RULE, LIST_RULE, MATH_RULE, MAX_BINS, STRUCT_RULE, TEMPORAL_RULE,
    TEXT_RULE,
};
use crate::duckdb::conversion::models::DatabricksInput as Input;
use crate::duckdb::conversion::models::DuckdbType;

fn finite_expression(node: &Value, input: &Input) -> bool {
    let finite = |arg: &Value| {
        if let Ok((key, DuckdbType::Double)) = column(&arg["column"], &input.columns) {
            return matches!(input.numeric_values.iter().find(|(k, _)| *k == key), Some((_, values)) if values.iter().flatten().all(|x| x.is_finite()));
        }
        let value = arg.get("cast").map_or(arg, |cast| &cast["this"]);
        let literal = value.get("neg").map_or(value, |neg| &neg["this"]);
        matches!(literal["literal"]["value"].as_str(), Some(s) if s.parse::<f64>().is_ok_and(f64::is_finite))
    };
    if let Some(product) = node.get("mul") {
        return finite(&product["left"]) && finite(&product["right"]);
    }
    matches!(scalar(&node["function"]), Ok((name, args)) if name == "coalesce" && args.iter().all(finite))
}

fn path_call(
    name: &str,
    args: &[(String, DuckdbType)],
    raw: &[Value],
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Signed, Varchar};
    let segment = |v: &Value| {
        v.get("null").is_some()
            || (matches!(v["literal"]["literal_type"].as_str(), Some("string"))
                && matches!(v["literal"]["value"].as_str(), Some(s) if !s.is_empty() && !s.contains(['/', '\\', ':']) && !matches!(s, "." | "..")))
    };
    let sql = match (name, args) {
        ("path_join", [_, _, ..]) if raw.iter().all(segment) => {
            let parts = args
                .iter()
                .map(|(s, _)| s.as_str())
                .collect::<Vec<_>>()
                .join(", '/', ");
            format!("CONCAT({parts})")
        }
        ("hive_partition_component", [(key, Varchar), (value, Varchar | Signed { .. })]) if matches!(raw[0]["literal"]["value"].as_str(), Some(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')) =>
        {
            let encoded = format!(
                "REPLACE(REPLACE(REPLACE(URL_ENCODE(CAST({value} AS STRING)), '+', '%20'), '%7E', '~'), '*', '%2A')"
            );
            format!("CONCAT({key}, '=', COALESCE({encoded}, '__HIVE_DEFAULT_PARTITION__'))")
        }
        _ => {
            return Err(refused_function(
                name,
                "expected simple path components".to_owned(),
            ));
        }
    };
    Ok((sql, Varchar))
}

fn literal_scale(name: &str, arg: &Value) -> Result<u8, Refusal> {
    arg["literal"]["value"]
        .as_str()
        .unwrap_or_default()
        .parse()
        .map_err(|_| refused_function(name, "expected a nonnegative literal scale".to_owned()))
}

pub(super) fn scalar(payload: &Value) -> Result<(String, &[Value]), Refusal> {
    let fields = understood(payload, "function", &["name", "args", "set_quantifier"])?;
    let name = field(fields, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(
        field(fields, "set_quantifier").as_str(),
        None | Some("none")
    ) {
        return Err(refused_function(
            &name,
            "expected an ordinary scalar call".to_owned(),
        ));
    }
    Ok((name, list(fields, "args")))
}

fn conditional(
    name: &str,
    args: &[(String, DuckdbType)],
    raw: &[Value],
    sql: &str,
) -> Result<(String, DuckdbType), Refusal> {
    match (name, args) {
        ("nullif" | "coalesce", [(value, ty), (_, DuckdbType::INTEGER)])
            if integer(&raw[1]) == Some(0)
                && (matches!(ty, DuckdbType::Double)
                    || (matches!(name, "nullif") && matches!(ty, DuckdbType::Decimal { .. }))) =>
        {
            let spelling = cast_type(*ty, *ty)?;
            Ok((
                format!(
                    "{}({value}, CAST(0 AS {spelling}))",
                    name.to_ascii_uppercase()
                ),
                *ty,
            ))
        }
        ("coalesce", _)
            if args.iter().any(|(_, ty)| *ty == DuckdbType::BIGINT)
                && args
                    .iter()
                    .all(|(_, ty)| matches!(*ty, DuckdbType::INTEGER | DuckdbType::BIGINT)) =>
        {
            Ok((format!("COALESCE({sql})"), DuckdbType::BIGINT))
        }
        ("coalesce", [(_, ty), ..]) | ("ifnull" | "nullif", [(_, ty), _])
            if *ty != DuckdbType::Interval && args.iter().all(|(_, other)| other == ty) =>
        {
            Ok((format!("{}({sql})", name.to_ascii_uppercase()), *ty))
        }
        ("if", [(_, DuckdbType::Boolean), (_, a), (_, b)]) if a == b => {
            Ok((format!("IF({sql})"), *a))
        }
        ("if", [(test, DuckdbType::Boolean), (x, a), (y, b)])
            if (*a == DuckdbType::Null) != (*b == DuckdbType::Null) =>
        {
            let ty = if *a == DuckdbType::Null { *b } else { *a };
            let spelling = cast_type(ty, ty)?;
            Ok((
                format!("IF({test}, CAST({x} AS {spelling}), CAST({y} AS {spelling}))"),
                ty,
            ))
        }
        ("constant_or_null", [(value, ty), (test, _)]) if raw[0].get("literal").is_some() => {
            Ok((format!("IF({test} IS NULL, NULL, {value})"), *ty))
        }
        _ => Err(refused_function(
            name,
            format!("unsupported conditional arguments to {name}"),
        )),
    }
}

fn bins(low: i64, high: i64, count: i64, nice: bool) -> Result<(String, DuckdbType), Refusal> {
    let values = if low == high {
        vec![i128::from(high)]
    } else {
        integer_bins((i128::from(low), i128::from(high)), i128::from(count), nice)
    };
    let mut items: Vec<String> = Vec::new();
    for value in values {
        let n = i32::try_from(value).map_err(|_| {
            refused_function("equi_width_bins", "bin boundary exceeds INTEGER".to_owned())
        })?;
        items.push(n.to_string());
    }
    Ok((
        format!("ARRAY({})", items.join(", ")),
        DuckdbType::list_of(DuckdbType::INTEGER),
    ))
}

pub(super) fn call(
    payload: &Value,
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if let Some([receiver, method]) = payload["qualified_name"].as_array().map(Vec::as_slice)
        && let Some(op) = method["name"].as_str()
        && matches!(op.to_ascii_lowercase().as_str(), "abs" | "round")
    {
        let fields = understood(
            payload,
            "function",
            &["name", "qualified_name", "args", "set_quantifier"],
        )?;
        let mut args = vec![serde_json::json!({"column": {"name": receiver}})];
        args.extend_from_slice(list(fields, "args"));
        let ordinary = serde_json::json!({"name": op, "args": args, "set_quantifier": field(fields, "set_quantifier")});
        return call(&ordinary, columns, log);
    }
    let (name, raw) = scalar(payload)?;
    if name == STEP_CALL && log.step_calls() {
        let over = super::step_calls::aggregate_call(raw).then_some("");
        return step_call(raw, over, columns, log);
    }
    if log.step_calls()
        && matches!(name.as_str(), "count" | "bool_and" | "max" | "sum")
        && let [arg] = raw
        && arg.get("case").is_some()
    {
        return super::aggregates::reduction_expression(&name, arg, "", columns, log);
    }
    if let Some(result) = checked_maps::map_read(payload, columns, log)? {
        return Ok(result);
    }
    if matches!(name.as_str(), "equi_width_bins")
        && let [low, high, count, nice] = raw
        && let (Some(low), Some(high), Some(count), Some(nice)) = (
            integer(low),
            integer(high),
            integer(count),
            nice["boolean"]["value"].as_bool(),
        )
        && low <= high
        && (1..=MAX_BINS).contains(&i128::from(count))
    {
        let _rule = log.rule(LIST_RULE);
        return bins(low, high, count, nice);
    }
    if matches!(name.as_str(), "if")
        && let [predicate, failure, otherwise] = raw
        && let Some(call) = failure.get("function")
        && let (op, [message]) = scalar(call)?
        && matches!(op.as_str(), "error")
        && message.get("literal").is_some()
        && let (condition, DuckdbType::Boolean) = expression(predicate, columns, log)?
        && let (text, DuckdbType::Varchar) = expression(message, columns, log)?
    {
        let _rule = log.rule(CONDITIONAL_RULE);
        let (value, ty) = expression(otherwise, columns, log)?;
        return Ok((format!("IF({condition}, RAISE_ERROR({text}), {value})"), ty));
    }
    let local = match name.as_str() {
        "current_catalog" | "current_database" | "current_schema" | "current_schemas"
        | "current_setting" | "in_search_path" | "current_query" | "current_query_id"
        | "txid_current" | "version" | "getenv" | "get_block_size" => {
            Some("the value describes the source connection or process, not the warehouse")
        }
        "nextval" | "currval" | "setval" => Some("sequence state belongs to the source database"),
        "write_log" | "sleep_ms" | "setseed" => Some("the call changes the DuckDB session"),
        "uuidv7" => Some("a new timestamp and random bits cannot reproduce the source UUID"),
        "hash" | "create_sort_key" | "icu_sort_key" | "timetz_byte_comparable" => {
            Some("the result depends on the source engine's encoding algorithm")
        }
        "get_type" | "make_type" => Some("Databricks has no DuckDB TYPE value"),
        "stats" => Some("statistics depend on the DuckDB query plan"),
        "duckdb_format_sql" | "json_deserialize_sql" => {
            Some("the result requires the DuckDB parser and SQL formatter")
        }
        _ => None,
    };
    if let Some(reason) = local {
        return Err(refused_function(&name, format!("{name}: {reason}")));
    }
    if matches!(name.as_str(), "struct_contains" | "struct_position")
        && let [row, needle] = raw
        && let Some(tuple) = row.get("function")
        && let (op, members) = scalar(tuple)?
        && matches!(op.as_str(), "row")
        && !members.is_empty()
        && matches!(needle["literal"]["literal_type"].as_str(), Some("string"))
    {
        let _rule = log.rule(STRUCT_RULE);
        let (needle, _) = expression(needle, columns, log)?;
        let mut position = "CASE".to_owned();
        for (i, member) in members.iter().enumerate() {
            let (sql, ty) = column(&member["column"], &columns.columns)?;
            if ty == DuckdbType::Varchar {
                position.push_str(&format!(" WHEN `{sql}` = {needle} THEN {}", i + 1));
            } else if !ty.is_integer() {
                return Err(refused_function(
                    &name,
                    "expected text and integer fields".to_owned(),
                ));
            }
        }
        let sql = if matches!(position.as_str(), "CASE") {
            "CAST(NULL AS INT)".to_owned()
        } else {
            format!("{position} END")
        };
        return Ok(if matches!(name.as_str(), "struct_contains") {
            (format!("({sql} IS NOT NULL)"), DuckdbType::Boolean)
        } else {
            (sql, DuckdbType::INTEGER)
        });
    }
    if matches!(name.as_str(), "list_grade_up")
        && let [arg, ..] = raw
        && !stable_grade(arg, columns)
    {
        return Err(refused_function(
            &name,
            "cannot prove stable list tie order".to_owned(),
        ));
    }
    if let [arg] = raw
        && let Some(inner) = arg.get("function")
        && let Some(result) = set_consumer(&name, inner, columns, log)?
    {
        return Ok(result);
    }
    if let [_, lambda, ..] = raw
        && lambda.get("lambda").is_some()
    {
        return lambda_call(&name, raw, columns, log);
    }
    if matches!(
        name.as_str(),
        "to_json" | "array_to_json" | "row_to_json" | "json_object"
    ) {
        if let Some(result) = checked_maps::map_json(payload, columns, log)? {
            return Ok(result);
        }
        return create_json(&name, raw, columns, log);
    }
    if matches!(name.as_str(), "json")
        && let Some(converted) = integer_text_json(raw, columns, log)?
    {
        return Ok(converted);
    }
    if name.starts_with("json")
        && let [doc, rest @ ..] = raw
        && doc.get("column").is_some()
    {
        if matches!(name.as_str(), "json_array_length") {
            return Err(refused_function(&name, "Databricks has no unsigned BIGINT result type; cast the length to BIGINT in DuckDB".to_owned()));
        }
        return json_call(&name, (doc, rest), columns, log);
    }
    if let Some(value) = temporal_call(&name, raw, columns, log)? {
        return Ok(value);
    }
    if matches!(name.as_str(), "str_split_regex" | "string_split_regex") {
        return regex_call("regexp_split_to_array", raw, columns, log);
    }
    if name.starts_with("regexp_") && raw.len() > 1 {
        return regex_call(&name, raw, columns, log);
    }
    if let ("array_to_string", [_, separator]) = (name.as_str(), raw)
        && !matches!(
            separator["literal"]["literal_type"].as_str(),
            Some("string")
        )
        && !matches!(scalar(&separator["function"]), Ok((op, [n])) if op == "chr" && integer(n).is_some())
    {
        return Err(refused_function(
            &name,
            "array_to_string requires a string literal separator for Databricks".to_owned(),
        ));
    }
    eager_call(name, raw, columns, log)
}

fn eager_call(
    name: String,
    raw: &[Value],
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if let ("try", [arg]) = (name.as_str(), raw)
        && let Some(op) = arg.get("operator")
        && matches!(op["operator"]["var"]["this"].as_str(), Some("//"))
    {
        let fields = understood(op, "operator", &["this", "operator", "expression"])?;
        let operand = |node: &Value| {
            if node.get("column").is_none() && integer(node).is_none() {
                return Err(refused_function(
                    &name,
                    "expected integer columns or literals".to_owned(),
                ));
            }
            expression(node, columns, log)
        };
        let (x, ty) = operand(field(fields, "this"))?;
        let (y, other) = operand(field(fields, "expression"))?;
        if ty == other && matches!(ty, DuckdbType::INTEGER | DuckdbType::BIGINT) {
            let _rule = log.rule(CONDITIONAL_RULE);
            let (minimum, target) = if ty == DuckdbType::BIGINT {
                (i64::MIN, "BIGINT")
            } else {
                (i64::from(i32::MIN), "INT")
            };
            return Ok((
                format!(
                    "IF({y} = 0 OR ({x} = {minimum} AND {y} = -1), NULL, CAST({x} DIV {y} AS {target}))"
                ),
                ty,
            ));
        }
    }
    if let ("if", [test, value, failure]) = (name.as_str(), raw)
        && let Some(message) = guard_failure(failure)?
    {
        let (test, DuckdbType::Boolean) = expression(test, columns, log)? else {
            return Err(refused_function(
                &name,
                "expected a boolean test".to_owned(),
            ));
        };
        let (value, ty) = expression(value, columns, log)?;
        let (message, _) = expression(message, columns, log)?;
        let _rule = log.rule(CONDITIONAL_RULE);
        let spelling = cast_type(ty, ty)?;
        return Ok((
            format!("IF({test}, {value}, CAST(RAISE_ERROR({message}) AS {spelling}))"),
            ty,
        ));
    }
    if let Some(cell) = h3_vertices(&name, raw)
        && let (cell, DuckdbType::BIGINT) = expression(cell, columns, log)?
    {
        let _rule = log.rule(MATH_RULE);
        return Ok((
            format!(
                "CASE WHEN {cell} IS NULL THEN NULL ELSE CAST(SIZE(SPLIT(H3_BOUNDARYASWKT({cell}), ',')) AS BIGINT) END"
            ),
            DuckdbType::BIGINT,
        ));
    }
    let args = raw
        .iter()
        .map(|arg| expression(arg, columns, log))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(result) = h3_call(&name, &args) {
        let _rule = log.rule(MATH_RULE);
        return Ok(result);
    }
    if matches!(name.as_str(), "cast_to_type")
        && let [(value, DuckdbType::Varchar), (_, DuckdbType::INTEGER)] = args.as_slice()
        && let Some(values) = texts(&raw[0], columns)
        && values.into_iter().all(shared_integer_text)
    {
        let _rule = log.rule(CAST_RULE);
        return Ok((format!("CAST({value} AS INT)"), DuckdbType::INTEGER));
    }
    if let Some(sql) = formatted(&name, &args, raw, columns) {
        let _rule = log.rule(TEXT_RULE);
        return Ok((sql, DuckdbType::Varchar));
    }
    if matches!(
        (name.as_str(), args.as_slice()),
        ("chr" | "factorial" | "!", [(_, DuckdbType::INTEGER)])
            | (
                "binom",
                [(_, DuckdbType::INTEGER), (_, DuckdbType::INTEGER)]
            )
    ) && let Some(value) = integer_call(&name, raw, columns)
    {
        let _rule = log.rule(if matches!(name.as_str(), "chr") {
            TEXT_RULE
        } else {
            MATH_RULE
        });
        return Ok(value);
    }
    if let Some(result) = type_call(&name, raw, &args) {
        let _rule = log.rule(MATH_RULE);
        return Ok(result);
    }
    typed_call(name, (raw, args), columns, log)
}

fn shared_integer_text(text: &str) -> bool {
    match text.trim_matches(' ').parse::<i32>() {
        Ok(_) => true,
        Err(_) => !text.bytes().any(|b| b.is_ascii_digit()),
    }
}

fn type_call(
    name: &str,
    raw: &[Value],
    args: &[(String, DuckdbType)],
) -> Option<(String, DuckdbType)> {
    use DuckdbType::{Blob, Boolean, Date, Double, Signed, Varchar};
    Some(match (name, args) {
        ("cast_to_type", [(value, Signed { .. }), (_, Double)]) => {
            (format!("CAST({value} AS DOUBLE)"), Double)
        }
        ("replace_type", [(value, ty @ Signed { .. }), (_, from), (_, to)])
            if raw[0].get("column").is_some()
                && raw[1..]
                    .iter()
                    .all(|arg| arg["cast"]["this"].get("null").is_some())
                && from == ty
                && *to == DuckdbType::BIGINT =>
        {
            (format!("CAST({value} AS BIGINT)"), DuckdbType::BIGINT)
        }
        (
            "typeof" | "pg_typeof",
            [(_, ty @ (Signed { .. } | Boolean | Double | Varchar | Blob | Date))],
        ) if raw[0].get("column").is_some() => {
            let mut label = ty.name();
            if matches!(name, "pg_typeof") {
                label.make_ascii_lowercase();
            }
            (format!("'{label}'"), Varchar)
        }
        ("can_cast_implicitly", [(_, Signed { bits: from }), (_, Signed { bits: to })])
            if raw.iter().all(|arg| arg.get("column").is_some()) =>
        {
            ((from <= to).to_string(), Boolean)
        }
        ("is_histogram_other_bin", [(value, Signed { bits })]) => {
            let maximum = (1_i128 << (bits - 1)) - 1;
            (format!("({value} = {maximum})"), Boolean)
        }
        _ => return None,
    })
}

fn typed_call(
    name: String,
    (raw, args): (&[Value], Vec<(String, DuckdbType)>),
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{
        Blob, Boolean, Date, Decimal, Double, Signed, Timestamp, TimestampTz, Varchar,
    };
    if let Some(value) = collection_call(&name, &args, raw, log)? {
        return Ok(value);
    }
    if let [
        (sql, ty @ (DuckdbType::List(_) | DuckdbType::Array { .. })),
        rest @ ..,
    ] = args.as_slice()
    {
        return list_call(&name, (sql, *ty), rest, log);
    }
    let sql = args
        .iter()
        .map(|(sql, _)| sql.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let function = name.to_ascii_uppercase();
    if let [(text, Varchar), rest @ ..] = args.as_slice()
        && let Some(result) = text_call(&name, (text, rest, raw), columns, log)?
    {
        return Ok(result);
    }
    if matches!(
        name.as_str(),
        "coalesce" | "ifnull" | "nullif" | "if" | "constant_or_null"
    ) {
        let _rule = log.rule(CONDITIONAL_RULE);
        return conditional(&name, &args, raw, &sql);
    }
    let _rule = log.rule(match args.first().map(|arg| arg.1) {
        Some(Varchar | Blob) => TEXT_RULE,
        Some(Date | Timestamp | TimestampTz) => TEMPORAL_RULE,
        _ => MATH_RULE,
    });
    let long = |body: String| (format!("CAST({body} AS BIGINT)"), DuckdbType::BIGINT);
    let result = match (name.as_str(), args.as_slice()) {
        ("len" | "char_length" | "character_length", [(_, Varchar)]) => {
            long(format!("LENGTH({sql})"))
        }
        ("strlen", [(_, Varchar)]) | ("octet_length", [(_, Blob)]) => {
            long(format!("OCTET_LENGTH({sql})"))
        }
        ("bit_length", [(_, Varchar)]) => long(format!("BIT_LENGTH({sql})")),
        ("encode", [(_, Varchar)]) => (format!("ENCODE({sql}, 'UTF-8')"), Blob),
        ("decode", [(_, Blob)]) => (format!("VALIDATE_UTF8(CAST({sql} AS STRING))"), Varchar),
        ("repeat", [(value, ty @ (Varchar | Blob)), (count, Signed { .. })]) => {
            let (input, size) = if *ty == Blob {
                (
                    format!("HEX({value})"),
                    format!("2L * OCTET_LENGTH({value})"),
                )
            } else {
                (value.clone(), format!("OCTET_LENGTH({value})"))
            };
            let copies = format!(
                "CASE WHEN {count} IS NULL OR {value} IS NULL THEN NULL WHEN {count} <= 0 OR {size} = 0 THEN 0 ELSE CAST(CAST(CAST({count} AS BIGINT) * ({size}) AS INT) DIV ({size}) AS INT) END"
            );
            let repeated = format!("REPEAT({input}, {copies})");
            (
                if *ty == Blob {
                    format!("UNHEX({repeated})")
                } else {
                    repeated
                },
                *ty,
            )
        }
        ("md5_number", [(_, Blob | Varchar)]) => {
            return Err(refused_function(
                &name,
                "an unsigned 128-bit digest needs 39 decimal digits on Databricks".to_owned(),
            ));
        }
        ("md5_number_lower" | "md5_number_upper", [(_, Varchar)]) => {
            return Err(refused_function(
                &name,
                "Databricks has no unsigned 64-bit integer result type".to_owned(),
            ));
        }
        ("hex" | "to_hex", [(_, Blob | Varchar | DuckdbType::BIGINT)]) => {
            (format!("HEX({sql})"), Varchar)
        }
        ("bin" | "to_binary", [(_, DuckdbType::BIGINT)]) => (format!("BIN({sql})"), Varchar),
        ("md5" | "sha1", [(_, Blob | Varchar)]) => (format!("{function}({sql})"), Varchar),
        ("sha256", [(_, Blob | Varchar)]) => (format!("SHA2({sql}, 256)"), Varchar),
        ("to_base64" | "base64", [(_, Blob)]) => (
            format!("REPLACE(BASE64({sql}), CONCAT(CHR(13), CHR(10)), '')"),
            Varchar,
        ),
        ("contains", [(_, Varchar), (_, Varchar)]) => (format!("CONTAINS({sql})"), Boolean),
        ("prefix" | "starts_with", [(_, Varchar), (_, Varchar)]) => {
            (format!("STARTSWITH({sql})"), Boolean)
        }
        ("suffix" | "ends_with", [(_, Varchar), (_, Varchar)]) => {
            (format!("ENDSWITH({sql})"), Boolean)
        }
        ("instr" | "strpos", [(_, Varchar), (_, Varchar)]) => long(format!("INSTR({sql})")),
        ("position", [(needle, Varchar), (text, Varchar)]) => {
            long(format!("INSTR({text}, {needle})"))
        }
        ("ltrim" | "rtrim" | "trim", [(text, Varchar), (chars, Varchar)]) => {
            let side = match name.as_str() {
                "ltrim" => "LEADING",
                "rtrim" => "TRAILING",
                _ => "BOTH",
            };
            (format!("TRIM({side} {chars} FROM {text})"), Varchar)
        }
        ("ltrim" | "rtrim" | "trim", [(_, Varchar)]) => {
            let pattern = match name.as_str() {
                "ltrim" => r"^\p{Zs}+",
                "rtrim" => r"\p{Zs}+\z",
                _ => r"^\p{Zs}+|\p{Zs}+\z",
            };
            (format!("REGEXP_REPLACE({sql}, r'{pattern}', '')"), Varchar)
        }
        ("replace" | "translate", [(_, Varchar), (_, Varchar), (_, Varchar)]) => {
            (format!("{function}({sql})"), Varchar)
        }
        ("concat_ws", [_, _, ..]) if args.iter().all(|(_, ty)| *ty == Varchar) => {
            (format!("CONCAT_WS({sql})"), Varchar)
        }
        ("concat", [_, ..])
            if args
                .iter()
                .all(|(_, ty)| matches!(ty, Varchar | Signed { .. } | DuckdbType::Null)) =>
        {
            let parts = args
                .iter()
                .map(|(arg, _)| format!("CAST({arg} AS STRING)"))
                .collect::<Vec<_>>()
                .join(", ");
            (format!("CONCAT_WS('', {parts})"), Varchar)
        }
        ("greatest" | "least", [(_, ty), _, ..])
            if *ty != DuckdbType::Interval && args.iter().all(|(_, other)| other == ty) =>
        {
            (format!("{function}({sql})"), *ty)
        }
        (
            "greatest" | "least",
            [(_, DuckdbType::INTEGER), (_, DuckdbType::BIGINT)]
            | [(_, DuckdbType::BIGINT), (_, DuckdbType::INTEGER)],
        ) => (format!("{function}({sql})"), DuckdbType::BIGINT),
        ("add" | "subtract" | "multiply" | "divide" | "mod" | "fdiv" | "fmod", [left, right]) => {
            arithmetic(&name, left, right, log)?
        }
        (
            "decimal_division",
            [
                (
                    x,
                    Decimal {
                        precision: 9,
                        scale: 2,
                    },
                ),
                (
                    y,
                    Decimal {
                        precision: 9,
                        scale: 2,
                    },
                ),
            ],
        ) => (
            format!("CAST(BROUND(CAST({x} AS DECIMAL(21,14)) / {y}, 12) AS DECIMAL(21,12))"),
            Decimal {
                precision: 21,
                scale: 12,
            },
        ),
        (
            "gcd" | "greatest_common_divisor" | "lcm" | "least_common_multiple",
            [(x, Signed { .. }), (y, Signed { .. })],
        ) => (common_factor(&name, x, y), DuckdbType::BIGINT),
        ("ceil" | "ceiling" | "floor" | "trunc" | "round", [(x, ty)]) => {
            rounding(&name, x, *ty, 0)?
        }
        ("round" | "round_even" | "roundbankers", [(x, ty), (_, DuckdbType::INTEGER)]) => {
            rounding(&name, x, *ty, literal_scale(&name, &raw[1])?)?
        }
        ("pow" | "power" | "nextafter", [_, _]) => {
            math_call(&name, (&raw[0], Some(&raw[1])), columns, log)?
        }
        ("path_join" | "hive_partition_component", _) => {
            let _rule = log.rule(TEXT_RULE);
            return path_call(&name, &args, raw);
        }
        ("signbit", [(value, Double)]) if finite_expression(&raw[0], columns) => {
            let _rule = log.rule(MATH_RULE);
            (format!("(CAST({value} AS STRING) LIKE '-%')"), Boolean)
        }
        ("signbit" | "gamma" | "lgamma", [_]) => math_call(&name, (&raw[0], None), columns, log)?,
        ("atan2", [(_, Double), (_, Double)]) => (
            exact_result(&name, raw, columns, format!("ATAN2({sql})"))?,
            Double,
        ),
        (
            "acos" | "acosh" | "asin" | "asinh" | "atan" | "atanh" | "cos" | "cosh" | "exp"
            | "sinh" | "tan" | "tanh" | "cot" | "ln" | "log" | "log10",
            [(_, Double | Signed { .. })],
        ) => {
            let x = format!("CAST({sql} AS DOUBLE)");
            let body = match name.as_str() {
                "ln" | "log" | "log10" => {
                    let base = if matches!(name.as_str(), "ln") {
                        "LN"
                    } else {
                        "LOG10"
                    };
                    format!(
                        "CASE WHEN {x} < 0 THEN CAST('NaN' AS DOUBLE) WHEN {x} = 0 THEN CAST('-Infinity' AS DOUBLE) ELSE {base}({x}) END"
                    )
                }
                "cot" => {
                    let pole =
                        format!("IF(CAST({x} AS STRING) LIKE '-%', '-Infinity', 'Infinity')");
                    format!("IF({x} = 0, CAST({pole} AS DOUBLE), COT({x}))")
                }
                _ => format!("{function}({x})"),
            };
            (exact_result(&name, raw, columns, body)?, Double)
        }
        ("sqrt" | "even" | "degrees" | "radians", [(x, ty)]) if ty.is_numeric() => {
            (double_call(&name, x, *ty)?, Double)
        }
        ("abs" | "@", [(_, ty @ (Signed { .. } | Decimal { .. } | Double))]) => {
            (format!("ABS({sql})"), *ty)
        }
        ("sign", [(_, Signed { .. } | Decimal { .. } | Double)]) => (
            format!("CAST(NANVL(SIGN({sql}), 0D) AS TINYINT)"),
            Signed { bits: 8 },
        ),
        ("bit_count", [(_, Signed { bits })]) => {
            let value = if *bits < i64::BITS as u8 {
                let mask = (1_u64 << bits) - 1;
                format!("(CAST({sql} AS BIGINT) & {mask}L)")
            } else {
                sql
            };
            (
                format!("CAST(BIT_COUNT({value}) AS TINYINT)"),
                Signed { bits: 8 },
            )
        }
        ("xor", [(a, ty @ Signed { .. }), (b, other)]) if ty == other => {
            (format!("({a} ^ {b})"), *ty)
        }
        ("pi", []) => ("PI()".to_owned(), Double),
        ("isinf", [(_, Double)]) => (
            format!("(ABS({sql}) = CAST('Infinity' AS DOUBLE))"),
            Boolean,
        ),
        ("isnan", [(_, Double)]) => (format!("({sql} = CAST('NaN' AS DOUBLE))"), Boolean),
        ("isfinite", [(_, Double)]) => (
            format!("(ABS({sql}) < CAST('Infinity' AS DOUBLE))"),
            Boolean,
        ),
        ("isfinite" | "isinf", [(_, Date | Timestamp | TimestampTz)]) => {
            let answer = matches!(name.as_str(), "isfinite");
            (
                format!("IF({sql} IS NULL, CAST(NULL AS BOOLEAN), {answer})"),
                Boolean,
            )
        }
        _ => {
            return Err(refused_function(
                &name,
                format!("no Databricks rule for these arguments to {name}"),
            ));
        }
    };
    Ok(result)
}
