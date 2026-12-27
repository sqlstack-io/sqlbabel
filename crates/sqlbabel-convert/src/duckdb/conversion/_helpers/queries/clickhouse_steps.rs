//! How ClickHouse lowers each named step it proves, over the reader's VARIANT values held as canonical JSON text; `{name}` stands for the operand of that name.

use crate::duckdb::conversion::_helpers::support::templates::filled;
use std::collections::BTreeMap;

use crate::duckdb::conversion::_helpers::support::step_operands::auto_date;
use serde_json::Value;
use sqlbabel_blocks::steps::constants::{AUTO_DATE_ID, TRY_AUTO_DATE_ID};
use sqlbabel_blocks::steps::constants::{FLOAT_SUM_ID, STEP_CALL, WINDOW_FAMILY};
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::models::{OperandType, Step, StepTypes};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::UNPROVEN_STEP_CLASS;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::queries::clickhouse_step_moments::float_sum;
use crate::duckdb::conversion::_helpers::queries::clickhouse_step_numbers::number_step;
use crate::duckdb::conversion::_helpers::support::step_operands::{
    number_family, number_result, operand_column, pair_step, proven_class, step_operand,
    summed_pair,
};
use sqlbabel_blocks::steps::main::exact_float_text::exact_float_text;
use sqlbabel_blocks::steps::main::proof_grouping::proof_grouping;
use sqlbabel_blocks::steps::models::FloatSpelling;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, scalar, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::support::tree::{field, identifier, list, understood};
use crate::duckdb::conversion::models::{Constant, DuckdbType, StepInputs};

/// The name ClickHouse's step proofs and storage widths go by.
const CLICKHOUSE_WRITER: &str = "clickhouse";

/// How ClickHouse spells the exact text of a Float64.
const CLICKHOUSE_FLOAT: FloatSpelling = FloatSpelling {
    nan: "isNaN",
    log2: "log2({a})",
    integer: "Int64",
    text: "String",
};

