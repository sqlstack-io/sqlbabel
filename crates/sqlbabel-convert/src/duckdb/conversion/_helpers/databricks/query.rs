//! Render a SELECT over known columns or an explicit volume file projection.

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::ExpressionWalk;

use crate::duckdb::conversion::_helpers::databricks::aggregates::{
    direct_aggregate, distinct_keys, grouping, grouping_mask, projection, qualify,
};
use crate::duckdb::conversion::_helpers::databricks::bitmap_positions::bitmap_positions;
use crate::duckdb::conversion::_helpers::databricks::casts::{signed_result, text_values};
use crate::duckdb::conversion::_helpers::databricks::clock_precision::{
    clock_precision, epoch_result,
};
use crate::duckdb::conversion::_helpers::databricks::collections::bounded_collection;
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, column, expression, name, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::files::file_query;
use crate::duckdb::conversion::_helpers::databricks::fixtures::exact_clock_inputs;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::grouped::histogram;
use crate::duckdb::conversion::_helpers::databricks::interval_results::interval_result;
use crate::duckdb::conversion::_helpers::databricks::json::{json_rows, shape_input};
use crate::duckdb::conversion::_helpers::databricks::lists::{element_type, stable_column};
use crate::duckdb::conversion::_helpers::databricks::math::{numeric_values, rounded_result};
use crate::duckdb::conversion::_helpers::databricks::metrics::metric;
use crate::duckdb::conversion::_helpers::databricks::moments::same;
use crate::duckdb::conversion::_helpers::databricks::ordering::ordered_projection;
use crate::duckdb::conversion::_helpers::databricks::pivots::{rotated, rotation};
use crate::duckdb::conversion::_helpers::databricks::records::record_projection;
use crate::duckdb::conversion::_helpers::databricks::series::{integer, source};
use crate::duckdb::conversion::_helpers::databricks::sketches::sketch_query;
use crate::duckdb::conversion::_helpers::databricks::temporal::{infinite_literal, time_result};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::value_rows::named_rows;
use crate::duckdb::conversion::_helpers::queries::columns::{expanded, holds_columns};
use crate::duckdb::conversion::_helpers::queries::nested_lists::normalized_lists;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, list, node_kind, outside, refused, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    DOUBLE_DECIMAL_DIGITS, FIXTURE_RULE, FULL_SAMPLE_PERCENT, LIST_RULE, MAX_TREE_DEPTH,
    QUERY_RULE, TEMPORAL_RULE,
};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

pub(crate) fn query(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let _rule = log.rule(QUERY_RULE);
    let normalized = node["select"]["expressions"][0]["alias"]["this"]
        .get("function")
        .and_then(|_| normalized_lists(node));
    let node = normalized.as_ref().unwrap_or(node);
    if let Some((kind @ ("union" | "except" | "intersect"), payload)) = node_kind(node) {
        return set_operation(kind, payload, log);
    }
    if let Some((kind, payload)) = node_kind(node)
        && !matches!(kind, "select")
    {
        return Err(statement_refusal(kind, payload));
    }
    if node["select"]["joins"]
        .as_array()
        .is_some_and(|joins| !joins.is_empty())
    {
        return joined(&node["select"], log);
    }
    let select = understood(
        &node["select"],
        "select",
        &[
            "expressions",
            "distinct",
            "distinct_on",
            "with",
            "from",
            "where_clause",
            "group_by",
            "having",
            "windows",
            "qualify",
            "order_by",
            "limit",
            "offset",
            "fetch",
            "sample",
        ],
    )?;
    if !field(select, "sample").is_null() {
        let sample = understood(
            field(select, "sample"),
            "sample",
            &["method", "size", "unit_after_size", "is_using_sample"],
        )?;
        let with = field(select, "with");
        let tables = &field(select, "from")["expressions"];
        let single_row = match with["ctes"].as_array().map(Vec::as_slice) {
            Some([cte]) => cte["this"]["select"]["expressions"]
                .as_array()
                .is_some_and(|items| {
                    items
                        .iter()
                        .all(|item| item["alias"]["this"].get("literal").is_some())
                }),
            _ => false,
        };
        if !matches!(field(sample, "method").as_str(), Some("Row"))
            || row_count(field(sample, "size"))? == 0
            || !single_row
            || !matches!(tables.as_array().map(Vec::as_slice), Some([table]) if table.get("table").is_some())
        {
            return Err(outside(
                "sample",
                "the sample must include the entire single-row input".to_owned(),
            ));
        }
        return select_body(select, log);
    }
    if let Ok(result) = bitmap_positions(node, log) {
        return Ok(result);
    }
    for render in [file_query, json_rows, sketch_query, histogram] {
        if let Some(result) = render(&node["select"], log)? {
            return Ok(result);
        }
    }
    if node["select"]["expressions"][0]["alias"]["this"]["subquery"].is_object()
        && let Ok(result) = metric(&node["select"], None, log)
    {
        return Ok(result);
    }
    if let Some(normalized) = shape_input(&node["select"]) {
        return select_body(
            understood(
                &normalized,
                "select",
                &["expressions", "with", "from", "order_by"],
            )?,
            log,
        );
    }
    let Some(normalized) = exact_clock_inputs(&node["select"]) else {
        return select_body(select, log);
    };
    let result = select_body(&normalized, log)?;
    if result
        .1
        .iter()
        .any(|(_, ty)| matches!(ty, DuckdbType::Timestamp | DuckdbType::Time))
    {
        return Err(outside(
            "cast",
            "nanosecond clock inputs cannot lose declared precision in the result".to_owned(),
        ));
    }
    Ok(result)
}

fn statement_refusal(kind: &str, payload: &Value) -> Refusal {
    let command = match kind {
        "utility_statement" => payload["kind"].as_str(),
        "describe" => payload["style"].as_str(),
        _ => None,
    };
    let command = command
        .unwrap_or(kind)
        .replace('_', " ")
        .to_ascii_uppercase();
    let reason = match kind {
        "describe" => "requires DuckDB-specific result columns",
        "show" | "pragma" => "requires DuckDB session or catalog metadata",
        "attach" | "detach" | "use" | "connect_database" | "set_statement" => {
            "changes the source session"
        }
        "install" | "load_extension" | "update_extensions" => "manages DuckDB extensions",
        "copy" | "export" => "requires a source file or catalog operation",
        _ => "is outside self-contained query conversion",
    };
    refused(kind, format!("{command} {reason}"))
}

/// DuckDB seeds the grand total on empty input; Spark expands only existing rows.
fn nonempty_input(select: &Payload) -> bool {
    let sources = field(select, "from")["expressions"].as_array();
    field(select, "where_clause").is_null()
        && matches!(sources.map(Vec::as_slice), Some([source]) if source.get("table").is_some() || source["subquery"]["this"]["values"].is_object())
}

pub(super) fn bind_input(
    select: &Payload,
    log: &ProvenanceLog,
) -> Result<(String, String, Input), Refusal> {
    let mut sql = String::new();
    let mut fixture = None;
    if !field(select, "with").is_null() {
        let (alias, body, columns) = fixture_rows(field(select, "with"), log)?;
        sql = format!("WITH `{alias}` AS ({body}) ");
        fixture = Some((alias, columns));
    }
    let (from, mut input) = relation(select, fixture, log)?;
    input.grouped = !field(select, "group_by").is_null();
    if let Some(keys) = field(select, "group_by")["expressions"].as_array() {
        for key in keys {
            if let Some((kind @ ("cube" | "rollup" | "grouping_sets"), group)) = node_kind(key)
                && let Some(terms) = group["expressions"].as_array()
            {
                let grand_total = matches!(kind, "cube" | "rollup")
                    || terms.iter().any(|t| t.get("tuple").is_some());
                if grand_total && !nonempty_input(select) {
                    return Err(outside(
                        "group_by",
                        "grand totals require a nonempty input".to_owned(),
                    ));
                }
                for term in terms {
                    let item = term.get("paren").map_or(term, |p| &p["this"]);
                    if let Ok((key, _)) = bound_column(&item["column"], &input) {
                        input.subtotal_keys.push(key);
                    }
                }
            }
        }
    }
    input.filtered = !field(select, "where_clause").is_null() || !field(select, "having").is_null();
    if let Some([key]) = field(select, "group_by")["expressions"]
        .as_array()
        .map(Vec::as_slice)
        && let Some(node) = key.get("column")
    {
        input.singleton_groups = input.distinct.contains(&bound_column(node, &input)?.0);
    }
    if !list(select, "windows").is_empty() {
        let [window] = list(select, "windows") else {
            return Err(outside("window", "expected one named window".to_owned()));
        };
        let definition = understood(window, "window", &["name", "spec"])?;
        input.window = Some((
            name(field(definition, "name"))?,
            field(definition, "spec").clone(),
        ));
    }
    Ok((sql, from, input))
}

