//! Project explicitly typed fields from one Unity Catalog volume file.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::name;
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::query::fixture_rows;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    identifier, list, outside, outside_function, understood,
};
use crate::duckdb::conversion::models::DuckdbType;

fn volume(path: &str) -> bool {
    let Some(tail) = path.strip_prefix("/Volumes/") else {
        return false;
    };
    let mut parts = tail.split('/');
    let valid = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    };
    (0..4).all(|_| parts.next().is_some_and(valid)) && parts.all(valid)
}

/// Validate each document without reserialising numbers, whitespace or key order.
fn json_lines(value: &Value, options: &[Value]) -> Result<bool, Refusal> {
    understood(&value["column"], "column", &["name"])?;
    let format = match options {
        [] => "auto",
        [opt] => literal(option(opt, "format")?)?,
        _ => return Ok(false),
    };
    if matches!(format, "auto") {
        return Err(outside_function(
            "read_json_objects",
            "read_json_objects can expand a top-level array into multiple rows even in a .jsonl file; use format = 'newline_delimited' for one document per line".to_owned(),
        ));
    }
    Ok(matches!(format, "newline_delimited")
        && name(&value["column"]["name"])?.eq_ignore_ascii_case("json"))
}

pub(super) fn file_query(
    select: &Value,
    log: &ProvenanceLog,
) -> Result<Option<(String, Columns)>, Refusal> {
    let relation = &select["from"]["expressions"][0];
    let call = &relation["function"];
    let table = &relation["table"];
    let Some((reader, format)) = file_reader(relation)? else {
        return Ok(None);
    };
    let invalid = || {
        outside(
            "file",
            format!("{reader} requires one volume file and an explicit supported projection"),
        )
    };
    let file;
    let (path, options) = if call.is_null() {
        file = identifier(&table["name"])?;
        (file.as_str(), &[][..])
    } else {
        let (_, [arg, options @ ..]) = scalar(call)? else {
            return Err(invalid());
        };
        (literal(arg)?, options)
    };
    if !volume(path) {
        return Err(outside(
            "file",
            format!(
                "{reader}: Databricks cannot read local files on the machine running the conversion; use a single /Volumes/catalog/schema/volume/file path"
            ),
        ));
    }
    let fields = understood(select, "select", &["expressions", "from", "with"])?;
    let from = understood(&select["from"], "from", &["expressions"])?;
    let ([item], [_]) = (list(fields, "expressions"), list(from, "expressions")) else {
        return Err(invalid());
    };
    understood(&item["alias"], "alias", &["this", "alias"])?;
    let alias = name(&item["alias"]["alias"])?;
    let value = &item["alias"]["this"];
    let prefix = if select["with"].is_null() {
        String::new()
    } else {
        let (key, sql, _) = fixture_rows(&select["with"], log)?;
        format!("WITH `{key}` AS ({sql}) ")
    };
    if matches!(format, "text") {
        if !json_lines(value, options)? {
            return Err(invalid());
        }
        let line = "TRIM(BOTH ' \\t\\r\\n' FROM `value`)";
        return Ok(Some((
            format!(
                "{prefix}SELECT CASE WHEN PARSE_JSON({line}) IS NOT NULL THEN {line} END AS `{alias}` FROM read_files('{path}', format => 'text') WHERE {line} <> ''"
            ),
            vec![(alias, DuckdbType::Json)],
        )));
    }
    let extra = match (format, options) {
        ("csv", [opt]) if option(opt, "header")?["boolean"]["value"].as_bool() == Some(true) => {
            ", header => true, mode => 'FAILFAST'"
        }
        ("json", [opt]) if matches!(literal(option(opt, "format")?)?, "newline_delimited") => {
            ", multiLine => false, mode => 'FAILFAST'"
        }
        ("json", []) if path.ends_with(".jsonl") => ", multiLine => false, mode => 'FAILFAST'",
        ("parquet", [opt])
            if option(opt, "binary_as_string")?["boolean"]["value"].as_bool() == Some(false) =>
        {
            ""
        }
        ("parquet" | "binaryFile", []) => "",
        _ => return Err(invalid()),
    };
    let (expr, ty) = if reader.eq_ignore_ascii_case("parquet_file_metadata")
        || reader.eq_ignore_ascii_case("parquet_full_metadata")
    {
        if !options.is_empty() || !path.ends_with(".parquet") {
            return Err(invalid());
        }
        let (column, expected) = if reader.eq_ignore_ascii_case("parquet_full_metadata") {
            let dot = &value["dot"];
            understood(dot, "dot", &["this", "field"])?;
            let subscript = &dot["this"]["subscript"];
            understood(subscript, "subscript", &["this", "index"])?;
            if !name(&dot["field"])?.eq_ignore_ascii_case("num_rows")
                || !matches!(
                    subscript["index"]["literal"]["literal_type"].as_str(),
                    Some("number")
                )
                || !matches!(subscript["index"]["literal"]["value"].as_str(), Some("1"))
            {
                return Err(invalid());
            }
            (&subscript["this"]["column"], "parquet_file_metadata")
        } else {
            (&value["column"], "num_rows")
        };
        understood(column, "column", &["name"])?;
        if !name(&column["name"])?.eq_ignore_ascii_case(expected) {
            return Err(invalid());
        }
        ("COUNT(*)".to_owned(), DuckdbType::BIGINT)
    } else if matches!(format, "binaryFile") {
        understood(&value["column"], "column", &["name"])?;
        if !name(&value["column"]["name"])?.eq_ignore_ascii_case("content") {
            return Err(invalid());
        }
        if reader.eq_ignore_ascii_case("read_text") {
            (
                "VALIDATE_UTF8(CAST(`content` AS STRING))".to_owned(),
                DuckdbType::Varchar,
            )
        } else {
            ("`content`".to_owned(), DuckdbType::Blob)
        }
    } else {
        let cast = &value["cast"];
        understood(cast, "cast", &["this", "to"])?;
        let col = &cast["this"]["column"];
        understood(col, "column", &["name"])?;
        let key = name(&col["name"])?;
        if !matches!(cast["to"]["data_type"].as_str(), Some("big_int")) || key.starts_with('_') {
            return Err(invalid());
        }
        (format!("CAST(`{key}` AS BIGINT)"), DuckdbType::BIGINT)
    };
    Ok(Some((
        format!(
            "{prefix}SELECT {expr} AS `{alias}` FROM read_files('{path}', format => '{format}'{extra})"
        ),
        vec![(alias, ty)],
    )))
}