/// ClickHouse's lowering of step `id`, or `None` when it has none.
pub(crate) fn clickhouse_step(id: &str, types: &[SnowflakeType]) -> Option<String> {
    if matches!(id, AUTO_DATE_ID | TRY_AUTO_DATE_ID) {
        let (value, sql) = auto_date(
            id,
            |p| format!("match(s,{})", quoted(p)),
            (
                "splitByChar(' ',ifNull(s,''))[1]",
                "formatDateTime(d,'%a')",
                "left(v,4) NOT BETWEEN '1900' AND '2299'",
            ),
            (
                |scale| {
                    format!(
                        "arrayMap(days -> if(days>120529,toDate32(throwIf(days>120529,'Date32 out of range')),addDays(toDate32('1970-01-01'),days)),[intDiv(n,{scale})])[1]"
                    )
                },
                |msg| format!("toDate32(throwIf(length(toString(n))>0,{msg}))"),
            ),
        );
        let iso = "concat(toString(1900+(toInt32OrZero(p[1])+100)%400),'-',leftPad(p[2],2,'0'),'-',leftPad(p[3],2,'0'))";
        return Some(format!(
            r"arrayMap(s -> arrayMap(v -> arrayMap(p -> arrayMap(iso -> arrayMap(d -> arrayMap(n -> {sql},[toInt64OrZero(ifNull(s,''))])[1],[if(toString(toDate32OrNull(iso))=iso,toDate32OrNull(iso),NULL)])[1],[{iso}])[1],[splitByChar('-',ifNull(v,''))])[1],[{value}])[1],[replaceRegexpAll({{text}},'^[ \\t\\n]+|[ \\t\\n]+$','')])[1]"
        ));
    }
    if let Some(lowering) = number_step(id, types) {
        return Some(lowering);
    }
    if let Some(sql) = summed_pair(id, "Float64", float_sum, |a, op, b| format!("{a} {op} {b}")) {
        return Some(sql);
    }
    if let Some(sql) = pair_step(id, "min(", " * 1e0", "toFloat64(throwIf(1, {guard.0}))") {
        return Some(sql);
    }
    if id == FLOAT_SUM_ID {
        return Some(float_sum());
    }
    match id {
        "snowflake.array_size" => {
            Some("if(JSONType({array}) = 'Array', toDecimal32(JSONLength({array}), 0), NULL)")
        }
        "snowflake.array_contains" => Some(
            "multiIf({array} IS NULL OR {value} IS NULL, NULL, NOT startsWith({array}, '['), toBool(throwIf(1, {guard.0})), JSONType(assumeNotNull({value})) IN ('Object', 'Array', 'Double') OR arrayExists(i -> JSONType(assumeNotNull({array}), i) = 'Double' AND NOT (JSONExtractFloat(assumeNotNull({array}), i) != trunc(JSONExtractFloat(assumeNotNull({array}), i)) AND abs(JSONExtractFloat(assumeNotNull({array}), i)) >= 1e-6), range(1, JSONLength(assumeNotNull({array})) + 1)), toBool(throwIf(1, {guard.1})), has(arrayMap(i -> tuple(JSONType(assumeNotNull({array}), i), if(JSONType(assumeNotNull({array}), i) = 'String', JSONExtractString(assumeNotNull({array}), i), JSONExtractRaw(assumeNotNull({array}), i))), range(1, JSONLength(assumeNotNull({array})) + 1)), tuple(JSONType(assumeNotNull({value})), if(JSONType(assumeNotNull({value})) = 'String', JSONExtractString(assumeNotNull({value})), JSONExtractRaw(assumeNotNull({value}))))))",
        ),
        "snowflake.json_output" => Some(
            r#"if({value} IS NULL, NULL, arrayMap(v -> arrayMap(a -> arrayMap(o -> if(throwIf(o != v AND arrayExists((x, k) -> k % 2 = 1 AND match(x, '^-?[0-9]') AND if(match(x, '^-?[0-9]+$'), coalesce(toInt128OrNull(x) NOT BETWEEN toInt128('-9223372036854775808') AND toInt128('18446744073709551615'), 1), coalesce(isInfinite(toFloat64OrNull(x)), 1)), a, range(length(a))), {guard.0}) = 0, CASE WHEN position(o, '\\u00') = 0 AND position(o, char(127)) = 0 THEN o ELSE replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(o, char(127), '\\u007f'), '\\\\', char(1)), '\\u000A', '\\u000a'), '\\u000B', '\\u000b'), '\\u000C', '\\u000c'), '\\u000D', '\\u000d'), '\\u000E', '\\u000e'), '\\u000F', '\\u000f'), '\\u001A', '\\u001a'), '\\u001B', '\\u001b'), '\\u001C', '\\u001c'), '\\u001D', '\\u001d'), '\\u001E', '\\u001e'), '\\u001F', '\\u001f'), char(1), '\\\\') END, ''), [if(NOT (startsWith(v, '{') OR startsWith(v, '[')), v, arrayMap(r -> arrayStringConcat(arrayMap((y, j) -> if(j % 2 = 0, y, a[toUInt32(extract(y, '([0-9]+)"$')) + 1]), r, range(length(r)))), [splitByChar(char(1), replaceRegexpAll(arrayMap(t -> substring(t, 6, length(t) - 6), [toJSONString(CAST(concat('{"r":', arrayStringConcat(arrayMap((x, k) -> multiIf(k % 2 = 0, x, startsWith(a[k + 2], ':'), concat('"K', hex(JSONExtractString(x)), '!', toString(k), '"'), concat('"V', toString(k), '"')), a, range(length(a)))), '}') AS JSON))])[1], '("[KV][^"]*")', concat(char(1), '\\1', char(1))))])[1])])[1], [splitByChar(char(1), replaceRegexpAll(v, '("(?:[^"\\\\]|\\\\.)*"|-?[0-9][-+.0-9eE]*|true|false|null|\\{\\})', concat(char(1), '\\1', char(1))))])[1], [assumeNotNull({value})])[1])"#,
        ),
        "snowflake.variant_text" => Some(
            r#"multiIf({value} IS NULL OR {value} = 'null', NULL, startsWith({value}, '"'), JSONExtractString(assumeNotNull({value})), if({value} IS NULL, NULL, arrayMap(v -> arrayMap(a -> arrayMap(o -> if(throwIf(o != v AND arrayExists((x, k) -> k % 2 = 1 AND match(x, '^-?[0-9]') AND if(match(x, '^-?[0-9]+$'), coalesce(toInt128OrNull(x) NOT BETWEEN toInt128('-9223372036854775808') AND toInt128('18446744073709551615'), 1), coalesce(isInfinite(toFloat64OrNull(x)), 1)), a, range(length(a))), {guard.0}) = 0, CASE WHEN position(o, '\\u00') = 0 AND position(o, char(127)) = 0 THEN o ELSE replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(replace(o, char(127), '\\u007f'), '\\\\', char(1)), '\\u000A', '\\u000a'), '\\u000B', '\\u000b'), '\\u000C', '\\u000c'), '\\u000D', '\\u000d'), '\\u000E', '\\u000e'), '\\u000F', '\\u000f'), '\\u001A', '\\u001a'), '\\u001B', '\\u001b'), '\\u001C', '\\u001c'), '\\u001D', '\\u001d'), '\\u001E', '\\u001e'), '\\u001F', '\\u001f'), char(1), '\\\\') END, ''), [if(NOT (startsWith(v, '{') OR startsWith(v, '[')), v, arrayMap(r -> arrayStringConcat(arrayMap((y, j) -> if(j % 2 = 0, y, a[toUInt32(extract(y, '([0-9]+)"$')) + 1]), r, range(length(r)))), [splitByChar(char(1), replaceRegexpAll(arrayMap(t -> substring(t, 6, length(t) - 6), [toJSONString(CAST(concat('{"r":', arrayStringConcat(arrayMap((x, k) -> multiIf(k % 2 = 0, x, startsWith(a[k + 2], ':'), concat('"K', hex(JSONExtractString(x)), '!', toString(k), '"'), concat('"V', toString(k), '"')), a, range(length(a)))), '}') AS JSON))])[1], '("[KV][^"]*")', concat(char(1), '\\1', char(1))))])[1])])[1], [splitByChar(char(1), replaceRegexpAll(v, '("(?:[^"\\\\]|\\\\.)*"|-?[0-9][-+.0-9eE]*|true|false|null|\\{\\})', concat(char(1), '\\1', char(1))))])[1], [assumeNotNull({value})])[1]))"#,
        ),
        _ => None,
    }
    .map(str::to_owned)
}

