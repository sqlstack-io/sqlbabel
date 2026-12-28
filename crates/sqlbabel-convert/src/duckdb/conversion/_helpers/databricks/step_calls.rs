//! How Databricks lowers each named step it proves, over the reader's VARIANT values held as JSON text; `{name}` stands for the operand of that name.

use crate::duckdb::conversion::_helpers::support::templates::filled;
use std::collections::BTreeMap;

use crate::duckdb::conversion::_helpers::support::step_operands::auto_date;
use crate::duckdb::conversion::_helpers::support::step_operands::checked_zone;
use crate::duckdb::conversion::_helpers::support::step_operands::ymd;
use serde_json::Value;
use sqlbabel_blocks::blocks::constants::DATE_ADD_AMOUNT_LIMIT;
use sqlbabel_blocks::steps::constants::ORDERED_ID;
use sqlbabel_blocks::steps::constants::RECORDED_ZONE_ID;
use sqlbabel_blocks::steps::constants::{AUTO_DATE_ID, TRY_AUTO_DATE_ID};
use sqlbabel_blocks::steps::constants::{
    BASE64_BYTES_ID, CODE_POINT_ID, CONCAT_TEXT_ID, EDIT_DISTANCE_ID, FULL_LOWER_ID, FULL_UPPER_ID,
    HEX_DECODE_ID, HEX_TEXT_ID, SPLIT_PART_ID, TRY_HEX_DECODE_ID,
};
use sqlbabel_blocks::steps::constants::{
    CHECK_AMOUNT_ID, DATE_FROM_PARTS_ID, DISK_ID, DISK_STRINGS_ID, OFFSET_TEXT_ID,
};
use sqlbabel_blocks::steps::constants::{CHILD_CONTAINS_ID, CHILD_COUNT_ID};
use sqlbabel_blocks::steps::constants::{DATABRICKS_WRITER, FLOAT_SUM_ID, WINDOW_FAMILY};
use sqlbabel_blocks::steps::constants::{DATE_YMD_ID, TRY_DATE_YMD_ID};
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::models::{Operand, OperandType, Step, StepTypes};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::UNPROVEN_STEP_CLASS;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, string_literal};
use crate::duckdb::conversion::_helpers::databricks::json_containers::checked_integer;
use crate::duckdb::conversion::_helpers::databricks::step_moments::float_sum;
use crate::duckdb::conversion::_helpers::databricks::step_numbers::number_step;
use crate::duckdb::conversion::_helpers::support::step_operands::{
    calendar_integer, clock_difference, clock_format, clock_mask, date_boundary, date_part_step,
    date_shift, epoch_bounds, number_family, number_result, offset_format, operand_column,
    pair_step, part_precision, proven_class, step_operand, summed_pair,
};
use crate::duckdb::conversion::_helpers::support::tree::refused_function;
use crate::duckdb::conversion::models::DatabricksInput as Input;
use crate::duckdb::conversion::models::{DuckdbType, StepInputs};
use sqlbabel_blocks::steps::main::exact_float_text::exact_float_text;
use sqlbabel_blocks::steps::main::proof_grouping::proof_grouping;
use sqlbabel_blocks::steps::models::FloatSpelling;

/// How Databricks spells the exact text of a DOUBLE.
const DATABRICKS_FLOAT: FloatSpelling = FloatSpelling {
    nan: "isnan",
    log2: "log2({a})",
    integer: "BIGINT",
    text: "STRING",
};

