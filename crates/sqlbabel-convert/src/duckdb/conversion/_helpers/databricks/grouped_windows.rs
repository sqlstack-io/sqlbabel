//! Compute the filter beside the windows before binding any projected aliases.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::aggregates::{
    bounded_count, key, projection, qualify,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, name,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::query::{bind_input, order_term};
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::recognition::same;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::constants::{AGGREGATE_RULE, WINDOW_RULE};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "qualify",
        "expected a bounded window over the projected grouping keys".to_owned(),
    )
}

fn count(node: &Value) -> Result<bool, Refusal> {
    matches_formula(node, "CAST(count(*) AS DECIMAL(18,0))")
}

/// Bound SUM by both its ten extra digits and the final cast.
fn reduction(node: &Value, input: &Input) -> Result<(String, DuckdbType), Refusal> {
    let cast = understood(&node["cast"], "cast", &["this", "to"])?;
    let ty = target_type(field(cast, "to"))?;
    if count(node)? {
        return Ok(("CAST(COUNT(*) AS DECIMAL(18,0))".to_owned(), ty));
    }
    let (op, [arg]) = scalar(&field(cast, "this")["function"])? else {
        return Err(invalid());
    };
    let (
        column,
        DuckdbType::Decimal {
            precision,
            scale: 0,
        },
    ) = bound_column(&arg["column"], input)?
    else {
        return Err(invalid());
    };
    let DuckdbType::Decimal {
        precision: digits,
        scale: 0,
    } = ty
    else {
        return Err(invalid());
    };
    if !matches!(op.as_str(), "sum")
        || !bounded_count(input, digits.saturating_sub(precision).min(10))
    {
        return Err(invalid());
    }
    Ok((format!("CAST(SUM(`{column}`) AS DECIMAL({digits},0))"), ty))
}

/// Databricks needs the grouped reductions materialized before combining different window partitions.
#[derive(Default)]
struct Groups {
    keys: Vec<String>,
    metrics: Vec<String>,
}

impl Groups {
    fn metric(&mut self, sql: String) -> String {
        let index = self
            .metrics
            .iter()
            .position(|x| x == &sql)
            .unwrap_or_else(|| {
                self.metrics.push(sql);
                self.metrics.len() - 1
            });
        format!("`__metric{index}`")
    }

    fn source(&self, from: String, suffix: &str) -> String {
        if self.keys.is_empty() {
            return from;
        }
        let mut terms = self.keys.clone();
        terms.extend(
            self.metrics
                .iter()
                .enumerate()
                .map(|(i, x)| format!("{x} AS `__metric{i}`")),
        );
        format!(
            " FROM (SELECT {}{from}{suffix}) AS `grouped`",
            terms.join(", ")
        )
    }

    fn window(&mut self, node: &Value, input: &Input) -> Result<(String, DuckdbType), Refusal> {
        let (value, ty) = if let Some(cast) = node.get("cast") {
            understood(cast, "cast", &["this", "to"])?;
            (&cast["this"], Some(target_type(&cast["to"])?))
        } else {
            (node, None)
        };
        let fields = understood(
            &value["window_function"],
            "window_function",
            &["this", "over"],
        )?;
        let (op, args) = scalar(&field(fields, "this")["function"])?;
        let over = understood(field(fields, "over"), "over", &["partition_by", "order_by"])?;
        let mut parts: Vec<String> = Vec::new();
        for column in list(over, "partition_by") {
            let column = key(column, input)?;
            if !self.keys.contains(&column) {
                return Err(invalid());
            }
            parts.push(column);
        }
        let mut spec = String::new();
        if !parts.is_empty() {
            spec = format!("PARTITION BY {}", parts.join(", "));
        }
        match (op.as_str(), args, list(over, "order_by"), ty) {
            (
                "rank",
                [],
                [term],
                Some(
                    target @ DuckdbType::Decimal {
                        precision,
                        scale: 0,
                    },
                ),
            ) if bounded_count(input, precision) => {
                let term = understood(term, "order_by", &["this", "desc", "nulls_first"])?;
                let (metric, _) = reduction(field(term, "this"), input)?;
                let order = order_term(
                    &self.metric(metric),
                    flag(term, "desc"),
                    flag(term, "nulls_first"),
                );
                if !spec.is_empty() {
                    spec.push(' ');
                }
                Ok((
                    format!("CAST(RANK() OVER ({spec}ORDER BY {order}) AS DECIMAL({precision},0))"),
                    target,
                ))
            }
            (
                "sum",
                [arg],
                [],
                Some(
                    target @ DuckdbType::Decimal {
                        precision,
                        scale: 0,
                    },
                ),
            ) if count(arg)? && bounded_count(input, precision) => Ok((
                format!(
                    "CAST(SUM({}) OVER ({spec}) AS DECIMAL({precision},0))",
                    self.metric(reduction(arg, input)?.0)
                ),
                target,
            )),
            ("max", [arg], [], None) => {
                let (metric, target) = reduction(arg, input)?;
                Ok((
                    format!("MAX({}) OVER ({spec})", self.metric(metric)),
                    target,
                ))
            }
            _ => Err(invalid()),
        }
    }
}

