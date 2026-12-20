//! Scalar observations of simplification where one distance decides the result.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::number_literal_text;
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::constants::GEOMETRY_READER;

const COORD: &str = r"-?([1-7][0-9]|[0-9])([.][0-9]{1,6})?";

pub(super) fn read(reader: &str, node: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let Some([shape, tolerance, flags @ ..]) = builtin(node, "ST_SIMPLIFY", site) else {
        return Ok(None);
    };
    let Some(text) = number_literal_text(tolerance) else {
        return Ok(None);
    };
    let Ok(limit) = text.parse::<f64>() else {
        return Ok(None);
    };
    if !limit.is_normal() || limit.is_sign_negative() {
        return Ok(None);
    }
    let (input, geographic) = match (
        builtin(shape, "TO_GEOGRAPHY", site),
        builtin(shape, "TO_GEOMETRY", site),
    ) {
        (Some([input]), _) => (input, true),
        (_, Some([input])) => (input, false),
        _ => return Ok(None),
    };
    let _rule = site.context.log.rule(GEOMETRY_READER);
    let xy = format!("{COORD} {COORD}");
    let guard = raised("Outside the supported simplification domain");
    let (pattern, result, kind) = match (reader, geographic, flags) {
        ("ST_X", false, []) => (
            format!("POINT[(]{xy}[)]"),
            "p[1][1]".to_owned(),
            SnowflakeType::Float,
        ),
        ("ST_NPOINTS", _, []) => {
            let distance = if geographic {
                "radians(abs(p[2][2])) * 6371010"
            } else {
                "abs(p[2][2]-p[1][2])"
            };
            let horizontal = if geographic {
                "p[1][2]=0 AND p[3][2]=0"
            } else {
                "p[1][2]=p[3][2]"
            };
            let count = format!(
                "CASE WHEN {horizontal} AND (p[2][1]-p[1][1])*(p[3][1]-p[2][1])>0 \
                 THEN CASE WHEN {distance} < {limit}*0.999999 THEN 2::BIGINT \
                 WHEN {distance} > {limit}*1.000001 THEN 3::BIGINT ELSE {guard} END ELSE {guard} END"
            );
            (
                format!("LINESTRING[(]{xy},{xy},{xy}[)]"),
                count,
                SnowflakeType::SpatialPointCount,
            )
        }
        ("ST_DIMENSION", true, [flag]) => {
            let Some(preserve) = flag.pointer("/boolean/value").and_then(Value::as_bool) else {
                return Ok(None);
            };
            let collapsed = if preserve {
                "2::TINYINT"
            } else {
                "NULL::TINYINT"
            };
            let dimension = format!(
                "CASE WHEN p[1]=p[5] AND len(list_distinct(p))=4 AND \
                 p[1][1]<>p[3][1] AND p[1][2]<>p[3][2] AND \
                 list_bool_and(list_transform([1,2,3,4],lambda i: p[i][1]=p[i+1][1] OR p[i][2]=p[i+1][2])) AND \
                 112000*(abs(p[3][1]-p[1][1])+abs(p[3][2]-p[1][2])) < {limit} \
                 THEN {collapsed} ELSE {guard} END"
            );
            (
                format!("POLYGON[(][(]{xy}(,{xy}){{4}}[)][)]"),
                dimension,
                SnowflakeType::SpatialDimension,
            )
        }
        _ => return Ok(None),
    };
    let text = convert_expression(input, site)?;
    if text.data_type != SnowflakeType::Varchar {
        return Ok(None);
    }
    let sql = format!(
        "list_transform([upper({})],lambda w: CASE WHEN w IS NULL THEN NULL WHEN regexp_full_match(w,'{pattern}') \
         THEN list_transform([list_transform(regexp_extract_all(w,'{xy}'),lambda xy: string_split(xy,' ')::DOUBLE[])], \
         lambda p: {result})[1] ELSE {guard} END)[1]",
        text.sql
    );
    Ok(Some(Emitted::new(sql, kind)))
}
