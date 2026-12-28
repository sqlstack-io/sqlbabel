//! How ClickHouse lowers each named step it proves, over the reader's VARIANT values held as canonical JSON text; `{name}` stands for the operand of that name.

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
    CHECK_AMOUNT_ID, DATE_FROM_PARTS_ID, DISK_ID, DISK_STRINGS_ID, OFFSET_TEXT_ID, POLYGONS,
};
use sqlbabel_blocks::steps::constants::{CHILD_CONTAINS_ID, CHILD_COUNT_ID};
use sqlbabel_blocks::steps::constants::{DATE_YMD_ID, TRY_DATE_YMD_ID};
use sqlbabel_blocks::steps::constants::{FLOAT_SUM_ID, STEP_CALL, WINDOW_FAMILY};
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::models::{OperandType, Step, StepTypes};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::UNPROVEN_STEP_CLASS;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::_helpers::queries::clickhouse_step_moments::float_sum;
use crate::duckdb::conversion::_helpers::queries::clickhouse_step_numbers::number_step;
use crate::duckdb::conversion::_helpers::support::recognition::nanosecond_date;
use crate::duckdb::conversion::_helpers::support::step_operands::{
    calendar_integer, clock_difference, clock_format, clock_mask, date_boundary, date_part_step,
    date_shift, epoch_bounds, number_family, number_result, offset_format, operand_column,
    pair_step, part_precision, proven_class, step_operand, summed_pair,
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

/// ClickHouse limits each editDistanceUTF8 operand in bytes.
const EDIT_DISTANCE_BYTES: usize = 65_536;

/// How ClickHouse spells the exact text of a Float64.
const CLICKHOUSE_FLOAT: FloatSpelling = FloatSpelling {
    nan: "isNaN",
    log2: "log2({a})",
    integer: "Int64",
    text: "String",
};

/// Tie throws to the lambda argument so ClickHouse cannot evaluate them before multiIf.
fn polygon(strings: bool, attempt: bool) -> String {
    let coord = sqlbabel_blocks::spatial::constants::H3_WKT_COORD;
    let shape = quoted(&format!(
        r"\APOLYGON\(\({coord} {coord}(,{coord} {coord}){{3,4}}\)\)\z"
    ));
    let coord = quoted(coord);
    let guard = "toString(throwIf(small OR NOT small, {guard.0}))";
    let invalid = if attempt {
        "NULL"
    } else {
        "toString(throwIf(small OR NOT small, {guard.1}))"
    };
    let overflow = if attempt {
        "NULL"
    } else {
        "toString(throwIf(small OR NOT small, {guard.2}))"
    };
    let cells = "h3PolygonToCells(if(small, arrayZip(x,y), [(0.,0.),(0.,0.),(0.,0.),(0.,0.)]), toUInt8(if(small, assumeNotNull({level}), 0)))";
    let json = if strings {
        format!("toJSONString(arrayMap(c -> h3ToString(c), {cells}))")
    } else {
        format!("concat('[', arrayStringConcat(arrayMap(c -> toString(c), {cells}), ','), ']')")
    };
    format!(
        "arrayMap(v -> arrayMap((x,y) -> arrayMap(small -> multiIf(\
        {{text}} IS NULL, NULL, NOT match(assumeNotNull({{text}}), {shape}), {guard}, \
        v[1]!=v[-2] OR v[2]!=v[-1] OR arrayMin(y)<-80 OR arrayMax(y)>80 OR arrayMin(x)<-170 OR arrayMax(x)>170, {guard}, \
        {{allow}} AND length(v)=10 AND v[1]=v[7] AND v[3]=v[5] AND v[2]=v[6] AND v[4]=v[8] AND v[1]!=v[3] AND v[2]!=v[4], NULL, \
        NOT if(length(v)=8,(v[3]-v[1])*(v[6]-v[2])!=(v[5]-v[1])*(v[4]-v[2]),v[1]=v[7] AND v[3]=v[5] AND v[2]=v[4] AND v[6]=v[8] AND v[1]!=v[3] AND v[2]!=v[6]), {guard}, \
        {{level}}>15, {invalid}, {{level}}=15 AND length(v)=10 AND abs(v[1]-v[3]) BETWEEN 10 AND 30 AND abs(v[2]-v[6]) BETWEEN 10 AND 30, {overflow}, \
        NOT small, {guard}, {json}), \
        [ifNull({{level}} BETWEEN 0 AND 9 AND arrayMax(x)-arrayMin(x)<=0.001 AND arrayMax(y)-arrayMin(y)<=0.001, false)])[1], \
        [arrayFilter((e,i)->i%2=1,v,arrayEnumerate(v))],[arrayFilter((e,i)->i%2=0,v,arrayEnumerate(v))])[1], \
        [arrayMap(s -> toFloat64(s), extractAll(ifNull({{text}},''), {coord}))])[1]"
    )
}

/// Check validity in a matching Gregorian year before enforcing the Date32 range.
fn text_date(id: &str) -> Option<String> {
    let iso = "concat(toString(1900+(toInt32OrZero(p[1])+100)%400),'-',leftPad(p[2],2,'0'),'-',leftPad(p[3],2,'0'))";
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
        return Some(format!(
            r"arrayMap(s -> arrayMap(v -> arrayMap(p -> arrayMap(iso -> arrayMap(d -> arrayMap(n -> {sql},[toInt64OrZero(ifNull(s,''))])[1],[if(toString(toDate32OrNull(iso))=iso,toDate32OrNull(iso),NULL)])[1],[{iso}])[1],[splitByChar('-',ifNull(v,''))])[1],[{value}])[1],[replaceRegexpAll({{text}},'^[ \\t\\n]+|[ \\t\\n]+$','')])[1]"
        ));
    }
    if let Some(sql) = clock_mask(
        id,
        |p| format!("match(s,{})", quoted(p)),
        |v| format!("toInt64OrZero({v})"),
        (
            |h, m| format!("({h}*60+{m})*60"),
            |g| format!("toInt64(throwIf(length(ifNull(s,''))>=0,{g}))"),
        ),
    ) {
        return Some(format!(
            "CAST(arrayMap(s -> {sql},[{{text}}])[1] AS Nullable(Time64(6)))"
        ));
    }
    if matches!(id, DATE_YMD_ID | TRY_DATE_YMD_ID) {
        let sql = ymd(
            id,
            |invalid| {
                format!(
                    "multiIf(ifNull(toString(toDate32OrNull(iso)),'')<>iso,{invalid},toInt32OrZero(p[1]) NOT BETWEEN 1900 AND 2299,toDate32(throwIf(length(iso)>0,'Date32 out of range')),toDate32OrNull(iso))"
                )
            },
            |pattern| format!("match(s,{})", quoted(pattern)),
            |message| format!("toDate32(throwIf(length(iso)>0,{message}))"),
        );
        return Some(format!(
            "arrayMap(s -> arrayMap(p -> arrayMap(iso -> {sql},[{iso}])[1],[splitByChar('-',trimRight(ifNull(s,'')))])[1],[{{text}}])[1]"
        ));
    }
    None
}

