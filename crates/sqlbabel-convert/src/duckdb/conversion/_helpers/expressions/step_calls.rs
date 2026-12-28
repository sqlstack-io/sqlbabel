//! How BigQuery lowers each named step it proves, over the reader's VARIANT values held as JSON text; `{name}` stands for the operand of that name.

use crate::duckdb::conversion::_helpers::support::templates::filled;
use std::collections::BTreeMap;

use crate::duckdb::conversion::_helpers::support::step_operands::auto_date;
use crate::duckdb::conversion::_helpers::support::step_operands::checked_zone;
use crate::duckdb::conversion::_helpers::support::step_operands::ymd;
use serde_json::Value;
use sqlbabel_blocks::blocks::constants::DATE_ADD_AMOUNT_LIMIT;
use sqlbabel_blocks::steps::constants::ORDERED_ID;
use sqlbabel_blocks::steps::constants::RECORDED_ZONE_ID;
use sqlbabel_blocks::steps::constants::SPLIT_CALENDAR_PARTS;
use sqlbabel_blocks::steps::constants::{AUTO_DATE_ID, TRY_AUTO_DATE_ID};
use sqlbabel_blocks::steps::constants::{
    BASE64_BYTES_ID, CODE_POINT_ID, CONCAT_TEXT_ID, EDIT_DISTANCE_ID, FULL_LOWER_ID, FULL_UPPER_ID,
    HEX_DECODE_ID, HEX_TEXT_ID, SPLIT_PART_ID, TRY_HEX_DECODE_ID,
};
use sqlbabel_blocks::steps::constants::{CHECK_AMOUNT_ID, DATE_FROM_PARTS_ID, OFFSET_TEXT_ID};
use sqlbabel_blocks::steps::constants::{DATE_YMD_ID, TRY_DATE_YMD_ID};
use sqlbabel_blocks::steps::constants::{FLOAT_SUM_ID, STEP_CALL, WINDOW_FAMILY};
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::models::{OperandType, Step, StepTypes};
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::UNPROVEN_STEP_CLASS;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::operators::{
    Arithmetic, computed, float_arithmetic,
};
use crate::duckdb::conversion::_helpers::expressions::step_moments::float_sum;
use crate::duckdb::conversion::_helpers::expressions::step_numbers::number_step;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::step_operands::{
    calendar_integer, clock_difference, clock_format, clock_mask, date_boundary, date_part_step,
    date_shift, epoch_bounds, number_family, number_result, offset_format, operand_column,
    pair_step, part_precision, proven_class, step_operand, summed_pair,
};
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::refused_function;
use crate::duckdb::conversion::constants::TEMPORAL_RANGE_DIVERGENCE;
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, StepInputs};
use sqlbabel_blocks::steps::main::exact_float_text::exact_float_text;
use sqlbabel_blocks::steps::main::proof_grouping::proof_grouping;
use sqlbabel_blocks::steps::models::FloatSpelling;

/// The name BigQuery's step proofs and storage widths go by.
const BIGQUERY_WRITER: &str = "bigquery";

/// BigQuery raises on 2^1024. Start at most at 1022 so the prover can test the next power and recover exponent 1023 without overflow.
const BIGQUERY_FLOAT: FloatSpelling = FloatSpelling {
    nan: "IS_NAN",
    log2: "LEAST(1022, LOG({a}, 2))",
    integer: "INT64",
    text: "STRING",
};

