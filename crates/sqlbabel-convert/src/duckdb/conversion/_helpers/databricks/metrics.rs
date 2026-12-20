//! Aggregate a closed projection without creating a table in the target session.

use regex::Regex;
use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    name, string_literal, typed_text,
};
use crate::duckdb::conversion::_helpers::databricks::fixtures::positional_rows;
use crate::duckdb::conversion::_helpers::databricks::inline_text::mapped;
use crate::duckdb::conversion::_helpers::databricks::metric_statistics::statistical_metric;
use crate::duckdb::conversion::_helpers::databricks::moments::{formula, matches_formula, same};
use crate::duckdb::conversion::_helpers::databricks::query::fixture_rows;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::casts::decimal_text_value;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{field, flag, list, outside, understood};
use crate::duckdb::conversion::constants::{
    AGGREGATE_RULE, METRIC_PATTERN_BYTES, METRIC_REPEAT_LIMIT,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "select",
        "expected a closed aggregate over the same literal relation".to_owned(),
    )
}

pub(crate) fn metric(
    node: &Value,
    setup: Option<&Value>,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let select = understood(node, "select", &["with", "expressions"])?;
    if node["with"]["recursive"] == true {
        return Err(invalid());
    }
    let (Some([cte]), [item]) = (
        node["with"]["ctes"].as_array().map(Vec::as_slice),
        list(select, "expressions"),
    ) else {
        return Err(invalid());
    };
    let alias = understood(&item["alias"], "alias", &["alias", "this"])?;
    let result = name(field(alias, "alias"))?;
    let original = field(alias, "this");
    let source = name(&cte["alias"])?;
    let relation = if let Some(setup) = setup {
        let create = understood(setup, "create_table", &["temporary", "name", "as_select"])?;
        let table = understood(field(create, "name"), "table", &["name"])?;
        let key = name(field(table, "name"))?;
        if !flag(create, "temporary")
            || key.eq_ignore_ascii_case(&source)
            || !same(field(create, "as_select"), &cte["this"])
        {
            return Err(invalid());
        }
        key
    } else {
        source
    };
    let _rule = log.rule(AGGREGATE_RULE);
    let (alias, rows, input) = fixture_rows(field(select, "with"), log)?;
    let normalized = positional_rows(&cte["this"])?;
    if !literal_rows(normalized.as_ref().unwrap_or(&cte["this"]), &input.columns) {
        return Err(invalid());
    }
    if let Some((sql, output)) = statistical_metric(original, &relation, &alias, &input)? {
        return Ok((
            format!("WITH `{alias}` AS ({rows}) SELECT {sql} AS `{result}`"),
            vec![(result, output)],
        ));
    }
    let mut sub = original.clone();
    let inner = sub
        .pointer_mut("/subquery/this/select")
        .ok_or_else(invalid)?;
    let projection =
        &inner["from"]["expressions"][0]["subquery"]["this"]["select"]["expressions"][0];
    let key = name(&projection["alias"]["alias"])?;
    let slot = inner.pointer_mut("/expressions/0").ok_or_else(invalid)?;
    let aggregate = std::mem::replace(slot, formula("0")?);
    let expected = format!(
        r#"(SELECT 0 FROM (SELECT "{relation}"."{key}" AS "{key}" FROM "{relation}") AS metric_input(v))"#
    );
    if !matches_formula(&sub, &expected)? {
        return Err(invalid());
    }
    let (_, ty) = input
        .columns
        .iter()
        .find(|(k, _)| k == &key)
        .ok_or_else(invalid)?;
    let (sql, output) = measure(aggregate, (&key, *ty), &input)?;
    Ok((
        format!("WITH `{alias}` AS ({rows}) SELECT {sql} AS `{result}` FROM `{alias}`"),
        vec![(result, output)],
    ))
}

/// CTAS evaluates even discarded columns. Never drop a computation or a failing cast.
fn literal_rows(node: &Value, columns: &Columns) -> bool {
    if let Some(union) = node.get("union") {
        return literal_rows(&union["left"], columns) && literal_rows(&union["right"], columns);
    }
    for (index, (_, ty)) in columns.iter().enumerate() {
        let cell = &node["select"]["expressions"][index]["alias"]["this"];
        let value = cell.get("cast").map_or(cell, |cast| &cast["this"]);
        if value.get("null").is_some() {
            continue;
        }
        let literal = value.get("neg").map_or(value, |neg| &neg["this"]);
        let text = literal["literal"]["value"].as_str().unwrap_or_default();
        let valid = match ty {
            DuckdbType::Boolean => value.get("boolean").is_some(),
            DuckdbType::Varchar => {
                matches!(value["literal"]["literal_type"].as_str(), Some("string"))
            }
            DuckdbType::Date => typed_text(text, *ty).is_some(),
            DuckdbType::Decimal { precision, scale } => {
                matches!(literal["literal"]["literal_type"].as_str(), Some("number"))
                    && decimal_text_value(text, *scale)
                        .is_some_and(|n| n.unsigned_abs() < 10_u128.pow(u32::from(*precision)))
            }
            _ => false,
        };
        if !valid {
            return false;
        }
    }
    true
}