fn grouped_pair_count(
    select: &Payload,
    items: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, Columns)>, Refusal> {
    let [key, item] = items else {
        return Ok(None);
    };
    let alias = &item["alias"];
    if !input.grouped
        || key.get("column").is_none()
        || !matches!(scalar(&alias["this"]["function"]), Ok((op, _)) if op == "regr_count")
    {
        return Ok(None);
    }
    let (key, ty) = bound_column(&key["column"], input)?;
    understood(alias, "alias", &["this", "alias"])?;
    let result = name(&alias["alias"])?;
    if result.eq_ignore_ascii_case(&key)
        || !matches!(field(select, "group_by")["expressions"].as_array().map(Vec::as_slice), Some([group]) if bound_column(&group["column"], input)?.0 == key)
    {
        return Err(outside(
            "group_by",
            "expected a single grouping key and a distinct count alias".to_owned(),
        ));
    }
    let (count, output) = direct_aggregate(&alias["this"], input, log)?
        .ok_or_else(|| outside("regr_count", "expected bounded numeric pairs".to_owned()))?;
    Ok(Some((
        format!("`{key}`, {count} AS `{result}`"),
        vec![(key, ty), (result, output)],
    )))
}

fn select_body(select: &Payload, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let (mut sql, from, input) = bind_input(select, log)?;
    let items = list(select, "expressions");
    let bound;
    let items = if items.iter().any(holds_columns) {
        let names = input
            .columns
            .iter()
            .map(|(key, _)| key.clone())
            .collect::<Vec<_>>();
        bound = expanded(items, &names)?;
        &bound[..]
    } else if let [item] = items
        && let Some(star) = item.get("star")
        && understood(star, "star", &[]).is_err()
    {
        bound = modified_star(star, &input)?;
        &bound[..]
    } else {
        items
    };
    let pairs = grouped_pair_count(select, items, &input, log)?;
    let grouped_count = pairs.is_some();
    let (projected, columns) = if let Some(pair) = pairs {
        pair
    } else if let [item] = items
        && let Some(alias) = item.get("alias")
        && let Some((value, ty)) = signed_result(&alias["this"], &input, log)?
            .or(clock_precision(&alias["this"], &input, log)?)
            .or(epoch_result(
                &alias["this"],
                field(select, "with"),
                &input,
                log,
            )?)
            .or(interval_result(&alias["this"], &input, log)?)
            .or(direct_aggregate(&alias["this"], &input, log)?)
            .or(bounded_collection(
                &alias["this"],
                field(select, "with"),
                &input,
                log,
            )?)
    {
        understood(alias, "alias", &["alias", "this"])?;
        let key = name(&alias["alias"])?;
        (format!("{value} AS `{key}`"), vec![(key, ty)])
    } else if let [item] = items
        && let Some(alias) = item.get("alias")
        && let Some(time) = time_result(&alias["this"], &input, log)
    {
        let _rule = log.rule(TEMPORAL_RULE);
        let fields = understood(alias, "alias", &["alias", "this"])?;
        let key = name(field(fields, "alias"))?;
        (format!("{time} AS `{key}`"), vec![(key, DuckdbType::Time)])
    } else {
        let (projected, output) = project(items, Some(&input), log)?;
        if !output.infinite.is_empty()
            || output
                .columns
                .iter()
                .any(|(_, ty)| matches!(ty, DuckdbType::Time | DuckdbType::Interval))
        {
            return Err(outside(
                "select",
                "no native Databricks result for this projected value".to_owned(),
            ));
        }
        (projected, output.columns)
    };
    let order = field(select, "order_by");
    if log.divergence_mark() > 0 {
        let invalid = || {
            outside(
                "select",
                "order by input columns or the projected grouping key".to_owned(),
            )
        };
        if (input.grouped && !grouped_count) || !order["all"].is_null() {
            return Err(invalid());
        }
        if let Some(keys) = order["expressions"].as_array() {
            for key in keys {
                let term = name(&key["this"]["column"]["name"])?;
                if grouped_count {
                    if !columns
                        .first()
                        .is_some_and(|(key, _)| key.eq_ignore_ascii_case(&term))
                    {
                        return Err(invalid());
                    }
                    continue;
                }
                if columns
                    .iter()
                    .any(|(alias, _)| alias.eq_ignore_ascii_case(&term))
                {
                    return Err(invalid());
                }
            }
        }
    }
    sql.push_str("SELECT ");
    let on = list(select, "distinct_on");
    if flag(select, "distinct") && on.is_empty() {
        if !columns.iter().all(|(_, ty)| set_key(*ty)) || log.divergence_mark() > 0 {
            return Err(outside("distinct", "expected exact scalar keys".to_owned()));
        }
        sql.push_str("DISTINCT ");
    }
    sql.push_str(&format!("{projected}{from}"));
    if !field(select, "where_clause").is_null() {
        let predicate = understood(field(select, "where_clause"), "where", &["this"])?;
        let (filter, ty) = expression(field(predicate, "this"), &input, log)?;
        if ty != DuckdbType::Boolean {
            return Err(outside("where", "expected a boolean predicate".to_owned()));
        }
        sql.push_str(&format!(" WHERE {filter}"));
    }
    if input.grouped {
        let keys = grouping(field(select, "group_by"), items, &input, log)?;
        sql.push_str(&format!(" GROUP BY {keys}"));
    }
    if !field(select, "having").is_null() {
        sql.push_str(&having_clause(field(select, "having"), &input, log)?);
    }
    if !field(select, "qualify").is_null() {
        if list(select, "expressions")
            .iter()
            .any(|item| item.get("column").is_none())
        {
            return Err(outside(
                "qualify",
                "expected plain projected columns".to_owned(),
            ));
        }
        let clause = understood(field(select, "qualify"), "qualify", &["this"])?;
        let predicate = qualify(field(clause, "this"), &input, log)?;
        sql.push_str(&format!(" QUALIFY {predicate}"));
    }
    let tail = order_and_limit(select, &input, &columns, log)?;
    if !on.is_empty() {
        sql.push_str(&first_per_key(select, &input, &tail)?);
    }
    sql.push_str(&tail);
    Ok((sql, columns))
}

fn having_clause(node: &Value, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    let invalid = || outside("having", "expected an integer sum comparison".to_owned());
    let having = understood(node, "having", &["this"])?;
    if !input.subtotal_keys.is_empty()
        && let Some(paren) = field(having, "this").get("paren")
    {
        let inner = understood(paren, "paren", &["this"])?;
        let test = understood(&field(inner, "this")["is_null"], "is_null", &["this"])?;
        let (key, _) = bound_column(&field(test, "this")["column"], input)?;
        if !input.subtotal_keys.contains(&key) {
            return Err(invalid());
        }
        return Ok(format!(" HAVING `{key}` IS NULL"));
    }
    let gt = understood(&field(having, "this")["gt"], "gt", &["left", "right"])?;
    let left = field(gt, "left");
    let right = field(gt, "right");
    if !input.grouped
        || !matches!(scalar(&left["function"]), Ok((op, _)) if op == "sum")
        || right.get("literal").is_none()
    {
        return Err(invalid());
    }
    let (sum, ty) = projection(left, input, log)?;
    let (bound, other) = expression(right, input, log)?;
    if ty != DuckdbType::Hugeint || !other.is_integer() {
        return Err(invalid());
    }
    Ok(format!(" HAVING {sum} > {bound}"))
}

fn first_per_key(select: &Payload, input: &Input, tail: &str) -> Result<String, Refusal> {
    let order = field(select, "order_by");
    let items = list(select, "expressions");
    let on = list(select, "distinct_on");
    let invalid = || {
        outside(
            "distinct_on",
            "expected plain columns ordered by a unique input key".to_owned(),
        )
    };
    if input.grouped
        || input.generated.is_some()
        || !field(select, "qualify").is_null()
        || !items.iter().all(|item| item.get("column").is_some())
        || ["limit", "offset", "fetch"]
            .iter()
            .any(|k| !field(select, k).is_null())
        || !order["expressions"].as_array().is_some_and(|terms| {
            terms.iter().any(|t| {
                column(&t["this"]["column"], &input.columns)
                    .is_ok_and(|(k, _)| input.distinct.contains(&k))
            })
        })
    {
        return Err(invalid());
    }
    let mut partitions: Vec<String> = Vec::new();
    for item in on {
        let (key, ty) = column(&item["column"], &input.columns)?;
        if !set_key(ty) {
            return Err(invalid());
        }
        partitions.push(format!("`{key}`"));
    }
    Ok(format!(
        " QUALIFY ROW_NUMBER() OVER (PARTITION BY {}{tail}) = 1",
        partitions.join(", ")
    ))
}