/// The settings ClickHouse needs for its lowering of step `id`, each `name = value`: its JSON functions read integers past 64 bits only with the RapidJSON parser, as DuckDB does.
pub(crate) fn clickhouse_step_settings(id: &str) -> &'static [(&'static str, &'static str)] {
    match id {
        "snowflake.array_size" | "snowflake.array_contains" => &[("allow_simdjson", "0")],
        _ => &[],
    }
}

/// The DuckDB type of ClickHouse's result for step `id`.
fn result_type(id: &str, types: &[SnowflakeType]) -> Option<DuckdbType> {
    if let Some(ty) = number_result(id, types) {
        return Some(ty);
    }
    match id {
        AUTO_DATE_ID | TRY_AUTO_DATE_ID => Some(DuckdbType::Date),
        "snowflake.array_size" => Some(DuckdbType::Decimal {
            precision: 9,
            scale: 0,
        }),
        "snowflake.array_contains" => Some(DuckdbType::Boolean),
        "snowflake.json_output" => Some(DuckdbType::Json),
        "snowflake.variant_text" => Some(DuckdbType::Varchar),
        FLOAT_SUM_ID => Some(DuckdbType::Double),
        _ => None,
    }
}

/// The DuckDB type of an operand of `family`, as the writer holds it.
fn operand_type(family: &str) -> Option<DuckdbType> {
    match family {
        "text" => Some(DuckdbType::Varchar),
        "variant" => Some(DuckdbType::Json),
        "float" => Some(DuckdbType::Double),
        _ => None,
    }
}

/// A call of a step a reader's site table placed in the writer's input: `args` are the quoted step id and its operands but an aggregate step's window, which `over` gives when the call is windowed. Refused unless the conversion allows step calls, so a call in a query never becomes one.
pub(crate) fn step_call(
    args: &[Value],
    over: Option<&str>,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let [id, operands @ ..] = args else {
        return Err(unsupported("step call"));
    };
    let id = text(id, log)?;
    let step = all_steps()
        .iter()
        .find(|step| step.id == id)
        .filter(|step| called(step) + step.guards.len() == operands.len())
        .ok_or_else(|| unsupported("step call"))?;
    let aggregate = called(step) < step.operands.len();
    if over.is_some() != aggregate {
        return Err(unsupported("aggregate step call"));
    }
    let (operands, guards) = operands.split_at(called(step));
    let operands = operands
        .iter()
        .map(|node| scalar(node, input, log))
        .collect::<Result<Vec<_>, _>>()?;
    let guards = guards
        .iter()
        .map(|node| text(node, log))
        .collect::<Result<Vec<_>, _>>()?;
    lowered(&id, (&operands, over), &guards, log)
}