fn condition(node: &mut Value) -> Option<&mut Value> {
    if node.get("case").is_some() {
        return node.pointer_mut("/case/whens/0/0");
    }
    match node {
        Value::Object(fields) => fields.values_mut().find_map(condition),
        Value::Array(items) => items.iter_mut().find_map(condition),
        _ => None,
    }
}

fn measure(
    mut aggregate: Value,
    (key, ty): (&str, DuckdbType),
    input: &DatabricksInput,
) -> Result<(String, DuckdbType), Refusal> {
    let count = DuckdbType::Decimal {
        precision: 18,
        scale: 0,
    };
    if condition(&mut aggregate).is_none() {
        for expr in [
            "COUNT(*)",
            "COUNT(DISTINCT v)",
            "MIN(length(v))",
            "MAX(length(v))",
        ] {
            if expr.contains("length") && ty != DuckdbType::Varchar {
                continue;
            }
            let template = format!("CAST({expr} AS DECIMAL(18,0))");
            if matches_formula(&aggregate, &template)? {
                return Ok((template.replace('v', &format!("`{key}`")), count));
            }
        }
        if ty
            == (DuckdbType::Decimal {
                precision: 12,
                scale: 2,
            })
        {
            for (op, precision) in [("MIN", 12), ("MAX", 12), ("sum", 24)] {
                let template = format!("CAST({op}(v) AS DECIMAL({precision},2))");
                if matches_formula(&aggregate, &template)? {
                    return Ok((
                        template.replace('v', &format!("`{key}`")),
                        DuckdbType::Decimal {
                            precision,
                            scale: 2,
                        },
                    ));
                }
            }
        }
        return Err(invalid());
    }
    let slot = condition(&mut aggregate).ok_or_else(invalid)?;
    let predicate = std::mem::replace(slot, formula("TRUE")?);
    let test = predicate_sql(&predicate, (key, ty), input)?;
    let hits = format!("COUNT(CASE WHEN {test} THEN 1 END)");
    let source = "COUNT(CASE WHEN TRUE THEN 1 END)";
    if matches_formula(&aggregate, &format!("CAST({source} AS DECIMAL(18,0))"))? {
        return Ok((format!("CAST({hits} AS DECIMAL(18,0))"), count));
    }
    if matches_formula(
        &aggregate,
        &format!("CAST({source} / NULLIF(COUNT(*), 0) * 100 AS DOUBLE)"),
    )? {
        return Ok((
            format!("CAST({hits} AS DOUBLE) / NULLIF(COUNT(*), 0) * 100"),
            DuckdbType::Double,
        ));
    }
    for (factor, step, cast, output) in [
        (
            100000000000_i64,
            "0.000000001",
            "DOUBLE",
            DuckdbType::Double,
        ),
        (
            1000000,
            "0.0001",
            "DECIMAL(22,6)",
            DuckdbType::Decimal {
                precision: 22,
                scale: 6,
            },
        ),
        (
            1000000,
            "0.0001",
            "DECIMAL(27,6)",
            DuckdbType::Decimal {
                precision: 27,
                scale: 6,
            },
        ),
    ] {
        let rounded = format!(
            "CAST(CAST(((CAST({source} AS HUGEINT) * {factor} + COUNT(*) // 2) // NULLIF(COUNT(*), 0)) AS DECIMAL(12,0)) * {step} AS {cast})"
        );
        if matches_formula(&aggregate, &rounded)? {
            return Ok((
                format!(
                    "CAST(CAST((CAST({hits} AS DECIMAL(20,0)) * {factor} + (COUNT(*) DIV 2)) DIV NULLIF(COUNT(*), 0) AS DECIMAL(12,0)) * {step} AS {cast})"
                ),
                output,
            ));
        }
    }
    Err(invalid())
}