pub(super) fn set_key(ty: DuckdbType) -> bool {
    matches!(
        ty,
        DuckdbType::Signed { .. } | DuckdbType::Boolean | DuckdbType::Varchar
    )
}

fn joined(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let select = understood(
        node,
        "select",
        &["expressions", "from", "joins", "with", "order_by"],
    )?;
    let invalid = || {
        outside(
            "join",
            "expected one qualified join over inline scalar rows".to_owned(),
        )
    };
    let (cte, body, source_rows) = fixture_rows(field(select, "with"), log)?;
    let mut input = Input {
        columns: source_rows.columns.clone(),
        ..Input::default()
    };
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let ([source], [join]) = (list(from, "expressions"), list(select, "joins")) else {
        return Err(invalid());
    };
    let table = understood(
        &source["table"],
        "table",
        &["name", "alias", "column_aliases"],
    )?;
    if !name(field(table, "name"))?.eq_ignore_ascii_case(&cte)
        || !input.columns.iter().all(|(_, ty)| set_key(*ty))
    {
        return Err(invalid());
    }
    let left = name(field(table, "alias"))?;
    let join = understood(
        join,
        "join",
        &["this", "kind", "on", "by_type", "nearest_by"],
    )?;
    let kind = match field(join, "kind").as_str() {
        Some("Inner") => "INNER",
        Some("Left") => "LEFT",
        Some("Semi") => "LEFT SEMI",
        Some("Anti") => "LEFT ANTI",
        Some("Cross") => "CROSS",
        _ => return Err(invalid()),
    };
    if !field(join, "by_type").is_null()
        && !name(field(join, "by_type"))?.eq_ignore_ascii_case(kind)
    {
        return Err(invalid());
    }
    let mut sql = format!(" FROM `{cte}` AS `{left}`");
    let rhs = field(join, "this");
    let aliases = list(table, "column_aliases");
    let (right, relation) = if let Some(t) = rhs.get("table") {
        let t = understood(t, "table", &["name", "alias"])?;
        if !aliases.is_empty() || !name(field(t, "name"))?.eq_ignore_ascii_case(&cte) {
            return Err(invalid());
        }
        (name(field(t, "alias"))?, format!("`{cte}`"))
    } else {
        let sub = understood(&rhs["subquery"], "subquery", &["alias", "this"])?;
        let alias = name(field(sub, "alias"))?;
        let (row, other) = rows(field(sub, "this"), log)?;
        let [(key, ty)] = other.columns.as_slice() else {
            return Err(invalid());
        };
        if !set_key(*ty) || !matches!(kind, "INNER") {
            return Err(invalid());
        }
        if !aliases.is_empty() {
            if aliases.len() != input.columns.len() {
                return Err(invalid());
            }
            let mut names: Vec<String> = Vec::new();
            for (item, (col, _)) in aliases.iter().zip(&mut input.columns) {
                *col = name(item)?;
                if names.iter().any(|n| n.eq_ignore_ascii_case(col)) {
                    return Err(invalid());
                }
                names.push(col.clone());
            }
            sql.push_str(&format!(" (`{}`)", names.join("`, `")));
        }
        if input
            .columns
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(key))
        {
            return Err(invalid());
        }
        input.generated = Some((alias.clone(), key.clone()));
        input.columns.push((key.clone(), *ty));
        (alias, format!("({row})"))
    };
    if left.eq_ignore_ascii_case(&right) {
        return Err(invalid());
    }
    input.relation = Some((cte.clone(), left.clone()));
    if input.generated.is_none() {
        input.outer = Some(right.clone());
    }
    sql.push_str(&format!(" {kind} JOIN {relation} AS `{right}`"));
    if !field(join, "nearest_by").is_null() {
        if !matches!(kind, "INNER")
            || input.generated.is_some()
            || !field(join, "on").is_null()
            || list(select, "expressions")
                .iter()
                .any(|item| item["alias"]["this"]["column"]["table"].is_null())
        {
            return Err(invalid());
        }
        sql.push_str(&nearest(
            field(join, "nearest_by"),
            &source_rows,
            &left,
            &right,
        )?);
    } else if !matches!(kind, "CROSS") {
        let (on, DuckdbType::Boolean) = expression(field(join, "on"), &input, log)? else {
            return Err(invalid());
        };
        sql.push_str(&format!(" ON {on}"));
    } else if !field(join, "on").is_null() {
        return Err(invalid());
    }
    if matches!(kind, "LEFT SEMI" | "LEFT ANTI") {
        input.outer = None;
    }
    let (items, columns) = join_items(list(select, "expressions"), &input, log)?;
    let order = order_and_limit(select, &Input::default(), &columns, log)?;
    Ok((
        format!("WITH `{cte}` AS ({body}) SELECT {items}{sql}{order}"),
        columns,
    ))
}

/// An inner nearest join omits null distances. A tied minimum has no portable winner.
fn nearest(node: &Value, input: &Input, left: &str, right: &str) -> Result<String, Refusal> {
    let invalid = || {
        outside(
            "nearest_join",
            "expected one unique nearest row by bounded integer distance".to_owned(),
        )
    };
    let fields = understood(node, "nearest_join", &["unqualified", "results", "by"])?;
    let (op, [arg]) = scalar(&field(fields, "by")["function"])? else {
        return Err(invalid());
    };
    if !matches!(op.as_str(), "abs") || row_count(field(fields, "results"))? != 1 {
        return Err(invalid());
    }
    let sub = understood(&arg["sub"], "sub", &["left", "right"])?;
    let values = |side: &str, table: &str| {
        let col = understood(&field(sub, side)["column"], "column", &["name", "table"])?;
        let key = name(field(col, "name"))?;
        if !name(field(col, "table"))?.eq_ignore_ascii_case(table)
            || !input.columns.contains(&(key.clone(), DuckdbType::BIGINT))
        {
            return Err(invalid());
        }
        let (_, rows) = input
            .numeric_values
            .iter()
            .find(|(k, _)| *k == key)
            .ok_or_else(invalid)?;
        let mut numbers: Vec<i64> = Vec::new();
        for &n in rows.iter().flatten() {
            if n.abs() > f64::from(i32::MAX) || n.fract().classify() != std::num::FpCategory::Zero {
                return Err(invalid());
            }
            numbers.push(n as i64);
        }
        Ok((format!("`{table}`.`{key}`"), numbers))
    };
    let (x, xs) = values("left", left)?;
    let (y, mut ys) = values("right", right)?;
    let id = input.distinct.first().ok_or_else(invalid)?;
    ys.sort_unstable();
    for a in xs {
        let split = ys.partition_point(|b| *b < a);
        let neighbours = &ys[split.saturating_sub(2)..ys.len().min(split + 2)];
        if let Some(best) = neighbours.iter().map(|b| a.abs_diff(*b)).min()
            && neighbours
                .iter()
                .filter(|b| a.abs_diff(**b) == best)
                .count()
                > 1
        {
            return Err(invalid());
        }
    }
    Ok(format!(
        " ON {x} IS NOT NULL AND {y} IS NOT NULL QUALIFY ROW_NUMBER() OVER (PARTITION BY `{left}`.`{id}` ORDER BY ABS({x} - {y})) = 1"
    ))
}

fn join_items(
    expressions: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let invalid = || {
        outside(
            "join",
            "expected distinct joined columns or a row count".to_owned(),
        )
    };
    let mut columns = Columns::new();
    let mut items: Vec<String> = Vec::new();
    for item in expressions {
        let (key, value, ty) = if let Some(col) = item.get("column") {
            if col["table"].is_null() && input.outer.is_some() {
                return Err(invalid());
            }
            let (value, ty) = expression(item, input, log)?;
            (name(&col["name"])?, value, ty)
        } else {
            let alias = understood(&item["alias"], "alias", &["this", "alias"])?;
            let value = field(alias, "this");
            if value["column"]["table"].is_null()
                && (expressions.len() != 1
                    || !matches!(scalar(&value["function"])?, (op, [arg]) if op == "count" && arg.get("star").is_some()))
            {
                return Err(invalid());
            }
            let (sql, ty) = projection(value, input, log)?;
            (name(field(alias, "alias"))?, sql, ty)
        };
        if columns
            .iter()
            .any(|(other, _)| other.eq_ignore_ascii_case(&key))
        {
            return Err(invalid());
        }
        items.push(format!("{value} AS `{key}`"));
        columns.push((key, ty));
    }
    Ok((items.join(", "), columns))
}

