//! Preserve the checked reader's NULL and type guards before writing JSON containers.

use serde_json::Value;
use sqlbabel_blocks::arrays::main::json_arrays_zip::json_arrays_zip;
use sqlbabel_blocks::arrays::main::json_to_array::json_to_array;
use sqlbabel_blocks::raises::main::identify_raises::identify_raises;
use sqlbabel_blocks::variants::main::json_array_cat::json_array_cat;
use sqlbabel_blocks::variants::main::json_kind_cast::json_kind_cast;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{expression, string_literal};
use crate::duckdb::conversion::_helpers::databricks::json_arrays::{
    appended, array_projection, constructed, prepended, prepended_size, repeated, repeated_size,
    singleton,
};
use crate::duckdb::conversion::_helpers::databricks::json_types::{site, supported};
use crate::duckdb::conversion::_helpers::databricks::map_cat::map_cat;
use crate::duckdb::conversion::_helpers::databricks::moments::{
    formula, matches_formula, qualified,
};
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::variance::bounded_integer;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::constants::{JSON_NULL, JSON_RULE};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

/// The reader's cast of a JSON value to one kind, which checked maps also read their keys through.
pub(super) fn kind_cast(source: &str, kind: &str, log: &ProvenanceLog) -> String {
    json_kind_cast(source, kind, log)
}

pub(super) fn checked(tag: &str, source: &str) -> String {
    format!(
        "sqlbabel.json_checked_v7('{tag}', CAST({source} AS VARCHAR), false, CAST([] AS VARCHAR[]), ['$'])"
    )
}

/// The JSON text of the reader's checked read of an integer's text, `node`, as Databricks holds it: the integer's digits, which the read keeps at every width. `None` for another shape or a value other than a 64-bit integer or a NUMBER of scale 0.
pub(super) fn checked_integer(
    node: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let Some(tag) = site(node) else {
        return Ok(None);
    };
    let value = &node["function"]["args"][1]["cast"]["this"]["cast"]["this"];
    if value.is_null() {
        return Ok(None);
    }
    let mut shape = node.clone();
    shape["function"]["args"][1]["cast"]["this"]["cast"]["this"] = formula("x")?;
    if !matches_formula(&shape, &checked(tag, "CAST(x AS VARCHAR)"))? {
        return Ok(None);
    }
    let (sql, ty) = expression(value, input, log)?;
    if !matches!(
        ty,
        DuckdbType::Decimal { scale: 0, .. } | DuckdbType::Signed { bits: ..=64 }
    ) {
        return Ok(None);
    }
    let _json = log.rule(JSON_RULE);
    Ok(Some(format!("CAST({sql} AS STRING)")))
}

fn object(values: &[String], x: &str, id: &str) -> Result<String, Refusal> {
    let mut sql = format!("CASE WHEN {x} IS NULL THEN NULL");
    for text in values {
        let inner = if text.starts_with('"') {
            serde_json::from_str::<String>(text).map_err(|_| invalid())?
        } else {
            text.clone()
        };
        if !supported(&inner, false) {
            return Err(invalid());
        }
        let output = if inner == JSON_NULL {
            "NULL".to_owned()
        } else if inner.starts_with('{') {
            string_literal(&inner)
        } else {
            continue;
        };
        sql.push_str(&format!(
            " WHEN {x} = {} THEN {output}",
            string_literal(text)
        ));
    }
    Ok(format!(
        "{sql} ELSE CAST(RAISE_ERROR('sqlbabel:100071#{id}: Failed to cast variant value to OBJECT') AS STRING) END"
    ))
}

