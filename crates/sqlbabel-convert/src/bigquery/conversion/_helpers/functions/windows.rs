//! Window calls: numbering, navigation and aggregate functions over a window DuckDB orders and frames as BigQuery does.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::expression;
use crate::bigquery::conversion::_helpers::functions::aggregates::windowed_aggregate;
use crate::bigquery::conversion::_helpers::functions::percentiles::percentile;
use crate::bigquery::conversion::_helpers::functions::preprocessing::transform;
use crate::bigquery::conversion::_helpers::queries::grouping::keyable;
use crate::bigquery::conversion::_helpers::queries::query::key_order;
use crate::bigquery::conversion::_helpers::support::bigquery_options;
use crate::bigquery::conversion::_helpers::support::guards::typed;
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, outside, outside_function, quoted, refused,
    refused_function, understood,
};
use crate::bigquery::conversion::constants::{
    ESTIMATE, ML_QUALIFIER, SMALL_QUANTILE_ROWS, WINDOW_PARTS, WINDOW_RULE,
};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// A converted window: the DuckDB text after `OVER`, and whether it orders and frames its rows.
pub(crate) struct Window {
    pub(crate) sql: String,
    ordered: bool,
    framed: bool,
}

/// A `window_function` node: `F(args) OVER (...)` or `F(args) OVER name`.
pub(crate) fn window_node(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "window_function", &["this", "over"])?;
    let call = match node_kind(field(node, "this")) {
        Some(("function" | "aggregate_function", call)) => understood(
            call,
            "function",
            &["name", "args", "set_quantifier", "qualified_name"],
        )?,
        _ => {
            return Err(refused(
                "window_function",
                "no rule converts this call over a window".to_owned(),
            ));
        }
    };
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    if matches!(field(call, "set_quantifier").as_str(), Some("distinct")) {
        return Err(outside_function(
            &name,
            "no rule converts DISTINCT over a window".to_owned(),
        ));
    }
    let args = list(call, "args");
    let window = over(field(node, "over"), site)?;
    let _rule = site.log.rule(WINDOW_RULE);
    if !list(call, "qualified_name").is_empty() {
        if let [qualifier, function] = list(call, "qualified_name")
            && identifier(qualifier)?.eq_ignore_ascii_case(ML_QUALIFIER)
            && matches!(window.sql.as_str(), "()")
            && let [column, options @ ..] = args
            && matches!(node_kind(column), Some(("column", _)))
        {
            let function = identifier(function)?.to_ascii_uppercase();
            let column = expression(column, site)?;
            let options = options
                .iter()
                .map(|arg| expression(arg, site))
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(result) = transform(&function, &column, &options) {
                if matches!(function.as_str(), "QUANTILE_BUCKETIZE" | "ROBUST_SCALER")
                    && site
                        .scope
                        .input_rows
                        .as_ref()
                        .is_none_or(|rows| rows.len() > SMALL_QUANTILE_ROWS)
                {
                    if !bigquery_options::current().estimate {
                        return Err(outside_function(
                            &name,
                            format!(
                                "the input may exceed {SMALL_QUANTILE_ROWS} rows and BigQuery can approximate quantiles; allow estimate to use discrete quantiles"
                            ),
                        ));
                    }
                    site.log.divergence(ESTIMATE, &format!("fn:{name}"));
                }
                return Ok(result);
            }
        }
        return Err(refused_function(
            &name,
            "no rule converts this qualified window call".to_owned(),
        ));
    }
    if let Some(result) = windowed_aggregate(&name, args, &format!(" OVER {}", window.sql), site) {
        return result;
    }
    let ranked = matches!(
        name.as_str(),
        "RANK" | "DENSE_RANK" | "PERCENT_RANK" | "CUME_DIST" | "NTILE" | "LAG" | "LEAD"
    );
    if (ranked || matches!(name.as_str(), "ROW_NUMBER")) && window.framed {
        return Err(outside_function(
            &name,
            format!("BigQuery's {name} takes no window frame"),
        ));
    }
    let ordered_by_rows = matches!(
        name.as_str(),
        "ROW_NUMBER" | "FIRST_VALUE" | "LAST_VALUE" | "NTH_VALUE"
    );
    if (ranked || ordered_by_rows) && !window.ordered {
        return Err(outside_function(
            &name,
            format!("BigQuery's {name} needs a window that orders its rows"),
        ));
    }
    let values: Vec<Emitted> = args
        .iter()
        .map(|argument| expression(argument, site))
        .collect::<Result<_, _>>()?;
    let mismatch = || {
        refused_function(
            &name,
            format!(
                "no rule converts {name} of {}",
                values
                    .iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    };
    if matches!(name.as_str(), "PERCENTILE_CONT" | "PERCENTILE_DISC") {
        if window.ordered || window.framed {
            return Err(outside_function(
                &name,
                format!("BigQuery's {name} takes a window that only partitions"),
            ));
        }
        let respect_nulls = field(call, "ignore_nulls").as_bool() == Some(false);
        return percentile(&name, &values, &window.sql, respect_nulls);
    }
    let lower = name.to_ascii_lowercase();
    let (sql, data_type) = match (name.as_str(), values.as_slice(), args) {
        ("ROW_NUMBER" | "RANK" | "DENSE_RANK", [], _) => {
            (format!("{lower}()"), BigqueryType::Int64)
        }
        ("PERCENT_RANK" | "CUME_DIST", [], _) => (format!("{lower}()"), BigqueryType::Float64),
        ("NTILE", [_], [buckets]) => match count(buckets) {
            Some(buckets) if buckets > 0 => (format!("ntile({buckets})"), BigqueryType::Int64),
            _ => return Err(mismatch()),
        },
        ("FIRST_VALUE" | "LAST_VALUE", [value], _) => {
            (format!("{lower}({})", value.sql), value.data_type)
        }
        ("NTH_VALUE", [value, _], [_, position]) => match count(position) {
            Some(position) if position > 0 => (
                format!("nth_value({}, {position})", value.sql),
                value.data_type,
            ),
            _ => return Err(mismatch()),
        },
        ("LAG" | "LEAD", [value, rest @ ..], [_, offsets @ ..]) => {
            let offset = match offsets.first().map(count) {
                None => String::new(),
                Some(Some(offset)) => format!(", {offset}"),
                Some(None) => return Err(mismatch()),
            };
            let default = match rest.get(1) {
                None => String::new(),
                Some(default)
                    if default.constant.is_some()
                        && (default.data_type == value.data_type
                            || matches!(default.data_type, BigqueryType::Null)) =>
                {
                    format!(", {}", default.sql)
                }
                Some(_) => return Err(mismatch()),
            };
            (
                format!("{lower}({}{offset}{default})", value.sql),
                value.data_type,
            )
        }
        _ => return Err(mismatch()),
    };
    Ok(typed(format!("{sql} OVER {}", window.sql), data_type))
}

/// The window of `OVER`: a name the block's WINDOW clause defines, or a specification of its own.
fn over(over: &Value, site: Site<'_>) -> Result<Window, Refusal> {
    let Some(name) = over.get("window_name").filter(|name| !name.is_null()) else {
        return specification(over, site);
    };
    let refinement = understood(
        over,
        "over",
        &["window_name", "alias", "partition_by", "order_by", "frame"],
    )?;
    let name = identifier(name)?;
    let Some((defined, spec)) = site
        .scope
        .windows
        .iter()
        .find(|(defined, _)| defined.eq_ignore_ascii_case(&name))
    else {
        return Err(refused(
            "over",
            format!("`{name}` names no window the block defines"),
        ));
    };
    let spec = refined(spec, refinement)?;
    let window = specification(&spec, site)?;
    let refines = WINDOW_PARTS
        .iter()
        .any(|part| refinement.get(*part).is_some_and(present));
    Ok(match refines {
        true => window,
        false => Window {
            sql: quoted(defined),
            ..window
        },
    })
}

/// A named window's specification with what a window naming it adds: an ORDER BY or frame the named one lacks.
pub(crate) fn refined(base: &Value, refinement: &Payload) -> Result<Value, Refusal> {
    let mut spec = base.clone();
    let Some(object) = spec.as_object_mut() else {
        return Err(refused(
            "window",
            "the named window has no specification".to_owned(),
        ));
    };
    for part in WINDOW_PARTS {
        let Some(value) = refinement.get(part).filter(|value| present(value)) else {
            continue;
        };
        if matches!(part, "partition_by") || object.get(part).is_some_and(present) {
            return Err(outside(
                "window",
                format!("a window naming another may not set its {part} again"),
            ));
        }
        object.insert(part.to_owned(), value.clone());
    }
    Ok(spec)
}

/// Whether a specification part is set: neither absent, null nor an empty list.
fn present(value: &Value) -> bool {
    !value.is_null() && value.as_array().is_none_or(|items| !items.is_empty())
}

/// `(PARTITION BY ... ORDER BY ... frame)`: partitions of keys DuckDB groups alike, ordered as the block's ORDER BY.
pub(crate) fn specification(spec: &Value, site: Site<'_>) -> Result<Window, Refusal> {
    let spec = understood(spec, "window", &["partition_by", "order_by", "frame"])?;
    let mut parts: Vec<String> = Vec::new();
    let partitions = list(spec, "partition_by");
    if !partitions.is_empty() {
        let mut keys: Vec<String> = Vec::new();
        for key in partitions {
            let key = expression(key, site)?;
            keyable(key.data_type)?;
            keys.push(key.sql);
        }
        parts.push(format!("PARTITION BY {}", keys.join(", ")));
    }
    let ordered = !list(spec, "order_by").is_empty();
    if ordered {
        parts.push(format!(
            "ORDER BY {}",
            key_order(field(spec, "order_by"), site)?
        ));
    }
    let framed = !field(spec, "frame").is_null();
    if framed {
        let measured = match list(spec, "order_by") {
            [key] => {
                let key = understood(key, "ordered", &["this", "desc", "nulls_first"])?;
                expression(field(key, "this"), site)?.data_type == BigqueryType::Int64
            }
            _ => false,
        };
        parts.push(frame(field(spec, "frame"), measured)?);
    }
    Ok(Window {
        sql: format!("({})", parts.join(" ")),
        ordered,
        framed,
    })
}

/// `ROWS` or `RANGE` between bounds; a RANGE offset measures the order key's values, so it needs one INT64 key, which DuckDB measures alike.
fn frame(frame: &Value, measured: bool) -> Result<String, Refusal> {
    let frame = understood(frame, "frame", &["kind", "start", "end", "kind_text"])?;
    let rows = match field(frame, "kind").as_str() {
        Some("Rows") => true,
        Some("Range") => false,
        _ => {
            return Err(outside(
                "frame",
                "no rule converts a frame other than ROWS or RANGE".to_owned(),
            ));
        }
    };
    let bound = |bound: &Value| -> Result<String, Refusal> {
        let offset = |direction: &str, offset: &Value| {
            match count(offset) {
            Some(offset) if rows || measured => Ok(format!("{offset} {direction}")),
            _ => Err(outside(
                "frame",
                "no rule converts a frame offset other than a ROWS count or a RANGE count over one INT64 key".to_owned(),
            )),
        }
        };
        match (bound.as_str(), node_kind(bound)) {
            (Some("UnboundedPreceding"), _) => Ok("UNBOUNDED PRECEDING".to_owned()),
            (Some("CurrentRow"), _) => Ok("CURRENT ROW".to_owned()),
            (Some("UnboundedFollowing"), _) => Ok("UNBOUNDED FOLLOWING".to_owned()),
            (_, Some(("Preceding", count))) => offset("PRECEDING", count),
            (_, Some(("Following", count))) => offset("FOLLOWING", count),
            _ => Err(outside(
                "frame",
                "no rule converts this frame bound".to_owned(),
            )),
        }
    };
    let kind = ["RANGE", "ROWS"][usize::from(rows)];
    let start = bound(field(frame, "start"))?;
    match field(frame, "end") {
        Value::Null => Ok(format!("{kind} {start}")),
        end => Ok(format!("{kind} BETWEEN {start} AND {}", bound(end)?)),
    }
}

/// The value of a non-negative integer literal, `None` for any other node.
pub(crate) fn count(node: &Value) -> Option<u64> {
    match node_kind(node) {
        Some(("literal", literal))
            if matches!(
                literal.get("literal_type").and_then(Value::as_str),
                Some("number")
            ) =>
        {
            match literal
                .get("value")
                .and_then(Value::as_str)
                .map(str::parse::<u64>)
            {
                Some(Ok(value)) => Some(value),
                _ => None,
            }
        }
        _ => None,
    }
}