fn set_operation(
    kind: &str,
    payload: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let op = understood(
        payload,
        kind,
        &[
            "left", "right", "all", "distinct", "by_name", "with", "order_by",
        ],
    )?;
    let (alias, body, input) = fixture_rows(field(op, "with"), log)?;
    let invalid = || {
        outside(
            kind,
            "expected compatible scalar columns in the same order".to_owned(),
        )
    };
    let operand = |node: &Value| {
        let select = understood(
            &node["select"],
            "select",
            &["expressions", "from", "where_clause"],
        )?;
        let (from, source) = relation(select, Some((alias.clone(), input.clone())), log)?;
        let (items, output) = project(list(select, "expressions"), Some(&source), log)?;
        if !output.infinite.is_empty() || !output.columns.iter().all(|(_, ty)| set_key(*ty)) {
            return Err(invalid());
        }
        let mut sql = format!("SELECT {items}{from}");
        if !field(select, "where_clause").is_null() {
            let clause = understood(field(select, "where_clause"), "where", &["this"])?;
            let (filter, DuckdbType::Boolean) = expression(field(clause, "this"), &source, log)?
            else {
                return Err(invalid());
            };
            sql.push_str(&format!(" WHERE {filter}"));
        }
        Ok((sql, output.columns))
    };
    let (left, columns) = operand(field(op, "left"))?;
    let rhs = field(op, "right");
    let literal = if let Some(values) = rhs.get("values") {
        let rows = understood(values, "values", &["expressions"])?;
        let [row] = list(rows, "expressions") else {
            return Err(invalid());
        };
        let row = understood(row, "row", &["expressions"])?;
        let [value] = list(row, "expressions") else {
            return Err(invalid());
        };
        Some(value)
    } else if let Ok(select) = understood(&rhs["select"], "select", &["expressions"])
        && let [value] = list(select, "expressions")
        && value.get("literal").is_some()
    {
        Some(value)
    } else {
        None
    };
    let right = if let Some(value) = literal {
        let (sql, ty) = expression(value, &Input::default(), log)?;
        if flag(op, "by_name")
            || !matches!(columns.as_slice(), [(_, target)] if *target == ty || (*target == DuckdbType::BIGINT && matches!(ty, DuckdbType::Signed { .. })))
        {
            return Err(invalid());
        }
        format!("SELECT {sql}")
    } else {
        let (sql, other) = operand(rhs)?;
        if columns.len() != other.len()
            || columns.iter().zip(other).any(|((a, ty), (b, t))| {
                *ty != t || (flag(op, "by_name") && !a.eq_ignore_ascii_case(&b))
            })
        {
            return Err(invalid());
        }
        sql
    };
    if log.divergence_mark() > 0 {
        return Err(invalid());
    }
    let all = if flag(op, "all") { " ALL" } else { "" };
    let order = order_and_limit(op, &Input::default(), &columns, log)?;
    Ok((
        format!(
            "WITH `{alias}` AS ({body}) {left} {}{all} {right}{order}",
            kind.to_ascii_uppercase()
        ),
        columns,
    ))
}

pub(super) fn order_and_limit(
    select: &Payload,
    input: &Input,
    columns: &Columns,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let mut sql = String::new();
    let mut total_order = false;
    let items = list(select, "expressions");
    if !field(select, "order_by").is_null() {
        let order = understood(
            field(select, "order_by"),
            "order_by",
            &["expressions", "all"],
        )?;
        let mut terms: Vec<String> = Vec::new();
        if !field(order, "all").is_null() {
            let all = understood(field(order, "all"), "order_by", &["desc", "nulls_first"])?;
            for (alias, ty) in columns {
                if matches!(
                    ty,
                    DuckdbType::List(_) | DuckdbType::Array { .. } | DuckdbType::Pairs(..)
                ) {
                    return Err(outside("order_by", "cannot order collections".to_owned()));
                }
                terms.push(order_term(
                    &format!("`{alias}`"),
                    flag(all, "desc"),
                    flag(all, "nulls_first"),
                ));
            }
        }
        let mut ordered: Vec<String> = Vec::new();
        for item in list(order, "expressions") {
            let term = understood(item, "order_by", &["this", "desc", "nulls_first"])?;
            let key = &field(term, "this")["column"];
            let (sql, ty) = if let Some(position) = integer(field(term, "this")) {
                let invalid = || {
                    outside(
                        "order_by",
                        "expected a finite projected column position".to_owned(),
                    )
                };
                let index = usize::try_from(position - 1).map_err(|_| invalid())?;
                let (alias, ty) = columns
                    .get(index)
                    .filter(|_| input.infinite.is_empty())
                    .ok_or_else(invalid)?;
                (format!("`{alias}`"), *ty)
            } else if let Some(mask) = grouping_mask(field(term, "this"), input)? {
                let mut alias = None;
                for projected in items {
                    if grouping_mask(&projected["alias"]["this"], input)?.as_ref() == Some(&mask) {
                        alias = Some(name(&projected["alias"]["alias"])?);
                        break;
                    }
                }
                let alias = alias.ok_or_else(|| {
                    outside("order_by", "expected a projected grouping mask".to_owned())
                })?;
                (format!("`{alias}`"), mask.1)
            } else if key["table"].is_null() {
                let (alias, ty) = column(key, columns).or_else(|_| column(key, &input.columns))?;
                ordered.push(alias.clone());
                if items.iter().all(|item| item.get("column").is_some()) {
                    total_order |= input.distinct.contains(&alias)
                        || (columns.len() == 1
                            && columns[0].0 == alias
                            && matches!(ty, DuckdbType::Signed { .. }));
                }
                if input.infinite.contains(&alias) {
                    return Err(outside(
                        "order_by",
                        "cannot order intervals or infinite temporal values or collections"
                            .to_owned(),
                    ));
                }
                (format!("`{alias}`"), ty)
            } else {
                let value = field(term, "this");
                let (mut sql, ty) = expression(value, input, log)?;
                if flag(select, "distinct")
                    && list(select, "distinct_on").is_empty()
                    && let Some(projected) = items
                        .iter()
                        .find(|item| same(&item["alias"]["this"], value))
                {
                    sql = format!("`{}`", name(&projected["alias"]["alias"])?);
                }
                (sql, ty)
            };
            if matches!(
                ty,
                DuckdbType::Interval
                    | DuckdbType::List(_)
                    | DuckdbType::Array { .. }
                    | DuckdbType::Pairs(..)
            ) {
                return Err(outside(
                    "order_by",
                    "cannot order intervals or infinite temporal values or collections".to_owned(),
                ));
            }
            terms.push(order_term(
                &sql,
                flag(term, "desc"),
                flag(term, "nulls_first"),
            ));
        }
        total_order |= matches!(list(select,"expressions"), [item] if item.get("star").is_some())
            && columns
                .iter()
                .all(|(key, ty)| set_key(*ty) && ordered.contains(key));
        total_order |= ordered_projection(select, order, columns);
        sql.push_str(&format!(" ORDER BY {}", terms.join(", ")));
    }
    if ["limit", "fetch", "offset"]
        .iter()
        .any(|key| !field(select, key).is_null())
    {
        if !total_order || !field(select, "group_by").is_null() {
            return Err(outside(
                "limit",
                "limit: expected deterministic row selection".to_owned(),
            ));
        }
        let count = match (field(select, "limit"), field(select, "fetch")) {
            (limit, Value::Null) => {
                let limit = understood(limit, "limit", &["this", "percent"])?;
                if flag(limit, "percent") {
                    if flag(select, "distinct") {
                        return Err(outside(
                            "limit",
                            "percent selection must follow deduplication".to_owned(),
                        ));
                    }
                    let percent = row_count(field(limit, "this"))?;
                    if percent as u32 > FULL_SAMPLE_PERCENT
                        || !field(select, "offset").is_null()
                        || !field(select, "qualify").is_null()
                    {
                        return Err(outside(
                            "limit",
                            "expected a percentage up to 100 without offset or qualify".to_owned(),
                        ));
                    }
                    return Ok(format!(
                        " QUALIFY ROW_NUMBER() OVER ({}) <= FLOOR(({percent}D / 100D) * COUNT(*) OVER ()){sql}",
                        sql.trim()
                    ));
                }
                field(limit, "this")
            }
            (Value::Null, fetch) => field(
                understood(fetch, "fetch", &["direction", "count", "rows"])?,
                "count",
            ),
            _ => return Err(outside("limit", "expected one row limit".to_owned())),
        };
        sql.push_str(&format!(" LIMIT {}", row_count(count)?));
        if !field(select, "offset").is_null() {
            let offset = understood(field(select, "offset"), "offset", &["this", "rows"])?;
            sql.push_str(&format!(" OFFSET {}", row_count(field(offset, "this"))?));
        }
    }
    Ok(sql)
}