fn concat(left: &str, right: &str, id: &str) -> String {
    format!(
        "CASE WHEN {left} IS NULL OR {right} IS NULL THEN NULL WHEN LEFT({left}, 1) <> '[' THEN CAST(RAISE_ERROR('sqlbabel:100098#{id}: Left argument of ARRAY_CAT is not an array') AS STRING) WHEN LEFT({right}, 1) <> '[' THEN CAST(RAISE_ERROR('sqlbabel:100098#{id}: Right argument of ARRAY_CAT is not an array') AS STRING) WHEN {left} = '[]' THEN {right} WHEN {right} = '[]' THEN {left} ELSE CONCAT(LEFT({left}, LENGTH({left}) - 1), ',', SUBSTRING({right}, 2)) END"
    )
}

fn constructed_array(node: &Value, input: &DatabricksInput) -> Result<(String, String), Refusal> {
    let elements = &node["cast"]["this"]["function"]["args"][0]["array"]["expressions"];
    let mut source: Vec<String> = Vec::new();
    let mut target: Vec<String> = Vec::new();
    for item in elements.as_array().ok_or_else(invalid)? {
        let json = &item["cast"]["this"];
        if let Some(tag) = site(json) {
            let col = &json["function"]["args"][1]["cast"]["this"]["cast"]["this"]["column"];
            let key = bounded_integer(col, input)?;
            let value = checked(tag, &format!("CAST({} AS VARCHAR)", qualified(col)?));
            source.push(format!("CAST({value} AS JSON)"));
            target.push(format!("COALESCE(CAST(`{key}` AS STRING), 'null')"));
        } else {
            let cast = &json["function"]["args"][0]["cast"]["this"]["cast"];
            let n = integer(&cast["this"]).ok_or_else(invalid)?;
            let DuckdbType::Decimal {
                precision,
                scale: 0,
            } = target_type(&cast["to"])?
            else {
                return Err(invalid());
            };
            if n.unsigned_abs().to_string().len() > usize::from(precision)
                || i32::try_from(n).is_err()
            {
                return Err(invalid());
            }
            source.push(format!(
                "CAST(json(CAST(CAST({n} AS DECIMAL({precision},0)) AS VARCHAR)) AS JSON)"
            ));
            target.push(format!("'{n}'"));
        }
    }
    if source.is_empty() {
        return Err(invalid());
    }
    Ok((
        format!("CAST(to_json([{}]) AS JSON)", source.join(", ")),
        format!("ARRAY({})", target.join(", ")),
    ))
}