/// Databricks's lowering of step `id`, or `None` when it has none.
pub(crate) fn databricks_step(id: &str, types: &[SnowflakeType]) -> Option<String> {
    if matches!(id, AUTO_DATE_ID | TRY_AUTO_DATE_ID) {
        let (value, sql) = auto_date(
            id,
            |p| format!("s RLIKE r'{}'", p.replace('$', r"\z")),
            (
                "substring_index(s,' ',1)",
                "date_format(d,'EEE')",
                "left(v,4)='0000'",
            ),
            (
                |scale| format!("DATE_ADD(DATE '1970-01-01',CAST(n DIV ({scale}) AS INT))"),
                |msg| format!("CAST(RAISE_ERROR({msg}) AS DATE)"),
            ),
        );
        return Some(format!(
            r"TRANSFORM(ARRAY(trim(BOTH ' \t\n' FROM {{text}})), s -> TRANSFORM(ARRAY(TRY_CAST(s AS BIGINT)), n -> TRANSFORM(ARRAY({value}), v -> TRANSFORM(ARRAY(TRY_CAST(v AS DATE)),d -> {sql})[0])[0])[0])[0]"
        ));
    }
    if let Some(lowering) = text_step(id).or_else(|| number_step(id, types)) {
        return Some(lowering);
    }
    if let Some(sql) = summed_pair(id, "DOUBLE", float_sum, |a, op, b| format!("{a} {op} {b}")) {
        return Some(sql);
    }
    if let Some(sql) = pair_step(
        id,
        "bool_and(",
        "::DOUBLE",
        "CAST(RAISE_ERROR({guard.0}) AS DOUBLE)",
    ) {
        return Some(sql);
    }
    if let Some((unit, ty)) = calendar_integer(id) {
        let Ok((sql, _)) = super::temporal::part(unit, ("{date}".to_owned(), ty)) else {
            return None;
        };
        return Some(sql);
    }
    if let Some(p) = part_precision(id) {
        return Some(format!("CAST({{part}} AS DECIMAL({p},0))"));
    }
    if let Some((unit, precision)) = date_part_step(id) {
        let Ok((sql, _)) = super::temporal::part(unit, ("{date}".to_owned(), DuckdbType::Date))
        else {
            return None;
        };
        return Some(format!("CAST({sql} AS DECIMAL({precision},0))"));
    }
    if let Some((unit, precision)) = clock_difference(id) {
        let Ok((value, _)) = super::temporal::difference(
            &unit.to_ascii_lowercase(),
            false,
            ("{start}".to_owned(), DuckdbType::Time),
            ("{end}".to_owned(), DuckdbType::Time),
        ) else {
            return None;
        };
        return Some(format!("CAST({value} AS DECIMAL({precision},0))"));
    }
    if let Some((low, high, factor)) = epoch_bounds(id) {
        return Some(format!(
            "CASE WHEN {{units}} NOT BETWEEN {low} AND {high} THEN CAST(RAISE_ERROR({{guard.0}}) AS TIMESTAMP_NTZ) ELSE TIMESTAMPADD(MICROSECOND, CAST({{units}} AS BIGINT) * {factor}L, TIMESTAMP_NTZ '1970-01-01 00:00:00') END"
        ));
    }
    if matches!(id, CHILD_COUNT_ID | CHILD_CONTAINS_ID) {
        let read = if id == CHILD_COUNT_ID {
            "CAST(SIZE(H3_TOCHILDREN(c, {level})) AS DECIMAL(9,0))"
        } else {
            "ARRAY_CONTAINS(H3_TOCHILDREN(c, {level}), {member})"
        };
        return Some(format!(
            "TRANSFORM(ARRAY({{cell}}), c -> CASE WHEN c IS NULL THEN NULL WHEN NOT H3_ISVALID(c) THEN RAISE_ERROR({{guard.0}}) WHEN {{level}} NOT BETWEEN H3_RESOLUTION(c) AND 15 THEN RAISE_ERROR({{guard.1}}) WHEN {{level}} - H3_RESOLUTION(c) > 2 THEN RAISE_ERROR({{guard.2}}) ELSE {read} END)[0]"
        ));
    }
    if let Some(sql) = super::steps::polygon_lowering(id) {
        return Some(sql);
    }
    if let Some(sql) = super::steps::cell_lowering(id) {
        return Some(sql);
    }
    if matches!(id, DISK_ID | DISK_STRINGS_ID) {
        let ring = match id {
            DISK_STRINGS_ID => "TRANSFORM(H3_KRING(p.c, CAST(p.k AS INT)), i -> H3_H3TOSTRING(i))",
            _ => "H3_KRING(p.c, CAST(p.k AS INT))",
        };
        return Some(format!(
            "TRANSFORM(ARRAY(NAMED_STRUCT('c', CAST({{cell}} AS BIGINT), 'k', {{radius}})), p -> CASE WHEN p.c IS NULL OR p.k IS NULL THEN NULL WHEN p.k < 0 THEN CAST(RAISE_ERROR({{guard.0}}) AS STRING) WHEN p.k > 2 THEN CAST(RAISE_ERROR({{guard.1}}) AS STRING) ELSE TO_JSON({ring}) END)[0]"
        ));
    }
    if id == RECORDED_ZONE_ID {
        let check = checked_zone("CAST(RAISE_ERROR({guard.0}) AS STRING)");
        return Some(format!("TRANSFORM(ARRAY({{zone}}), z -> {check})[0]"));
    }
    if id == OFFSET_TEXT_ID {
        return Some(offset_format());
    }
    if let Some(sql) = clock_mask(
        id,
        |p| format!("s RLIKE r'{}'", p.replace('$', r"\z")),
        |v| format!("TRY_CAST({v} AS BIGINT)"),
        (
            |h, m| format!("({h}*60+{m})*60000000L"),
            |g| format!("CAST(RAISE_ERROR({g}) AS BIGINT)"),
        ),
    ) {
        return Some(format!("TRANSFORM(ARRAY({{text}}), s -> {sql})[0]"));
    }
    if matches!(id, DATE_YMD_ID | TRY_DATE_YMD_ID) {
        let value = "TRY_CAST(CONCAT(LPAD(split_part(s,'-',1),4,'0'),'-',split_part(s,'-',2),'-',RTRIM(split_part(s,'-',3))) AS DATE)";
        let predicate = |pattern: &str| format!("s RLIKE r'{}'", pattern.replace('$', r"\z"));
        let sql = ymd(
            id,
            |invalid| {
                if id == TRY_DATE_YMD_ID {
                    value.to_owned()
                } else {
                    format!("coalesce({value},{invalid})")
                }
            },
            predicate,
            |message| format!("CAST(RAISE_ERROR({message}) AS DATE)"),
        );
        return Some(format!("TRANSFORM(ARRAY({{text}}), s -> {sql})[0]"));
    }
    if id == DATE_FROM_PARTS_ID {
        return Some("DATE_ADD(ADD_MONTHS(MAKE_DATE(CAST({year} AS INT), 1, 1), CAST({month} - 1 AS INT)), CAST({day} - 1 AS INT))".to_owned());
    }
    if id == CHECK_AMOUNT_ID {
        return Some(format!(
            "CASE WHEN ABS({{amount}}) > {DATE_ADD_AMOUNT_LIMIT} THEN CAST(RAISE_ERROR({{guard.0}}) AS DECIMAL(38,0)) ELSE {{amount}} END"
        ));
    }
    if let Some((unit, per, limit)) = date_shift(id) {
        let op = match unit {
            "DAY" | "WEEK" => "DATE_ADD",
            _ => "ADD_MONTHS",
        };
        return Some(format!(
            "CASE WHEN {{amount}} NOT BETWEEN -{limit} AND {limit} THEN CAST(RAISE_ERROR({{guard.0}}) AS DATE) ELSE {op}({{date}}, CAST({{amount}} AS INT) * {per}) END"
        ));
    }
    if let Some((unit, trunc)) = date_boundary(id) {
        if trunc {
            return Some(format!("CAST(DATE_TRUNC('{unit}', {{date}}) AS DATE)"));
        }
        let index = |day: &str| match unit {
            "YEAR" => format!("YEAR({day})"),
            "QUARTER" => format!("(YEAR({day}) * 4 + QUARTER({day}))"),
            "MONTH" => format!("(YEAR({day}) * 12 + MONTH({day}))"),
            "WEEK" => format!("TRUNC({day}, 'WEEK')"),
            _ => day.to_owned(),
        };
        let (a, b) = (index("{start}"), index("{end}"));
        let sql = match unit {
            "WEEK" => format!("DATEDIFF({b}, {a}) DIV 7"),
            "DAY" => format!("DATEDIFF({b}, {a})"),
            _ => format!("{b} - {a}"),
        };
        return Some(format!("CAST({sql} AS DECIMAL(9,0))"));
    }
    if id == FLOAT_SUM_ID {
        return Some(float_sum());
    }
    if matches!(id, "snowflake.next_day" | "snowflake.previous_day") {
        let start = match id {
            "snowflake.next_day" => "a.d",
            _ => "DATE_SUB(a.d, 8)",
        };
        return Some(format!(
            "TRANSFORM(ARRAY(NAMED_STRUCT('d', {{date}}, 'w', LOWER(LEFT(REGEXP_REPLACE({{day}}, r'^\\p{{Zs}}+', ''), 2)))), a -> \
             CASE WHEN a.d IS NULL OR a.w IS NULL THEN NULL \
             WHEN NOT ARRAY_CONTAINS(ARRAY('mo', 'tu', 'we', 'th', 'fr', 'sa', 'su'), a.w) \
             THEN CAST(RAISE_ERROR({{guard.0}}) AS DATE) ELSE NEXT_DAY({start}, a.w) END)[0]"
        ));
    }
    match id {
        ORDERED_ID => Some("TRANSFORM(ARRAY({cells}), cells -> IF(JSON_ARRAY_LENGTH(cells) > 1, CAST(RAISE_ERROR({guard.0}) AS STRING), cells))[0]"),
        "snowflake.array_size" => Some("CAST(JSON_ARRAY_LENGTH({array}) AS DECIMAL(9,0))"),
        "snowflake.array_contains" => Some(
            "CASE WHEN {array} IS NULL OR {value} IS NULL THEN NULL WHEN NOT STARTSWITH({array}, '[') THEN CAST(RAISE_ERROR({guard.0}) AS BOOLEAN) WHEN STARTSWITH({value}, '{') OR STARTSWITH({value}, '[') OR ({value} RLIKE '^-?[0-9]' AND ({value} RLIKE '[.eE]' OR COALESCE(TRY_CAST({value} AS DECIMAL(38,0)) NOT BETWEEN -9223372036854775808 AND 18446744073709551615, TRUE))) OR EXISTS(TRANSFORM(FROM_JSON({array}, 'ARRAY<STRING>'), (r, i) -> COALESCE((SCHEMA_OF_VARIANT(CAST(PARSE_JSON({array}) AS ARRAY<VARIANT>)[i]) <> 'STRING' AND r RLIKE '^-?[0-9]' AND (r RLIKE '[.eE]' OR COALESCE(TRY_CAST(r AS DECIMAL(38,0)) NOT BETWEEN -9223372036854775808 AND 18446744073709551615, TRUE))) AND NOT (TRY_CAST(r AS DOUBLE) % 1 <> 0 AND ABS(TRY_CAST(r AS DOUBLE)) >= 1e-6), FALSE)), b -> b) THEN CAST(RAISE_ERROR({guard.1}) AS BOOLEAN) ELSE ARRAY_CONTAINS(TRANSFORM(CAST(PARSE_JSON({array}) AS ARRAY<VARIANT>), e -> TO_JSON(e)), TO_JSON(PARSE_JSON({value}))) END",
        ),
        "snowflake.json_output" => Some(
            r#"CASE WHEN {value} IS NULL THEN NULL ELSE transform(array({value}), v -> transform(array(split(regexp_replace(v, r'"(?:[^"\\]|\\.)*"|-?[0-9][-+.0-9eE]*|true|false|null|\{\}', concat(chr(1), '$0', chr(1))), chr(1), -1)), a -> transform(array(CASE WHEN NOT (startswith(v, '{') OR startswith(v, '[')) THEN v ELSE array_join(transform(split(regexp_replace(to_json(parse_json(array_join(transform(a, (x, k) -> CASE WHEN k % 2 = 0 THEN x WHEN startswith(a[k + 1], ':') THEN concat('"K', hex(CAST(parse_json(x) AS STRING)), '!', k, '"') ELSE concat('"V', k, '"') END), ''))), r'"[KV][^"]*"', concat(chr(1), '$0', chr(1))), chr(1), -1), (y, j) -> CASE WHEN j % 2 = 0 THEN y ELSE a[CAST(regexp_extract(y, r'([0-9]+)"$', 1) AS INT)] END), '') END), o -> CASE WHEN o <> v AND size(filter(a, (x, k) -> k % 2 = 1 AND x RLIKE '^-?[0-9]' AND CASE WHEN x RLIKE '^-?[0-9]+$' THEN COALESCE(TRY_CAST(x AS DECIMAL(38,0)) NOT BETWEEN -9223372036854775808 AND 18446744073709551615, TRUE) ELSE COALESCE(ABS(TRY_CAST(x AS DOUBLE)) = double('infinity'), TRUE) END)) > 0 THEN CAST(RAISE_ERROR({guard.0}) AS STRING) ELSE CASE WHEN instr(o, r'\u00') = 0 AND instr(o, chr(127)) = 0 THEN o ELSE replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(o, chr(127), r'\u007f'), r'\\', chr(1)), r'\u000A', r'\u000a'), r'\u000B', r'\u000b'), r'\u000C', r'\u000c'), r'\u000D', r'\u000d'), r'\u000E', r'\u000e'), r'\u000F', r'\u000f'), r'\u001A', r'\u001a'), r'\u001B', r'\u001b'), r'\u001C', r'\u001c'), r'\u001D', r'\u001d'), r'\u001E', r'\u001e'), r'\u001F', r'\u001f'), chr(1), r'\\') END END)[0])[0])[0] END"#,
        ),
        _ => None,
    }
    .map(str::to_owned)
}

