//! Render registered VARIANT writers over closed JSON inputs.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::bitmap_arrays::bitmap_arrays;
use crate::duckdb::conversion::_helpers::databricks::expressions::{name, string_literal};
use crate::duckdb::conversion::_helpers::databricks::fixtures::positional_rows;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::json_containers::checked_container;
use crate::duckdb::conversion::_helpers::databricks::json_types::{
    output_replacements, output_site, site,
};
use crate::duckdb::conversion::_helpers::databricks::moments::matches_formula;
use crate::duckdb::conversion::_helpers::databricks::query::{bind_input, order_and_limit};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::top_k::top_k;
use crate::duckdb::conversion::_helpers::databricks::variant_arrays::array_text;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::{
    document_input, invalid, normalize,
};
use crate::duckdb::conversion::_helpers::databricks::variant_objects::{
    computed_get, object_projection,
};
use crate::duckdb::conversion::_helpers::expressions::json_literals::{document, located, written};
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{field, list, understood};
use crate::duckdb::conversion::models::DuckdbType;

fn unwrap_query<'a>(
    node: &'a Value,
    log: &ProvenanceLog,
) -> Result<(&'a Value, Vec<String>), Refusal> {
    if node["select"]["with"].is_object() {
        return Ok((node, Vec::new()));
    }
    let outer = understood(&node["select"], "select", &["expressions", "from"])?;
    let from = understood(field(outer, "from"), "from", &["expressions"])?;
    let ([table], [item]) = (list(from, "expressions"), list(outer, "expressions")) else {
        return Err(invalid());
    };
    let sub = understood(&table["subquery"], "subquery", &["this", "alias"])?;
    name(field(sub, "alias"))?;
    let star = understood(&item["star"], "star", &["replace"])?;
    let mut keys: Vec<String> = Vec::new();
    let mut forms: Vec<Vec<String>> = Vec::new();
    for replacement in list(star, "replace") {
        let key = name(&replacement["alias"])?;
        let tag = output_site(replacement).ok_or_else(invalid)?;
        for (index, form) in output_replacements(&tag, std::slice::from_ref(&key), log)
            .into_iter()
            .enumerate()
        {
            match forms.get_mut(index) {
                Some(written) => written.push(form),
                None => forms.push(vec![form]),
            }
        }
        keys.push(key);
    }
    let mut matched = false;
    for form in forms.iter().filter(|form| form.len() == keys.len()) {
        matched = matched || matches_formula(item, &format!("* REPLACE ({})", form.join(", ")))?;
    }
    if keys.is_empty() || !matched {
        return Err(invalid());
    }
    Ok((field(sub, "this"), keys))
}

fn path_read(path: &str, x: &str, values: &[String]) -> Result<String, Refusal> {
    let mut rest = path.strip_prefix('$').ok_or_else(invalid)?;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix(".\"") {
            let (key, tail) = after.split_once('"').ok_or_else(invalid)?;
            if key.is_empty() || key.contains('\\') {
                return Err(invalid());
            }
            rest = tail;
        } else {
            let (index, tail) = rest
                .strip_prefix('[')
                .and_then(|s| s.split_once(']'))
                .ok_or_else(invalid)?;
            if index.len() > crate::duckdb::conversion::constants::JSON_PATH_INDEX_DIGITS
                || index.parse::<u32>().is_err()
                || !index.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(invalid());
            }
            rest = tail;
        }
    }
    let mut sql = format!("CASE {x}");
    for value in values {
        let root = document(value).ok_or_else(invalid)?;
        if let Some(node) = located(&root, path).ok_or_else(invalid)? {
            let text = written(node).ok_or_else(invalid)?;
            sql.push_str(&format!(
                " WHEN {} THEN {}",
                string_literal(value),
                string_literal(&text)
            ));
        }
    }
    if sql == format!("CASE {x}") {
        return Ok("CAST(NULL AS STRING)".to_owned());
    }
    Ok(format!("{sql} ELSE CAST(NULL AS STRING) END"))
}