fn option<'a>(node: &'a Value, wanted: &str) -> Result<&'a Value, Refusal> {
    let eq = &node["eq"];
    understood(eq, "eq", &["left", "right"])?;
    let key = &eq["left"]["column"];
    understood(key, "column", &["name"])?;
    if !name(&key["name"])?.eq_ignore_ascii_case(wanted) {
        return Err(outside(
            "file",
            format!("expected the {wanted} reader option"),
        ));
    }
    Ok(&eq["right"])
}
fn file_reader(relation: &Value) -> Result<Option<(&str, &str)>, Refusal> {
    let call = &relation["function"];
    let table = &relation["table"];
    let reader = if let Some(reader) = call["name"].as_str() {
        reader
    } else if table["name"]["name"]
        .as_str()
        .is_some_and(|path| path.ends_with(".parquet"))
    {
        understood(table, "table", &["name"])?;
        "read_parquet"
    } else {
        return Ok(None);
    };
    let format = match reader.to_ascii_lowercase().as_str() {
        "read_csv" | "read_csv_auto" => "csv",
        "read_json_objects" => "text",
        "read_json" | "read_ndjson" | "read_json_auto" | "read_ndjson_auto" => "json",
        "read_parquet" | "parquet_scan" | "parquet_file_metadata" | "parquet_full_metadata" => {
            "parquet"
        }
        "read_blob" | "read_text" => "binaryFile",
        _ => return Ok(None),
    };
    Ok(Some((reader, format)))
}