/// The DuckDB type of Databricks's result for step `id`.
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
        CHILD_COUNT_ID | "snowflake.array_size" => Some(DuckdbType::Decimal {
            precision: 9,
            scale: 0,
        }),
        CHILD_CONTAINS_ID | "snowflake.array_contains" => Some(DuckdbType::Boolean),
        ORDERED_ID | "snowflake.json_output" => Some(DuckdbType::Json),
        FLOAT_SUM_ID => Some(DuckdbType::Double),
        _ if epoch_bounds(id).is_some() => Some(DuckdbType::Timestamp),
        _ if sqlbabel_blocks::steps::constants::CELL_STEPS
            .iter()
            .flatten()
            .any(|name| *name == id) =>
        {
            Some(DuckdbType::Json)
        }
        _ if sqlbabel_blocks::steps::constants::POLYGONS
            .iter()
            .any(|(key, _)| *key == id) =>
        {
            Some(DuckdbType::Json)
        }
        DISK_ID | DISK_STRINGS_ID => Some(DuckdbType::Json),
        OFFSET_TEXT_ID | RECORDED_ZONE_ID => Some(DuckdbType::Varchar),
        DATE_YMD_ID | TRY_DATE_YMD_ID | DATE_FROM_PARTS_ID => Some(DuckdbType::Date),
        _ if date_shift(id).is_some() => Some(DuckdbType::Date),
        _ if matches!(date_boundary(id), Some((_, true))) => Some(DuckdbType::Date),
        "snowflake.next_day" | "snowflake.previous_day" => Some(DuckdbType::Date),
        _ => None,
    }
}

