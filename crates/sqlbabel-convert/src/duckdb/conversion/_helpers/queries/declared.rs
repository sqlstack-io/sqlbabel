//! Bind physical tables by their full declared path. Unlike inline fixtures, their rows are unknown.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, outside, refused, understood, unresolved_node,
};
use crate::duckdb::conversion::constants::{MAX_DECIMAL_PRECISION, QUERY_RULE};
use crate::duckdb::conversion::models::DuckdbType;

/// Target SQL, ordered result columns and any warning about a changed label.
type Projection = (String, Columns, Option<String>);

/// Leave CTEs, file readers and derived relations to the self-contained query rules.
pub(crate) fn declared_query(
    node: &Value,
    tables: &Payload,
    (log, target): (&ProvenanceLog, Dialect),
) -> Option<Result<Projection, Refusal>> {
    let select = node.get("select")?;
    let [source] = select["from"]["expressions"].as_array()?.as_slice() else {
        return None;
    };
    let table = source.get("table")?;
    if !select["with"].is_null() || !plain(table["name"]["name"].as_str()?) {
        return None;
    }
    let _rule = log.rule(QUERY_RULE);
    Some(project((select, table), tables, target))
}

fn plain(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn name(node: &Value) -> Result<String, Refusal> {
    let value = identifier(node)?;
    if !plain(&value) {
        return Err(outside(
            "identifier",
            format!("unsupported identifier `{value}`"),
        ));
    }
    Ok(value)
}

fn project(
    (select, table): (&Value, &Value),
    tables: &Payload,
    target: Dialect,
) -> Result<Projection, Refusal> {
    let table = understood(table, "table", &["name", "schema", "catalog", "alias"])?;
    let path = ["catalog", "schema", "name"]
        .into_iter()
        .map(|key| field(table, key))
        .filter(|part| !part.is_null())
        .map(name)
        .collect::<Result<Vec<_>, _>>()?
        .join(".");
    let (declared, columns) = tables
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(&path))
        .ok_or_else(|| {
            unresolved_node(
                "table",
                format!("`{path}` is not declared in the project's sources"),
            )
        })?;
    let select = understood(select, "select", &["expressions", "from"])?;
    understood(field(select, "from"), "from", &["expressions"])?;
    let qualifier = match field(table, "alias") {
        Value::Null => name(field(table, "name"))?,
        alias => name(alias)?,
    };
    let quote = |key: &str| match target {
        Dialect::Snowflake => super::snowflake::quoted(key),
        _ => Ok(format!("`{key}`")),
    };
    let alias_sql = quote(&qualifier)?;
    let reference =
        |key: &str| -> Result<String, Refusal> { Ok(format!("{alias_sql}.{}", quote(key)?)) };
    let input = declared_columns(columns)?;
    let binding = (
        qualifier.as_str(),
        field(table, "alias").is_null().then_some(path.as_str()),
    );
    let mut warning = None;
    let items = list(select, "expressions");
    let mut sql: Vec<String> = Vec::new();
    let mut output = Columns::new();
    for item in items {
        if let Some(star) = item.get("star") {
            let star = understood(star, "star", &["table"])?;
            check_qualifier(star, &qualifier)?;
            for (key, ty) in &input {
                sql.push(reference(key)?);
                output.push((key.clone(), *ty));
            }
            continue;
        }
        let (expr, alias) = match node_kind(item) {
            Some(("alias", alias)) => {
                let fields = understood(alias, "alias", &["this", "alias"])?;
                (field(fields, "this"), Some(name(field(fields, "alias"))?))
            }
            _ => (item, None),
        };
        let (value, key, ty) = if let Some(function) = expr.get("function") {
            let call = understood(function, "function", &["name", "args", "set_quantifier"])?;
            let [arg] = list(call, "args") else {
                return Err(refused("function", "expected one SUM input".to_owned()));
            };
            if items.len() != 1
                || !field(call, "name")
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("sum"))
                || !matches!(field(call, "set_quantifier").as_str(), None | Some("none"))
            {
                return Err(refused(
                    "function",
                    "expected a single ordinary SUM".to_owned(),
                ));
            }
            let (key, ty, spelling) = column(arg, binding, &input)?;
            let (scale, result) = match ty {
                DuckdbType::Decimal { scale, .. } => (
                    scale,
                    DuckdbType::Decimal {
                        precision: 38,
                        scale,
                    },
                ),
                DuckdbType::Signed { .. } => (0, DuckdbType::Hugeint),
                _ => {
                    return Err(outside(
                        "sum",
                        format!("SUM needs an exact number, got {}", ty.name()),
                    ));
                }
            };
            let wide = match target {
                Dialect::BigQuery => "BIGNUMERIC".to_owned(),
                Dialect::Snowflake if scale == MAX_DECIMAL_PRECISION => {
                    return Err(outside(
                        "sum",
                        "Snowflake NUMBER supports at most 37 fractional digits".to_owned(),
                    ));
                }
                Dialect::Snowflake => format!("NUMBER(38, {scale})"),
                _ => format!("DECIMAL(38, {scale})"),
            };
            let sum = format!("SUM(CAST({} AS {wide}))", reference(&key)?);
            let sum = match (target, result) {
                (Dialect::BigQuery, DuckdbType::Decimal { scale, .. }) => format!(
                    "IF(ABS({sum}) >= BIGNUMERIC '1e{}', ERROR('Overflow in SUM of DECIMAL'), {sum})",
                    38 - scale
                ),
                (Dialect::BigQuery, DuckdbType::Hugeint) => format!(
                    "IF({sum} < BIGNUMERIC '{}' OR {sum} > BIGNUMERIC '{}', ERROR('Overflow in SUM of integers'), {sum})",
                    i128::MIN,
                    i128::MAX
                ),
                _ => sum,
            };
            let label = sum_label(&spelling);
            if alias.is_none() && target == Dialect::BigQuery {
                warning = Some(format!(
                    "BigQuery cannot use parentheses in column names. Renamed `{label}` to `sum_{key}`. Supply an explicit alias to choose the result name."
                ));
                (sum, format!("sum_{key}"), result)
            } else {
                (sum, label, result)
            }
        } else {
            let (key, ty, _) = column(expr, binding, &input)?;
            (reference(&key)?, key, ty)
        };
        let result = alias.unwrap_or(key);
        sql.push(format!("{value} AS {}", quote(&result)?));
        output.push((result, ty));
    }
    unique(&output)?;
    let relation = declared
        .split('.')
        .map(quote)
        .collect::<Result<Vec<_>, _>>()?
        .join(".");
    Ok((
        format!("SELECT {} FROM {relation} AS {alias_sql}", sql.join(", ")),
        output,
        warning,
    ))
}

