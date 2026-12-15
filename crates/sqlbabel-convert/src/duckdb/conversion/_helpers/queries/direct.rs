//! Results whose representation or rounding must never feed another operation.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::support::guards::doubled;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::constants::{
    BIT_AS_TEXT, CAST_RULE, MATH_RULE, TEXT_RAISE_DIVERGENCE, TIME_WITH_OFFSET_AS_TEXT,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// Only a named, outermost result may use these rules. Sort by unrelated input columns only.
pub(crate) fn direct_result(
    select: &Payload,
    item: &Value,
    column: usize,
    site: Site<'_>,
) -> Result<Option<(String, Emitted)>, Refusal> {
    let Some(("alias", alias)) = node_kind(item) else {
        return Ok(None);
    };
    let Some((kind, value)) = node_kind(&alias["this"]) else {
        return Ok(None);
    };
    let (difference, construct, result) = match kind {
        "function"
            if value["name"].as_str().is_some_and(|name| {
                name.eq_ignore_ascii_case("cbrt") || name.eq_ignore_ascii_case("log2")
            }) =>
        {
            let call = understood(
                value,
                kind,
                &["name", "args", "set_quantifier", "qualified_name"],
            )?;
            let [arg] = list(call, "args") else {
                return Ok(None);
            };
            if !list(call, "qualified_name").is_empty()
                || !matches!(field(call, "set_quantifier").as_str(), None | Some("none"))
            {
                return Ok(None);
            }
            let _rule = site.log.rule(MATH_RULE);
            let name = value["name"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let x = doubled(&name, &expression(arg, site)?)?;
            let (construct, body) = if matches!(name.as_str(), "log2") {
                (
                    "log2",
                    "CASE WHEN IS_NAN(x) OR x < 0 THEN CAST('NaN' AS FLOAT64) WHEN x = 0 THEN CAST('-inf' AS FLOAT64) WHEN IS_INF(x) THEN x ELSE LOG(x, 2) END",
                )
            } else {
                ("cbrt", "IF(IS_NAN(x) OR IS_INF(x) OR x = 0, x, CBRT(x))")
            };
            (
                "math_last_digits",
                construct,
                computed(
                    format!("WITH(x AS {}, {body})", x.sql),
                    DuckdbType::Double,
                    true,
                ),
            )
        }
        "literal" if matches!(value["literal_type"].as_str(), Some("bit_string")) => {
            if !site.options.bit_as_text {
                return Err(outside(
                    kind,
                    format!("allow {BIT_AS_TEXT} to return this BIT column as text"),
                ));
            }
            let literal = understood(value, kind, &["literal_type", "value"])?;
            let bits = field(literal, "value").as_str().unwrap_or_default();
            if bits.is_empty() || !bits.bytes().all(|b| matches!(b, b'0' | b'1')) {
                return Ok(None);
            }
            (
                BIT_AS_TEXT,
                "literal",
                constant(Constant::Text(bits.to_owned()), DuckdbType::Varchar),
            )
        }
        "cast"
            if matches!(value["to"]["data_type"].as_str(), Some("time"))
                && value["to"]["timezone"] == true
                && value["to"]["precision"].is_null() =>
        {
            let cast = understood(value, kind, &["this", "to"])?;
            let x = expression(field(cast, "this"), site)?;
            if !matches!(x.data_type, DuckdbType::Varchar | DuckdbType::Null) {
                return Ok(None);
            }
            if !site.options.time_with_offset_as_text {
                return Err(outside(
                    kind,
                    format!(
                        "allow {TIME_WITH_OFFSET_AS_TEXT} to return this TIMETZ column as text"
                    ),
                ));
            }
            let _rule = site.log.rule(CAST_RULE);
            site.log.divergence(TEXT_RAISE_DIVERGENCE, "cast");
            let sql = format!(
                r"WITH(t AS CAST({} AS STRING),
                z AS REGEXP_EXTRACT(t, r'([+-].*)$'),
                IF(t IS NULL, NULL, IF(REGEXP_CONTAINS(t, r'^([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\.[0-9]+)?[+-](0[0-9]|1[0-5])(:[0-5][0-9])?$'),
                CONCAT(LEFT(t, 8), RTRIM(RTRIM(IFNULL(REGEXP_EXTRACT(t, r'(\.[0-9]{{1,6}})'), ''), '0'), '.'),
                IF(z IN ('-00', '-00:00'), '+00', REGEXP_REPLACE(z, r':00$', ''))),
                ERROR('Expected HH:MM:SS with a numeric offset'))))",
                x.sql
            );
            (
                TIME_WITH_OFFSET_AS_TEXT,
                "cast",
                computed(sql, DuckdbType::Varchar, true),
            )
        }
        _ => return Ok(None),
    };
    let alias = understood(alias, "alias", &["this", "alias"])?;
    let name = identifier(field(alias, "alias"))?;
    let ordered = field(select, "order_by").as_object().is_some_and(|order| {
        !field(order, "all").is_null()
            || list(order, "expressions").iter().any(|key| {
                identifier(&key["this"]["column"]["name"])
                    .map_or(true, |key| key.eq_ignore_ascii_case(&name))
            })
    });
    if ordered
        || flag(select, "distinct")
        || !list(select, "distinct_on").is_empty()
        || !field(select, "group_by").is_null()
    {
        return Err(outside(
            kind,
            format!(
                "{difference} requires a direct result without grouping, DISTINCT or ordering by that result"
            ),
        ));
    }
    let mark = site.log.divergence_mark();
    site.log.divergence(difference, construct);
    site.log.column_divergences(mark..mark + 1, column);
    Ok(Some((name, result)))
}