/// A call of a step a reader's site table placed in the writer's input: `args` are the quoted step id and its operands. Refused unless the conversion allows step calls, so a call in a query never becomes one.
pub(super) fn step_call(
    args: &[Value],
    over: Option<&str>,
    columns: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let refusal = || refused_function("sqlbabel_step", "no placed step matches".to_owned());
    let [id, operands @ ..] = args else {
        return Err(refusal());
    };
    let id = id["literal"]["value"].as_str().ok_or_else(refusal)?;
    let step = all_steps()
        .iter()
        .find(|step| step.id == id)
        .filter(|step| called(step).len() + step.guards.len() == operands.len())
        .ok_or_else(refusal)?;
    let aggregate = called(step).len() < step.operands.len();
    if aggregate != over.is_some() {
        return Err(refused_function(
            "sqlbabel_step",
            "an aggregate step is called as an aggregate, any other as a scalar".to_owned(),
        ));
    }
    let mut values: Vec<(String, String)> = Vec::with_capacity(operands.len());
    let mut families: Vec<String> = Vec::with_capacity(operands.len());
    let mut types: Vec<SnowflakeType> = Vec::new();
    if let Some(over) = over {
        values.push(("over".to_owned(), over.to_owned()));
    }
    for (operand, node) in called(step).into_iter().zip(operands) {
        let family = operand.ty.family();
        let (value, ty) = match checked_integer(node, columns, log)? {
            Some(text) => (text, DuckdbType::Json),
            None => expression(node, columns, log)?,
        };
        let Some((family, number)) = step_operand(family, ty) else {
            return Err(refused_function(
                "sqlbabel_step",
                "the step operand has another type".to_owned(),
            ));
        };
        let sql = match family.as_str() {
            "date" | "text" => value,
            _ => format!("({value})"),
        };
        values.push((operand.name.to_owned(), sql));
        families.push(family);
        types.extend(number);
    }
    let (Some(lowering), Some(result)) = (databricks_step(id, &types), result_type(id, &types))
    else {
        return Err(refusal());
    };
    for (k, node) in operands[called(step).len()..].iter().enumerate() {
        let message = node["literal"]["value"].as_str().ok_or_else(refusal)?;
        values.push((format!("guard.{k}"), string_literal(message)));
    }
    if step.types == StepTypes::Numbers && !proven_class(DATABRICKS_WRITER, step, &types, &lowering)
    {
        log.divergence(UNPROVEN_STEP_CLASS, "fn:sqlbabel_step");
    }
    if aggregate {
        families.push(WINDOW_FAMILY.to_owned());
    }
    log.step_site(id, families);
    Ok((filled(&lowering, &values), result))
}