/// BigQuery rounds wide JSON numbers and caps pair coordinates beyond the guard bound to avoid overflow before the singleton CASE.
pub(crate) fn bigquery_step(id: &str, types: &[SnowflakeType]) -> Option<String> {
    match id {
        SPLIT_PART_ID => return Some(r"WITH(v AS STRUCT(CAST({text} AS STRING) AS s, CAST({delimiter} AS STRING) AS d, {part} AS n), parts AS SPLIT(REPLACE(REGEXP_REPLACE(TO_HEX(CAST(v.s AS BYTES)), r'(..)', r':\1'), REGEXP_REPLACE(TO_HEX(CAST(v.d AS BYTES)), r'(..)', r':\1'), '|'), '|'), CASE WHEN v.s IS NULL OR v.d IS NULL OR v.n IS NULL THEN NULL WHEN v.d = '' THEN IF(v.n BETWEEN -1 AND 1, v.s, '') ELSE CAST(FROM_HEX(REPLACE(IFNULL(parts[SAFE_ORDINAL(CASE WHEN v.n<0 THEN ARRAY_LENGTH(parts)+1+v.n WHEN v.n=0 THEN 1 ELSE v.n END)], ''), ':', '')) AS STRING) END)".to_owned()),
        CONCAT_TEXT_ID => return Some("CONCAT({a}, {b})".to_owned()),
        FULL_UPPER_ID | FULL_LOWER_ID => {
            let function = if id == FULL_UPPER_ID { "UPPER" } else { "LOWER" };
            let pairs = sqlbabel_blocks::text::constants::NEW_CASE_PAIRS;
            return Some(format!("WITH(original AS CAST({{text}} AS STRING), IF(original IS NULL, NULL, ARRAY_TO_STRING(ARRAY(SELECT IF(REGEXP_CONTAINS(letter, r'{pairs}'), letter, {function}(letter)) FROM UNNEST(SPLIT(original, '')) AS letter WITH OFFSET AS pos ORDER BY pos), '')))"));
        }
        BASE64_BYTES_ID => return Some(r"WITH(s AS REPLACE(CAST({text} AS STRING), CHR(10), ''), IF(REGEXP_CONTAINS(s, r'\APATTERN\z'), UPPER(TO_HEX(FROM_BASE64(s))), NULL))".replace("PATTERN", sqlbabel_blocks::text::constants::BASE64_PATTERN)),
        HEX_DECODE_ID | TRY_HEX_DECODE_ID => {
            let invalid = if id == HEX_DECODE_ID { "ERROR({guard.0})" } else { "NULL" };
            return Some("WITH(s AS CAST({text} AS STRING), IF(s IS NULL, NULL, COALESCE(IF(MOD(LENGTH(s), 2) = 0 AND NOT REGEXP_CONTAINS(s, r'[^0-9A-Fa-f]'), SAFE_CAST(FROM_HEX(s) AS STRING), NULL), FAIL)))".replace("FAIL", invalid));
        }
        HEX_TEXT_ID => return Some("UPPER(TO_HEX(CAST({text} AS BYTES)))".to_owned()),
        CODE_POINT_ID => return Some("WITH(n AS {code}, CASE WHEN n IS NULL THEN NULL WHEN n NOT BETWEEN 0 AND 1114111 OR n BETWEEN 55296 AND 57343 THEN ERROR({guard.0}) ELSE CODE_POINTS_TO_STRING([CAST(n AS INT64)]) END)".to_owned()),
        EDIT_DISTANCE_ID => {
            return Some(
                "CAST(EDIT_DISTANCE(CAST({a} AS STRING), CAST({b} AS STRING)) AS NUMERIC)"
                    .to_owned(),
            );
        }
        _ => {}
    }
    if matches!(id, AUTO_DATE_ID | TRY_AUTO_DATE_ID) {
        let (value, sql) = auto_date(
            id,
            |p| format!("REGEXP_CONTAINS(s,r'{p}')"),
            (
                "SPLIT(s,' ')[OFFSET(0)]",
                "FORMAT_DATE('%a',d)",
                "left(v,4)='0000'",
            ),
            (
                |scale| format!("DATE_FROM_UNIX_DATE(DIV(n,{scale}))"),
                |msg| format!("ERROR({msg})"),
            ),
        );
        return Some(format!(
            r"WITH(s AS TRIM({{text}},' \t\n'),n AS SAFE_CAST(s AS INT64),v AS {value},d AS SAFE.PARSE_DATE('%Y-%m-%d',IF(left(v,4)='0000',concat('2000',substr(v,5)),v)),{sql})"
        ));
    }
    if let Some(lowering) = number_step(id, types) {
        return Some(lowering);
    }
    if let Some(sql) = summed_pair(id, "FLOAT64", float_sum, |left, op, right| {
        let operator = if op == '*' {
            Arithmetic::Multiply
        } else {
            Arithmetic::Subtract
        };
        float_arithmetic(left, operator, right)
    }) {
        return Some(sql);
    }
    if let Some(sql) = pair_step(id, "LOGICAL_AND(", " * 1e0", "ERROR({guard.0})") {
        return Some(
            sql.replace("{x}", "LEAST(16777217e0, GREATEST(-16777217e0, {x}))")
                .replace("{y}", "LEAST(16777217e0, GREATEST(-16777217e0, {y}))"),
        );
    }
    if let Some((unit, ty)) = calendar_integer(id) {
        return super::datetimes::calendar_part(unit, &computed("{date}".to_owned(), ty, true))
            .map(|(sql, _)| sql);
    }
    if part_precision(id).is_some() {
        return Some("CAST({part} AS NUMERIC)".to_owned());
    }
    if let Some((unit, _)) = date_part_step(id) {
        let date = computed("{date}".to_owned(), DuckdbType::Date, true);
        let (sql, _) = super::datetimes::calendar_part(unit, &date)?;
        return Some(format!("CAST({sql} AS NUMERIC)"));
    }
    if let Some((unit, _)) = clock_difference(id) {
        return Some(format!(
            "CAST(TIME_DIFF({{end}}, {{start}}, {unit}) AS NUMERIC)"
        ));
    }
    if let Some((low, high, factor)) = epoch_bounds(id) {
        return Some(format!(
            "DATETIME(TIMESTAMP_MICROS(IF({{units}} NOT BETWEEN {low} AND {high}, ERROR({{guard.0}}), CAST({{units}} AS INT64) * {factor})), 'UTC')"
        ));
    }
    if id == RECORDED_ZONE_ID {
        let check = checked_zone("ERROR({guard.0})");
        return Some(format!("WITH(z AS {{zone}}, {check})"));
    }
    if id == OFFSET_TEXT_ID {
        return Some(offset_format());
    }
    if let Some(sql) = clock_mask(
        id,
        |p| format!("REGEXP_CONTAINS(s,r'{p}')"),
        |v| format!("SAFE_CAST({v} AS INT64)"),
        (
            |h, m| format!("TIME({h},{m},0)"),
            |g| format!("TIME(CAST(ERROR({g}) AS TIMESTAMP))"),
        ),
    ) {
        return Some(format!("WITH(s AS {{text}}, {sql})"));
    }
    if matches!(id, DATE_YMD_ID | TRY_DATE_YMD_ID) {
        let sql = ymd(
            id,
            |invalid| {
                let value = "SAFE.PARSE_DATE('%Y-%m-%d', RTRIM(s,' '))";
                if id == TRY_DATE_YMD_ID {
                    value.to_owned()
                } else {
                    format!("coalesce({value},{invalid})")
                }
            },
            |pattern| format!("REGEXP_CONTAINS(s,r'{pattern}')"),
            |message| format!("ERROR({message})"),
        );
        return Some(format!("WITH(s AS {{text}}, {sql})"));
    }
    if id == DATE_FROM_PARTS_ID {
        return Some("DATE_ADD(DATE_ADD(DATE({year}, 1, 1), INTERVAL ({month} - 1) MONTH), INTERVAL ({day} - 1) DAY)".to_owned());
    }
    if id == CHECK_AMOUNT_ID {
        return Some(format!(
            "IF(ABS({{amount}}) > {DATE_ADD_AMOUNT_LIMIT}, ERROR({{guard.0}}), {{amount}})"
        ));
    }
    if let Some((unit, _, limit)) = date_shift(id) {
        return Some(format!(
            "IF({{amount}} NOT BETWEEN -{limit} AND {limit}, ERROR({{guard.0}}), DATE_ADD({{date}}, INTERVAL {{amount}} {unit}))"
        ));
    }
    if let Some((unit, trunc)) = date_boundary(id) {
        let field = match unit {
            "WEEK" => "ISOWEEK",
            _ => unit,
        };
        return Some(if trunc {
            format!("DATE_TRUNC({{date}}, {field})")
        } else {
            format!("CAST(DATE_DIFF({{end}}, {{start}}, {field}) AS NUMERIC)")
        });
    }
    if id == FLOAT_SUM_ID {
        return Some(float_sum());
    }
    if matches!(id, "snowflake.next_day" | "snowflake.previous_day") {
        let sign = match id {
            "snowflake.next_day" => "+",
            _ => "-",
        };
        return Some(format!(
            "CASE WHEN {{date}} IS NULL OR {{day}} IS NULL THEN NULL ELSE {{date}} {sign} (1 + MOD(6 {sign} \
             ((CASE LOWER(LEFT(REGEXP_REPLACE({{day}}, r'^\\p{{Zs}}+', ''), 2)) WHEN 'mo' THEN 1 WHEN 'tu' THEN 2 WHEN 'we' THEN 3 \
             WHEN 'th' THEN 4 WHEN 'fr' THEN 5 WHEN 'sa' THEN 6 WHEN 'su' THEN 7 ELSE ERROR({{guard.0}}) END) \
             - (1 + MOD(EXTRACT(DAYOFWEEK FROM {{date}}) + 5, 7))), 7)) END"
        ));
    }
    match id {
        ORDERED_ID => Some("IF(ARRAY_LENGTH(JSON_QUERY_ARRAY({cells})) > 1, ERROR({guard.0}), {cells})"),
        "snowflake.array_size" => Some(
            "CAST(ARRAY_LENGTH(JSON_QUERY_ARRAY(PARSE_JSON({array}, wide_number_mode => 'round'))) AS NUMERIC)",
        ),
        "snowflake.array_contains" => Some(
            "CASE WHEN {array} IS NULL OR {value} IS NULL THEN NULL WHEN NOT STARTS_WITH({array}, '[') THEN ERROR({guard.0}) WHEN STARTS_WITH({value}, '{') OR STARTS_WITH({value}, '[') OR (REGEXP_CONTAINS({value}, r'^-?[0-9]') AND (REGEXP_CONTAINS({value}, r'[.eE]') OR COALESCE(SAFE_CAST({value} AS BIGNUMERIC) NOT BETWEEN BIGNUMERIC '-9223372036854775808' AND BIGNUMERIC '18446744073709551615', TRUE))) OR EXISTS(SELECT 1 FROM UNNEST(JSON_QUERY_ARRAY({array})) AS e WHERE (REGEXP_CONTAINS(e, r'^-?[0-9]') AND (REGEXP_CONTAINS(e, r'[.eE]') OR COALESCE(SAFE_CAST(e AS BIGNUMERIC) NOT BETWEEN BIGNUMERIC '-9223372036854775808' AND BIGNUMERIC '18446744073709551615', TRUE))) AND NOT REGEXP_CONTAINS(e, r'^-?[0-9]+[.][0-9]*[1-9]$')) THEN ERROR({guard.1}) ELSE IF(STARTS_WITH({value}, '\"'), CONCAT('S', JSON_VALUE({value})), CONCAT('R', {value})) IN (SELECT IF(STARTS_WITH(e, '\"'), CONCAT('S', JSON_VALUE(e)), CONCAT('R', e)) FROM UNNEST(JSON_QUERY_ARRAY({array})) AS e) END",
        ),
        "snowflake.json_output" => Some(
            r#"CASE WHEN {value} IS NULL THEN NULL ELSE (SELECT CASE WHEN o <> v AND EXISTS(SELECT 1 FROM UNNEST(a) AS x WITH OFFSET k WHERE MOD(k, 2) = 1 AND REGEXP_CONTAINS(x, r'^-?[0-9]') AND IF(REGEXP_CONTAINS(x, r'^-?[0-9]+$'), COALESCE(SAFE_CAST(x AS BIGNUMERIC) NOT BETWEEN BIGNUMERIC '-9223372036854775808' AND BIGNUMERIC '18446744073709551615', TRUE), COALESCE(IS_INF(SAFE_CAST(x AS FLOAT64)), TRUE))) THEN ERROR({guard.0}) ELSE CASE WHEN STRPOS(o, r'\u00') = 0 AND STRPOS(o, '\x7f') = 0 THEN o ELSE replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(o, '\x7f', r'\u007f'), r'\\', '\x01'), r'\u000A', r'\u000a'), r'\u000B', r'\u000b'), r'\u000C', r'\u000c'), r'\u000D', r'\u000d'), r'\u000E', r'\u000e'), r'\u000F', r'\u000f'), r'\u001A', r'\u001a'), r'\u001B', r'\u001b'), r'\u001C', r'\u001c'), r'\u001D', r'\u001d'), r'\u001E', r'\u001e'), r'\u001F', r'\u001f'), '\x01', r'\\') END END FROM (SELECT v, a, CASE WHEN NOT (STARTS_WITH(v, '{') OR STARTS_WITH(v, '[')) THEN v ELSE (SELECT STRING_AGG(CASE WHEN MOD(j, 2) = 0 THEN y ELSE a[OFFSET(CAST(REGEXP_EXTRACT(y, r'([0-9]+)"$') AS INT64))] END, '' ORDER BY j) FROM UNNEST(SPLIT(REGEXP_REPLACE(TO_JSON_STRING(PARSE_JSON((SELECT STRING_AGG(CASE WHEN MOD(k, 2) = 0 THEN x WHEN STARTS_WITH(a[OFFSET(k + 1)], ':') THEN CONCAT('"K', TO_HEX(CAST(JSON_VALUE(x) AS BYTES)), '!', CAST(k AS STRING), '"') ELSE CONCAT('"V', CAST(k AS STRING), '"') END, '' ORDER BY k) FROM UNNEST(a) AS x WITH OFFSET k))), r'("[KV][^"]*")', CONCAT('\x01', r'\1', '\x01')), '\x01')) AS y WITH OFFSET j) END AS o FROM (SELECT v, SPLIT(REGEXP_REPLACE(v, r'("(?:[^"\\]|\\.)*"|-?[0-9][-+.0-9eE]*|true|false|null|\{\})', CONCAT('\x01', r'\1', '\x01')), '\x01') AS a FROM (SELECT {value} AS v)))) END"#,
        ),
        "snowflake.variant_text" => Some(
            r#"CASE WHEN {value} IS NULL OR {value} = 'null' THEN NULL WHEN STARTS_WITH({value}, '"') THEN JSON_VALUE({value}) ELSE CASE WHEN {value} IS NULL THEN NULL ELSE (SELECT CASE WHEN o <> v AND EXISTS(SELECT 1 FROM UNNEST(a) AS x WITH OFFSET k WHERE MOD(k, 2) = 1 AND REGEXP_CONTAINS(x, r'^-?[0-9]') AND IF(REGEXP_CONTAINS(x, r'^-?[0-9]+$'), COALESCE(SAFE_CAST(x AS BIGNUMERIC) NOT BETWEEN BIGNUMERIC '-9223372036854775808' AND BIGNUMERIC '18446744073709551615', TRUE), COALESCE(IS_INF(SAFE_CAST(x AS FLOAT64)), TRUE))) THEN ERROR({guard.0}) ELSE CASE WHEN STRPOS(o, r'\u00') = 0 AND STRPOS(o, '\x7f') = 0 THEN o ELSE replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(o, '\x7f', r'\u007f'), r'\\', '\x01'), r'\u000A', r'\u000a'), r'\u000B', r'\u000b'), r'\u000C', r'\u000c'), r'\u000D', r'\u000d'), r'\u000E', r'\u000e'), r'\u000F', r'\u000f'), r'\u001A', r'\u001a'), r'\u001B', r'\u001b'), r'\u001C', r'\u001c'), r'\u001D', r'\u001d'), r'\u001E', r'\u001e'), r'\u001F', r'\u001f'), '\x01', r'\\') END END FROM (SELECT v, a, CASE WHEN NOT (STARTS_WITH(v, '{') OR STARTS_WITH(v, '[')) THEN v ELSE (SELECT STRING_AGG(CASE WHEN MOD(j, 2) = 0 THEN y ELSE a[OFFSET(CAST(REGEXP_EXTRACT(y, r'([0-9]+)"$') AS INT64))] END, '' ORDER BY j) FROM UNNEST(SPLIT(REGEXP_REPLACE(TO_JSON_STRING(PARSE_JSON((SELECT STRING_AGG(CASE WHEN MOD(k, 2) = 0 THEN x WHEN STARTS_WITH(a[OFFSET(k + 1)], ':') THEN CONCAT('"K', TO_HEX(CAST(JSON_VALUE(x) AS BYTES)), '!', CAST(k AS STRING), '"') ELSE CONCAT('"V', CAST(k AS STRING), '"') END, '' ORDER BY k) FROM UNNEST(a) AS x WITH OFFSET k))), r'("[KV][^"]*")', CONCAT('\x01', r'\1', '\x01')), '\x01')) AS y WITH OFFSET j) END AS o FROM (SELECT v, SPLIT(REGEXP_REPLACE(v, r'("(?:[^"\\]|\\.)*"|-?[0-9][-+.0-9eE]*|true|false|null|\{\})', CONCAT('\x01', r'\1', '\x01')), '\x01') AS a FROM (SELECT {value} AS v)))) END END"#,
        ),
        _ => None,
    }
    .map(str::to_owned)
}

