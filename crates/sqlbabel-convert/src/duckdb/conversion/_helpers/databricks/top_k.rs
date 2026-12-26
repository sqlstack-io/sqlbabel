//! Exact top-k over closed rows. A counter overflow or ambiguous rank still raises.

use serde_json::Value;
use sqlbabel_blocks::aggregates::main::frequencies::frequencies;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::array_aggregates::array_aggregate;
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, name,
};
use crate::duckdb::conversion::_helpers::databricks::fixtures::positional_rows;
use crate::duckdb::conversion::_helpers::databricks::moments::{
    matches_formula, partition, qualified,
};
use crate::duckdb::conversion::_helpers::databricks::query::{
    bind_input, fixture_rows, order_and_limit,
};
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::_helpers::support::recognition::same;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{Payload, field, list, understood};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn render(key: &str, window: &str, k: u64, capacity: u64) -> String {
    let boundary = k + 1;
    let rows = format!("COLLECT_LIST(`{key}`){window}");
    let entries = "REVERSE(ARRAY_SORT(TRANSFORM(ARRAY_DISTINCT(xs), x -> NAMED_STRUCT('n', SIZE(FILTER(xs, y -> y = x)), 'v', x))))";
    let ranks = format!("SLICE(es, 1, {boundary})");
    let pairs = format!(
        "TRANSFORM(SLICE(es, 1, {k}), e -> CONCAT('[', SUBSTRING(TO_JSON(ARRAY(e.v)), 2, LENGTH(TO_JSON(ARRAY(e.v))) - 2), ',', CAST(e.n AS STRING), ']'))"
    );
    format!(
        "TRANSFORM(ARRAY({rows}), xs -> TRANSFORM(ARRAY({entries}), es -> CASE WHEN SIZE(es) > {capacity} THEN RAISE_ERROR('Top-k input exceeds the proven counter capacity') WHEN SIZE(ARRAY_DISTINCT(TRANSFORM({ranks}, e -> e.n))) < SIZE({ranks}) THEN RAISE_ERROR('Top-k frequencies tie within the requested ranks') ELSE CONCAT('[', ARRAY_JOIN({pairs}, ','), ']') END)[0])[0]"
    )
}

fn ranked(expr: &Value, input: &Input) -> Result<(String, bool), Refusal> {
    const MAX_OUTPUT: i64 = 10;
    const MAX_COUNTERS: i64 = 100_000;
    const MAX_BYTES: usize = 65536;
    let args = &expr["subscript"]["this"]["function"]["args"];
    let guards = &args[1]["lambda"]["body"]["case"]["whens"];
    let capacity = integer(&guards[0][0]["gt"]["right"]).ok_or_else(invalid)?;
    let boundary =
        integer(&guards[1][0]["lt"]["right"]["function"]["args"][1]).ok_or_else(invalid)?;
    if !(2..=MAX_OUTPUT + 1).contains(&boundary)
        || !(boundary - 1..=MAX_COUNTERS).contains(&capacity)
    {
        return Err(invalid());
    }
    let k = (boundary - 1) as u64;
    let mut histogram = &args[0]["array"]["expressions"][0];
    for _ in 0..4 {
        histogram = &histogram["function"]["args"][0];
    }
    let call = histogram.get("window_function");
    let (over, window) = partition(call, input)?;
    let histogram = call.map_or(histogram, |w| &w["this"]);
    let arg = &histogram["function"]["args"][0];
    let col = &arg.get("cast").map_or(arg, |cast| &cast["this"])["column"];
    let (key, ty) = bound_column(col, input)?;
    let source = qualified(col)?;
    let value = match ty {
        DuckdbType::Varchar => {
            let (_, values) = input
                .text_values
                .iter()
                .find(|(k, _)| *k == key)
                .ok_or_else(invalid)?;
            for text in values {
                if text.len() > MAX_BYTES || text.chars().any(char::is_control) {
                    return Err(invalid());
                }
            }
            source
        }
        DuckdbType::Decimal { scale: 0, .. } if input.small_decimals.contains(&key) => {
            format!("CAST({source} AS HUGEINT)")
        }
        _ => return Err(invalid()),
    };
    if !matches_formula(expr, &frequencies(&value, &over, k, capacity as u64))? {
        return Err(invalid());
    }
    Ok((
        render(&key, &window, k, capacity as u64),
        !window.is_empty(),
    ))
}