fn row_count(node: &Value) -> Result<i32, Refusal> {
    let literal = &node["literal"];
    if matches!(literal["literal_type"].as_str(), Some("number"))
        && let Ok(value) = literal["value"].as_str().unwrap_or_default().parse::<i32>()
        && value >= 0
    {
        return Ok(value);
    }
    Err(outside(
        "literal",
        "expected a nonnegative integer row count".to_owned(),
    ))
}

/// Unit-step counters include the seed; a fixed key with MAX retains only the terminal value.
fn counter_rows(node: &Value, log: &ProvenanceLog) -> Result<(String, String, Input), Refusal> {
    let invalid = || outside("with", "expected a bounded unit-step counter".to_owned());
    let cte = understood(node, "cte", &["alias", "columns", "this", "key_items"])?;
    let alias = name(field(cte, "alias"))?;
    let union = understood(
        &field(cte, "this")["union"],
        "union",
        &["all", "left", "right"],
    )?;
    let seed = understood(&field(union, "left")["select"], "select", &["expressions"])?;
    let step = understood(
        &field(union, "right")["select"],
        "select",
        &["expressions", "from", "where_clause"],
    )?;
    let from = understood(field(step, "from"), "from", &["expressions"])?;
    let [relation] = list(from, "expressions") else {
        return Err(invalid());
    };
    let (constant, key, start, next) = match (
        list(cte, "columns"),
        list(cte, "key_items"),
        list(seed, "expressions"),
        list(step, "expressions"),
    ) {
        ([key], [], [start], [next]) => (None, name(key)?, start, next),
        ([id, key], [group, reduction], [value, start], [same, next]) => {
            let id = name(id)?;
            let key = name(key)?;
            let (function, [arg]) = scalar(&reduction["function"])? else {
                return Err(invalid());
            };
            if id.eq_ignore_ascii_case(&key) || !matches!(function.as_str(), "max") {
                return Err(invalid());
            }
            for (expr, expected) in [(group, &id), (same, &id), (arg, &key)] {
                column(
                    &expr["column"],
                    &vec![(expected.clone(), DuckdbType::INTEGER)],
                )?;
            }
            (Some((id, row_count(value)?)), key, start, next)
        }
        _ => return Err(invalid()),
    };
    let table = understood(&relation["table"], "table", &["name"])?;
    let add = understood(&next["add"], "add", &["left", "right"])?;
    let filter = understood(field(step, "where_clause"), "where", &["this"])?;
    let lt = understood(&field(filter, "this")["lt"], "lt", &["left", "right"])?;
    let ty = expression(start, &Input::default(), log)?.1;
    let first = row_count(start.get("cast").map_or(start, |cast| &cast["this"]))?;
    let last = first.max(row_count(field(lt, "right"))?);
    let spelling = match ty {
        DuckdbType::INTEGER => "INT",
        DuckdbType::BIGINT => "BIGINT",
        _ => return Err(invalid()),
    };
    let columns = vec![(key.clone(), ty)];
    if !flag(union, "all")
        || !name(field(table, "name"))?.eq_ignore_ascii_case(&alias)
        || row_count(field(add, "right"))? != 1
    {
        return Err(invalid());
    }
    for op in [add, lt] {
        column(&field(op, "left")["column"], &columns)?;
    }
    if let Some((id, value)) = constant {
        let sql = format!("SELECT {value} AS `{id}`, CAST({last} AS {spelling}) AS `{key}`");
        return Ok((
            alias,
            sql,
            Input {
                columns: vec![(id.clone(), DuckdbType::INTEGER), (key, ty)],
                distinct: vec![id],
                ..Input::default()
            },
        ));
    }
    let count = i64::from(last) - i64::from(first) + 1;
    let sql = format!("SELECT CAST(id + {first}L AS {spelling}) AS `{key}` FROM RANGE({count})");
    Ok((
        alias,
        sql,
        Input {
            columns,
            distinct: vec![key],
            ..Input::default()
        },
    ))
}

