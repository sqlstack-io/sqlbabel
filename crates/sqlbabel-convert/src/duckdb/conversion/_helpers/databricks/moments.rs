//! Keep guarded pair statistics in their original order of floating-point operations.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::text_to_float::text_to_float;
use sqlbabel_blocks::blocks::models::TextFailure;
use sqlbabel_blocks::floats::constants::{EXACT_SUM_UNITS, FLOAT_SUM_ORDER};
use sqlbabel_blocks::floats::main::exact_float_moments::exact_float_moments;
use sqlbabel_blocks::floats::main::exact_float_sum::exact_float_sum;
use sqlbabel_blocks::floats::main::pair_moments::pair_moments;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::aggregates::full_partition;
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, guard_failure, name,
};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::tree::{node_kind, outside};
use crate::duckdb::conversion::constants::{
    AGGREGATE_RULE, DOUBLE_ZERO, VARIANCE_ROWS, VARIANCE_WHOLE_DIGITS, WINDOW_RULE,
};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "case",
        "expected guarded moments over complete pairs".to_owned(),
    )
}

pub(super) fn qualified(column: &Value) -> Result<String, Refusal> {
    let field = name(&column["name"])?;
    if column["table"].is_null() {
        return Ok(format!("\"{field}\""));
    }
    let table = name(&column["table"])?;
    Ok(format!("\"{table}\".\"{field}\""))
}

fn coordinate(value: &Value, input: &Input) -> Result<(String, String), Refusal> {
    let cast = value.get("cast");
    let column = &cast.map_or(value, |c| &c["this"])["column"];
    let (key, ty) = bound_column(column, input)?;
    match ty {
        DuckdbType::Decimal { scale: 0, .. }
            if cast.is_some() && input.small_decimals.contains(&key) => {}
        DuckdbType::Double
            if input
                .numeric_values
                .iter()
                .find(|(k, _)| *k == key)
                .is_some_and(|(_, vs)| vs.iter().flatten().all(|v| (4.0 * v).is_finite())) => {}
        _ => return Err(invalid()),
    }
    let source = qualified(column)?;
    let target = format!("`{key}`");
    if cast.is_some() {
        return Ok((
            format!("CAST({source} AS DOUBLE)"),
            format!("CAST({target} AS DOUBLE)"),
        ));
    }
    Ok((source, target))
}

/// Compare every filter, partition and divisor, ignoring only source positions.
pub(super) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter().all(|(k, v)| {
                    y.get(k)
                        .is_some_and(|w| matches!(k.as_str(), "span") || same(v, w))
                })
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same(v, w))
        }
        _ => a == b,
    }
}

pub(super) fn formula(sql: &str) -> Result<Value, Refusal> {
    let parsed = sqlbabel_parse::duckdb::parse(&format!("SELECT {sql}")).map_err(|_| invalid())?;
    let [statement] = parsed.statements.as_slice() else {
        return Err(invalid());
    };
    let mut tree = serde_json::to_value(statement).map_err(|_| invalid())?;
    if !parsed.gaps.is_empty() {
        return Ok(Value::Null);
    }
    Ok(tree["select"]["expressions"][0].take())
}

pub(super) fn matches_formula(node: &Value, sql: &str) -> Result<bool, Refusal> {
    let expected = formula(sql)?;
    Ok(!expected.is_null() && same(node, &expected))
}

pub(super) fn partition(
    window: Option<&Value>,
    input: &Input,
) -> Result<(String, String), Refusal> {
    let Some(w) = window else {
        return Ok((String::new(), String::new()));
    };
    if input.grouped {
        return Err(invalid());
    }
    let target = full_partition(w, input)?;
    let source = match w["over"]["partition_by"].as_array().map(Vec::as_slice) {
        Some([]) => " OVER ()".to_owned(),
        Some([key]) => format!(" OVER (PARTITION BY {})", qualified(&key["column"])?),
        _ => return Err(invalid()),
    };
    Ok((source, format!(" {target}")))
}

