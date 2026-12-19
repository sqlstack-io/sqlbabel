//! Results whose representation or rounding must never feed another operation.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::conditionals::{case, diagnostic_case};
use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::lists::returned;
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::patterns::{
    capturing_only, matches_empty, regex_groups, regex_literal,
};
use crate::duckdb::conversion::_helpers::queries::query::hiding_alias;
use crate::duckdb::conversion::_helpers::support::guards::doubled;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::constants::{
    BIGNUMERIC_LIMIT, BIT_AS_TEXT, CAST_RULE, JAVASCRIPT_RULE, MATH_RULE, TEXT_RAISE_DIVERGENCE,
    TEXT_RULE, TIME_WITH_OFFSET_AS_TEXT, WIDE_INTEGER_AS_TEXT,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Element, Emitted};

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
        "case" | "paren" => {
            let Some(branches) = diagnostic_case(&alias["this"])? else {
                return Ok(None);
            };
            (None, "CASE", case(branches, site, true)?)
        }
        "function"
            if value["name"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case("regexp_extract_all"))
                && value["args"][2].get("array").is_some() =>
        {
            let Some(pairs) = named_matches(value, site)? else {
                return Ok(None);
            };
            (None, "regexp_extract_all", returned(pairs, site))
        }
        "function"
            if value["name"]
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case("decimal_division")) =>
        {
            let Some(result) = decimal_division(value, site)? else {
                return Ok(None);
            };
            (
                Some(crate::duckdb::conversion::constants::NUMERIC_RANGE_DIVERGENCE),
                "decimal_division",
                result,
            )
        }
        "function"
            if value["name"].as_str().is_some_and(|name| {
                name.eq_ignore_ascii_case("cbrt")
                    || name.eq_ignore_ascii_case("log2")
                    || name.eq_ignore_ascii_case("md5_number")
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
            let name = value["name"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if matches!(name.as_str(), "md5_number") {
                let _rule = site.log.rule(TEXT_RULE);
                let x = expression(arg, site)?;
                let input = match x.data_type {
                    DuckdbType::Varchar | DuckdbType::Blob => x.sql,
                    DuckdbType::Null => "CAST(NULL AS STRING)".to_owned(),
                    _ => return Ok(None),
                };
                let sql = format!(
                    "WITH(h AS TO_HEX(REVERSE(MD5({input}))), ((CAST(CAST(CONCAT('0x', SUBSTR(h, 1, 8)) AS INT64) AS BIGNUMERIC) * 4294967296 + CAST(CONCAT('0x', SUBSTR(h, 9, 8)) AS INT64)) * 4294967296 + CAST(CONCAT('0x', SUBSTR(h, 17, 8)) AS INT64)) * 4294967296 + CAST(CONCAT('0x', SUBSTR(h, 25, 8)) AS INT64))"
                );
                (
                    None,
                    "md5_number",
                    computed(sql, DuckdbType::Unsigned { bits: 128 }, true),
                )
            } else {
                let _rule = site.log.rule(MATH_RULE);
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
                    Some("math_last_digits"),
                    construct,
                    computed(
                        format!("WITH(x AS {}, {body})", x.sql),
                        DuckdbType::Double,
                        true,
                    ),
                )
            }
        }
        "cast" | "literal" => {
            let Some((difference, result)) = direct_scalar(kind, value, site)? else {
                return Ok(None);
            };
            (Some(difference), kind, result)
        }
        _ => return Ok(None),
    };
    let alias = understood(alias, "alias", &["this", "alias"])?;
    let name = identifier(field(alias, "alias"))?;
    let shadowed =
        !field(select, "order_by").is_null() && hiding_alias(select, site.scope)?.is_some();
    let ordered = field(select, "order_by").as_object().is_some_and(|order| {
        shadowed
            || !field(order, "all").is_null()
            || list(order, "expressions").iter().any(|key| {
                identifier(&key["this"]["column"]["name"]).map_or(true, |key| {
                    !site.scope.names_column(&key) || key.eq_ignore_ascii_case(&name)
                })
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
                "{} requires a direct result without grouping, DISTINCT or ordering by that result",
                difference.unwrap_or(construct)
            ),
        ));
    }
    if let Some(difference) = difference {
        let mark = site.log.divergence_mark();
        site.log.divergence(difference, construct);
        site.log.column_divergences(mark..mark + 1, column);
    }
    Ok(Some((name, result)))
}

