//! Translate checked JSON type inspections on a closed column of JSON documents.

use serde_json::Value;
use sqlbabel_blocks::macros::constants::{
    JSON_CHECKED_V7, JSON_EXPONENT_V1, VARIANT_FLOAT_V1, VARIANT_FLOAT_V2, VARIANT_JSON_TEXT_V2,
    VARIANT_TEXT_V2,
};
use sqlbabel_blocks::semi_structured::constants::JSON_OUTPUT;
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::models::Step;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    expression, guard_failure, name,
};
use crate::duckdb::conversion::_helpers::databricks::fixtures::positional_rows;
use crate::duckdb::conversion::_helpers::databricks::json_arrays::array_projection;
use crate::duckdb::conversion::_helpers::databricks::json_checks::checked_json;
use crate::duckdb::conversion::_helpers::databricks::json_kinds::literal_kinds;
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::query::{bind_input, order_and_limit, query};
use crate::duckdb::conversion::_helpers::databricks::steps::canonical_json;
use crate::duckdb::conversion::_helpers::databricks::variant_writers::writer_query;
use crate::duckdb::conversion::_helpers::databricks::vectors::vector_query;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, outside, understood};
use crate::duckdb::conversion::constants::{
    JSON_NEGATIVE_ZERO, JSON_RULE, QUERY_RULE, QUOTIENT_SITE_DIGITS,
};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "json_type",
        "expected checked JSON over a closed column with original type guards".to_owned(),
    )
}

pub(super) fn site(node: &Value) -> Option<&str> {
    match node {
        Value::Array(items) => items.iter().find_map(site),
        Value::Object(fields) => fields.values().find_map(site),
        Value::String(s)
            if s.starts_with('#')
                && s.len() == QUOTIENT_SITE_DIGITS + 1
                && s[1..].bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            Some(s)
        }
        _ => None,
    }
}

/// The VARIANT output step a reader's wrapper calls in place of its helper macro when step calls are placed.
fn output_step() -> Option<&'static Step> {
    all_steps().iter().find(|step| step.block == JSON_OUTPUT)
}

/// The site of the reader's output wrapper call in `node`: the one its helper macro takes, or the one the output step's guard message carries.
pub(super) fn output_site(node: &Value) -> Option<String> {
    if let Some(tag) = site(node) {
        return Some(tag.to_owned());
    }
    let message = output_step()?.guards.first()?.raises.split_once("#?")?;
    guard_site(node, message)
}

/// The site a guard message `before#<site>after` in `node` carries.
fn guard_site(node: &Value, (before, after): (&str, &str)) -> Option<String> {
    match node {
        Value::Array(items) => items
            .iter()
            .find_map(|item| guard_site(item, (before, after))),
        Value::Object(fields) => fields
            .values()
            .find_map(|item| guard_site(item, (before, after))),
        Value::String(s) => {
            let tag = s.strip_prefix(before)?.strip_suffix(after)?;
            site(&Value::String(tag.to_owned())).map(str::to_owned)
        }
        _ => None,
    }
}