/// Whether the registered step takes a window, including the empty window for a grouped call.
pub(super) fn aggregate_step(call: &Value) -> bool {
    if !call["name"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case(STEP_CALL))
    {
        return false;
    }
    let id = call["args"][0]["literal"]["value"].as_str();
    all_steps()
        .iter()
        .any(|step| Some(step.id) == id && called(step) < step.operands.len())
}

/// How many operands a call of `step` takes as arguments: all but an aggregate step's window.
fn called(step: &Step) -> usize {
    step.operands
        .iter()
        .filter(|operand| operand.ty != OperandType::Window)
        .count()
}

/// A step the reader applies to one output column of the query it wraps.
pub(crate) struct OutputStep {
    column: String,
    id: String,
    guards: Vec<String>,
}

/// The query of `SELECT * REPLACE (sqlbabel_step(id, "C", guard...) AS "C", ...) FROM (query)` and the step it applies to each output column it names; `None` for any other node, or when the conversion allows no step calls.
pub(crate) fn output_steps<'a>(
    node: &'a Value,
    log: &ProvenanceLog,
) -> Result<Option<(&'a Value, Vec<OutputStep>)>, Refusal> {
    let Some(select) = node.get("select").and_then(Value::as_object) else {
        return Ok(None);
    };
    let [only] = list(select, "expressions") else {
        return Ok(None);
    };
    let replace = list_of(&only["star"], "replace");
    if !log.step_calls() || replace.is_empty() || !replace.iter().all(step_replacement) {
        return Ok(None);
    }
    understood(&only["star"], "star", &["replace"])?;
    let select = understood(&node["select"], "select", &["expressions", "from"])?;
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [table] = list(from, "expressions") else {
        return Err(unsupported("step output"));
    };
    let sub = understood(&table["subquery"], "subquery", &["this", "alias"])?;
    let mut steps: Vec<OutputStep> = Vec::new();
    for replacement in replace {
        let fields = understood(replacement, "alias", &["this", "alias"])?;
        let column = identifier(field(fields, "alias"))?;
        let call = understood(
            &field(fields, "this")["function"],
            "function",
            &["name", "args", "set_quantifier"],
        )?;
        let [id, operand, guards @ ..] = list(call, "args") else {
            return Err(unsupported("step call"));
        };
        let operand = understood(&operand["column"], "column", &["name"])?;
        if field(call, "set_quantifier").as_str() != Some("none")
            || !identifier(field(operand, "name"))?.eq_ignore_ascii_case(&column)
            || steps
                .iter()
                .any(|step| step.column.eq_ignore_ascii_case(&column))
        {
            return Err(unsupported("step output"));
        }
        steps.push(OutputStep {
            column,
            id: text(id, log)?,
            guards: guards
                .iter()
                .map(|node| text(node, log))
                .collect::<Result<_, _>>()?,
        });
    }
    Ok(Some((field(sub, "this"), steps)))
}

/// The step of `steps` on output column `name`, applied to that column's item `sql` of type `ty`; `None` when no step names the column.
pub(crate) fn output_step(
    steps: &[OutputStep],
    name: &str,
    item: &(String, DuckdbType),
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(step) = steps
        .iter()
        .find(|step| step.column.eq_ignore_ascii_case(name))
    else {
        return Ok(None);
    };
    lowered(
        &step.id,
        (std::slice::from_ref(item), None),
        &step.guards,
        log,
    )
    .map(Some)
}

/// Whether a star replacement is a step call.
fn step_replacement(replacement: &Value) -> bool {
    replacement["this"]["function"]["name"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case(STEP_CALL))
}

/// The array `key` of node `node`, empty when absent.
fn list_of<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node.get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// A known text constant.
fn text(node: &Value, log: &ProvenanceLog) -> Result<String, Refusal> {
    match literal(node, log)?.constant {
        Some(Constant::Text(text)) => Ok(text),
        _ => Err(unsupported("step call")),
    }
}