/// Run one RE2 scan per mandatory group, then zip the two match arrays by position.
fn named_matches(value: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let call = understood(value, "function", &["name", "args", "set_quantifier"])?;
    let [arg, pattern, fields] = list(call, "args") else {
        return Ok(None);
    };
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Ok(None);
    }
    let _rule = site
        .log
        .rule(crate::duckdb::conversion::constants::LIST_RULE);
    let Some(Constant::Text(pattern)) = expression(pattern, site)?.constant else {
        return Ok(None);
    };
    let Some(Constant::List(names)) = expression(fields, site)?.constant else {
        return Ok(None);
    };
    let [Constant::Text(first), Constant::Text(second)] = names.as_slice() else {
        return Ok(None);
    };
    if first.is_empty()
        || second.is_empty()
        || first.eq_ignore_ascii_case(second)
        || regex_groups(&pattern) != Some(names.len())
        || matches_empty(&pattern)
    {
        return Ok(None);
    }
    let (Some(p), Some(q)) = (capturing_only(&pattern, 1), capturing_only(&pattern, 2)) else {
        return Ok(None);
    };
    let x = expression(arg, site)?;
    let Some(element) = Element::of(DuckdbType::Varchar) else {
        return Ok(None);
    };
    if x.data_type != DuckdbType::Varchar {
        return Ok(None);
    }
    let sql = format!(
        "IF({0} IS NULL, NULL, ARRAY(SELECT AS STRUCT {5} AS {1}, REGEXP_EXTRACT_ALL({0}, {2})[OFFSET({6})] AS {3} FROM UNNEST(REGEXP_EXTRACT_ALL({0}, {4})) AS {5} WITH OFFSET {6} ORDER BY {6}))",
        x.operand(),
        quoted(first),
        regex_literal(&q),
        quoted(second),
        regex_literal(&p),
        site.scope.fresh("part"),
        site.scope.fresh("pos")
    );
    Ok(Some(computed(
        sql,
        DuckdbType::Pairs(element, element),
        true,
    )))
}

/// The canonical digits of an integer literal too wide for BIGNUMERIC.
fn oversized(text: &str) -> Option<String> {
    let digits = text
        .strip_prefix(['+', '-'])
        .unwrap_or(text)
        .trim_start_matches('0');
    if !digits.bytes().all(|b| b.is_ascii_digit())
        || (digits.len(), digits) <= (BIGNUMERIC_LIMIT.len(), BIGNUMERIC_LIMIT)
    {
        return None;
    }
    Some(if text.starts_with('-') {
        format!("-{digits}")
    } else {
        digits.to_owned()
    })
}

/// Divide DECIMAL(9,2) inputs at DuckDB’s scale before checking NUMERIC storage.
fn decimal_division(value: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let call = understood(value, "function", &["name", "args", "set_quantifier"])?;
    let [left, right] = list(call, "args") else {
        return Ok(None);
    };
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Ok(None);
    }
    let _rule = site.log.rule(MATH_RULE);
    let x = expression(left, site)?;
    let y = expression(right, site)?;
    if ![x.data_type, y.data_type].iter().all(|t| {
        matches!(
            t,
            DuckdbType::Decimal {
                precision: 9,
                scale: 2
            }
        )
    }) {
        return Ok(None);
    }
    let sql = format!(
        "WITH(v AS STRUCT(CAST({} AS BIGNUMERIC) AS a, CAST({} AS BIGNUMERIC) AS b), q AS ROUND(v.a / v.b, 12, 'ROUND_HALF_EVEN'), IF(q IS NULL OR q = TRUNC(q, 9), CAST(q AS NUMERIC), ERROR('numeric overflow: quotient needs more than nine decimal places')))",
        x.sql, y.sql
    );
    Ok(Some(computed(
        sql,
        DuckdbType::Decimal {
            precision: 21,
            scale: 12,
        },
        true,
    )))
}