/// The DuckDB type of BigQuery's result for step `id`.
fn result_type(id: &str, types: &[SnowflakeType]) -> Option<DuckdbType> {
    if let Some(ty) = number_result(id, types) {
        return Some(ty);
    }
    match id {
        _ if clock_format(id).is_some() => Some(DuckdbType::Time),
        AUTO_DATE_ID | TRY_AUTO_DATE_ID => Some(DuckdbType::Date),
        CONCAT_TEXT_ID | SPLIT_PART_ID | CODE_POINT_ID | HEX_TEXT_ID | HEX_DECODE_ID
        | TRY_HEX_DECODE_ID | BASE64_BYTES_ID | FULL_UPPER_ID | FULL_LOWER_ID => {
            Some(DuckdbType::Varchar)
        }
        EDIT_DISTANCE_ID => Some(DuckdbType::Decimal {
            precision: 9,
            scale: 0,
        }),
        "snowflake.array_size" => Some(DuckdbType::Decimal {
            precision: 9,
            scale: 0,
        }),
        "snowflake.array_contains" => Some(DuckdbType::Boolean),
        ORDERED_ID | "snowflake.json_output" => Some(DuckdbType::Json),
        "snowflake.variant_text" => Some(DuckdbType::Varchar),
        FLOAT_SUM_ID => Some(DuckdbType::Double),
        _ if epoch_bounds(id).is_some() => Some(DuckdbType::Timestamp),
        OFFSET_TEXT_ID | RECORDED_ZONE_ID => Some(DuckdbType::Varchar),
        DATE_YMD_ID | TRY_DATE_YMD_ID | DATE_FROM_PARTS_ID => Some(DuckdbType::Date),
        _ if date_shift(id).is_some() => Some(DuckdbType::Date),
        _ if matches!(date_boundary(id), Some((_, true))) => Some(DuckdbType::Date),
        "snowflake.next_day" | "snowflake.previous_day" => Some(DuckdbType::Date),
        _ => None,
    }
}