/// ClickHouse's lowering of step `id` over converted `operands` with guard messages `guards`, recorded as a site the conversion lowered.
fn lowered(
    id: &str,
    (operands, over): (&[(String, DuckdbType)], Option<&str>),
    guards: &[String],
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let step = all_steps()
        .iter()
        .find(|step| step.id == id)
        .filter(|step| called(step) == operands.len() && step.guards.len() == guards.len())
        .ok_or_else(|| unsupported("step call"))?;
    let mut values: Vec<(String, String)> = Vec::with_capacity(operands.len() + guards.len());
    let mut families: Vec<String> = Vec::with_capacity(operands.len());
    let mut types: Vec<SnowflakeType> = Vec::new();
    if let Some(over) = over {
        values.push(("over".to_owned(), over.to_owned()));
    }
    let called_operands = step
        .operands
        .iter()
        .filter(|operand| operand.ty != OperandType::Window);
    for (operand, (value, ty)) in called_operands.zip(operands) {
        let family = operand.ty.family();
        let fixed = operand_type(&family);
        let Some((family, number)) = step_operand(family, *ty, fixed) else {
            return Err(unsupported("step operand"));
        };
        values.push((operand.name.to_owned(), format!("({value})")));
        families.push(family);
        types.extend(number);
    }
    let (Some(lowering), Some(result)) = (clickhouse_step(id, &types), result_type(id, &types))
    else {
        return Err(unsupported("step call"));
    };
    for (k, message) in guards.iter().enumerate() {
        values.push((format!("guard.{k}"), quoted(message)));
    }
    if step.types == StepTypes::Numbers && !proven_class(CLICKHOUSE_WRITER, step, &types, &lowering)
    {
        log.divergence(UNPROVEN_STEP_CLASS, "fn:sqlbabel_step");
    }
    if over.is_some() {
        families.push(WINDOW_FAMILY.to_owned());
    }
    log.step_site(id, families);
    Ok((typed(&filled(&lowering, &values), result)?, result))
}

/// The ClickHouse column type holding an operand of `family`, or why ClickHouse cannot take one yet.
fn column_type(family: &str) -> Result<String, String> {
    match family {
        "variant" | "text" => return Ok("Nullable(String)".to_owned()),
        "float" => return Ok("Nullable(Float64)".to_owned()),
        WINDOW_FAMILY => return Ok("Int64".to_owned()),
        _ => {}
    }
    match number_family(family) {
        Some((precision, scale)) => Ok(format!("Nullable(Decimal({precision}, {scale}))")),
        None => Err(format!(
            "ClickHouse takes no step operand of family {family} yet"
        )),
    }
}

/// A ClickHouse string literal of `text`.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// A ClickHouse query giving `lowering` over each input row as text under `settings`, in row order, one JSON array a line.
pub(crate) fn clickhouse_step_script(
    (lowering, settings): (&str, &BTreeMap<String, String>),
    inputs: &StepInputs<'_>,
) -> Result<String, String> {
    let StepInputs {
        operands,
        rows,
        guards,
        scale,
        float,
    } = *inputs;
    let mut columns: Vec<String> = vec!["ordinal UInt32".to_owned()];
    let mut bound = lowering.to_owned();
    for (k, (name, family)) in operands.iter().enumerate() {
        columns.push(format!("c{k} {}", column_type(family)?));
        bound = bound.replace(&format!("{{{name}}}"), &operand_column(k, family));
    }
    for (k, message) in guards.iter().enumerate() {
        bound = bound.replace(&format!("{{guard.{k}}}"), &quoted(message));
    }
    let mut values: Vec<String> = Vec::with_capacity(rows.len());
    for (ordinal, row) in rows.iter().enumerate() {
        let mut cells: Vec<String> = vec![ordinal.to_string()];
        cells.extend(
            row.iter()
                .map(|value| value.as_deref().map_or("NULL".to_owned(), quoted)),
        );
        values.push(format!("({})", cells.join(", ")));
    }
    let settings: Vec<String> = settings
        .iter()
        .map(|(name, value)| format!("{name} = {value}"))
        .collect();
    let settings = match settings.is_empty() {
        true => String::new(),
        false => format!(" SETTINGS {}", settings.join(", ")),
    };
    let from = format!(
        "values({}, {})",
        quoted(&columns.join(", ")),
        values.join(", ")
    );
    let (group, key) = proof_grouping(operands);
    if float {
        return Ok(format!(
            "SELECT {} FROM (SELECT {bound} AS v, {key} AS k FROM {from}{group}) ORDER BY k{settings} FORMAT JSONCompactEachRow",
            exact_float_text("v", &CLICKHOUSE_FLOAT)
        ));
    }
    let text = match scale {
        Some(scale) => format!("toDecimalString({bound}, {scale})"),
        None => format!("toString({bound})"),
    };
    Ok(format!(
        "SELECT {text} FROM {from}{group} ORDER BY {key}{settings} FORMAT JSONCompactEachRow"
    ))
}