fn projected(node: &Value, items: &[Value]) -> Result<String, Refusal> {
    let item = items
        .iter()
        .find(|item| same(&item["alias"]["this"], node))
        .ok_or_else(invalid)?;
    Ok(format!("`{}`", name(&item["alias"]["alias"])?))
}

/// Resolve both sides against the already computed SELECT list, outside the window stage.
fn majority(node: &Value, items: &[Value]) -> Result<String, Refusal> {
    let condition = &node["paren"]["this"]["or"];
    let gt = &condition["left"]["paren"]["this"]["gt"];
    let total = &gt["right"];
    let n = &condition["right"]["paren"]["this"]["eq"]["left"];
    let mut shape = node.clone();
    if !count(n)? || total["cast"]["this"].get("window_function").is_none() {
        return Err(invalid());
    }
    shape["paren"]["this"]["or"]["left"]["paren"]["this"]["gt"]["right"] =
        serde_json::json!({"literal":{"literal_type":"number","value":"0"}});
    if !matches_formula(
        &shape,
        "((CAST((CAST(CAST(count(*) AS DECIMAL(18,0)) AS DECIMAL(38,0)) * CAST(2 AS DECIMAL(38,0))) AS DECIMAL(19,0)) > 0) OR (CAST(count(*) AS DECIMAL(18,0)) = CAST(1 AS DECIMAL(1,0))))",
    )? {
        return Err(invalid());
    }
    let count = projected(n, items)?;
    let total = projected(total, items)?;
    Ok(format!("{count} * 2 > {total} OR {count} = 1"))
}

impl Groups {
    fn predicate(
        &mut self,
        node: &Value,
        input: &Input,
        log: &ProvenanceLog,
    ) -> Result<String, Refusal> {
        let inner = understood(&node["paren"], "paren", &["this"])?;
        let (kind, test) = node_kind(field(inner, "this")).ok_or_else(invalid)?;
        understood(test, kind, &["left", "right"])?;
        let left = &test["left"];
        let right = &test["right"];
        let op = match kind {
            "eq" => "=",
            "gte" => ">=",
            _ => return Err(invalid()),
        };
        let sql = if count(left)? {
            "COUNT(*)".to_owned()
        } else {
            self.window(left, input)?.0
        };
        if right["cast"]["this"].get("literal").is_none() {
            return Err(invalid());
        }
        let (bound, DuckdbType::Decimal { scale: 0, .. }) = expression(right, input, log)? else {
            return Err(invalid());
        };
        Ok(format!("{sql} {op} {bound}"))
    }
}