pub(super) fn fixture_rows(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<(String, String, Input), Refusal> {
    let _rule = log.rule(FIXTURE_RULE);
    let with = understood(node, "with", &["ctes", "recursive"])?;
    let [cte, rest @ ..] = list(with, "ctes") else {
        return Err(refused("with", "expected a literal relation".to_owned()));
    };
    for item in list(with, "ctes") {
        if let Some((kind @ ("insert" | "update" | "delete" | "merge"), payload)) =
            node_kind(&item["this"])
        {
            return Err(statement_refusal(kind, payload));
        }
    }
    if flag(with, "recursive") {
        let counter = match rest {
            [] => cte,
            [counter] => {
                let fixture = understood(cte, "cte", &["alias", "this"])?;
                rows(field(fixture, "this"), log)?;
                if name(field(fixture, "alias"))?.eq_ignore_ascii_case(&name(&counter["alias"])?) {
                    return Err(outside("with", "duplicate relation name".to_owned()));
                }
                counter
            }
            _ => return Err(outside("with", "expected one recursive counter".to_owned())),
        };
        return counter_rows(counter, log);
    }
    let cte = understood(cte, "cte", &["alias", "this", "columns"])?;
    let mut alias = name(field(cte, "alias"))?;
    let normalized = named_rows(field(cte, "this"), list(cte, "columns"))?;
    let input = normalized.as_ref().unwrap_or(field(cte, "this"));
    let (mut body, mut columns) = rows(input, log)?;
    if !rest.is_empty() {
        let mut seen = vec![alias.to_ascii_lowercase()];
        for next in rest {
            let cte = understood(next, "cte", &["alias", "this", "materialized"])?;
            let select = understood(
                &field(cte, "this")["select"],
                "select",
                &["from", "expressions"],
            )?;
            let from = understood(field(select, "from"), "from", &["expressions"])?;
            let [relation] = list(from, "expressions") else {
                return Err(outside("with", "expected one source".to_owned()));
            };
            let table = understood(&relation["table"], "table", &["name"])?;
            let next_name = name(field(cte, "alias"))?;
            if !name(field(table, "name"))?.eq_ignore_ascii_case(&alias)
                || seen.contains(&next_name.to_ascii_lowercase())
            {
                return Err(outside(
                    "with",
                    "expected distinct consecutive relations".to_owned(),
                ));
            }
            let (items, output) = project(list(select, "expressions"), Some(&columns), log)?;
            if !output.columns.iter().all(|(_, ty)| set_key(*ty)) || log.divergence_mark() > 0 {
                return Err(outside(
                    "with",
                    "expected exact scalar projections".to_owned(),
                ));
            }
            body = format!("SELECT {items} FROM ({body}) AS `{alias}`");
            columns = output;
            alias = next_name;
            seen.push(alias.to_ascii_lowercase());
        }
        return Ok((alias, body, columns));
    }
    if columns
        .records
        .iter()
        .any(|(key, _)| key.eq_ignore_ascii_case(&alias))
    {
        return Err(outside(
            "struct",
            "a record name cannot also qualify the input relation".to_owned(),
        ));
    }
    columns.distinct = distinct_keys(input, &columns);
    for (index, (name, ty)) in columns.columns.iter().enumerate() {
        if matches!(
            ty,
            DuckdbType::Varchar
                | DuckdbType::Json
                | DuckdbType::Uuid
                | DuckdbType::Interval
                | DuckdbType::Time
                | DuckdbType::Date
                | DuckdbType::Timestamp
                | DuckdbType::TimestampTz
        ) && let Some(values) = text_values(input, index)
        {
            columns.text_values.push((name.clone(), values));
        }
        if matches!(ty, DuckdbType::Double | DuckdbType::Signed { .. })
            && let Some(values) = numeric_values(input, index)
        {
            columns.numeric_values.push((name.clone(), values));
        }
        if let DuckdbType::Decimal { precision, scale } = *ty
            && let Some(values) = numeric_values(input, index)
        {
            if precision > DOUBLE_DECIMAL_DIGITS
                && scale <= DOUBLE_DECIMAL_DIGITS
                && values
                    .iter()
                    .flatten()
                    .all(|x| x.abs() < 10_f64.powi(i32::from(DOUBLE_DECIMAL_DIGITS - scale)))
            {
                columns.small_decimals.push(name.clone());
                if scale == 0
                    && values
                        .iter()
                        .flatten()
                        .all(|x| (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(x))
                {
                    columns.int_decimals.push(name.clone());
                }
            }
            columns.cast_values.push((name.clone(), values));
        }
        if matches!(ty, DuckdbType::List(_)) && stable_column(input, index) {
            columns.stable_grades.push(name.clone());
        }
    }
    Ok((alias, body, columns))
}

fn relation(
    select: &Payload,
    fixture: Option<(String, Input)>,
    log: &ProvenanceLog,
) -> Result<(String, Input), Refusal> {
    Ok(if field(select, "from").is_null() {
        (String::new(), Input::default())
    } else {
        let from = understood(field(select, "from"), "from", &["expressions"])?;
        match list(from, "expressions") {
            [relation, extra @ ..] if relation.get("table").is_some() && extra.len() <= 1 => {
                let table = understood(&relation["table"], "table", &["name", "alias"])?;
                let wanted = name(field(table, "name"))?;
                let (alias, mut columns) = fixture
                    .filter(|(alias, _)| alias.eq_ignore_ascii_case(&wanted))
                    .ok_or_else(|| {
                        outside("table", format!("{wanted} is not defined in this query"))
                    })?;
                let mut from = format!(" FROM `{alias}`");
                let visible = if field(table, "alias").is_null() {
                    alias.clone()
                } else {
                    let visible = name(field(table, "alias"))?;
                    if columns
                        .records
                        .iter()
                        .any(|(key, _)| key.eq_ignore_ascii_case(&visible))
                    {
                        return Err(outside("table", "alias shadows a record".to_owned()));
                    }
                    from.push_str(&format!(" AS `{visible}`"));
                    visible
                };
                columns.relation = Some((alias, visible.clone()));
                if let [other] = extra {
                    let binding = understood(&other["alias"], "alias", &["this", "alias"])?;
                    let qualifier = name(field(binding, "alias"))?;
                    let (sql, key, ty) =
                        source(&field(binding, "this")["function"], &columns, log)?;
                    if visible.eq_ignore_ascii_case(&qualifier)
                        || columns
                            .columns
                            .iter()
                            .any(|(k, _)| k.eq_ignore_ascii_case(&key))
                        || !columns.records.is_empty()
                    {
                        return Err(outside(
                            "from",
                            "expected distinct source and column names".to_owned(),
                        ));
                    }
                    if matches!(key.as_str(), "unnest") {
                        from.push_str(&format!(
                            " CROSS JOIN LATERAL {sql} AS `{qualifier}`(`unnest`)"
                        ));
                    } else {
                        from.push_str(&format!(" CROSS JOIN {sql} AS `{qualifier}`"));
                    }
                    columns.distinct.clear();
                    columns.generated = Some((qualifier, key.clone()));
                    columns.columns.push((key, ty));
                }
                (from, columns)
            }
            [relation] if relation["alias"]["this"].get("function").is_some() => {
                let binding = understood(
                    &relation["alias"],
                    "alias",
                    &["this", "alias", "column_aliases"],
                )?;
                let qualifier = name(field(binding, "alias"))?;
                let [key] = list(binding, "column_aliases") else {
                    return Err(outside(
                        "alias",
                        "expected a single generated column name".to_owned(),
                    ));
                };
                let key = name(key)?;
                let mut input = Input::default();
                let (sql, _, ty) = source(&field(binding, "this")["function"], &input, log)?;
                input.columns.push((key.clone(), ty));
                input.relation = Some((qualifier.clone(), qualifier.clone()));
                (format!(" FROM {sql} AS `{qualifier}`(`{key}`)"), input)
            }
            [relation]
                if relation["function"]["name"].as_str().is_some_and(|op| {
                    matches!(
                        op.to_ascii_lowercase().as_str(),
                        "range" | "generate_series" | "unnest"
                    )
                }) =>
            {
                let mut input = Input::default();
                let (sql, key, ty) = source(&relation["function"], &input, log)?;
                let from = if matches!(key.as_str(), "unnest") {
                    format!(" FROM (SELECT col AS `unnest` FROM {sql})")
                } else {
                    format!(" FROM {sql}")
                };
                input.columns.push((key, ty));
                (from, input)
            }
            [relation]
                if relation["function"]["name"].as_str().is_some_and(|op| {
                    op.eq_ignore_ascii_case("repeat") || op.eq_ignore_ascii_case("repeat_row")
                }) =>
            {
                repeated_rows(&relation["function"], log)?
            }
            [relation]
                if relation["lateral"]["ordinality"]["boolean"]["value"].as_bool()
                    == Some(true) =>
            {
                let lateral = understood(
                    &relation["lateral"],
                    "lateral",
                    &["this", "ordinality", "implicit"],
                )?;
                let (op, args) = scalar(&field(lateral, "this")["function"])?;
                let [arg] = args else {
                    return Err(outside("lateral", "expected one list".to_owned()));
                };
                if !matches!(op.as_str(), "unnest") {
                    return Err(outside(
                        "lateral",
                        "expected unnest with ordinality".to_owned(),
                    ));
                }
                let (sql, ty) = expression(arg, &Input::default(), log)?;
                let columns = vec![
                    ("unnest".to_owned(), element_type(ty)?),
                    ("ordinality".to_owned(), DuckdbType::BIGINT),
                ];
                (
                    format!(
                        " FROM (SELECT col AS `unnest`, pos + 1L AS `ordinality` FROM POSEXPLODE({sql}))"
                    ),
                    Input {
                        columns,
                        ..Input::default()
                    },
                )
            }
            [node] if rotation(node) => rotated(node, fixture)?,
            [derived] if matches!(node_kind(&derived["subquery"]["this"]), Some(("describe" | "show", payload)) if payload["target"]["select"].is_object()) => {
                describe_projection(&derived["subquery"], fixture, log)?
            }
            [derived] if derived["subquery"]["this"]["select"].is_object() => {
                let sub = understood(&derived["subquery"], "subquery", &["this"])?;
                let nested = understood(
                    &field(sub, "this")["select"],
                    "select",
                    &["from", "expressions", "order_by", "limit"],
                )?;
                let tables = understood(field(nested, "from"), "from", &["expressions"])?;
                if !matches!(list(tables,"expressions"), [table] if table.get("table").is_some() || table["subquery"]["this"]["pivot"].is_object())
                {
                    return Err(outside(
                        "subquery",
                        "expected an inline table projection".to_owned(),
                    ));
                }
                let (from, source) = relation(nested, fixture, log)?;
                let (sql, output) = project(list(nested, "expressions"), Some(&source), log)?;
                if !output.columns.iter().all(|(_, ty)| set_key(*ty)) || log.divergence_mark() > 0 {
                    return Err(outside(
                        "subquery",
                        "expected exact scalar projections".to_owned(),
                    ));
                }
                let suffix = order_and_limit(nested, &source, &output.columns, log)?;
                (
                    format!(" FROM (SELECT {sql}{from}{suffix}) AS `v`"),
                    Input {
                        columns: output.columns,
                        ..Input::default()
                    },
                )
            }
            [relation] if matches!(relation["function"]["name"].as_str(), Some(s) if s.eq_ignore_ascii_case("query_table") || s.eq_ignore_ascii_case("query")) => {
                literal_relation(&relation["function"], fixture, log)?
            }
            [relation] => match metadata_refusal(&relation["function"]) {
                Some(reason) => return Err(reason),
                None => values(&relation["subquery"], log)?,
            },
            _ => return Err(refused("from", "expected one input relation".to_owned())),
        }
    })
}

fn literal_relation(
    call: &Value,
    fixture: Option<(String, Input)>,
    log: &ProvenanceLog,
) -> Result<(String, Input), Refusal> {
    let invalid = || {
        outside(
            "query",
            "expected an inline table name or a single literal SELECT".to_owned(),
        )
    };
    let (op, [arg]) = scalar(call)? else {
        return Err(invalid());
    };
    let text = literal(arg)?;
    if matches!(op.as_str(), "query_table") {
        let (alias, input) = fixture
            .filter(|(key, _)| key.eq_ignore_ascii_case(text))
            .ok_or_else(invalid)?;
        Ok((format!(" FROM `{alias}`"), input))
    } else {
        let parsed = sqlbabel_parse::duckdb::parse(text).map_err(|_| invalid())?;
        let [statement] = parsed.statements.as_slice() else {
            return Err(invalid());
        };
        if !parsed.gaps.is_empty() || statement.tree_depth() > MAX_TREE_DEPTH {
            return Err(invalid());
        }
        let tree = serde_json::to_value(statement).map_err(|_| invalid())?;
        let nested = understood(&tree["select"], "select", &["expressions"])?;
        if !list(nested, "expressions")
            .iter()
            .all(|item| item["alias"]["this"].get("literal").is_some())
        {
            return Err(invalid());
        }
        let (body, input) = rows(&tree, log)?;
        Ok((format!(" FROM ({body}) AS `v`"), input))
    }
}

/// SHOW and DESCRIBE expose the bound projection without reading any catalog entries.
fn describe_projection(
    node: &Value,
    fixture: Option<(String, Input)>,
    log: &ProvenanceLog,
) -> Result<(String, Input), Refusal> {
    let sub = understood(node, "subquery", &["this", "alias"])?;
    let invalid = || {
        outside(
            "describe",
            "expected one aliased scalar column over an inline table".to_owned(),
        )
    };
    let (kind, payload) = node_kind(field(sub, "this")).ok_or_else(invalid)?;
    let command = understood(payload, kind, &["target", "this"])?;
    if !matches!(field(command, "this").as_str(), None | Some("")) {
        return Err(invalid());
    }
    let select = understood(
        &field(command, "target")["select"],
        "select",
        &["from", "expressions"],
    )?;
    let tables = understood(field(select, "from"), "from", &["expressions"])?;
    let [item] = list(select, "expressions") else {
        return Err(invalid());
    };
    if !matches!(list(tables,"expressions"), [table] if table.get("table").is_some()) {
        return Err(invalid());
    }
    let (_, input) = relation(select, fixture, log)?;
    let alias = understood(&item["alias"], "alias", &["this", "alias"])?;
    let label = string_literal(&name(field(alias, "alias"))?);
    let (_, ty) = column(&field(alias, "this")["column"], &input.columns)?;
    if !matches!(
        ty,
        DuckdbType::Signed { .. }
            | DuckdbType::Boolean
            | DuckdbType::Varchar
            | DuckdbType::Double
            | DuckdbType::Date
            | DuckdbType::Decimal { .. }
    ) {
        return Err(invalid());
    }
    let columns: Columns = [
        "column_name",
        "column_type",
        "null",
        "key",
        "default",
        "extra",
    ]
    .into_iter()
    .map(|key| (key.to_owned(), DuckdbType::Varchar))
    .collect();
    let visible = name(field(sub, "alias"))?;
    let sql = format!(
        " FROM (SELECT {label} AS `column_name`, '{}' AS `column_type`, 'YES' AS `null`, CAST(NULL AS STRING) AS `key`, CAST(NULL AS STRING) AS `default`, CAST(NULL AS STRING) AS `extra`) AS `{visible}`",
        ty.name()
    );
    Ok((
        sql,
        Input {
            columns,
            ..Input::default()
        },
    ))
}

fn metadata_refusal(call: &Value) -> Option<Refusal> {
    let op = call["name"].as_str()?.to_ascii_lowercase();
    let reason = match op.as_str() {
        "read_json_objects" | "read_ndjson_objects" => {
            "read_files parses fields rather than preserving each raw JSON object"
        }
        "sniff_csv"
        | "glob"
        | "read_duckdb"
        | "parquet_bloom_probe"
        | "parquet_file_metadata"
        | "parquet_full_metadata"
        | "parquet_kv_metadata"
        | "parquet_metadata"
        | "parquet_schema" => {
            "Databricks cannot inspect local files on the machine running the conversion"
        }
        "enable_logging" | "disable_logging" | "truncate_duckdb_logs" | "duckdb_logs_parsed" => {
            "the logging configuration and log entries belong to the DuckDB session"
        }
        "checkpoint" | "force_checkpoint" => "only DuckDB can checkpoint its database files",
        "check_peg_parser" | "sql_tokenize" => "these results require the DuckDB parser",
        "which_secret" => "secret selection depends on the local DuckDB configuration",
        "icu_calendar_names" => "Databricks cannot enumerate DuckDB's ICU calendars",
        "pg_timezone_names" => {
            "Databricks cannot enumerate DuckDB's time zones and current offsets"
        }
        "pragma_storage_info" => "Databricks cannot inspect DuckDB storage segments",
        "pragma_table_info" => {
            "Databricks cannot inspect DuckDB's local table schema and column identifiers"
        }
        "pragma_collations" => "Databricks cannot enumerate DuckDB's installed collations",
        "pragma_platform" | "pragma_version" => "Databricks cannot report the DuckDB build",
        "pragma_database_size" => "Databricks cannot inspect the size of attached DuckDB databases",
        "duckdb_available_metrics"
        | "duckdb_columns"
        | "duckdb_connection_count"
        | "duckdb_constraints"
        | "duckdb_coordinate_systems"
        | "duckdb_databases"
        | "duckdb_dependencies"
        | "duckdb_extension_repositories"
        | "duckdb_extensions"
        | "duckdb_external_file_cache"
        | "duckdb_functions"
        | "duckdb_grammar_extensions"
        | "duckdb_indexes"
        | "duckdb_keywords"
        | "duckdb_log_contexts"
        | "duckdb_logs"
        | "duckdb_memory"
        | "duckdb_optimizers"
        | "duckdb_prepared_statements"
        | "duckdb_profiling_settings"
        | "duckdb_schemas"
        | "duckdb_secret_type_parameters"
        | "duckdb_secret_types"
        | "duckdb_secrets"
        | "duckdb_sequences"
        | "duckdb_settings"
        | "duckdb_tables"
        | "duckdb_temporary_files"
        | "duckdb_triggers"
        | "duckdb_types"
        | "duckdb_variables"
        | "duckdb_views" => "Databricks cannot inspect DuckDB's local catalog or engine state",
        _ => return None,
    };
    Some(refused_function(&op, format!("{op}: {reason}")))
}

fn repeated_rows(call: &Value, log: &ProvenanceLog) -> Result<(String, Input), Refusal> {
    let (op, args) = scalar(call)?;
    let (values, count) = match (op.as_str(), args) {
        ("repeat", [value, count]) => (std::slice::from_ref(value), row_count(count)?),
        ("repeat_row", [values @ .., last]) if !values.is_empty() => {
            let arg = understood(
                &last["named_argument"],
                "named_argument",
                &["name", "value", "separator"],
            )?;
            if !name(field(arg, "name"))?.eq_ignore_ascii_case("num_rows") {
                return Err(outside("repeat_row", "expected num_rows".to_owned()));
            }
            (values, row_count(field(arg, "value"))?)
        }
        _ => {
            return Err(refused(
                "from",
                "expected a literal repeat or repeat_row source".to_owned(),
            ));
        }
    };
    let mut input = Input::default();
    let mut fields: Vec<String> = Vec::new();
    for (index, value) in values.iter().enumerate() {
        let text = &value["literal"];
        let alias = if matches!(op.as_str(), "repeat") {
            let label = text["value"].as_str().unwrap_or_default();
            if !matches!(text["literal_type"].as_str(), Some("string"))
                || label.is_empty()
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                return Err(outside(
                    "repeat",
                    "expected a simple text column label".to_owned(),
                ));
            }
            label.to_owned()
        } else {
            format!("column{index}")
        };
        if !matches!(text["literal_type"].as_str(), Some("string" | "number")) {
            return Err(outside(
                "repeat_row",
                "expected text or numeric literals".to_owned(),
            ));
        }
        let (sql, ty) = expression(value, &Input::default(), log)?;
        fields.push(format!("{sql} AS `{alias}`"));
        input.columns.push((alias, ty));
    }
    Ok((
        format!(" FROM (SELECT {} FROM RANGE({count}))", fields.join(", ")),
        input,
    ))
}

pub(super) fn order_term(alias: &str, descending: bool, first: bool) -> String {
    let direction = if descending { "DESC" } else { "ASC" };
    let nulls = if first { "FIRST" } else { "LAST" };
    format!("{alias} {direction} NULLS {nulls}")
}

/// Multiple DuckDB generators zip their rows rather than forming a Cartesian product.
fn generator(
    value: &Value,
    items: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    let Some(call) = value.get("function") else {
        return Ok(None);
    };
    let op = call["name"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(
        op.as_str(),
        "unnest" | "generate_subscripts" | "regexp_split_to_table"
    ) {
        return Ok(None);
    }
    let _rule = log.rule(LIST_RULE);
    let (_, args) = scalar(call)?;
    let invalid = || {
        outside(
            "generator",
            "expected one list generator alongside plain columns".to_owned(),
        )
    };
    if items
        .iter()
        .filter(|item| item.get("column").is_none())
        .count()
        != 1
    {
        return Err(invalid());
    }
    let (sql, ty) = expression(args.first().ok_or_else(invalid)?, input, log)?;
    if matches!(op.as_str(), "regexp_split_to_table") {
        let [_, pattern] = args else {
            return Err(invalid());
        };
        let text = pattern["literal"]["value"].as_str().ok_or_else(invalid)?;
        let class = text.strip_prefix('[').and_then(|s| s.strip_suffix(']'));
        let chars = class.unwrap_or(text);
        if ty != DuckdbType::Varchar
            || !matches!(pattern["literal"]["literal_type"].as_str(), Some("string"))
            || chars.is_empty()
            || (class.is_none() && chars.len() != 1)
            || !chars
                .trim_end_matches('-')
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b',' | b' ' | b':' | b';' | b'_'))
        {
            return Err(invalid());
        }
        return Ok(Some((
            format!("EXPLODE(SPLIT({sql}, '{text}', -1))"),
            DuckdbType::Varchar,
        )));
    }
    let element = element_type(ty)?;
    match (op.as_str(), args) {
        ("unnest", [_]) => Ok(Some((format!("EXPLODE({sql})"), element))),
        ("generate_subscripts", [_, dim])
            if dim["literal"]["literal_type"].as_str() == Some("number")
                && dim["literal"]["value"].as_str() == Some("1") =>
        {
            Ok(Some((
                format!("EXPLODE(TRANSFORM({sql}, (x, i) -> i + 1L))"),
                DuckdbType::BIGINT,
            )))
        }
        _ => Err(invalid()),
    }
}