fn calendar_part_step(id: &str) -> Option<String> {
    if let Some((unit, ty)) = calendar_integer(id) {
        let Ok((sql, _)) = super::clickhouse_dates::extract(unit, "{date}", ty) else {
            return None;
        };
        return Some(sql);
    }
    if let Some(p) = part_precision(id) {
        return Some(format!("CAST({{part}} AS Nullable(Decimal({p}, 0)))"));
    }
    if let Some((unit, precision)) = date_part_step(id) {
        let Ok((sql, _)) = super::clickhouse_dates::extract(unit, "{date}", DuckdbType::Date)
        else {
            return None;
        };
        return Some(format!("CAST({sql} AS Nullable(Decimal({precision}, 0)))"));
    }
    None
}

/// Lower a text operation without changing its Unicode character boundaries.
fn text_step(id: &str) -> Option<String> {
    match id {
        SPLIT_PART_ID => Some(r"arrayMap((s,d,n) -> multiIf(isNull(s) OR isNull(d) OR isNull(n), NULL, d = '', if(n BETWEEN -1 AND 1, s, ''), unhex(replaceAll(splitByString('|', replaceAll(replaceRegexpAll(hex(assumeNotNull(s)), '(..)', ':\\1'), replaceRegexpAll(hex(assumeNotNull(d)), '(..)', ':\\1'), '|'))[if(n=0, 1, assumeNotNull(n))], ':', ''))), [{text}], [{delimiter}], [{part}])[1]".to_owned()),
        CONCAT_TEXT_ID => Some("concat({a}, {b})".to_owned()),
        FULL_UPPER_ID | FULL_LOWER_ID => {
            let function = if id == FULL_UPPER_ID { "upperUTF8" } else { "lowerUTF8" };
            let pairs = sqlbabel_blocks::text::constants::NEW_CASE_PAIRS;
            Some(format!("arrayMap(s -> if(isNull(s), NULL, arrayStringConcat(arrayMap(c -> if(match(c, '{pairs}'), c, {function}(c)), extractAll(assumeNotNull(s), '(?s).')))), [{{text}}])[1]"))
        }
        BASE64_BYTES_ID => Some(r"arrayMap(s -> if(match(s, '\\APATTERN\\z'), hex(tryBase64Decode(s)), NULL), [replaceAll({text}, char(10), '')])[1]".replace("PATTERN", sqlbabel_blocks::text::constants::BASE64_PATTERN)),
        HEX_DECODE_ID | TRY_HEX_DECODE_ID => {
            let invalid = if id == HEX_DECODE_ID { "toString(throwIf(ifNull(modulo(length(s), 2) != 0 OR match(s, '[^0-9A-Fa-f]') OR NOT isValidUTF8(unhex(s)), 0), {guard.0}))" } else { "NULL" };
            Some("arrayMap(s -> if(isNull(s), NULL, if(modulo(length(s), 2) = 0 AND NOT match(s, '[^0-9A-Fa-f]') AND isValidUTF8(unhex(s)), unhex(s), FAIL)), [{text}])[1]".replace("FAIL", invalid))
        }
        HEX_TEXT_ID => Some("hex({text})".to_owned()),
        CODE_POINT_ID => Some(format!("arrayMap(n -> if(isNull(n), NULL, arrayMap(u -> {}, [toUInt32(if(n BETWEEN 0 AND 1114111, n, 0)) + throwIf(ifNull(n NOT BETWEEN 0 AND 1114111 OR n BETWEEN 55296 AND 57343, 0), {{guard.0}})])[1]), [{{code}}])[1]", super::clickhouse_text::encoded("u"))),
        EDIT_DISTANCE_ID => Some("CAST(multiIf({a} = '', lengthUTF8({b}), {b} = '', lengthUTF8({a}), editDistanceUTF8({a}, {b})) AS Nullable(Decimal(9,0)))".to_owned()),
        _ => None
    }
}