/// The reader's output wrapper replacements of `keys` at `tag`: through the helper macro, then, when the reader placed step calls, through the output step's.
pub(super) fn output_replacements(tag: &str, keys: &[String], log: &ProvenanceLog) -> Vec<String> {
    let macro_form = keys
        .iter()
        .map(|key| {
            format!(
                "CAST(sqlbabel.{VARIANT_JSON_TEXT_V2}('{tag}', \"{key}\") AS JSON) AS \"{key}\""
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let step_form = output_step().filter(|_| log.step_calls()).and_then(|step| {
        let raises = step.guards.first()?.raises.replacen("#?", tag, 1);
        Some(
            keys.iter()
                .map(|key| {
                    format!(
                        "sqlbabel_step('{}', \"{key}\", '{raises}') AS \"{key}\"",
                        step.id
                    )
                })
                .collect::<Vec<_>>()
                .join(", "),
        )
    });
    std::iter::once(macro_form).chain(step_form).collect()
}

/// Exponents can round-trip verbatim even when the checked reader rejects them.
fn integer_numbers_only(value: &Value) -> bool {
    match value {
        Value::Number(n) => n.is_i64() || n.is_u64(),
        Value::Array(items) => items.iter().all(integer_numbers_only),
        Value::Object(fields) => fields.values().all(integer_numbers_only),
        _ => true,
    }
}

/// Canonical containers rule out duplicate keys and lossy numeric reformatting.
pub(super) fn supported(text: &str, exponent: bool) -> bool {
    const INTEGER_DIGITS: usize = 18;
    const WHOLE_DIGITS: usize = 9;
    const FRACTION_DIGITS: usize = 5;
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    if text.trim() != text {
        return false;
    }
    match value {
        Value::Array(_) | Value::Object(_) => {
            integer_numbers_only(&value)
                && serde_json::to_string(&value).is_ok_and(|encoded| encoded == text)
                && !text.contains(['\\', '.', '\u{7f}'])
                && text
                    .split(|c: char| !c.is_ascii_digit())
                    .all(|n| n.len() <= INTEGER_DIGITS)
        }
        Value::Number(n) if text.contains(['e', 'E']) => {
            exponent && n.as_f64().is_some_and(f64::is_normal)
        }
        Value::Number(_) => {
            let digits = text.trim_start_matches('-');
            text != JSON_NEGATIVE_ZERO
                && digits.split_once('.').map_or(
                    digits.len() <= INTEGER_DIGITS,
                    |(whole, fraction)| {
                        whole.len() <= WHOLE_DIGITS
                            && fraction.len() <= FRACTION_DIGITS
                            && fraction.bytes().any(|d| d != b'0')
                    },
                )
        }
        Value::String(s) => !s.contains('\0') && !text.contains("\\u"),
        _ => true,
    }
}

/// Every column `node` names, in order of first appearance, with repeats.
fn column_names(node: &Value) -> Vec<String> {
    match node {
        Value::Object(fields) => match fields.get("column").map(|c| name(&c["name"])) {
            Some(Ok(key)) => vec![key],
            _ => fields.values().flat_map(column_names).collect(),
        },
        Value::Array(items) => items.iter().flat_map(column_names).collect(),
        _ => Vec::new(),
    }
}

/// The query a VARIANT output wrapper reads, and the columns it rewrites, in order.
fn wrapped_query<'a>(
    node: &'a Value,
    log: &ProvenanceLog,
) -> Result<(&'a Value, Vec<String>), Refusal> {
    let outer = understood(&node["select"], "select", &["expressions", "from"])?;
    let from = understood(field(outer, "from"), "from", &["expressions"])?;
    let ([table], [item]) = (list(from, "expressions"), list(outer, "expressions")) else {
        return Err(invalid());
    };
    let sub = understood(&table["subquery"], "subquery", &["this", "alias"])?;
    name(field(sub, "alias"))?;
    let inner = field(sub, "this");
    let tag = output_site(item).ok_or_else(invalid)?;
    let mut keys: Vec<String> = Vec::new();
    for key in column_names(item) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let mut matched = false;
    for replaced in output_replacements(&tag, &keys, log) {
        matched = matched || matches_formula(item, &format!("* REPLACE ({replaced})"))?;
    }
    if keys.is_empty() || !matched {
        return Err(invalid());
    }
    Ok((inner, keys))
}

/// Whether every rewritten column already holds the text the wrapper would write.
fn canonical_outputs(inner: &Value, keys: &[String], placed: bool) -> Result<bool, Refusal> {
    let mut found = 0;
    let items = inner["select"]["expressions"].as_array().map(Vec::as_slice);
    for item in items.unwrap_or_default() {
        let Ok(alias) = name(&item["alias"]["alias"]) else {
            continue;
        };
        if keys.contains(&alias) {
            if !canonical_json(&item["alias"]["this"], placed)? {
                return Ok(false);
            }
            found += 1;
        }
    }
    Ok(found == keys.len())
}

fn container(
    expr: &Value,
    checked: &str,
    (x, values): (&str, &[String]),
    input: &DatabricksInput,
) -> Result<(String, DuckdbType), Refusal> {
    for (kind, prefix) in [("ARRAY", '['), ("OBJECT", '{')] {
        let expected = format!(
            "list_transform([CAST({checked} AS JSON)], lambda v: CASE WHEN json_type(v) IN ('{kind}') THEN v END)[1]"
        );
        if matches_formula(expr, &expected)? {
            return Ok((
                format!("CASE WHEN SUBSTRING({x}, 1, 1) = '{prefix}' THEN {x} END"),
                DuckdbType::Json,
            ));
        }
    }
    array_projection(expr, checked, (x, values), input)
}

pub(crate) fn json_query(
    node: &Value,
    helper: &str,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let _query = log.rule(QUERY_RULE);
    let _json = log.rule(JSON_RULE);
    if helper == JSON_CHECKED_V7
        && let Some(result) = literal_kinds(node, true, log)?
    {
        return Ok(result);
    }
    if helper == VARIANT_TEXT_V2 {
        let refusal = match writer_query(node, true, log) {
            Ok(result) => return Ok(result),
            Err(refusal) => refusal,
        };
        return column_query(node, helper, log).map_err(|_| refusal);
    }
    if helper == VARIANT_JSON_TEXT_V2
        && let Ok(result) = writer_query(node, false, log)
    {
        return Ok(result);
    }
    if helper == VARIANT_JSON_TEXT_V2
        && let Ok((inner, keys)) = wrapped_query(node, log)
        && canonical_outputs(inner, &keys, log.step_calls())?
    {
        return query(inner, log);
    }
    column_query(node, helper, log)
}

/// One projection over a closed column of JSON text, read through `helper`.
fn column_query(
    node: &Value,
    helper: &str,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let node = if helper == VARIANT_JSON_TEXT_V2 {
        let (inner, keys) = wrapped_query(node, log)?;
        if keys != [name(&inner["select"]["expressions"][0]["alias"]["alias"])?] {
            return Err(invalid());
        }
        inner
    } else {
        node
    };
    let mut select = understood(
        &node["select"],
        "select",
        &[
            "with",
            "from",
            "expressions",
            "order_by",
            "group_by",
            "where_clause",
        ],
    )?
    .clone();
    let with = understood(field(&select, "with"), "with", &["ctes"])?;
    let [cte] = list(with, "ctes") else {
        return Err(invalid());
    };
    let relation = name(&cte["alias"])?;
    let from = understood(field(&select, "from"), "from", &["expressions"])?;
    let [table] = list(from, "expressions") else {
        return Err(invalid());
    };
    understood(&table["table"], "table", &["name"])?;
    if let Some(rows) = positional_rows(&cte["this"])? {
        select.get_mut("with").ok_or_else(invalid)?["ctes"][0]["this"] = rows;
    }
    let (prefix, from, input) = bind_input(&select, log)?;
    if matches!(
        helper,
        JSON_CHECKED_V7 | VARIANT_FLOAT_V1 | VARIANT_FLOAT_V2 | VARIANT_JSON_TEXT_V2
    ) && let Ok((sql, columns)) = vector_query(&select, (&input, &from), helper, log)
    {
        return Ok((format!("{prefix}{sql}"), columns));
    }
    if helper == VARIANT_JSON_TEXT_V2
        && !input.grouped
        && !input.filtered
        && let [item] = list(&select, "expressions")
        && let Some(message) = guard_failure(&item["alias"]["this"])?
    {
        let output = name(&item["alias"]["alias"])?;
        let (message, _) = expression(message, &input, log)?;
        let columns = vec![(output.clone(), DuckdbType::Json)];
        let order = order_and_limit(&select, &input, &columns, log)?;
        return Ok((
            format!(
                "{prefix}SELECT CAST(RAISE_ERROR({message}) AS STRING) AS `{output}`{from}{order}"
            ),
            columns,
        ));
    }
    if matches!(helper, VARIANT_FLOAT_V1 | VARIANT_FLOAT_V2) || input.grouped || input.filtered {
        return Err(invalid());
    }
    let [(key, values)] = input.text_values.as_slice() else {
        return Err(invalid());
    };
    let exponent = helper == JSON_EXPONENT_V1;
    if !input.columns.contains(&(key.clone(), DuckdbType::Varchar)) {
        return Err(invalid());
    }
    let [item] = list(&select, "expressions") else {
        return Err(invalid());
    };
    let alias = understood(&item["alias"], "alias", &["this", "alias"])?;
    let output = name(field(alias, "alias"))?;
    let expr = field(alias, "this");
    let source = format!("\"{relation}\".\"{key}\"");
    let target = format!("`{relation}`.`{key}`");
    let tag = site(expr).ok_or_else(invalid)?;
    let checked = format!(
        "sqlbabel.json_checked_v7('{tag}', CAST({source} AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])"
    );
    let (sql, ty) = if helper == JSON_CHECKED_V7 && integer_reader(expr, &source, &checked)? {
        for value in values {
            if !supported(value, false)
                && !value.strip_suffix(".0").is_some_and(|n| {
                    supported(n, false)
                        && !n.contains('.')
                        && n.parse::<i64>().is_ok_and(|number| number.to_string() == n)
                })
            {
                return Err(invalid());
            }
        }
        (
            format!(
                "CASE WHEN {target} RLIKE '^-?[0-9]+([.]0+)?$' THEN CAST({target} AS DECIMAL(38,0)) END"
            ),
            DuckdbType::Decimal {
                precision: 38,
                scale: 0,
            },
        )
    } else if helper == JSON_CHECKED_V7
        && let Some(found) = checked_json(expr, (&source, tag), (key, values))?
    {
        found
    } else if helper == VARIANT_TEXT_V2 {
        let read = format!("sqlbabel.variant_text_v2('{tag}', to_json({source}))");
        checked_json(expr, (&read, tag), (key, values))?.ok_or_else(invalid)?
    } else if !values.iter().all(|v| supported(v, exponent)) {
        return Err(outside(
            "json_type",
            "JSON inputs must preserve numeric precision, keys and validation".to_owned(),
        ));
    } else if exponent {
        inspect(expr, &source, &checked, &target)?
    } else if helper == VARIANT_JSON_TEXT_V2 {
        container(expr, &checked, (&target, values), &input)?
    } else {
        read(expr, &checked, &target)?
    };
    let columns = vec![(output.clone(), ty)];
    let order = order_and_limit(&select, &input, &columns, log)?;
    Ok((
        format!("{prefix}SELECT {sql} AS `{output}`{from}{order}"),
        columns,
    ))
}

fn inspect(
    expr: &Value,
    source: &str,
    checked: &str,
    x: &str,
) -> Result<(String, DuckdbType), Refusal> {
    let exponent = format!("sqlbabel.json_exponent_v1({source})");
    let numeric = format!("SUBSTRING({x}, 1, 1) IN ('-', '0','1','2','3','4','5','6','7','8','9')");
    let boolean = DuckdbType::Boolean;
    let temporal =
        format!("(CASE WHEN {exponent} THEN false WHEN {checked} IS NOT NULL THEN false END)");
    if matches_formula(expr, &temporal)? {
        return Ok((format!("CASE WHEN {x} IS NOT NULL THEN FALSE END"), boolean));
    }
    let number = format!(
        "(CASE WHEN {exponent} THEN true ELSE json_type({checked}) IN ('BIGINT','UBIGINT','DOUBLE') END)"
    );
    if matches_formula(expr, &number)? {
        return Ok((numeric, boolean));
    }
    let double = format!(
        "(CASE WHEN {exponent} THEN CAST({source} AS DOUBLE) ELSE list_transform([CAST({checked} AS JSON)], lambda v: CASE WHEN json_type(v) IN ('BIGINT', 'UBIGINT', 'DOUBLE') THEN CAST(v AS DOUBLE) END)[1] END)"
    );
    if matches_formula(expr, &double)? {
        return Ok((
            format!("CASE WHEN {numeric} THEN CAST({x} AS DOUBLE) END"),
            DuckdbType::Double,
        ));
    }
    let string =
        format!("(CASE WHEN {exponent} THEN false ELSE json_type({checked}) = 'VARCHAR' END)");
    if matches_formula(expr, &string)? {
        return Ok((format!("SUBSTRING({x}, 1, 1) = '\"'"), boolean));
    }
    for (kind, condition) in [
        ("BOOLEAN", format!("{x} IN ('true', 'false')")),
        ("ARRAY", format!("SUBSTRING({x}, 1, 1) = '['")),
        ("OBJECT", format!("SUBSTRING({x}, 1, 1) = '{{'")),
    ] {
        let expected = format!(
            "if({exponent}, false, list_transform([{checked}], lambda j: (CASE WHEN j IS NULL THEN NULL ELSE json_type(j) = '{kind}' END))[1])"
        );
        if matches_formula(expr, &expected)? {
            return Ok((condition, boolean));
        }
    }
    if let Some(sql) = numeric_kind(expr, checked, x, Some(&exponent))? {
        return Ok((sql, boolean));
    }
    decimal_reader(expr, source, checked, x)
}

pub(super) fn numeric_kind(
    expr: &Value,
    checked: &str,
    x: &str,
    exponent: Option<&str>,
) -> Result<Option<String>, Refusal> {
    let stored = format!(
        "list_transform([{checked}], lambda j: (CASE json_type(j) WHEN 'NULL' THEN 'NULL_VALUE' WHEN 'BIGINT' THEN 'INTEGER' WHEN 'UBIGINT' THEN 'INTEGER' WHEN 'DOUBLE' THEN CASE WHEN contains(CAST(j AS VARCHAR), '.') THEN 'DECIMAL' ELSE 'INTEGER' END WHEN 'VARCHAR' THEN 'VARCHAR' WHEN 'BOOLEAN' THEN 'BOOLEAN' WHEN 'OBJECT' THEN 'OBJECT' WHEN 'ARRAY' THEN 'ARRAY' END))[1]"
    );
    for (kinds, pattern) in [
        ("'INTEGER'", "^-?[0-9]+$"),
        ("'INTEGER', 'DECIMAL'", "^-?[0-9]+([.][0-9]+)?$"),
    ] {
        let mut test = format!("({stored} IN ({kinds}))");
        if let Some(guard) = exponent {
            test = format!("if({guard}, false, {test})");
        }
        if matches_formula(expr, &test)? {
            return Ok(Some(format!("{x} RLIKE '{pattern}'")));
        }
    }
    Ok(None)
}

fn integer_reader(expr: &Value, source: &str, checked: &str) -> Result<bool, Refusal> {
    matches_formula(
        expr,
        &format!(
            "(CASE WHEN regexp_full_match({source}, '-?(0|[1-9][0-9]{{0,36}})[.]0+') AND len(replace({source}, '-', '')) <= 39 THEN CAST({source} AS DECIMAL(38,0)) ELSE list_transform([CAST({checked} AS JSON)], lambda v: CASE WHEN json_type(v) IN ('BIGINT', 'UBIGINT', 'DOUBLE') THEN CASE WHEN regexp_full_match(CAST(v AS VARCHAR), '-?[0-9]+([.]0+)?') THEN CAST(CAST(v AS VARCHAR) AS DECIMAL(38,0)) END END)[1] END)"
        ),
    )
}

fn decimal_reader(
    expr: &Value,
    source: &str,
    checked: &str,
    x: &str,
) -> Result<(String, DuckdbType), Refusal> {
    let args = &expr["paren"]["this"]["case"]["whens"][1][1]["function"]["args"];
    let DuckdbType::Decimal { precision, scale } = target_type(&args[0]["try_cast"]["to"])? else {
        return Err(invalid());
    };
    let message = args[1]["cast"]["this"]["cast"]["this"]["cast"]["this"]["literal"]["value"]
        .as_str()
        .ok_or_else(invalid)?;
    let tag = message
        .strip_prefix("sqlbabel:100046#")
        .and_then(|s| s.strip_suffix(": Numeric value out of range"))
        .ok_or_else(invalid)?;
    if tag.len() != QUOTIENT_SITE_DIGITS || !tag.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    let ty = format!("DECIMAL({precision},{scale})");
    let expected = format!(
        "(CASE WHEN sqlbabel.json_exponent_v1({source}) THEN NULL WHEN CASE WHEN regexp_full_match({source}, '-?(0|[1-9][0-9]*)([.][0-9]+)?') AND len(replace(replace({source}, '-', ''), '.', '')) <= 38 THEN true ELSE json_type({checked}) IN ('BIGINT','UBIGINT','DOUBLE') END THEN coalesce(try_cast({source} AS {ty}), CAST(CAST(CAST('{message}' AS INTEGER) AS \"NULL\") AS {ty})) END)"
    );
    if !matches_formula(expr, &expected)? {
        return Err(invalid());
    }
    Ok((
        format!(
            "CASE WHEN {x} RLIKE '^-?[0-9]+([.][0-9]+)?$' THEN COALESCE(TRY_CAST({x} AS {ty}), CAST(RAISE_ERROR('{message}') AS {ty})) END"
        ),
        DuckdbType::Decimal { precision, scale },
    ))
}

fn read(expr: &Value, checked: &str, x: &str) -> Result<(String, DuckdbType), Refusal> {
    let size = sqlbabel_blocks::variants::main::json_array_size::json_array_size(
        checked,
        &ProvenanceLog::default(),
    );
    if matches_formula(expr, &size)? {
        return Ok((
            format!("CAST(JSON_ARRAY_LENGTH({x}) AS DECIMAL(9,0))"),
            DuckdbType::Decimal {
                precision: 9,
                scale: 0,
            },
        ));
    }
    for (kind, result, sql, ty) in [
        (
            "BOOLEAN",
            "CAST(v AS BOOLEAN)",
            format!("CASE WHEN {x} IN ('true','false') THEN CAST({x} AS BOOLEAN) END"),
            DuckdbType::Boolean,
        ),
        (
            "VARCHAR",
            "json_extract_string(v, '$')",
            format!(
                "CASE WHEN SUBSTRING({x}, 1, 1) = '\"' THEN CAST(PARSE_JSON({x}) AS STRING) END"
            ),
            DuckdbType::Varchar,
        ),
    ] {
        let expected = format!(
            "list_transform([CAST({checked} AS JSON)], lambda v: CASE WHEN json_type(v) IN ('{kind}') THEN {result} END)[1]"
        );
        if matches_formula(expr, &expected)? {
            return Ok((sql, ty));
        }
    }
    let date = format!(
        "CAST(CASE WHEN json_type({checked}) = 'DATE' THEN CAST({checked} AS VARCHAR) END AS DATE)"
    );
    if matches_formula(expr, &date)? {
        return Ok(("CAST(NULL AS DATE)".to_owned(), DuckdbType::Date));
    }
    for (tag, ty) in [
        ("TIME", "TIME_NS"),
        ("TIMESTAMP_NTZ", "TIMESTAMP_NS"),
        ("TIMESTAMP_LTZ", "TIMESTAMPTZ"),
        ("TIMESTAMP_TZ", "TIMESTAMPTZ"),
    ] {
        let cast = format!(
            "CAST(CASE WHEN json_type({checked}) = '{tag}' THEN CAST({checked} AS VARCHAR) END AS {ty})"
        );
        let expected = match tag {
            "TIME" => format!("strftime(make_timestamp_ns(epoch_ns({cast})), '%H:%M:%S.%n')"),
            "TIMESTAMP_NTZ" => format!("strftime({cast}, '%Y-%m-%d %H:%M:%S.%n')"),
            _ => format!("strftime(timezone('UTC', {cast}), '%Y-%m-%d %H:%M:%S.%n') || ' Z'"),
        };
        if matches_formula(expr, &expected)? {
            return Ok(("CAST(NULL AS STRING)".to_owned(), DuckdbType::Varchar));
        }
    }
    Err(invalid())
}