/// Every subset must fit the 2^-16 grid guard, even after multiplying two coordinates.
fn bounded(column: &Value, input: &Input) -> Result<(String, String), Refusal> {
    let (key, ty) = bound_column(column, input)?;
    let values = match ty {
        DuckdbType::Decimal { scale: 0, .. } if input.small_decimals.contains(&key) => {
            &input.cast_values
        }
        DuckdbType::Double => &input.numeric_values,
        _ => return Err(invalid()),
    };
    let (_, rows) = values.iter().find(|(k, _)| *k == key).ok_or_else(invalid)?;
    let count = u32::try_from(rows.len()).map_err(|_| invalid())?;
    let limit = (EXACT_SUM_UNITS >> 16) as f64;
    if !rows.iter().flatten().all(|v| {
        (v * 4.0).fract() == DOUBLE_ZERO && v.abs().max(1.0).powi(2) * f64::from(count) <= limit
    }) {
        return Err(invalid());
    }
    Ok((qualified(column)?, format!("`{key}`")))
}

fn guarded_sum(value: &str, over: &str, error: &str) -> String {
    let original = raised(&format!(
        "{FLOAT_SUM_ORDER}: a FLOAT sum whose value depends on the order of addition"
    ));
    exact_float_sum(value, "", over, &ProvenanceLog::default()).replace(&original, error)
}

pub(super) fn exact_sum(value: &str, over: &str, error: &str) -> String {
    let limit = EXACT_SUM_UNITS >> 16;
    format!(
        "(CASE WHEN count({value}){over} = 0 THEN NULL WHEN bool_and(({value}) * 65536 % 1 = 0){over} AND sum(abs({value})){over} <= {limit} THEN sum({value}){over} + 0.0 ELSE {error} END)"
    )
}

/// Test every triple sum order, or prove four products align to the same grid.
fn small_sum(value: &str, failure: &str) -> String {
    format!(
        "TRANSFORM(ARRAY(COLLECT_LIST({value})), xs -> CASE WHEN SIZE(xs) = 0 THEN NULL \
        WHEN SIZE(xs) <= 2 THEN AGGREGATE(xs, CAST(0 AS DOUBLE), (s,x) -> s + x) + 0.0 \
        WHEN SIZE(xs) = 3 THEN CASE WHEN xs[0] + xs[1] + xs[2] = xs[0] + xs[2] + xs[1] AND xs[0] + xs[1] + xs[2] = xs[1] + xs[2] + xs[0] THEN xs[0] + xs[1] + xs[2] + 0.0 ELSE {failure} END \
        WHEN SIZE(xs) = 4 AND (FORALL(xs, x -> x % 512 = 0 AND ABS(x) <= 1152921504606846976) OR FORALL(xs, x -> x % 1 = 0 AND ABS(x) <= 1125899906842624)) THEN AGGREGATE(xs, CAST(0 AS DOUBLE), (s,x) -> s + x) + 0.0 ELSE {failure} END)[0]"
    )
}

/// For a four-row input the product guard must hold even before filtering.
fn small_pairs(input: &Input, left: &Value, right: &Value) -> Result<bool, Refusal> {
    let values = |test: &Value| -> Result<_, Refusal> {
        let (key, _) = bound_column(&test["is_null"]["this"]["column"], input)?;
        input
            .cast_values
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v)
            .ok_or_else(invalid)
    };
    let x = values(left)?;
    let y = values(right)?;
    if matches!(x.len(), 0..=3) {
        return Ok(true);
    }
    Ok(x.iter().zip(y).all(|(a, b)| match (a, b) {
        (Some(a), Some(b)) => {
            a.fract() == DOUBLE_ZERO
                && b.fract() == DOUBLE_ZERO
                && (a * b) % 512.0 == DOUBLE_ZERO
                && (a * b).abs() <= 2_f64.powi(60)
        }
        _ => true,
    }))
}