/// Whether `args`, a step call's arguments, call a registered aggregate step.
pub(super) fn aggregate_call(args: &[Value]) -> bool {
    let Some(id) = args.first().and_then(|id| id["literal"]["value"].as_str()) else {
        return false;
    };
    all_steps()
        .iter()
        .find(|step| step.id == id)
        .is_some_and(|step| called(step).len() < step.operands.len())
}

/// The operands of `step` a call takes as arguments: all but an aggregate step's window.
fn called(step: &Step) -> Vec<&Operand> {
    let mut called: Vec<&Operand> = Vec::new();
    for operand in step.operands {
        if operand.ty != OperandType::Window {
            called.push(operand);
        }
    }
    called
}

/// The Databricks column type holding an operand of `family`, or why Databricks cannot take one yet.
fn column_type(family: &str) -> Result<String, String> {
    match family {
        "variant" | "text" => return Ok("STRING".to_owned()),
        "float" => return Ok("DOUBLE".to_owned()),
        "date" => return Ok("DATE".to_owned()),
        "timestamp" | "timestamp_ns" => return Ok("TIMESTAMP_NTZ".to_owned()),
        "boolean" => return Ok("BOOLEAN".to_owned()),
        "integer" => return Ok("INT".to_owned()),
        "bigint" | WINDOW_FAMILY => return Ok("BIGINT".to_owned()),
        _ => {}
    }
    match number_family(family) {
        Some((precision, scale)) => Ok(format!("DECIMAL({precision},{scale})")),
        None => Err(format!(
            "Databricks takes no step operand of family {family} yet"
        )),
    }
}

