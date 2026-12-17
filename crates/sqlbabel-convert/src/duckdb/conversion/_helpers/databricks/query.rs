//! A SELECT reads only its own typed rows, never an external relation.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::aggregates::{
    distinct_keys, key, projection, qualify,
};
use crate::duckdb::conversion::_helpers::databricks::casts::text_values;
use crate::duckdb::conversion::_helpers::databricks::expressions::{column, expression, name};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::lambdas::nonempty;
use crate::duckdb::conversion::_helpers::databricks::lists::{element_type, stable_column};
use crate::duckdb::conversion::_helpers::databricks::math::{numeric_values, rounded_result};
use crate::duckdb::conversion::_helpers::databricks::records::record_projection;
use crate::duckdb::conversion::_helpers::databricks::series::source;
use crate::duckdb::conversion::_helpers::databricks::temporal::infinite_literal;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, list, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{
    FIXTURE_RULE, FULL_SAMPLE_PERCENT, LIST_RULE, QUERY_RULE,
};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

pub(crate) fn query(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let _rule = log.rule(QUERY_RULE);
    let select = understood(
        &node["select"],
        "select",
        &[
            "expressions",
            "with",
            "from",
            "where_clause",
            "group_by",
            "windows",
            "qualify",
            "order_by",
            "limit",
            "offset",
            "fetch",
        ],
    )?;
    let mut sql = String::new();
    let mut fixture = None;
    if !field(select, "with").is_null() {
        let (alias, body, columns) = fixture_rows(field(select, "with"), log)?;
        sql = format!("WITH `{alias}` AS ({body}) ");
        fixture = Some((alias, columns));
    }
    let (from, mut input) = relation(select, fixture, log)?;
    input.grouped = !field(select, "group_by").is_null();
    if let Some([key]) = field(select, "group_by")["expressions"]
        .as_array()
        .map(Vec::as_slice)
        && let Some(node) = key.get("column")
    {
        input.singleton_groups = input.distinct.contains(&column(node, &input.columns)?.0);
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
    let (projection, output) = project(list(select, "expressions"), Some(&input), log)?;
    let columns = output.columns;
    let order = field(select, "order_by");
    if log.divergence_mark() > 0 {
        let invalid = || {
            outside(
                "select",
                "rounded results require ungrouped rows ordered only by input columns".to_owned(),
            )
        };
        if input.grouped || !order["all"].is_null() {
            return Err(invalid());
        }
        if let Some(keys) = order["expressions"].as_array() {
            for key in keys {
                let term = name(&key["this"]["column"]["name"])?;
                if columns
                    .iter()
                    .any(|(alias, _)| alias.eq_ignore_ascii_case(&term))
                {
                    return Err(invalid());
                }
            }
        }
    }
    if !output.infinite.is_empty()
        || columns
            .iter()
            .any(|(_, ty)| matches!(ty, DuckdbType::Time | DuckdbType::Interval))
    {
        return Err(outside(
            "select",
            "no native Databricks result for this projected value".to_owned(),
        ));
    }
    sql.push_str(&format!("SELECT {projection}{from}"));
    if !field(select, "where_clause").is_null() {
        let predicate = understood(field(select, "where_clause"), "where", &["this"])?;
        let (filter, ty) = expression(field(predicate, "this"), &input, log)?;
        if ty != DuckdbType::Boolean {
            return Err(outside("where", "expected a boolean predicate".to_owned()));
        }
        sql.push_str(&format!(" WHERE {filter}"));
    }
    if input.grouped {
        let group = understood(field(select, "group_by"), "group_by", &["expressions"])?;
        let keys = list(group, "expressions")
            .iter()
            .map(|item| key(item, &input))
            .collect::<Result<Vec<_>, _>>()?;
        if keys.is_empty() {
            return Err(outside("group_by", "expected grouping columns".to_owned()));
        }
        sql.push_str(&format!(" GROUP BY {}", keys.join(", ")));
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
    sql.push_str(&order_and_limit(select, &input, &columns, log)?);
    Ok((sql, columns))
}

fn order_and_limit(
    select: &Payload,
    input: &Input,
    columns: &Columns,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let mut sql = String::new();
    let mut total_order = false;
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
                if matches!(ty, DuckdbType::List(_)) {
                    return Err(outside("order_by", "cannot order collections".to_owned()));
                }
                terms.push(order_term(
                    &format!("`{alias}`"),
                    flag(all, "desc"),
                    flag(all, "nulls_first"),
                ));
            }
        }
        for item in list(order, "expressions") {
            let term = understood(item, "order_by", &["this", "desc", "nulls_first"])?;
            let key = &field(term, "this")["column"];
            let (sql, ty) = if key["table"].is_null() {
                let (alias, ty) = column(key, columns).or_else(|_| column(key, &input.columns))?;
                if list(select, "expressions")
                    .iter()
                    .all(|item| item.get("column").is_some())
                {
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
                expression(field(term, "this"), input, log)?
            };
            if matches!(
                ty,
                DuckdbType::Interval | DuckdbType::List(_) | DuckdbType::Array { .. }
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

fn fixture_rows(node: &Value, log: &ProvenanceLog) -> Result<(String, String, Input), Refusal> {
    let _rule = log.rule(FIXTURE_RULE);
    let with = understood(node, "with", &["ctes"])?;
    let [cte] = list(with, "ctes") else {
        return Err(refused(
            "with",
            "expected a single literal relation".to_owned(),
        ));
    };
    let cte = understood(cte, "cte", &["alias", "this"])?;
    let alias = name(field(cte, "alias"))?;
    let (body, mut columns) = rows(field(cte, "this"), log)?;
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
    columns.distinct = distinct_keys(field(cte, "this"), &columns);
    for (index, (name, ty)) in columns.columns.iter().enumerate() {
        if matches!(
            ty,
            DuckdbType::Varchar
                | DuckdbType::Json
                | DuckdbType::Uuid
                | DuckdbType::Interval
                | DuckdbType::Date
                | DuckdbType::Timestamp
                | DuckdbType::TimestampTz
        ) && let Some(values) = text_values(field(cte, "this"), index)
        {
            columns.text_values.push((name.clone(), values));
        }
        if matches!(ty, DuckdbType::Double | DuckdbType::Signed { .. })
            && let Some(values) = numeric_values(field(cte, "this"), index)
        {
            columns.numeric_values.push((name.clone(), values));
        }
        if matches!(ty, DuckdbType::List(_)) && nonempty(field(cte, "this"), index) {
            columns.nonempty_lists.push(name.clone());
        }
        if matches!(ty, DuckdbType::List(_)) && stable_column(field(cte, "this"), index) {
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
            [relation] => values(&relation["subquery"], log)?,
            _ => return Err(refused("from", "expected one input relation".to_owned())),
        }
    })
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

fn project(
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
            Some(("column", payload)) => (column(payload, &input.columns)?.0, item),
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