fn predicate_sql(
    node: &Value,
    (key, ty): (&str, DuckdbType),
    input: &DatabricksInput,
) -> Result<String, Refusal> {
    let v = format!("`{key}`");
    let tests: &[&str] = match ty {
        DuckdbType::Boolean => &["v", "NOT v"],
        DuckdbType::Decimal { .. } => &[
            "v = 0",
            "v < 0",
            "v NOT BETWEEN -90 AND 90",
            "v NOT BETWEEN -180 AND 180",
            "v NOT BETWEEN 0 AND 100",
            "v NOT BETWEEN 0 AND 1",
        ],
        DuckdbType::Varchar => &["v = ''"],
        DuckdbType::Date => &["v = DATE '1970-01-01'"],
        _ => &[],
    };
    for test in ["v IS NULL", "v IS NOT NULL"].iter().chain(tests) {
        if matches_formula(node, test)? {
            return Ok(test.replace('v', &v));
        }
    }
    if ty == DuckdbType::Date {
        for op in [
            "> 5", "<> 1", "<> 2", "<> 3", "<> 4", "<> 5", "<> 6", "<> 7",
        ] {
            if matches_formula(node, &format!("isodow(v) {op}"))? {
                return Ok(format!("WEEKDAY({v}) + 1 {op}"));
            }
        }
    }
    if ty != DuckdbType::Varchar {
        return Err(invalid());
    }
    for (source, target) in [
        ("trim(v, ' ') = ''", "TRIM(v) = ''"),
        ("v <> trim(v, ' ')", "v <> TRIM(v)"),
        (
            "contains(v, ' ') OR contains(v, chr(9)) OR contains(v, chr(160))",
            "CONTAINS(v, ' ') OR CONTAINS(v, CHR(9)) OR CONTAINS(v, ' ')",
        ),
        (
            "regexp_matches(v, '[^A-Za-z0-9]')",
            "v RLIKE '[^A-Za-z0-9]'",
        ),
    ] {
        if matches_formula(node, source)? {
            return Ok(target.replace('v', &v));
        }
    }
    let (_, values) = input
        .text_values
        .iter()
        .find(|(k, _)| k == key)
        .ok_or_else(invalid)?;
    format_test(node, &v, values)
}

/// Match the closed domain once so Java case folding and backtracking cannot change the count.
fn format_test(node: &Value, column: &str, values: &[String]) -> Result<String, Refusal> {
    let (prefix, call) = match node.get("not") {
        Some(negated) => ("NOT ", &negated["this"]),
        None => ("", node),
    };
    let args = &call["function"]["args"];
    let pattern = literal(&args[1])?;
    let (subject, fold) = match args[0].get("column") {
        Some(_) => ("v", None),
        None if matches_formula(&args[0], "lower(v)")? => ("lower(v)", Some("lower")),
        None => ("upper(v)", Some("upper")),
    };
    if !shared_pattern(pattern)
        || !matches_formula(
            node,
            &format!("{prefix}regexp_full_match({subject}, '{pattern}')"),
        )?
    {
        return Err(invalid());
    }
    let re = Regex::new(&format!(r"\A(?:{pattern})\z")).map_err(|_| invalid())?;
    let mut accepted: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for s in values {
        let hit = match fold {
            None => re.is_match(s),
            Some(op) => re.is_match(&mapped(op, s).ok_or_else(invalid)?),
        };
        if hit == prefix.is_empty() {
            accepted.insert(string_literal(s));
        }
    }
    if accepted.is_empty() {
        return Ok("FALSE".to_owned());
    }
    Ok(format!(
        "{column} IN ({})",
        accepted.into_iter().collect::<Vec<_>>().join(", ")
    ))
}

/// Keep counted repetitions below RE2's limit, including products in repeated groups.
fn shared_pattern(pattern: &str) -> bool {
    if matches!(
        pattern,
        r"[\x09-\x0d \x{a0}]+"
            | r"[\x09-\x0d \x{a0}]*(none|null|nil|nothing|n/a)[\x09-\x0d \x{a0}]*"
    ) {
        return true;
    }
    if pattern.len() > METRIC_PATTERN_BYTES
        || pattern.matches("){").count() > 1
        || pattern.split('[').skip(1).any(|s| !s.contains(']'))
        || !pattern.is_ascii()
        || pattern.contains(['\'', '\n', '\r'])
        || [
            "(?", "&&", "--", "~~", "[[", "[:", "**", "++", "*+", "+*", "?*", "?+", "}*", "}+",
            "}{", "*{", "+{", "?{", "???", "*??", "+??", "}??",
        ]
        .iter()
        .any(|s| pattern.contains(s))
        || pattern
            .split('\\')
            .skip(1)
            .any(|s| !s.starts_with(['.', '+', '(', ')']))
    {
        return false;
    }
    for s in pattern.split('{').skip(1) {
        let Some((range, _)) = s.split_once('}') else {
            return false;
        };
        for n in range.trim_end_matches(',').split(',') {
            if n.starts_with('0') || !n.parse::<u8>().is_ok_and(|v| v <= METRIC_REPEAT_LIMIT) {
                return false;
            }
        }
    }
    true
}