/// ClickHouse's lowering of step `id`, or `None` when it has none. Date32 starts on a Monday, so counting whole weeks from its first day avoids the undercount of `dateDiff('week')` from 1900.
pub(crate) fn clickhouse_step(id: &str, types: &[SnowflakeType]) -> Option<String> {
    if let Some(sql) = text_step(id) {
        return Some(sql);
    }
    if matches!(id, CHILD_COUNT_ID | CHILD_CONTAINS_ID) {
        let children = "h3ToChildren(c,toUInt8(if({level} BETWEEN r AND least(r+2,15),assumeNotNull({level}),r)))";
        let read = if id == CHILD_COUNT_ID {
            format!("toDecimal64(length({children}),0)")
        } else {
            format!(
                "if(isNull({{member}}),NULL,has({children},toUInt64(assumeNotNull({{member}}))))"
            )
        };
        let ty = if id == CHILD_COUNT_ID {
            "Decimal(9,0)"
        } else {
            "Bool"
        };
        return Some(format!(
            "arrayMap(c -> arrayMap(r -> CAST(multiIf(isNull({{cell}}),NULL,NOT h3IsValid(c),throwIf(r=r,{{guard.0}}),{{level}} NOT BETWEEN r AND 15,throwIf(r=r,{{guard.1}}),{{level}} > r+2,throwIf(r=r,{{guard.2}}),{read}) AS Nullable({ty})),[h3GetResolution(c)])[1],[toUInt64(ifNull({{cell}},0))])[1]"
        ));
    }
    if let Some(&(_, (strings, false, attempt))) = POLYGONS.iter().find(|(key, _)| *key == id) {
        return Some(polygon(strings, attempt));
    }
    if let Some(sql) = text_date(id) {
        return Some(sql);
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
    if let Some(sql) = calendar_part_step(id) {
        return Some(sql);
    }
    if let Some((unit, precision)) = clock_difference(id) {
        let clocks = ("assumeNotNull({start})", "assumeNotNull({end})");
        let Ok((value, _)) = super::clickhouse_times::time_diff(unit, clocks, false) else {
            return None;
        };
        return Some(format!(
            "if(isNull({{start}}) OR isNull({{end}}), NULL, CAST({value} AS Nullable(Decimal({precision}, 0))))"
        ));
    }
    if let Some((low, high, factor)) = epoch_bounds(id) {
        let start = -2_208_988_800_000_000_i128 / factor;
        let end = 10_413_792_000_000_000_i128 / factor - 1;
        return Some(format!(
            "fromUnixTimestamp64Micro(multiIf({{units}} IS NULL, NULL, {{units}} NOT BETWEEN {low} AND {high}, toInt64(throwIf(1, {{guard.0}})), {{units}} NOT BETWEEN {start} AND {end}, toInt64(throwIf(1, 'DateTime64 out of range')), toInt64({{units}}) * {factor}), 'UTC')"
        ));
    }
    if matches!(id, DISK_ID | DISK_STRINGS_ID) {
        let ring = "h3kRing(toUInt64(assumeNotNull({cell})), toUInt32(if({radius} BETWEEN 0 AND 2, assumeNotNull({radius}), 0)))";
        let cells = match id {
            DISK_STRINGS_ID => format!("toJSONString(arrayMap(c -> h3ToString(c), {ring}))"),
            _ => format!(
                "concat('[', arrayStringConcat(arrayMap(c -> toString(c), {ring}), ','), ']')"
            ),
        };
        return Some(format!(
            "multiIf({{cell}} IS NULL OR {{radius}} IS NULL, NULL, {{radius}} < 0, toString(throwIf(1, {{guard.0}})), {{radius}} > 2, toString(throwIf(1, {{guard.1}})), {cells})"
        ));
    }
    if id == RECORDED_ZONE_ID {
        let check = checked_zone("toString(throwIf(isNotNull(z),{guard.0}))");
        return Some(format!("arrayMap(z -> {check}, [{{zone}}])[1]"));
    }
    if id == OFFSET_TEXT_ID {
        return Some(offset_format());
    }
    if id == DATE_FROM_PARTS_ID {
        let first = "addMonths(makeDate32({year}, 1, 1), {month} - 1)";
        return Some(format!(
            "multiIf({{year}} IS NULL OR {{month}} IS NULL OR {{day}} IS NULL, NULL, {{year}} NOT BETWEEN 1900 AND 2299 OR {{month}} NOT BETWEEN 1 - ({{year}} - 1900) * 12 AND (2300 - {{year}}) * 12, toDate32(throwIf(1, 'Date32 month out of range')), {{day}} NOT BETWEEN 1 + dateDiff('day', {first}, toDate32('1900-01-01')) AND 1 + dateDiff('day', {first}, toDate32('2299-12-31')), toDate32(throwIf(1, 'Date32 day out of range')), addDays({first}, {{day}} - 1))"
        ));
    }
    if id == CHECK_AMOUNT_ID {
        return Some(format!(
            "if(abs({{amount}}) > {DATE_ADD_AMOUNT_LIMIT}, toDecimal128(throwIf(1, {{guard.0}}), 0), {{amount}})"
        ));
    }
    if let Some((unit, per, limit)) = date_shift(id) {
        let (op, field) = match unit {
            "DAY" | "WEEK" => ("addDays", "day"),
            _ => ("addMonths", "month"),
        };
        return Some(format!(
            "multiIf({{amount}} NOT BETWEEN -{limit} AND {limit}, toDate32(throwIf(1, {{guard.0}})), {{date}} IS NULL OR {{amount}} IS NULL, NULL, {{amount}} * {per} NOT BETWEEN dateDiff('{field}', {{date}}, toDate32('1900-01-01')) AND dateDiff('{field}', {{date}}, toDate32('2299-12-31')), toDate32(throwIf(1, 'Date32 out of range')), {op}({{date}}, {{amount}} * {per}))"
        ));
    }
    if let Some((unit, trunc)) = date_boundary(id) {
        if trunc {
            let Ok((sql, _)) = super::clickhouse_dates::truncated(unit, "{date}", DuckdbType::Date)
            else {
                return None;
            };
            return Some(format!("toDate32({sql})"));
        }
        let difference = match unit {
            "WEEK" => {
                let week = |day: &str| {
                    format!("intDiv(toInt32({day}) - toInt32(toDate32('1900-01-01')), 7)")
                };
                format!("{} - {}", week("{end}"), week("{start}"))
            }
            _ => format!("dateDiff('{unit}', {{start}}, {{end}})"),
        };
        return Some(format!("CAST({difference} AS Nullable(Decimal(9, 0)))"));
    }
    if id == FLOAT_SUM_ID {
        return Some(float_sum());
    }
    if matches!(id, "snowflake.next_day" | "snowflake.previous_day") {
        let sign = match id {
            "snowflake.next_day" => "+",
            _ => "-",
        };
        let index = r"toInt32(indexOf(['mo','tu','we','th','fr','sa','su'], lowerUTF8(leftUTF8(replaceRegexpOne({day}, '^\\p{Zs}+', ''), 2))))";
        let days = format!("(1 + modulo(6 {sign} ({index} - toInt32(toDayOfWeek({{date}}))), 7))");
        return Some(format!(
            "if({{date}} IS NULL OR {{day}} IS NULL, NULL, addDays({{date}}, 0 {sign} {days} + \
             throwIf({index} = 0, {{guard.0}}) + throwIf(toInt32({{date}}) {sign} {days} NOT BETWEEN \
             toInt32(toDate32('1900-01-01')) AND toInt32(toDate32('2299-12-31')), 'Date32 out of range')))"
        ));
    }
    match id {
        ORDERED_ID => Some("if(JSONLength({cells}) > 1, toString(throwIf(1, {guard.0})), {cells})"),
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
        "snowflake.variant_text" => Some(DuckdbType::Varchar),
        FLOAT_SUM_ID => Some(DuckdbType::Double),
        _ if epoch_bounds(id).is_some() => Some(DuckdbType::Timestamp),
        _ if POLYGONS.iter().any(|(key, _)| *key == id) => Some(DuckdbType::Json),
        DISK_ID | DISK_STRINGS_ID => Some(DuckdbType::Json),
        OFFSET_TEXT_ID | RECORDED_ZONE_ID => Some(DuckdbType::Varchar),
        DATE_YMD_ID | TRY_DATE_YMD_ID | DATE_FROM_PARTS_ID => Some(DuckdbType::Date),
        _ if date_shift(id).is_some() => Some(DuckdbType::Date),
        _ if matches!(date_boundary(id), Some((_, true))) => Some(DuckdbType::Date),
        "snowflake.next_day" | "snowflake.previous_day" => Some(DuckdbType::Date),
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
    if over.is_some() && !aggregate {
        return Err(unsupported("windowed step call"));
    }
    let (operands, guards) = operands.split_at(called(step));
    let operands = operands
        .iter()
        .zip(step.operands)
        .map(|(node, operand)| {
            if matches!(operand.ty, OperandType::Scalar("text")) && node.get("null").is_some() {
                return Ok((typed("NULL", DuckdbType::Varchar)?, DuckdbType::Varchar));
            }
            if id == EDIT_DISTANCE_ID {
                for value in input.values(node, log)? {
                    if let Constant::Text(text) = value
                        && text.len() > EDIT_DISTANCE_BYTES
                    {
                        return Err(unsupported("editDistanceUTF8 input length"));
                    }
                }
            }
            if matches!(operand.ty, OperandType::Scalar("date"))
                && let Some(timestamp) = nanosecond_date(node)
                && let (sql, DuckdbType::TimestampNs) = scalar(timestamp, input, log)?
            {
                return Ok((format!("toDate32({sql})"), DuckdbType::Date));
            }
            scalar(node, input, log)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let guards = guards
        .iter()
        .map(|node| text(node, log))
        .collect::<Result<Vec<_>, _>>()?;
    lowered(
        &id,
        (&operands, aggregate.then(|| over.unwrap_or(""))),
        &guards,
        log,
    )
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
        let Some((family, number)) = step_operand(family, *ty) else {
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
        "time" => return Ok("Nullable(Time64(6))".to_owned()),
        "date" => return Ok("Nullable(Date32)".to_owned()),
        "timestamp" | "timestamp_ns" => return Ok("Nullable(DateTime64(6, 'UTC'))".to_owned()),
        "integer" => return Ok("Nullable(Int32)".to_owned()),
        "boolean" => return Ok("Nullable(Bool)".to_owned()),
        "bigint" => return Ok("Nullable(Int64)".to_owned()),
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
        timestamp,
        clock,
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
    if clock {
        bound = format!("toInt64(CAST({bound} AS Nullable(Decimal64(6))) * 1000000)*1000");
    }
    if timestamp {
        bound = format!("toUnixTimestamp64Micro({bound})");
    }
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