/// A call of a step a reader's site table placed in the writer's input: `args` are the quoted step id and its operands but an aggregate step's window, which `over` gives as ` OVER (...)` when the call is windowed and a grouped call leaves empty. Only reached when the conversion allows step calls, so a call in a query never becomes one.
pub(super) fn step_call(
    args: &[Value],
    over: Option<&str>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let refusal = || refused_function("sqlbabel_step", "no placed step matches".to_owned());
    let [id, operands @ ..] = args else {
        return Err(refusal());
    };
    let Some(Constant::Text(id)) = expression(id, site)?.constant else {
        return Err(refusal());
    };
    let step = all_steps()
        .iter()
        .find(|step| step.id == id)
        .filter(|step| called(step).len() + step.guards.len() == operands.len())
        .ok_or_else(refusal)?;
    let aggregate = called(step).len() < step.operands.len();
    if over.is_some() && !aggregate {
        return Err(refused_function(
            "sqlbabel_step",
            "only an aggregate step is called over a window".to_owned(),
        ));
    }
    let mut sum_scope;
    let inner = match aggregate {
        true => Site {
            aggregates: false,
            scope: if id == FLOAT_SUM_ID {
                sum_scope = site.scope.clone();
                sum_scope.float_sum_input = true;
                &sum_scope
            } else {
                site.scope
            },
            ..site
        },
        false => site,
    };
    let mut values: Vec<(String, String)> = Vec::with_capacity(operands.len());
    let mut families: Vec<String> = Vec::with_capacity(operands.len());
    let mut types: Vec<SnowflakeType> = Vec::new();
    if aggregate {
        values.push(("over".to_owned(), over.unwrap_or_default().to_owned()));
    }
    for (operand, node) in called(step).into_iter().zip(operands) {
        let family = operand.ty.family();
        let value = expression(node, inner)?;
        let Some((family, number)) = step_operand(family, value.data_type) else {
            return Err(refused_function(
                "sqlbabel_step",
                "the step operand has another type".to_owned(),
            ));
        };
        values.push((operand.name.to_owned(), format!("({})", value.sql)));
        families.push(family);
        types.extend(number);
    }
    let (Some(lowering), Some(result)) = (bigquery_step(&id, &types), result_type(&id, &types))
    else {
        return Err(refusal());
    };
    for (k, node) in operands[called(step).len()..].iter().enumerate() {
        let Some(Constant::Text(message)) = expression(node, site)?.constant else {
            return Err(refusal());
        };
        values.push((format!("guard.{k}"), string_literal(&message)));
    }
    if step.types == StepTypes::Numbers && !proven_class(BIGQUERY_WRITER, step, &types, &lowering) {
        site.log.divergence(UNPROVEN_STEP_CLASS, "fn:sqlbabel_step");
    }
    match id.as_str() {
        DATE_FROM_PARTS_ID => {
            for operator in ["add", "make_date", "to_days", "to_months"] {
                site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, operator);
            }
        }
        "snowflake.next_day" => site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, "add"),
        "snowflake.previous_day" => site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, "sub"),
        _ if SPLIT_CALENDAR_PARTS
            .iter()
            .any(|&(_, (_, _, nanos), _)| id == nanos) =>
        {
            site.log
                .divergence(TEMPORAL_RANGE_DIVERGENCE, "make_timestamp")
        }
        _ if date_shift(&id).is_some() => {
            site.log.divergence(TEMPORAL_RANGE_DIVERGENCE, "date_add")
        }
        _ => {}
    }
    if aggregate {
        families.push(WINDOW_FAMILY.to_owned());
    }
    site.log.step_site(&id, families);
    Ok(computed(filled(&lowering, &values), result, true))
}