/// A combined state may read an identity projection of the original key columns.
fn projected(select: &Payload) -> Result<Option<(Value, String, Vec<String>)>, Refusal> {
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [table] = list(from, "expressions") else {
        return Err(invalid());
    };
    let Some(sub) = table.get("subquery") else {
        return Ok(None);
    };
    let fields = understood(sub, "subquery", &["this", "alias", "column_aliases"])?;
    let alias = name(field(fields, "alias"))?;
    let inner = understood(&sub["this"]["select"], "select", &["from", "expressions"])?;
    let columns = list(fields, "column_aliases");
    let items = list(inner, "expressions");
    if columns.len() != items.len() {
        return Err(invalid());
    }
    let source = name(&inner["from"]["expressions"][0]["table"]["name"])?;
    let mut keys: Vec<String> = Vec::new();
    for (col, item) in columns.iter().zip(items) {
        let key = name(col)?;
        if keys.iter().any(|k| k.eq_ignore_ascii_case(&key))
            || !matches_formula(item, &format!(r#""{source}"."{key}" AS "{key}""#))?
        {
            return Err(invalid());
        }
        keys.push(key);
    }
    let nested = field(inner, "from").clone();
    Ok(Some((nested, alias, keys)))
}

pub(super) fn top_k(
    node: &Value,
    output: &str,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let mut select = understood(
        node,
        "select",
        &[
            "with",
            "expressions",
            "from",
            "where_clause",
            "group_by",
            "order_by",
        ],
    )?
    .clone();
    let with = understood(field(&select, "with"), "with", &["ctes"])?;
    let [cte] = list(with, "ctes") else {
        return Err(invalid());
    };
    if let Some(rows) = positional_rows(&cte["this"])? {
        select.get_mut("with").ok_or_else(invalid)?["ctes"][0]["this"] = rows;
    }
    let items = list(&select, "expressions");
    let last = items.last().ok_or_else(invalid)?;
    let alias = understood(&last["alias"], "alias", &["this", "alias"])?;
    if name(field(alias, "alias"))? != output {
        return Err(invalid());
    }
    let expr = field(alias, "this").clone();
    let mut columns = Columns::new();
    if field(&select, "from").is_null()
        && items.len() == 1
        && matches_formula(&expr, "CAST(NULL AS JSON)")?
    {
        understood(node, "select", &["with", "expressions"])?;
        let (key, body, _) = fixture_rows(field(&select, "with"), log)?;
        return Ok((
            format!("WITH `{key}` AS ({body}) SELECT CAST(NULL AS STRING) AS `{output}`"),
            vec![(output.to_owned(), DuckdbType::Json)],
        ));
    }
    let alias = projected(&select)?.map(|(nested, alias, keys)| {
        select.insert("from".to_owned(), nested);
        (alias, keys)
    });
    let (prefix, mut from, mut input) = bind_input(&select, log)?;
    if let Some((key, keys)) = alias {
        input.columns.retain(|(k, _)| keys.contains(k));
        if input.grouped
            || input.filtered
            || !field(&select, "order_by").is_null()
            || input.columns.len() != keys.len()
        {
            return Err(invalid());
        }
        input.relation.as_mut().ok_or_else(invalid)?.1 = key.clone();
        from.push_str(&format!(" AS `{key}`"));
    }
    let (sql, window) = ranked(&expr, &input).or_else(|_| array_aggregate(&expr, &input, log))?;
    let mut projection = String::new();
    if input.filtered {
        let predicate = understood(field(&select, "where_clause"), "where", &["this"])?;
        let (filter, ty) = expression(field(predicate, "this"), &input, log)?;
        if ty != DuckdbType::Boolean {
            return Err(invalid());
        }
        from.push_str(&format!(" WHERE {filter}"));
    }
    let items = list(&select, "expressions");
    if input.grouped {
        let group = understood(field(&select, "group_by"), "group_by", &["expressions"])?;
        let ([group], [first, _]) = (list(group, "expressions"), items) else {
            return Err(invalid());
        };
        let first = understood(&first["alias"], "alias", &["this", "alias"])?;
        let key = name(field(first, "alias"))?;
        if !same(group, field(first, "this"))
            || group.get("column").is_none()
            || key.eq_ignore_ascii_case(output)
        {
            return Err(invalid());
        }
        let (term, ty) = expression(group, &input, log)?;
        projection = format!("{term} AS `{key}`, ");
        columns.push((key, ty));
        from.push_str(&format!(" GROUP BY {term}"));
    } else if items.len() != 1 || !window && !field(&select, "order_by").is_null() {
        return Err(invalid());
    }
    columns.push((output.to_owned(), DuckdbType::Json));
    let order = order_and_limit(&select, &input, &columns, log)?;
    Ok((
        format!("{prefix}SELECT {projection}{sql} AS `{output}`{from}{order}"),
        columns,
    ))
}