fn modified_star(node: &Value, input: &Input) -> Result<Vec<Value>, Refusal> {
    let star = understood(node, "star", &["table", "except", "replace", "rename"])?;
    let invalid = || {
        outside(
            "star",
            "expected distinct modifications of visible input columns".to_owned(),
        )
    };
    if input.generated.is_some() || !input.infinite.is_empty() {
        return Err(invalid());
    }
    if !field(star, "table").is_null() {
        let table = name(field(star, "table"))?;
        if !input
            .relation
            .as_ref()
            .is_some_and(|(_, alias)| alias.eq_ignore_ascii_case(&table))
        {
            return Err(invalid());
        }
    }
    let read = |key: &str| json!({"column":{"name":{"name":key}}});
    let mut items = input
        .columns
        .iter()
        .map(|(key, _)| Some(read(key)))
        .collect::<Vec<_>>();
    let mut changed: Vec<usize> = Vec::new();
    let mut position = |id: &Value| {
        let key = name(id)?;
        let index = input
            .columns
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(&key))
            .ok_or_else(invalid)?;
        if changed.contains(&index) {
            return Err(invalid());
        }
        changed.push(index);
        Ok(index)
    };
    for key in list(star, "except") {
        items[position(key)?] = None;
    }
    for replacement in list(star, "replace") {
        let fields = understood(replacement, "alias", &["this", "alias"])?;
        let index = position(field(fields, "alias"))?;
        items[index] = Some(json!({"alias":replacement}));
    }
    for pair in list(star, "rename") {
        let Some([old, new]) = pair.as_array().map(Vec::as_slice) else {
            return Err(invalid());
        };
        let index = position(old)?;
        items[index] = Some(json!({"alias":{"this":read(&input.columns[index].0),"alias":new}}));
    }
    let result = items.into_iter().flatten().collect::<Vec<_>>();
    if result.is_empty() {
        return Err(invalid());
    }
    Ok(result)
}