pub(super) fn filtered_windows(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<Option<(String, Columns)>, Refusal> {
    if node["qualify"].is_null()
        || !node["expressions"].as_array().is_some_and(|items| {
            items
                .iter()
                .any(|x| x["alias"]["this"].is_object() && x["alias"]["this"]["column"].is_null())
        })
    {
        return Ok(None);
    }
    let select = understood(
        node,
        "select",
        &[
            "expressions",
            "with",
            "from",
            "group_by",
            "having",
            "qualify",
            "order_by",
        ],
    )?;
    let (prefix, from, input) = bind_input(select, log)?;
    if !bounded_count(&input, 9)
        || !input.columns.iter().all(|(_, ty)| {
            matches!(
                ty,
                DuckdbType::Varchar | DuckdbType::Decimal { scale: 0, .. }
            )
        })
    {
        return Err(invalid());
    }
    let _rule = log.rule(WINDOW_RULE);
    let mut groups = Groups::default();
    if input.grouped {
        let _aggregate = log.rule(AGGREGATE_RULE);
        let group = understood(&node["group_by"], "group_by", &["expressions"])?;
        for term in list(group, "expressions") {
            if term.get("column").is_none() {
                return Err(invalid());
            }
            let column = key(term, &input)?;
            if column.to_ascii_lowercase().starts_with("`__metric") || groups.keys.contains(&column)
            {
                return Err(invalid());
            }
            groups.keys.push(column);
        }
        if groups.keys.is_empty() {
            return Err(invalid());
        }
    }
    let mut columns = Columns::new();
    let mut fields: Vec<String> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    let mut projected_window = false;
    for item in list(select, "expressions") {
        let alias = understood(&item["alias"], "alias", &["this", "alias"])?;
        let id = name(field(alias, "alias"))?;
        if id.eq_ignore_ascii_case("__keep")
            || columns
                .iter()
                .any(|(other, _)| id.eq_ignore_ascii_case(other))
        {
            return Err(invalid());
        }
        let value = field(alias, "this");
        let (sql, ty) = if let Some(col) = value.get("column") {
            let (source, ty) = bound_column(col, &input)?;
            if source != id || input.grouped && !groups.keys.contains(&key(value, &input)?) {
                return Err(invalid());
            }
            keys.push(id.clone());
            (format!("`{id}`"), ty)
        } else if !input.grouped {
            if value["cast"]["this"].get("window_function").is_some() {
                projected_window = true;
            } else if value["paren"]["this"]["neg"]["this"]
                .get("column")
                .is_none()
            {
                return Err(invalid());
            }
            projection(value, &input, log)?
        } else if count(value)? {
            let (sql, ty) = reduction(value, &input)?;
            (groups.metric(sql), ty)
        } else {
            projected_window = true;
            groups.window(value, &input)?
        };
        fields.push(format!("{sql} AS `{id}`"));
        columns.push((id, ty));
    }
    let test = &node["qualify"]["this"]["paren"]["this"]["eq"]["left"];
    if !projected_window && test["cast"]["this"].get("window_function").is_none() {
        return Err(invalid());
    }
    let (suffix, extra, filter) = groups.clauses(node, &input, log)?;
    let from = groups.source(from, &suffix);
    fields.extend(extra);
    if log.divergence_mark() > 0 {
        return Err(invalid());
    }
    let output = columns
        .iter()
        .map(|(k, _)| format!("`{k}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let order = output_order(node, &input, &keys)?;
    let sql = format!(
        "{prefix}SELECT {output} FROM (SELECT {}{from}) AS `ranked` WHERE {filter}{order}",
        fields.join(", ")
    );
    Ok(Some((sql, columns)))
}

impl Groups {
    fn clauses(
        &mut self,
        node: &Value,
        input: &Input,
        log: &ProvenanceLog,
    ) -> Result<(String, Option<String>, String), Refusal> {
        let clause = understood(&node["qualify"], "qualify", &["this"])?;
        let test = field(clause, "this");
        let mut suffix = String::new();
        let filter = if input.grouped {
            suffix = format!(" GROUP BY {}", self.keys.join(", "));
            if !node["having"].is_null() {
                let having = understood(&node["having"], "having", &["this"])?;
                let test = field(having, "this");
                if !count(&test["paren"]["this"]["gte"]["left"])? {
                    return Err(invalid());
                }
                suffix.push_str(&format!(" HAVING {}", self.predicate(test, input, log)?));
            }
            if test["paren"]["this"].get("or").is_some() {
                return Ok((
                    suffix,
                    None,
                    majority(test, node["expressions"].as_array().ok_or_else(invalid)?)?,
                ));
            }
            if count(&test["paren"]["this"]["eq"]["left"])?
                || count(&test["paren"]["this"]["gte"]["left"])?
            {
                return Err(invalid());
            }
            self.predicate(test, input, log)?
        } else if node["having"].is_null()
            && test["paren"]["this"]["eq"]["left"]["column"]["table"].is_object()
            && test["paren"]["this"]["eq"]["right"]["cast"]["this"]
                .get("literal")
                .is_some()
        {
            expression(test, input, log)?.0
        } else if node["having"].is_null() {
            qualify(test, input, log)?
        } else {
            return Err(invalid());
        };
        Ok((
            suffix,
            Some(format!("{filter} AS `__keep`")),
            "`__keep`".to_owned(),
        ))
    }
}

fn output_order(node: &Value, input: &Input, keys: &[String]) -> Result<String, Refusal> {
    let mut order: Vec<String> = Vec::new();
    if !node["order_by"].is_null() {
        let terms = understood(&node["order_by"], "order_by", &["expressions"])?;
        for term in list(terms, "expressions") {
            let term = understood(term, "order_by", &["this", "desc", "nulls_first"])?;
            let (id, _) = bound_column(&field(term, "this")["column"], input)?;
            if !keys.contains(&id) {
                return Err(invalid());
            }
            order.push(order_term(
                &format!("`{id}`"),
                flag(term, "desc"),
                flag(term, "nulls_first"),
            ));
        }
    }
    Ok(if order.is_empty() {
        String::new()
    } else {
        format!(" ORDER BY {}", order.join(", "))
    })
}
