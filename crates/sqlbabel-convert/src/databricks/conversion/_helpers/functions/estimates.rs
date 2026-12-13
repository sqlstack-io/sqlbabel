//! Aggregates whose source returns an estimate the conversion computes exactly, relying on estimate: APPROX_PERCENTILE and its synonym PERCENTILE_APPROX as the exact discrete percentile, APPROX_TOP_K as the exact most frequent items.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::provenance::models::Estimate;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::{ESTIMATE, TOP_K_CUTOFF};

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::rewrites::small_integer;
use crate::databricks::conversion::_helpers::functions::structs::interned;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    list, node_kind, outside_function, refused_function,
};
use crate::databricks::conversion::constants::{AGGREGATE_RULE, LAMBDA_ELEMENT};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, Literal};
use crate::databricks::estimates::constants::{
    DEFAULT_PERCENTILE_ACCURACY, DEFAULT_TOP_K, TOP_K_CUTOFF_ERROR,
};
use crate::databricks::estimates::main::_top_k_map_size::top_k_map_size;

/// `APPROX_PERCENTILE(x, fraction [, accuracy])` or PERCENTILE_APPROX of an integer up to INT, as DuckDB's exact discrete percentile at each literal decimal fraction, relying on estimate: Databricks's page bounds its estimate's rank within 1/accuracy of the fraction, accuracy 10000 when the call gives none.
pub(crate) fn approx_percentile(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if !site.aggregates {
        return Err(refused_function(
            name,
            format!("no rule converts {name} where an aggregate cannot appear"),
        ));
    }
    let (value, fraction, accuracy) = match args {
        [value, fraction] => (value, fraction, None),
        [value, fraction, accuracy] => (value, fraction, Some(accuracy)),
        _ => {
            return Err(refused_function(
                name,
                format!("only {name} of a value, a fraction and an optional accuracy converts"),
            ));
        }
    };
    let inner = site.without_aggregates();
    let (fractions, listed) = percentages(name, fraction, inner)?;
    let accuracy = match accuracy {
        None => DEFAULT_PERCENTILE_ACCURACY.to_string(),
        Some(accuracy) => positive_integer(name, "an accuracy", accuracy, inner)?.to_string(),
    };
    let value = expression(value, inner)?;
    if !small_integer(value.data_type) {
        return Err(refused_function(
            name,
            format!(
                "no rule converts {name} of a {}: only integers up to INT, which its estimate returns exactly as written",
                value.data_type.name()
            ),
        ));
    }
    let _rule = site.log.rule(AGGREGATE_RULE);
    site.log.divergence(ESTIMATE, &format!("fn:{name}"));
    let (sql, data_type) = match (listed, Element::of(value.data_type)) {
        (false, _) => (
            format!("quantile_disc({}, {})", value.sql, fractions[0]),
            value.data_type,
        ),
        (true, Some(element)) => (
            format!("quantile_disc({}, [{}])", value.sql, fractions.join(", ")),
            DatabricksType::Array(element),
        ),
        (true, None) => {
            return Err(refused_function(
                name,
                format!(
                    "no rule types {name} of an array of fractions over a {}",
                    value.data_type.name()
                ),
            ));
        }
    };
    site.log.estimate(Estimate::Percentile {
        fractions,
        accuracy,
    });
    Ok(typed(sql, data_type))
}

/// `APPROX_TOP_K(x [, k [, maxItemsTracked]])` of an integer, STRING, BOOLEAN or DATE, as the exact `k` most frequent items with their counts, most frequent first, NULL an item of its own, and over no rows the empty ARRAY Spark's evaluation builds from an empty sketch, relying on estimate: Databricks's page bounds each count within 2 * rows / maxItemsTracked of the exact count, k 5 and maxItemsTracked 10000 when the call gives none. Databricks returns only the items whose count its frequent-items sketch can tell apart from its error, so fewer than k, or none, where the rows hold more distinct items than the sketch keeps exactly. Relying on top_k_cutoff, the converted SQL raises there unless the k-th count exceeds twice the sketch's largest error, 3.5 * rows / its map size, which keeps every top item. The map size is the power of two from 4/3 of maxItemsTracked, which keeps 3/4 of it exactly.
pub(crate) fn approx_top_k(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    if !site.aggregates {
        return Err(refused_function(
            name,
            format!("no rule converts {name} where an aggregate cannot appear"),
        ));
    }
    let inner = site.without_aggregates();
    let (default_k, default_tracked) = DEFAULT_TOP_K;
    let (value, k, tracked) = match args {
        [value] => (value, default_k, default_tracked),
        [value, k] => (
            value,
            positive_integer(name, "k", k, inner)?,
            default_tracked,
        ),
        [value, k, tracked] => (
            value,
            positive_integer(name, "k", k, inner)?,
            positive_integer(name, "maxItemsTracked", tracked, inner)?,
        ),
        _ => {
            return Err(refused_function(
                name,
                format!("only {name} of a value, k and maxItemsTracked converts"),
            ));
        }
    };
    if tracked < k {
        return Err(outside_function(
            name,
            format!("{name} tracking fewer items than k, which Databricks rejects"),
        ));
    }
    let value = expression(value, inner)?;
    let counted = value.data_type.is_integral()
        || matches!(
            value.data_type,
            DatabricksType::String | DatabricksType::Boolean | DatabricksType::Date
        );
    let fields = interned(&[
        ("item".to_owned(), value.data_type),
        ("count".to_owned(), DatabricksType::BigInt),
    ]);
    let Some(data_type) = DatabricksType::struct_array(fields).filter(|_| counted) else {
        return Err(refused_function(
            name,
            format!(
                "no rule converts {name} of a {}: only integers, STRING, BOOLEAN and DATE convert",
                value.data_type.name()
            ),
        ));
    };
    let _rule = site.log.rule(AGGREGATE_RULE);
    site.log.divergence(ESTIMATE, &format!("fn:{name}"));
    site.log.estimate(Estimate::TopK {
        k: k.to_string(),
        max_items: tracked.to_string(),
    });
    site.log.divergence(TOP_K_CUTOFF, &format!("fn:{name}"));
    let e = LAMBDA_ELEMENT;
    let counts = format!("histogram({{'v': {x}}})", x = value.sql);
    let top = format!(
        "list_transform(list_slice(list_sort(list_transform(map_entries({counts}), \
         lambda {e}: {{'n': -CAST(struct_extract({e}, 'value') AS BIGINT), \
         'item': struct_extract(struct_extract({e}, 'key'), 'v')}})), 1, {k}), \
         lambda {e}: {{'item': struct_extract({e}, 'item'), 'count': -struct_extract({e}, 'n')}})"
    );
    let map_size = top_k_map_size(tracked);
    Ok(typed(
        format!(
            "CASE WHEN cardinality({counts}) > {exact_items} \
             AND CAST(list_sort(map_values({counts}), 'DESC')[{k}] AS HUGEINT) * {map_size} \
             <= 7 * CAST(count(*) AS HUGEINT) THEN CAST({raise} AS {duckdb}) \
             ELSE coalesce({top}, CAST([] AS {duckdb})) END",
            exact_items = map_size / 4 * 3,
            raise = raised(TOP_K_CUTOFF_ERROR),
            duckdb = data_type.duckdb_name()
        ),
        data_type,
    ))
}