pub(super) fn project(
    items: &[Value],
    source: Option<&Input>,
    log: &ProvenanceLog,
) -> Result<(String, Input), Refusal> {
    let empty = Input::default();
    let input = source.unwrap_or(&empty);
    let mut output = Input::default();
    let mut fields: Vec<String> = Vec::new();
    for item in items {
        let (alias, value) = match node_kind(item) {
            Some(("alias", payload)) => {
                let alias = understood(payload, "alias", &["alias", "this"])?;
                (name(field(alias, "alias"))?, field(alias, "this"))
            }
            Some(("column", payload)) if input.generated.is_some() => {
                (name(&payload["name"])?, item)
            }
            Some(("column", payload)) => (bound_column(payload, input)?.0, item),
            Some(("star", payload)) if items.len() == 1 && !input.columns.is_empty() => {
                understood(payload, "star", &[])?;
                return Ok(("*".to_owned(), input.clone()));
            }
            _ => {
                return Err(refused(
                    "alias",
                    "give each computed result an alias".to_owned(),
                ));
            }
        };
        let (sql, ty) = if source.is_some()
            && let Some(result) = generator(value, items, input, log)?
        {
            result
        } else if items.len() == 1
            && let Ok((op, [arg])) = scalar(&value["function"])
            && matches!(op.as_str(), "alias")
        {
            column(&arg["column"], &input.columns)?;
            (format!("'{alias}'"), DuckdbType::Varchar)
        } else if let Some(record) = record_projection(value, input, log)? {
            if !record.fields.is_empty() {
                output.records.push((alias.clone(), record.fields));
            }
            (record.sql, record.ty)
        } else if source.is_some()
            && value["function"]["name"].as_str().is_some_and(|name| {
                matches!(name.to_ascii_lowercase().as_str(), "sin" | "cbrt" | "log2")
            })
        {
            (
                rounded_result(&value["function"], input, log, fields.len())?,
                DuckdbType::Double,
            )
        } else if let Some(source) = source
            && let Some((op @ ("add" | "sub" | "mul"), binary)) = node_kind(value)
            && let Ok((key, _)) = column(&binary["left"]["column"], &output.columns)
            && !input
                .columns
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case(&key))
            && let Some(index) = output.columns.iter().position(|(k, _)| *k == key)
            && let Some(original) = items[index]["alias"]["this"].get("column")
        {
            let mut rewritten = value.clone();
            rewritten[op]["left"]["column"] = original.clone();
            expression(&rewritten, source, log)?
        } else if let Some(source) = source {
            projection(value, source, log)?
        } else if let Some(ty) = infinite_literal(value)? {
            output.infinite.push(alias.clone());
            ("NULL".to_owned(), ty)
        } else {
            expression(value, input, log)?
        };
        if ty == DuckdbType::Null
            || output
                .columns
                .iter()
                .any(|(other, _)| other.eq_ignore_ascii_case(&alias))
        {
            return Err(outside(
                "select",
                "expected distinct names and typed output columns".to_owned(),
            ));
        }
        fields.push(format!("{sql} AS `{alias}`"));
        output.columns.push((alias, ty));
    }
    Ok((fields.join(", "), output))
}

fn rows(node: &Value, log: &ProvenanceLog) -> Result<(String, Input), Refusal> {
    if let Some(union) = node.get("union") {
        let fields = understood(union, "union", &["left", "right", "all"])?;
        let (left, columns) = rows(field(fields, "left"), log)?;
        let (right, other) = rows(field(fields, "right"), log)?;
        if !flag(fields, "all") || columns != other {
            return Err(outside(
                "union",
                "expected UNION ALL with equal column types and names".to_owned(),
            ));
        }
        return Ok((format!("{left} UNION ALL {right}"), columns));
    }
    let select = understood(&node["select"], "select", &["expressions"])?;
    let (items, columns) = project(list(select, "expressions"), None, log)?;
    Ok((format!("SELECT {items}"), columns))
}

fn values(node: &Value, log: &ProvenanceLog) -> Result<(String, Input), Refusal> {
    let subquery = understood(node, "subquery", &["this", "alias", "column_aliases"])?;
    if let Some((kind @ ("describe" | "show"), payload)) = node_kind(field(subquery, "this")) {
        return Err(statement_refusal(kind, payload));
    }
    let values = understood(
        &field(subquery, "this")["values"],
        "values",
        &["expressions"],
    )?;
    let aliases = list(subquery, "column_aliases");
    let mut columns = Columns::new();
    let mut rows: Vec<String> = Vec::new();
    for row in list(values, "expressions") {
        let fields = understood(row, "row", &["expressions"])?;
        let mut cells: Vec<String> = Vec::new();
        for (i, cell) in list(fields, "expressions").iter().enumerate() {
            let (sql, ty) = expression(cell, &Input::default(), log)?;
            if rows.is_empty() {
                let alias = aliases
                    .get(i)
                    .map(name)
                    .transpose()?
                    .unwrap_or_else(|| format!("col{i}"));
                if columns
                    .iter()
                    .any(|(other, _)| other.eq_ignore_ascii_case(&alias))
                    || ty == DuckdbType::Null
                {
                    return Err(outside(
                        "values",
                        "expected unique names and a typed first row".to_owned(),
                    ));
                }
                columns.push((alias, ty));
            }
            if ty != DuckdbType::Null && columns.get(i).map(|c| c.1) != Some(ty) {
                return Err(outside("values", "mixed VALUES types".to_owned()));
            }
            cells.push(sql);
        }
        if cells.len() != columns.len() || (!aliases.is_empty() && aliases.len() != columns.len()) {
            return Err(outside(
                "values",
                "VALUES rows and aliases need equal widths".to_owned(),
            ));
        }
        rows.push(format!("({})", cells.join(", ")));
    }
    let names = columns
        .iter()
        .map(|(alias, _)| format!("`{alias}`"))
        .collect::<Vec<_>>()
        .join(", ");
    Ok((
        format!(" FROM VALUES {} AS `v` ({names})", rows.join(", ")),
        Input {
            columns,
            ..Input::default()
        },
    ))
}