/// A Databricks query giving `lowering` over each input row as text, in row order; Databricks takes no settings.
pub(crate) fn databricks_step_script(
    (lowering, settings): (&str, &BTreeMap<String, String>),
    inputs: &StepInputs<'_>,
) -> Result<String, String> {
    if !settings.is_empty() {
        return Err("Databricks step lowerings take no settings".to_owned());
    }
    let StepInputs {
        operands,
        rows,
        guards,
        float,
        timestamp,
        clock,
        ..
    } = *inputs;
    let mut names: Vec<String> = vec!["ordinal".to_owned()];
    let mut typed: Vec<String> = vec!["ordinal".to_owned()];
    let mut bound = lowering.to_owned();
    for (k, (name, family)) in operands.iter().enumerate() {
        names.push(format!("c{k}"));
        let cell = match *family {
            "time" => format!(
                "TIMESTAMPDIFF(MICROSECOND, TIMESTAMP_NTZ '2000-01-01 00:00:00', CAST(CONCAT('2000-01-01 ', c{k}) AS TIMESTAMP_NTZ))"
            ),
            _ => format!("CAST(c{k} AS {})", column_type(family)?),
        };
        typed.push(format!("{cell} AS c{k}"));
        bound = bound.replace(&format!("{{{name}}}"), &operand_column(k, family));
    }
    for (k, message) in guards.iter().enumerate() {
        bound = bound.replace(&format!("{{guard.{k}}}"), &string_literal(message));
    }
    let mut values: Vec<String> = Vec::with_capacity(rows.len());
    for (ordinal, row) in rows.iter().enumerate() {
        let mut cells: Vec<String> = vec![ordinal.to_string()];
        cells.extend(
            row.iter()
                .map(|value| value.as_deref().map_or("NULL".to_owned(), string_literal)),
        );
        values.push(format!("({})", cells.join(", ")));
    }
    let from = format!(
        "(SELECT {} FROM VALUES {} AS t({}))",
        typed.join(", "),
        values.join(", "),
        names.join(", ")
    );
    if clock {
        bound = format!("({bound}) * 1000L");
    }
    if timestamp {
        bound = format!("TIMESTAMPDIFF(MICROSECOND, TIMESTAMP_NTZ '1970-01-01 00:00:00', {bound})");
    }
    let (group, key) = proof_grouping(operands);
    Ok(match float {
        true => format!(
            "SELECT {} FROM (SELECT {bound} AS v, {key} AS k FROM {from}{group}) ORDER BY k",
            exact_float_text("v", &DATABRICKS_FLOAT)
        ),
        false => format!("SELECT CAST({bound} AS STRING) FROM {from}{group} ORDER BY {key}"),
    })
}