/// Only a final column can change how a cast or literal represents its result.
fn direct_scalar(
    kind: &str,
    value: &Value,
    site: Site<'_>,
) -> Result<Option<(&'static str, Emitted)>, Refusal> {
    let result = match kind {
        "cast"
            if matches!(value["to"]["data_type"].as_str(), Some("float"))
                && value["to"]["precision"].is_null() =>
        {
            let cast = understood(value, kind, &["this", "to"])?;
            let _rule = site.log.rule(JAVASCRIPT_RULE);
            let x = expression(field(cast, "this"), site)?;
            if !matches!(x.data_type, DuckdbType::Varchar | DuckdbType::Null) {
                return Ok(None);
            }
            (
                TEXT_RAISE_DIVERGENCE,
                computed(
                    format!("sqlbabel_float32(CAST({} AS STRING))", x.sql),
                    DuckdbType::Double,
                    true,
                ),
            )
        }
        "cast"
            if matches!(value["to"]["data_type"].as_str(), Some("custom"))
                && value["to"]["name"]
                    .as_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case("bignum")) =>
        {
            let cast = understood(value, kind, &["this", "to"])?;
            let _rule = site.log.rule(CAST_RULE);
            let x = expression(field(cast, "this"), site)?;
            if !matches!(x.data_type, DuckdbType::Varchar | DuckdbType::Null) {
                return Ok(None);
            }
            if let Some(Constant::Text(text)) = &x.constant
                && let Some(digits) = oversized(text)
            {
                if !site.options.wide_integer_as_text {
                    return Err(outside(
                        kind,
                        format!(
                            "allow {WIDE_INTEGER_AS_TEXT} to return this oversized BIGNUM as text"
                        ),
                    ));
                }
                (
                    WIDE_INTEGER_AS_TEXT,
                    constant(Constant::Text(digits), DuckdbType::Varchar),
                )
            } else {
                let sql = format!(
                    r"WITH(t AS CAST({} AS STRING), IF(t IS NULL OR REGEXP_CONTAINS(t, r'^[+-]?[0-9]+$'), CAST(t AS BIGNUMERIC), ERROR('Bad BIGNUMERIC value')))",
                    x.sql
                );
                (
                    TEXT_RAISE_DIVERGENCE,
                    computed(sql, DuckdbType::Hugeint, true),
                )
            }
        }
        "cast" if matches!(value["to"]["data_type"].as_str(), Some("uint128")) => {
            let cast = understood(value, kind, &["this", "to"])?;
            let _rule = site.log.rule(CAST_RULE);
            let x = expression(field(cast, "this"), site)?;
            if !matches!(
                x.data_type,
                DuckdbType::Varchar
                    | DuckdbType::Null
                    | DuckdbType::Signed { .. }
                    | DuckdbType::Unsigned { .. }
            ) {
                return Ok(None);
            }
            let sql = format!(
                r"WITH(t AS CAST({} AS STRING), n AS SAFE_CAST(t AS BIGNUMERIC), IF(t IS NULL OR (REGEXP_CONTAINS(t, r'^[+-]?[0-9]+$') AND n BETWEEN 0 AND BIGNUMERIC '340282366920938463463374607431768211455'), n, ERROR('Bad BIGNUMERIC value for UHUGEINT')))",
                x.sql
            );
            (
                TEXT_RAISE_DIVERGENCE,
                computed(sql, DuckdbType::Unsigned { bits: 128 }, true),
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
                computed(sql, DuckdbType::Varchar, true),
            )
        }
        _ => return Ok(None),
    };
    Ok(Some(result))
}