/// Use array element text rather than coercing unlike JSON types into one Spark array.
fn zip(
    args: &[Value],
    input: &DatabricksInput,
    relation: &str,
) -> Result<(Vec<String>, String), Refusal> {
    const MAX_FIELDS: usize = 9;
    if args.is_empty() || args.len() > MAX_FIELDS {
        return Err(invalid());
    }
    let mut source: Vec<String> = Vec::new();
    let mut arrays: Vec<String> = Vec::new();
    let mut fields: Vec<String> = Vec::new();
    let mut columns = input.text_values.iter();
    for (i, arg) in args.iter().enumerate() {
        let key = string_literal(&format!("\"${}\":", i + 1));
        fields.push(format!("{key}, COALESCE(z.`{i}`, 'null')"));
        if arg.get("cast").is_some() {
            let (sql, array) = constructed_array(arg, input)?;
            source.push(sql);
            arrays.push(array);
            continue;
        }
        let (name, values) = columns.next().ok_or_else(invalid)?;
        source.push(checked(
            site(arg).ok_or_else(invalid)?,
            &format!(r#""{relation}"."{name}""#),
        ));
        if values.is_empty() {
            arrays.push("CAST(NULL AS ARRAY<STRING>)".to_owned());
            continue;
        }
        let mut cases = format!("CASE `{relation}`.`{name}`");
        for text in values {
            let items: Vec<Value> = serde_json::from_str(text).map_err(|_| invalid())?;
            let items = items
                .iter()
                .map(|v| string_literal(&v.to_string()))
                .collect::<Vec<_>>();
            cases.push_str(&format!(
                " WHEN {} THEN CAST(ARRAY({}) AS ARRAY<STRING>)",
                string_literal(text),
                items.join(", ")
            ));
        }
        arrays.push(format!("{cases} END"));
    }
    Ok((
        source,
        format!(
            "CONCAT('[', ARRAY_JOIN(TRANSFORM(ARRAYS_ZIP({}), z -> CONCAT('{{', {}, '}}')), ','), ']')",
            arrays.join(", "),
            fields.join(", ',', ")
        ),
    ))
}

pub(super) fn checked_container(
    expr: &Value,
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let (relation, _) = input.relation.as_ref().ok_or_else(invalid)?;
    let columns = &input.text_values;
    if let Ok(sql) = repeated_size(expr, input, log).or_else(|_| prepended_size(expr, input, log)) {
        let ty = DuckdbType::Decimal {
            precision: 9,
            scale: 0,
        };
        return Ok((sql, ty));
    }
    if let Ok(sql) = map_cat(expr, input, false)
        .or_else(|_| appended(expr, input))
        .or_else(|_| singleton(expr, input))
        .or_else(|_| constructed(expr, input, log))
        .or_else(|_| repeated(expr, input, log))
        .or_else(|_| prepended(expr, input, log))
    {
        return Ok((sql, DuckdbType::Json));
    }
    if columns.is_empty() {
        return Err(invalid());
    }
    let source = |tag: &str, key: &str| checked(tag, &format!(r#""{relation}"."{key}""#));
    let target = |key: &str| format!("`{relation}`.`{key}`");
    let mut valid = true;
    for (k, values) in columns {
        if !input.columns.contains(&(k.clone(), DuckdbType::Varchar))
            || values.iter().any(|v| !supported(v, false))
        {
            valid = false;
            continue;
        }
        if let Some(tag) = site(expr)
            && matches_formula(expr, &json_to_array(&source(tag, k), log))?
        {
            return array_projection(expr, &source(tag, k), (&target(k), values), input);
        }
    }
    if !valid {
        return Err(invalid());
    }
    if let [(key, values)] = columns.as_slice() {
        let tag = site(expr).ok_or_else(invalid)?;
        let value = source(tag, key);
        let x = target(key);
        let reparsed = checked(tag, "json_extract_string(v, '$')");
        let parsed = format!(
            "list_transform([{value}], lambda v: CASE WHEN json_type(v) = 'VARCHAR' THEN {reparsed} ELSE v END)[1]"
        );
        let (cast, ids) = identify_raises(&json_kind_cast(&parsed, "OBJECT", log));
        if let [id] = ids.as_slice()
            && matches_formula(expr, &cast)?
        {
            return Ok((object(values, &x, id)?, DuckdbType::Json));
        }
        if matches_formula(expr, &format!("({} IS NULL)", json_to_array(&value, log)))? {
            return Ok((
                format!("({x} IS NULL OR {x} = 'null')"),
                DuckdbType::Boolean,
            ));
        }
        if let Ok(result) = array_projection(expr, &value, (&x, values), input) {
            return Ok(result);
        }
    }
    let args = &expr["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
    if let [(a, _), (b, _)] = columns.as_slice()
        && let Some(pack) = args.get("function")
    {
        let left = source(site(&pack["args"][0]).ok_or_else(invalid)?, a);
        let right = source(site(&pack["args"][1]).ok_or_else(invalid)?, b);
        let (cat, ids) = identify_raises(&json_array_cat((&left, &right), log));
        if let [id] = ids.as_slice()
            && matches_formula(expr, &cat)?
        {
            return Ok((concat(&target(a), &target(b), id), DuckdbType::Json));
        }
    }
    let items = args["array"]["expressions"]
        .as_array()
        .ok_or_else(invalid)?;
    let (arrays, sql) = zip(items, input, relation)?;
    if !matches_formula(expr, &identify_raises(&json_arrays_zip(&arrays, log)).0)? {
        return Err(invalid());
    }
    Ok((sql, DuckdbType::Json))
}