/// The fractions `fraction` writes, each a decimal literal from 0 to 1, and whether it is an ARRAY of them; Databricks rejects a fraction that is no constant, NULL, typed as an integer or outside 0 to 1.
fn percentages(
    name: &str,
    fraction: &Value,
    site: Site<'_>,
) -> Result<(Vec<String>, bool), Refusal> {
    let listed = match node_kind(fraction) {
        Some(("function", call))
            if call
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|called| called.eq_ignore_ascii_case("ARRAY")) =>
        {
            call.as_object().map(|call| list(call, "args"))
        }
        _ => None,
    };
    let written = match listed {
        Some(elements) if !elements.is_empty() => elements,
        _ => std::slice::from_ref(fraction),
    };
    let mut fractions: Vec<String> = Vec::new();
    for element in written {
        fractions.push(percentage(name, element, site)?);
    }
    Ok((fractions, listed.is_some()))
}

/// One fraction written as a decimal literal from 0 to 1.
fn percentage(name: &str, fraction: &Value, site: Site<'_>) -> Result<String, Refusal> {
    if matches!(node_kind(fraction), Some(("column", _))) {
        return Err(outside_function(
            name,
            format!("{name} of a column fraction, which Databricks rejects as no constant"),
        ));
    }
    let written = expression(fraction, site)?;
    let text = number(&written);
    match (text, written.data_type) {
        (_, DatabricksType::Null) => Err(outside_function(
            name,
            format!("{name} of a NULL fraction, which Databricks rejects"),
        )),
        (_, DatabricksType::Array(element)) if element.scalar().is_integral() => {
            Err(outside_function(
                name,
                format!("{name} of an array of integer fractions, which Databricks rejects"),
            ))
        }
        (_, data_type) if data_type.is_integral() => Err(outside_function(
            name,
            format!(
                "{name} of a fraction typed {}, which Databricks rejects",
                data_type.name()
            ),
        )),
        (Some(text), DatabricksType::Decimal { .. }) => match decimal_fraction(text) {
            Some(true) => Ok(text.to_owned()),
            Some(false) => Err(outside_function(
                name,
                format!("{name} of the fraction {text}, outside 0 to 1, which Databricks rejects"),
            )),
            None => Err(refused_function(
                name,
                format!("only {name} of fractions written as decimals converts"),
            )),
        },
        _ => Err(refused_function(
            name,
            format!("only {name} of fractions written as decimals converts"),
        )),
    }
}

/// Whether the plain decimal `text`, digits with a point, lies from 0 to 1; `None` for any other text.
fn decimal_fraction(text: &str) -> Option<bool> {
    let (whole, part) = text.split_once('.')?;
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(part) {
        return None;
    }
    let zero_part = part.bytes().all(|byte| byte == b'0');
    Some(match whole.trim_start_matches('0').as_bytes() {
        [] => true,
        [b'1'] => zero_part,
        _ => false,
    })
}

/// An INT literal greater than 0, as `what` must be; Databricks rejects any other constant.
fn positive_integer(name: &str, what: &str, node: &Value, site: Site<'_>) -> Result<u32, Refusal> {
    let written = expression(node, site)?;
    let parsed = number(&written)
        .filter(|_| written.data_type == DatabricksType::Int)
        .map(str::parse::<i64>);
    match parsed {
        Some(Ok(number)) if number > 0 => u32::try_from(number).map_err(|_too_large| {
            outside_function(
                name,
                format!("{name} of {what} past INT, which Databricks rejects"),
            )
        }),
        Some(Ok(_)) => Err(outside_function(
            name,
            format!("{name} of {what} that is not positive, which Databricks rejects"),
        )),
        _ => Err(refused_function(
            name,
            format!("only {name} of {what} written as an INT literal converts"),
        )),
    }
}

/// The number `written` is a literal of, as written.
fn number(written: &Emitted) -> Option<&str> {
    match &written.literal {
        Some(Literal::Number(text)) => Some(text),
        _ => None,
    }
}