fn covariance(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<Option<String>, Refusal> {
    let case = &node["paren"]["this"]["case"];
    let test = &case["whens"][0][0]["lt"];
    let count = &test["left"];
    let window = count.get("window_function");
    let product = &case["else_"]["div"]["left"]["paren"]["this"]["sub"]["left"];
    let Some(message) = guard_failure(&product["paren"]["this"]["case"]["else_"])? else {
        return Ok(None);
    };
    let _rule = log.rule(if window.is_some() {
        WINDOW_RULE
    } else {
        AGGREGATE_RULE
    });
    let (over, target) = partition(window, input)?;
    let call = &window.map_or(count, |w| &w["this"])["function"];
    let pair = &call["args"][0]["case"]["whens"][0][0]["and"];
    let bind = |v: &Value| -> Result<_, Refusal> {
        let column = &v["is_null"]["this"]["column"];
        let (key, ty) = bound_column(column, input)?;
        if let Ok((source, target)) = bounded(column, input) {
            return Ok((source, target, ty, false));
        }
        if window.is_some()
            || !(input.int_decimals.contains(&key)
                || matches!(
                    ty,
                    DuckdbType::Decimal {
                        precision: 1..=15,
                        ..
                    }
                ))
            || !input
                .cast_values
                .iter()
                .any(|(k, values)| *k == key && matches!(values.len(), 0..=4))
        {
            return Err(invalid());
        }
        Ok((qualified(column)?, format!("`{key}`"), ty, true))
    };
    let (x, a, xt, wide_x) = bind(&pair["right"])?;
    let (y, b, yt, wide_y) = bind(&pair["left"])?;
    if (wide_x || wide_y) && !small_pairs(input, &pair["left"], &pair["right"])? {
        return Err(invalid());
    }
    let fewest = match test["right"]["literal"]["value"].as_str() {
        Some("1") => 1,
        Some("2") => 2,
        _ => return Err(invalid()),
    };
    let render = |x: &str, y: &str, over: &str, sum: &dyn Fn(&str) -> String| {
        let kept = |v: &str| format!("CASE WHEN {y} IS NOT NULL AND {x} IS NOT NULL THEN {v} END");
        let n = format!("count({}){over}", kept("1"));
        let values = format!("CAST({n} AS DOUBLE)");
        let divisor = if fewest == 1 {
            values.clone()
        } else {
            format!("({values} - 1)")
        };
        let cast = |v: &str, ty| {
            if ty == DuckdbType::Double {
                v.to_owned()
            } else {
                format!("CAST({v} AS DOUBLE)")
            }
        };
        let x = cast(x, xt);
        let y = cast(y, yt);
        let products = sum(&kept(&format!("({y}) * ({x})")));
        format!(
            "(CASE WHEN {n} < {fewest} THEN NULL ELSE ({products} - {} * {} / {values}) / {divisor} END)",
            sum(&kept(&x)),
            sum(&kept(&y))
        )
    };
    let error = raised(literal(message)?);
    let expected = render(&x, &y, &over, &|v| guarded_sum(v, &over, &error));
    if !matches_formula(node, &expected)? {
        return Err(invalid());
    }
    let (text, _) = expression(message, &Input::default(), log)?;
    let failure = format!("RAISE_ERROR({text})");
    Ok(Some(render(&a, &b, &target, &|v| {
        if wide_x || wide_y {
            small_sum(v, &failure)
        } else {
            exact_sum(v, &target, &failure)
        }
    })))
}

fn average(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<Option<String>, Refusal> {
    let div = &node["paren"]["this"]["div"];
    let sum = &div["left"]["paren"]["this"]["case"];
    let count = &div["right"];
    let window = count.get("window_function");
    let call = &window.map_or(count, |w| &w["this"])["function"];
    let branch = &call["args"][0]["case"]["whens"][0];
    if branch[0].get("is_null").is_none() || input.generated.is_some() || input.outer.is_some() {
        return Ok(None);
    }
    let Some(message) = guard_failure(&sum["else_"])? else {
        return Ok(None);
    };
    let _rule = log.rule(if window.is_some() {
        WINDOW_RULE
    } else {
        AGGREGATE_RULE
    });
    let (over, target) = partition(window, input)?;
    let (y, b) = bounded(&branch[0]["is_null"]["this"]["column"], input)?;
    let value = &branch[1];
    bounded(
        &value.get("cast").map_or(value, |c| &c["this"])["column"],
        input,
    )?;
    let (x, a) = coordinate(value, input)?;
    let paired = format!("CASE WHEN {y} IS NOT NULL THEN {x} END");
    let total = guarded_sum(&paired, &over, &raised(literal(message)?));
    if !matches_formula(node, &format!("({total} / count({paired}){over})"))? {
        return Err(invalid());
    }
    let (text, _) = expression(message, &Input::default(), log)?;
    let kept = format!("CASE WHEN {b} IS NOT NULL THEN {a} END");
    let total = exact_sum(&kept, &target, &format!("RAISE_ERROR({text})"));
    Ok(Some(format!(
        "({total} / NULLIF(count({kept}){target}, 0))"
    )))
}

/// A null competes with every non-null choice, so collect records rather than bare values.
pub(super) fn unique_choice(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let branch = &node["case"]["whens"][0];
    let Some(window) = branch[0]["gt"]["left"].get("window_function") else {
        return Ok(None);
    };
    let Some(message) = guard_failure(&branch[1])? else {
        return Ok(None);
    };
    let column = &node["case"]["else_"]["window_function"]["this"]["function"]["args"][0]["column"];
    let (key, ty) = bound_column(column, input)?;
    if !matches!(ty, DuckdbType::Varchar | DuckdbType::Decimal { .. }) {
        return Err(invalid());
    }
    let _rule = log.rule(WINDOW_RULE);
    let (over, target) = partition(Some(window), input)?;
    let source = qualified(column)?;
    let error = raised(literal(message)?);
    let expected = format!(
        "CASE WHEN count(DISTINCT struct_pack(v := {source})){over} > 1 THEN {error} ELSE min({source}){over} END"
    );
    if !matches_formula(node, &expected)? {
        return Err(invalid());
    }
    let (text, _) = expression(message, &Input::default(), log)?;
    Ok(Some((
        format!(
            "CASE WHEN SIZE(COLLECT_SET(NAMED_STRUCT('v', `{key}`)){target}) > 1 THEN RAISE_ERROR({text}) ELSE MIN(`{key}`){target} END"
        ),
        ty,
    )))
}

fn variance_body(count: &str, total: &str, squares: &str, sample: bool) -> String {
    let minimum = if sample { 2 } else { 1 };
    let n = format!("CAST({count} AS DOUBLE)");
    let divisor = if sample {
        format!("({n} - 1)")
    } else {
        n.clone()
    };
    format!(
        "(CASE WHEN {count} < {minimum} THEN NULL ELSE ({n} * {squares} - list_transform([{total}], lambda float_total: float_total * float_total)[1]) / ({n} * {divisor}) END)"
    )
}

fn short_half_unit(value: &str) -> bool {
    let bare = value.strip_prefix('-').unwrap_or(value);
    let digits = bare.strip_suffix(".5").unwrap_or(bare);
    !digits.is_empty()
        && digits.len() <= VARIANCE_WHOLE_DIGITS
        && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Short integers and half units have exact sums and squares in every input order.
fn text_variance(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let root = matches!(node["function"]["name"].as_str(), Some("sqrt"));
    let value = if root {
        &node["function"]["args"][0]
    } else {
        node
    };
    let array = &value["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
    let list = &array["function"]["args"][0]["function"]["args"][0];
    let case = &list["function"]["args"][0]["cast"]["this"]["paren"]["this"]["case"];
    let Some(column) = case["whens"][0][0]["is_null"]["this"].get("column") else {
        return Ok(None);
    };
    let (key, DuckdbType::Varchar) = bound_column(column, input)? else {
        return Ok(None);
    };
    let Some((_, rows)) = input.text_values.iter().find(|(k, _)| *k == key) else {
        return Ok(None);
    };
    if rows.len() > VARIANCE_ROWS || !rows.iter().all(|v| short_half_unit(v)) {
        return Ok(None);
    }
    let scratch = ProvenanceLog::default();
    let text = text_to_float(&qualified(column)?, (TextFailure::Text, false), &scratch);
    for sample in [false, true] {
        let formula = exact_float_moments(
            &text,
            "",
            |n, sum, squares| variance_body(n, sum, squares, sample),
            &scratch,
        );
        let expected = if root {
            format!("sqrt({formula})")
        } else {
            formula
        };
        if !matches_formula(node, &identify_raises(&expected).0)? {
            continue;
        }
        let _rule = log.rule(AGGREGATE_RULE);
        let x = format!("CAST(`{key}` AS DOUBLE)");
        let n = format!("CAST(COUNT(`{key}`) AS DOUBLE)");
        let minimum = if sample { 2 } else { 1 };
        let divisor = if sample {
            format!("({n} - 1)")
        } else {
            n.clone()
        };
        let result = format!(
            "CASE WHEN {n} < {minimum} THEN NULL ELSE ({n} * SUM({x} * {x}) - SUM({x}) * SUM({x})) / ({n} * {divisor}) END"
        );
        return Ok(Some(if root {
            format!("SQRT({result})")
        } else {
            result
        }));
    }
    Ok(None)
}

pub(super) fn paired(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    if node.get("subscript").is_some() || node["function"]["args"][0].get("subscript").is_some() {
        return text_variance(node, input, log);
    }
    if node["paren"]["this"].get("div").is_some() {
        return average(node, input, log);
    }
    let branches = &node["paren"]["this"]["case"]["whens"];
    let Some((op @ ("lt" | "eq"), first)) = node_kind(&branches[0][0]) else {
        return Ok(None);
    };
    let guard = &branches[if matches!(op, "eq") { 2 } else { 1 }];
    if guard[0].get("not").is_none() {
        return covariance(node, input, log);
    }
    let Some(message) = guard_failure(&guard[1])? else {
        return Ok(None);
    };
    let count = &first["left"];
    let window = count.get("window_function");
    let call = &window.map_or(count, |w| &w["this"])["function"];
    let pair = &call["args"][0]["case"]["whens"][0][0]["and"];
    if pair.is_null() {
        return Ok(None);
    }
    let _rule = log.rule(if window.is_some() {
        WINDOW_RULE
    } else {
        AGGREGATE_RULE
    });
    let bind = |test: &Value| coordinate(&test["is_null"]["this"]["paren"]["this"], input);
    let (x, a) = bind(&pair["left"])?;
    let (y, b) = bind(&pair["right"])?;
    let (over, target) = partition(window, input)?;
    let error = raised(literal(message)?);
    let choices: &[&str] = match (op, branches.as_array().map(Vec::len)) {
        ("eq", Some(3)) => &["REGR_SXX", "REGR_SXY", "REGR_SYY"],
        ("lt", Some(3)) => &["REGR_SLOPE", "REGR_INTERCEPT"],
        ("lt", Some(4)) => &["CORR", "REGR_R2"],
        _ => return Err(invalid()),
    };
    for statistic in choices {
        let expected = pair_moments((&x, None), (&y, None), (statistic, &over), &error);
        if matches_formula(node, &expected)? {
            let (text, _) = expression(message, &Input::default(), log)?;
            let failure = format!("RAISE_ERROR({text})");
            let grid = |v: &str| Some(format!("(4 * ({v})) % 1 = 0"));
            return Ok(Some(pair_moments(
                (&a, grid(&a)),
                (&b, grid(&b)),
                (statistic, &target),
                &failure,
            )));
        }
    }
    Err(invalid())
}