/// DuckDB quotes every keyword class in implicit result names, even unreserved words.
fn sum_label(spelling: &str) -> String {
    let parts = spelling.split('.').map(|part| {
        if sqlbabel_parse::duckdb::classify(part) == Default::default() {
            part.to_owned()
        } else {
            format!("\"{part}\"")
        }
    });
    format!("sum({})", parts.collect::<Vec<_>>().join("."))
}

fn check_qualifier(fields: &Payload, qualifier: &str) -> Result<(), Refusal> {
    if !field(fields, "table").is_null() {
        let given = name(field(fields, "table"))?;
        if !given.eq_ignore_ascii_case(qualifier) {
            return Err(unresolved_node(
                "column",
                format!("no input named `{given}`"),
            ));
        }
    }
    Ok(())
}

fn column(
    node: &Value,
    (qualifier, path): (&str, Option<&str>),
    input: &Columns,
) -> Result<(String, DuckdbType, String), Refusal> {
    let (key, spelling) = if let Some(full) = node.get("name_path") {
        let fields = understood(full, "name_path", &["parts"])?;
        let Some((last, parts)) = list(fields, "parts").split_last() else {
            return Err(refused("column", "empty column path".to_owned()));
        };
        let prefix = parts
            .iter()
            .map(name)
            .collect::<Result<Vec<_>, _>>()?
            .join(".");
        if !path.is_some_and(|path| path.eq_ignore_ascii_case(&prefix)) {
            return Err(unresolved_node(
                "column",
                format!("no input named `{prefix}`"),
            ));
        }
        let key = name(last)?;
        let spelling = format!("{prefix}.{key}");
        (key, spelling)
    } else {
        let fields = understood(&node["column"], "column", &["name", "table"])?;
        check_qualifier(fields, qualifier)?;
        let key = name(field(fields, "name"))?;
        let spelling = match field(fields, "table") {
            Value::Null => key.clone(),
            table => format!("{}.{key}", name(table)?),
        };
        (key, spelling)
    };
    input
        .iter()
        .find(|(column, _)| column.eq_ignore_ascii_case(&key))
        .map(|(column, ty)| (column.clone(), *ty, spelling))
        .ok_or_else(|| {
            unresolved_node(
                "column",
                format!("`{qualifier}` has no declared column `{key}`"),
            )
        })
}

fn unique(columns: &Columns) -> Result<(), Refusal> {
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (key, _) in columns {
        if !seen.insert(key.to_ascii_lowercase()) {
            return Err(outside("column", format!("repeated column `{key}`")));
        }
    }
    Ok(())
}

fn declared_columns(columns: &Value) -> Result<Columns, Refusal> {
    let mut input = Columns::new();
    for entry in columns.as_array().into_iter().flatten() {
        let Some(key) = entry[0].as_str().filter(|key| plain(key)) else {
            return Err(outside(
                "column",
                "expected a plain source column".to_owned(),
            ));
        };
        let spelling = entry[1].as_str().unwrap_or_default();
        let ty = source_type(spelling).ok_or_else(|| {
            outside(
                "column",
                format!("unsupported DuckDB type `{spelling}` for `{key}`"),
            )
        })?;
        input.push((key.to_owned(), ty));
    }
    unique(&input)?;
    Ok(input)
}

fn source_type(spelling: &str) -> Option<DuckdbType> {
    Some(match spelling.trim().to_ascii_uppercase().as_str() {
        "INTEGER" | "INT" => DuckdbType::INTEGER,
        "BIGINT" => DuckdbType::BIGINT,
        "VARCHAR" | "TEXT" => DuckdbType::Varchar,
        "BOOLEAN" | "BOOL" => DuckdbType::Boolean,
        "DATE" => DuckdbType::Date,
        "TIMESTAMP" => DuckdbType::Timestamp,
        decimal => {
            let params = decimal
                .strip_prefix("DECIMAL")?
                .trim()
                .strip_prefix('(')?
                .strip_suffix(')')?;
            let (precision, scale) = params.split_once(',')?;
            let (Ok(precision), Ok(scale)) =
                (precision.trim().parse::<u8>(), scale.trim().parse::<u8>())
            else {
                return None;
            };
            if !(1..=38).contains(&precision) || scale > precision {
                return None;
            }
            DuckdbType::Decimal { precision, scale }
        }
    })
}