fn projection(
    expr: &Value,
    source: &str,
    (x, values): (&str, &[String]),
    text: bool,
) -> Result<(String, DuckdbType), Refusal> {
    if matches_formula(expr, source)? {
        return Ok((x.to_owned(), DuckdbType::Json));
    }
    if let Ok((op, [arg, path])) = scalar(&expr["function"])
        && matches!(op.as_str(), "json_extract")
        && matches_formula(arg, source)?
    {
        return Ok((path_read(literal(path)?, x, values)?, DuckdbType::Json));
    }
    if matches_formula(expr, "CAST(NULL AS JSON)")? {
        return Ok(("CAST(NULL AS STRING)".to_owned(), DuckdbType::Json));
    }
    if let Ok(message) = literal(&expr["cast"]["this"]["cast"]["this"]["cast"]["this"])
        && let Some(id) = message
            .strip_prefix("sqlbabel:1852#")
            .and_then(|s| s.strip_suffix(": GET index outside 0 through 2147483647"))
        && id.len() == crate::duckdb::conversion::constants::QUOTIENT_SITE_DIGITS
        && id.bytes().all(|b| b.is_ascii_hexdigit())
        && matches_formula(
            expr,
            &format!(r#"CAST(CAST(CAST('{message}' AS INTEGER) AS "NULL") AS JSON)"#),
        )?
    {
        return Ok((
            format!("CAST(RAISE_ERROR('{message}') AS STRING)"),
            DuckdbType::Json,
        ));
    }
    let Some(tag) = site(expr) else {
        return object_projection(expr, source, (x, values), None);
    };
    let json = format!("sqlbabel.variant_json_text_v2('{tag}', {source})");
    if matches_formula(expr, &json)? {
        return Ok((x.to_owned(), DuckdbType::Varchar));
    }
    if matches_formula(expr, &format!("md5({json})"))? {
        return Ok((format!("MD5({x})"), DuckdbType::Varchar));
    }
    if text
        && matches_formula(
            expr,
            &format!("sqlbabel.variant_text_v2('{tag}', {source})"),
        )?
    {
        return Ok((
            format!(
                r#"CASE WHEN {x} = 'null' THEN NULL WHEN SUBSTRING({x}, 1, 1) = '"' THEN CAST(PARSE_JSON({x}) AS STRING) ELSE {x} END"#
            ),
            DuckdbType::Varchar,
        ));
    }
    object_projection(expr, source, (x, values), Some(tag))
}

fn singleton_text(expr: &Value) -> Result<(String, DuckdbType), Refusal> {
    let read = site(expr);
    let object = if read.is_some() {
        &expr["function"]["args"][1]["function"]["args"][0]
    } else {
        let inner = &expr["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
        &inner["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0]
    };
    let args = &object["function"]["args"];
    let key = literal(&args[0])?;
    let value = literal(&args[1])?;
    if key.is_empty()
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-'))
        || value.contains(['\'', '\\'])
        || value.chars().any(char::is_control)
    {
        return Err(invalid());
    }
    let doc = format!("json_object('{key}', '{value}')");
    if let Some(tag) = read {
        let expected =
            format!(r#"sqlbabel.variant_text_v2('{tag}', json_extract({doc}, '$."{key}"'))"#);
        if matches_formula(expr, &expected)? {
            return Ok((string_literal(value), DuckdbType::Varchar));
        }
    } else {
        let tag = super::json_kinds::guard_tag(expr).ok_or_else(invalid)?;
        let expected = format!(
            r#"list_transform([list_transform([{doc}], lambda o: (CASE WHEN o IS NULL OR json_type(o) = 'NULL' THEN NULL WHEN json_type(o) <> 'OBJECT' THEN CAST(CAST(CAST('sqlbabel:100071#{tag}: Failed to cast variant value to OBJECT' AS INTEGER) AS "NULL") AS JSON) ELSE CAST(to_json(list_sort(json_keys(o))) AS JSON) END))[1]], lambda a: (CASE WHEN json_type(a) = 'ARRAY' THEN CAST(json_array_length(a) AS DECIMAL(9,0)) END))[1]"#
        );
        if matches_formula(expr, &expected)? {
            return Ok((
                "CAST(1 AS DECIMAL(9,0))".to_owned(),
                DuckdbType::Decimal {
                    precision: 9,
                    scale: 0,
                },
            ));
        }
    }
    Err(invalid())
}

pub(super) fn writer_query(
    node: &Value,
    text: bool,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let (inner, mut replacements) = unwrap_query(node, log)?;
    if let [key] = replacements.as_slice()
        && let Ok(result) =
            top_k(&inner["select"], key, log).or_else(|_| bitmap_arrays(inner, key, false, log))
    {
        return Ok(result);
    }
    let mut select = understood(
        &inner["select"],
        "select",
        &["with", "from", "expressions", "order_by"],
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
    let body = &mut select.get_mut("with").ok_or_else(invalid)?["ctes"][0]["this"];
    let documents = document_input(body)?;
    if documents {
        normalize(body, !text)?;
    }
    if let Some(rows) = positional_rows(body)? {
        *body = rows;
    }
    let (prefix, from, input) = bind_input(&select, log)?;
    let document = if documents {
        let [
            (ordinal, DuckdbType::Decimal { scale: 0, .. }),
            (key, DuckdbType::Varchar),
            rest @ ..,
        ] = input.columns.as_slice()
        else {
            return Err(invalid());
        };
        if rest.len() > 1 {
            return Err(invalid());
        }
        let (_, values) = input
            .text_values
            .iter()
            .find(|(k, _)| k == key)
            .ok_or_else(invalid)?;
        if let Some(order) = select.get("order_by").filter(|o| !o.is_null()) {
            let order = understood(order, "order_by", &["expressions"])?;
            let [item] = list(order, "expressions") else {
                return Err(invalid());
            };
            if !matches_formula(&item["this"], &format!("\"{relation}\".\"{ordinal}\""))? {
                return Err(invalid());
            }
        }
        Some((
            format!("\"{relation}\".\"{key}\""),
            format!("`{relation}`.`{key}`"),
            values,
            rest.first(),
        ))
    } else {
        None
    };
    let mut columns = Columns::new();
    let mut expressions: Vec<String> = Vec::new();
    for item in list(&select, "expressions") {
        let alias = understood(&item["alias"], "alias", &["this", "alias"])?;
        let output = name(field(alias, "alias"))?;
        if columns.iter().any(|(k, _)| k.eq_ignore_ascii_case(&output)) {
            return Err(invalid());
        }
        let expr = field(alias, "this");
        let (sql, ty) = match &document {
            Some((source, x, values, Some(step))) => {
                let sql = computed_get(expr, (source, x, values), (&relation, step), log)?;
                (sql, DuckdbType::Json)
            }
            Some((source, x, values, None)) => projection(expr, source, (x, values), text)?,
            None if text
                && (site(expr).is_some() || super::json_kinds::guard_tag(expr).is_some()) =>
            {
                singleton_text(expr)?
            }
            None => match array_text(expr, &input, log) {
                Ok(sql) => (sql, DuckdbType::Json),
                Err(_) if !text => checked_container(expr, &input, log)?,
                Err(error) => return Err(error),
            },
        };
        if ty == DuckdbType::Json {
            let i = replacements
                .iter()
                .position(|k| k == &output)
                .ok_or_else(invalid)?;
            replacements.remove(i);
        }
        expressions.push(format!("{sql} AS `{output}`"));
        columns.push((output, ty));
    }
    if !replacements.is_empty() {
        return Err(invalid());
    }
    let order = order_and_limit(&select, &input, &columns, log)?;
    Ok((
        format!("{prefix}SELECT {}{from}{order}", expressions.join(", ")),
        columns,
    ))
}