/// Shared text steps and their malformed-input guards.
fn text_step(id: &str) -> Option<String> {
    match id {
        SPLIT_PART_ID => Some("TRANSFORM(ARRAY(NAMED_STRUCT('s', CAST({text} AS STRING), 'd', CAST({delimiter} AS STRING), 'n', {part})), v -> CASE WHEN v.s IS NULL OR v.d IS NULL OR v.n IS NULL THEN NULL WHEN v.n NOT BETWEEN -2147483647 AND 2147483647 THEN '' WHEN v.d = '' THEN IF(v.n BETWEEN -1 AND 1, v.s, '') ELSE SPLIT_PART(v.s, v.d, CAST(IF(v.n=0, 1, v.n) AS INT)) END)[0]".to_owned()),
        CONCAT_TEXT_ID => Some("concat({a}, {b})".to_owned()),
        FULL_UPPER_ID => Some("UPPER(CAST({text} AS STRING))".to_owned()),
        FULL_LOWER_ID => Some("LOWER(REPLACE(CAST({text} AS STRING), 'Σ', 'σ'))".to_owned()),
        BASE64_BYTES_ID => Some(r"TRANSFORM(ARRAY(REPLACE(CAST({text} AS STRING), CHR(10), '')), s -> IF(s RLIKE r'\APATTERN\z', HEX(UNBASE64(s)), NULL))[0]".replace("PATTERN", sqlbabel_blocks::text::constants::BASE64_PATTERN)),
        HEX_DECODE_ID | TRY_HEX_DECODE_ID => {
            let invalid = if id == HEX_DECODE_ID { "CAST(RAISE_ERROR({guard.0}) AS STRING)" } else { "NULL" };
            Some("TRANSFORM(ARRAY(CAST({text} AS STRING)), s -> IF(s IS NULL, NULL, COALESCE(IF(LENGTH(s) % 2 = 0 AND NOT (s RLIKE '[^0-9A-Fa-f]'), TRY_VALIDATE_UTF8(CAST(UNHEX(s) AS STRING)), NULL), FAIL)))[0]".replace("FAIL", invalid))
        }
        HEX_TEXT_ID => Some("HEX(CAST({text} AS STRING))".to_owned()),
        CODE_POINT_ID => Some("TRANSFORM(ARRAY({code}), n -> CASE WHEN n IS NULL THEN NULL WHEN n NOT BETWEEN 0 AND 1114111 OR n BETWEEN 55296 AND 57343 THEN CAST(RAISE_ERROR({guard.0}) AS STRING) ELSE SUBSTR(DECODE(UNHEX(CONCAT('00000041', LPAD(HEX(CAST(n AS INT)), 8, '0'))), 'UTF-32BE'), 2) END)[0]".to_owned()),
        EDIT_DISTANCE_ID => Some("CAST(LEVENSHTEIN({a}, {b}) AS DECIMAL(9,0))".to_owned()),
        _ => None,
    }
}