/// The operands of `step` a call takes as arguments: all but an aggregate step's window.
fn called(step: &Step) -> Vec<&sqlbabel_blocks::steps::models::Operand> {
    step.operands
        .iter()
        .filter(|operand| operand.ty != OperandType::Window)
        .collect()
}

/// Whether `call`, a function node's payload, calls a registered aggregate step.
pub(crate) fn aggregate_step(call: &Value) -> bool {
    let Some(id) = call["args"][0]["literal"]["value"].as_str() else {
        return false;
    };
    call["name"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case(STEP_CALL))
        && all_steps()
            .iter()
            .find(|step| step.id == id)
            .is_some_and(|step| called(step).len() < step.operands.len())
}

/// The BigQuery column type holding an operand of `family`, or why BigQuery cannot take one yet.
fn column_type(family: &str) -> Result<&'static str, String> {
    match (family, number_family(family)) {
        ("variant" | "text", _) => Ok("STRING"),
        ("float", _) => Ok("FLOAT64"),
        ("time", _) => Ok("TIME"),
        ("date", _) => Ok("DATE"),
        ("timestamp" | "timestamp_ns", _) => Ok("DATETIME"),
        (WINDOW_FAMILY | "bigint" | "integer", _) => Ok("INT64"),
        (_, Some(_)) => Ok("NUMERIC"),
        _ => Err(format!(
            "BigQuery takes no step operand of family {family} yet"
        )),
    }
}

/// A BigQuery query giving `lowering` over each input row as text, in row order; BigQuery takes no settings.
pub(crate) fn bigquery_step_script(
    (lowering, settings): (&str, &BTreeMap<String, String>),
    inputs: &StepInputs<'_>,
) -> Result<String, String> {
    if !settings.is_empty() {
        return Err("BigQuery step lowerings take no settings".to_owned());
    }
    let StepInputs {
        operands,
        rows,
        guards,
        scale,
        float,
        timestamp,
        clock,
    } = *inputs;
    let mut types: Vec<&str> = Vec::with_capacity(operands.len());
    let mut bound = lowering.to_owned();
    for (k, (name, family)) in operands.iter().enumerate() {
        types.push(if (float || timestamp) && number_family(family).is_some() {
            "BIGNUMERIC"
        } else {
            column_type(family)?
        });
        bound = bound.replace(&format!("{{{name}}}"), &operand_column(k, family));
    }
    for (k, message) in guards.iter().enumerate() {
        bound = bound.replace(&format!("{{guard.{k}}}"), &string_literal(message));
    }
    let structs: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(ordinal, row)| {
            let mut fields: Vec<String> = vec![format!("{ordinal} AS ordinal")];
            for (k, (value, ty)) in row.iter().zip(&types).enumerate() {
                let value = value.as_deref().map_or("NULL".to_owned(), string_literal);
                fields.push(format!("CAST({value} AS {ty}) AS c{k}"));
            }
            format!("STRUCT({})", fields.join(", "))
        })
        .collect();
    let from = format!("UNNEST([{}])", structs.join(", "));
    if clock {
        bound = format!("TIME_DIFF({bound}, TIME '00:00:00', MICROSECOND)*1000");
    }
    if timestamp {
        bound = format!("DATETIME_DIFF({bound}, DATETIME '1970-01-01 00:00:00', MICROSECOND)");
    }
    let (group, key) = proof_grouping(operands);
    if float {
        return Ok(format!(
            "SELECT {} FROM (SELECT {bound} AS v, {key} AS k FROM {from}{group}) ORDER BY k",
            exact_float_text("v", &BIGQUERY_FLOAT)
        ));
    }
    let text = match scale {
        Some(scale) => format!("FORMAT('%.{scale}f', {bound})"),
        None => format!("CAST({bound} AS STRING)"),
    };
    Ok(format!("SELECT {text} FROM {from}{group} ORDER BY {key}"))
}
