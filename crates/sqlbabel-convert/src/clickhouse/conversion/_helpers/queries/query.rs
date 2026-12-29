//! A query to DuckDB: the input fixture, one query block over it, and its clauses.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::dispatch::expression;
use crate::clickhouse::conversion::_helpers::expressions::literals::{
    condition, quoted_text, rendered,
};
use crate::clickhouse::conversion::_helpers::functions::calls::type_property;
use crate::clickhouse::conversion::_helpers::functions::json::dynamic_value;
use crate::clickhouse::conversion::_helpers::functions::rounding::round_down;
use crate::clickhouse::conversion::_helpers::functions::strings::column_text;
use crate::clickhouse::conversion::_helpers::queries::fixture::fixture;
use crate::clickhouse::conversion::_helpers::support::scope::{Column, Scope, Site};
use crate::clickhouse::conversion::_helpers::support::tree::{
    digits_value, field, identifier, list, node_kind, outside, outside_function, quoted, refused,
    understood,
};
use crate::clickhouse::conversion::constants::{
    DECIMAL_OVERFLOW, ORDER_RULE, SELECT_RULE, TYPE_DEFAULT,
};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted, Literal};

/// A common table expression: its name, its DuckDB definition and its columns.
pub(crate) struct Table {
    /// The name.
    pub(crate) name: String,
    /// Number of rows in the VALUES list.
    pub(crate) rows: usize,
    /// `name AS (...)` in DuckDB.
    pub(crate) sql: String,
    /// Its columns.
    pub(crate) columns: Vec<Column>,
}

/// The DuckDB SQL of a statement and its result columns, or the refusal of its first unhandled part.
pub(crate) fn statement(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, ClickHouseType)>), Refusal> {
    match node_kind(node) {
        Some(("select", payload)) => block(payload, log),
        Some((kind, _)) => Err(refused(
            kind,
            format!("no rule converts a {kind} statement"),
        )),
        None => Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        )),
    }
}

/// One query block: `[WITH input AS (...)] SELECT ... [FROM input] [WHERE] [ORDER BY] [LIMIT]`, its results written as the recording reads them.
fn block(
    payload: &Value,
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, ClickHouseType)>), Refusal> {
    let select = understood(
        payload,
        "select",
        &[
            "expressions",
            "from",
            "where_clause",
            "order_by",
            "limit",
            "offset",
            "with",
        ],
    )?;
    let _rule = log.rule(SELECT_RULE);
    let tables = match field(select, "with") {
        Value::Null => Vec::new(),
        with => common_tables(with, log)?,
    };
    let mut scope = from(field(select, "from"), &tables)?;
    let mut sql = String::new();
    if !tables.is_empty() {
        let definitions: Vec<&str> = tables.iter().map(|table| table.sql.as_str()).collect();
        sql.push_str(&format!("WITH {} ", definitions.join(", ")));
    }
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    let items = list(select, "expressions");
    let filter = clause(select, "where_clause")?;
    for item in items {
        let site = Site { log, scope: &scope };
        let projected = projected(item, site, items.len() == 1, filter)?;
        for (name, emitted) in &projected {
            if scope.alias(name).is_some() {
                return Err(refused("alias", format!("`{name}` is defined twice")));
            }
            scope.aliases.push((name.clone(), emitted.clone()));
        }
        outputs.extend(projected);
    }
    if outputs.is_empty() {
        return Err(refused("select", "the query projects nothing".to_owned()));
    }
    distinct_names(outputs.iter().map(|(name, _)| name))?;
    let items: Vec<String> = outputs
        .iter()
        .map(|(name, emitted)| format!("{} AS {}", rendered(emitted), quoted(name)))
        .collect();
    sql.push_str(&format!("SELECT {}", items.join(", ")));
    if let Some(relation) = &scope.relation {
        sql.push_str(&format!(" FROM {}", quoted(relation)));
    }
    let site = Site { log, scope: &scope };
    if let Some(filter) = filter {
        let filtered = expression(filter, site)?;
        sql.push_str(&format!(" WHERE {}", condition(&filtered, "where")?));
    }
    if let Some(order_by) = select.get("order_by").filter(|order| !order.is_null()) {
        let _rule = log.rule(ORDER_RULE);
        sql.push_str(&format!(" ORDER BY {}", order(order_by, site)?));
    }
    if let Some(limit) = select.get("limit").filter(|limit| !limit.is_null()) {
        sql.push_str(&format!(" LIMIT {}", row_count(limit, "limit")?));
    }
    if let Some(offset) = select.get("offset").filter(|offset| !offset.is_null()) {
        sql.push_str(&format!(" OFFSET {}", row_count(offset, "offset")?));
    }
    let columns: Vec<(String, ClickHouseType)> = outputs
        .into_iter()
        .map(|(name, emitted)| (name, emitted.data_type))
        .collect();
    if let Some(message) = scope.rejection.take() {
        return Ok((format!("SELECT error({})", quoted_text(message)), columns));
    }
    Ok((sql, columns))
}

/// A refusal when two names differ only in ASCII case, which DuckDB resolves as one name.
fn distinct_names<'a>(names: impl Iterator<Item = &'a String>) -> Result<(), Refusal> {
    let mut seen: Vec<&String> = Vec::new();
    for name in names {
        if seen.iter().any(|other| other.eq_ignore_ascii_case(name)) {
            return Err(refused(
                "identifier",
                format!(
                    "no rule tells `{name}` from a name equal to it but for case, as DuckDB does not"
                ),
            ));
        }
        seen.push(name);
    }
    Ok(())
}

/// A clause holding one expression, such as `WHERE`.
fn clause<'a>(
    select: &'a serde_json::Map<String, Value>,
    name: &str,
) -> Result<Option<&'a Value>, Refusal> {
    match select.get(name).filter(|clause| !clause.is_null()) {
        None => Ok(None),
        Some(clause) => Ok(Some(field(understood(clause, name, &["this"])?, "this"))),
    }
}

/// The `WITH` list: only the input fixture, `input AS (SELECT * FROM values('...', ...))`.
fn common_tables(with: &Value, log: &ProvenanceLog) -> Result<Vec<Table>, Refusal> {
    let with = understood(with, "with", &["ctes"])?;
    let mut tables: Vec<Table> = Vec::new();
    for cte in list(with, "ctes") {
        let cte = understood(cte, "cte", &["alias", "this"])?;
        let name = identifier(field(cte, "alias"))?;
        if tables.iter().any(|table| table.name == name) {
            return Err(refused("cte", format!("`{name}` is defined twice")));
        }
        tables.push(fixture(&name, field(cte, "this"), log)?);
    }
    Ok(tables)
}

/// The relation the block reads: none, or one common table by name.
fn from(node: &Value, tables: &[Table]) -> Result<Scope, Refusal> {
    if node.is_null() {
        return Ok(Scope::default());
    }
    let from = understood(node, "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Err(refused(
            "from",
            "no rule converts a FROM list of more than one relation".to_owned(),
        ));
    };
    let Some(("table", table)) = node_kind(source) else {
        return Err(refused(
            "from",
            "no rule converts a FROM source other than a named relation".to_owned(),
        ));
    };
    let table = understood(table, "table", &["name"])?;
    let name = identifier(field(table, "name"))?;
    match tables.iter().find(|table| table.name == name) {
        Some(found) => Ok(Scope {
            relation: Some(name),
            rows: found.rows,
            columns: found.columns.clone(),
            ..Scope::default()
        }),
        None => Err(refused(
            "table",
            format!("`{name}` names no relation the statement defines"),
        )),
    }
}

/// Bind a single whole-group column. A scalar context must never absorb an aggregate.
fn aggregate(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let unsupported = || {
        refused(
            "parameterized_agg",
            "no rule converts parameterized_agg".to_owned(),
        )
    };
    let call = understood(
        payload,
        "parameterized_agg",
        &["this", "params", "expressions"],
    )?;
    let Some(("identifier", label)) = node_kind(field(call, "this")) else {
        return Err(unsupported());
    };
    let inputs = list(call, "expressions");
    let mut levels: Vec<&str> = Vec::new();
    for param in list(call, "params") {
        let Some(("literal", level)) = node_kind(param) else {
            return Err(unsupported());
        };
        let level = understood(level, "literal", &["literal_type", "value"])?;
        if !matches!(field(level, "literal_type").as_str(), Some("number")) {
            return Err(unsupported());
        }
        levels.push(field(level, "value").as_str().ok_or_else(unsupported)?);
    }
    if !matches!(levels.len(), 1..=3)
        || !matches!(inputs.len(), 1 | 2)
        || !inputs
            .iter()
            .all(|input| matches!(node_kind(input), Some(("column", _))))
    {
        return Err(unsupported());
    }
    let name = identifier(label)?;
    reduction(&name, &levels, inputs, site)?.ok_or_else(unsupported)
}

/// Bind direct columns for whole-group reductions and projection-only wide casts.
fn column_call(
    payload: &Value,
    site: Site<'_>,
    filtered_alias: bool,
) -> Result<Option<Emitted>, Refusal> {
    use sqlbabel_blocks::steps::models::WideIntegerInput;

    let call = understood(payload, "function", &["name", "args", "set_quantifier"])?;
    let inputs = list(call, "args");
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Ok(None);
    }
    let name = field(call, "name").as_str().unwrap_or_default();
    let dynamic = matches!(
        name,
        "dynamicElement" | "dynamicType" | "isDynamicElementInSharedData"
    );
    if dynamic
        || name.starts_with("normalizeUTF8")
        || name.starts_with("JSONExtractKeys")
        || name.starts_with("JSONExtractArrayRaw")
        || matches!(
            name,
            "format"
                | "printf"
                | "multiMatchAny"
                | "jaroSimilarity"
                | "jaroWinklerSimilarity"
                | "netloc"
                | "cutToFirstSignificantSubdomain"
                | "cutToFirstSignificantSubdomainRFC"
                | "cutToFirstSignificantSubdomainWithWWW"
                | "cutToFirstSignificantSubdomainWithWWWRFC"
                | "extractURLParameters"
                | "extractURLParameterNames"
                | "extractURLParameter"
                | "cutURLParameter"
        )
    {
        if filtered_alias {
            return Err(outside_function(
                name,
                format!("{name} requires a projection whose alias is not used in WHERE"),
            ));
        }
        if dynamic {
            return dynamic_value(name, inputs, site).map(Some);
        }
        return column_text(name, inputs, site).map(Some);
    }
    if matches!(name, "roundDown") {
        return round_down(inputs, site).map(Some);
    }
    if matches!(
        name,
        "toTypeName" | "toColumnTypeName" | DECIMAL_OVERFLOW | TYPE_DEFAULT
    ) {
        return type_property(name, inputs, site).map(Some);
    }
    if !matches!(inputs.len(), 1 | 2)
        || !inputs
            .iter()
            .all(|input| matches!(node_kind(input), Some(("column", _))))
    {
        return Ok(None);
    }
    if let [input] = inputs
        && (name.starts_with("toInt128") || name.starts_with("toUInt128"))
    {
        let value = expression(input, site)?;
        let Some(column) = site
            .scope
            .columns
            .iter()
            .find(|c| quoted(&c.name) == value.sql)
        else {
            return Ok(None);
        };
        let domain = match column.data_type {
            ClickHouseType::Integer { signed, bits } => WideIntegerInput::Integer(signed, bits),
            ClickHouseType::Float64 => {
                let Some((lo, hi)) = column.bounds else {
                    return Ok(None);
                };
                WideIntegerInput::Float64(lo, hi)
            }
            ClickHouseType::String => WideIntegerInput::String(column.max_bytes),
            ClickHouseType::FixedString { length } => WideIntegerInput::FixedString(length),
            _ => return Ok(None),
        };
        return Ok(domain
            .convert(name, &value.sql, column.nullable, site.log)
            .map(|(sql, signed, nullable)| {
                Emitted::typed(sql, ClickHouseType::integer(signed, 128), nullable)
            }));
    }
    reduction(name, &[], inputs, site)
}

/// Keep parameterized and ordinary calls distinct while binding the actual input values once.
fn reduction(
    name: &str,
    levels: &[&str],
    inputs: &[Value],
    site: Site<'_>,
) -> Result<Option<Emitted>, Refusal> {
    use sqlbabel_blocks::steps::models::{ElementKind, ScalarOperand};

    let mut values: Vec<(Emitted, ScalarOperand)> = Vec::new();
    for input in inputs {
        let value = expression(input, site)?;
        let ClickHouseType::Integer { signed, bits } = value.data_type else {
            return Ok(None);
        };
        let ty = ScalarOperand {
            kind: ElementKind::Integer { signed, bits },
            nullable: value.nullable,
        };
        values.push((value, ty));
    }
    let mut operands: Vec<(&str, ScalarOperand, &[i128])> = Vec::new();
    for (value, ty) in &values {
        let Some(column) = site
            .scope
            .columns
            .iter()
            .find(|c| quoted(&c.name) == value.sql)
        else {
            return Ok(None);
        };
        operands.push((value.sql.as_str(), *ty, column.integers.as_slice()));
    }
    if matches!((name, levels), ("intervalLengthSum", [])) {
        return Ok(
            ScalarOperand::interval_length(&operands, site.scope.rows, site.log)
                .map(|sql| Emitted::typed(sql, ClickHouseType::integer(false, 64), false)),
        );
    }
    if let Some((sql, output, array)) =
        ScalarOperand::small_rank((name, levels), &operands, site.scope.rows, site.log)
    {
        let data_type = match (array, output.kind) {
            (
                true,
                ElementKind::Integer {
                    signed: false,
                    bits: 8,
                },
            ) => ClickHouseType::Array {
                element: "UInt8",
                target: "UTINYINT",
                nullable: false,
            },
            (false, ElementKind::Integer { signed, bits }) => ClickHouseType::integer(signed, bits),
            (false, ElementKind::Float32) => ClickHouseType::Float32,
            _ => return Ok(None),
        };
        return Ok(Some(Emitted::typed(sql, data_type, output.nullable)));
    }
    if levels.len() > 1 {
        return Ok(
            ScalarOperand::quartiles((name, levels), &operands, site.scope.rows, site.log).map(
                |(sql, kind)| {
                    let (element, target) = if kind == ElementKind::Float32 {
                        ("Float32", "FLOAT")
                    } else {
                        ("Float64", "DOUBLE")
                    };
                    Emitted::typed(
                        sql,
                        ClickHouseType::Array {
                            element,
                            nullable: false,
                            target,
                        },
                        false,
                    )
                },
            ),
        );
    }
    let level = levels.first().copied();
    if level.is_none()
        && let Some(sql) = ScalarOperand::extreme_pair(name, &operands, site.log)
    {
        let fields = Box::new([
            (ClickHouseType::integer(false, 8), false),
            (ClickHouseType::integer(false, 32), false),
        ]);
        return Ok(Some(Emitted::typed(
            sql,
            ClickHouseType::Tuple(fields),
            values[0].1.nullable,
        )));
    }
    if let Some((sql, output)) =
        ScalarOperand::weighted_reduction((name, level), &operands, site.scope.rows, site.log)
    {
        let ty = match output.kind {
            ElementKind::Float64 => ClickHouseType::Float64,
            ElementKind::Float32 => ClickHouseType::Float32,
            ElementKind::Integer { signed, bits } => ClickHouseType::integer(signed, bits),
            _ => return Ok(None),
        };
        return Ok(Some(Emitted::typed(sql, ty, output.nullable)));
    }
    if level.is_none()
        && let Some((sql, nullable)) =
            ScalarOperand::integer_moments(name, &operands, site.scope.rows, site.log)
    {
        return Ok(Some(Emitted::typed(sql, ClickHouseType::Float64, nullable)));
    }
    let [(value, ty)] = values.as_slice() else {
        return Ok(None);
    };
    if let Some(sql) = ty.interpolated_median(
        (name, level.unwrap_or("0.5")),
        &value.sql,
        (value.bounds, site.scope.rows),
        site.log,
    ) {
        return Ok(Some(Emitted::typed(
            sql,
            ClickHouseType::Float64,
            value.nullable,
        )));
    }
    if let Some(level) = level {
        return Ok(ty
            .exact_median(name, level, &value.sql, site.log)
            .map(|sql| Emitted::typed(sql, value.data_type.clone(), value.nullable)));
    }
    if let Some((sql, bits, nullable)) =
        ty.small_distinct(name, &value.sql, site.scope.rows, site.log)
    {
        return Ok(Some(Emitted::typed(
            sql,
            ClickHouseType::integer(false, bits),
            nullable,
        )));
    }
    if let Some((sql, signed)) = ty.sum_count(name, &value.sql, site.log) {
        let fields = Box::new([
            (ClickHouseType::integer(signed, 64), false),
            (ClickHouseType::integer(false, 64), false),
        ]);
        return Ok(Some(Emitted::typed(
            sql,
            ClickHouseType::Tuple(fields),
            false,
        )));
    }
    let Some((sql, result)) = ty.integer_aggregate(name, &value.sql, site.log) else {
        return Ok(None);
    };
    let data_type = match result.kind {
        ElementKind::Integer { signed, bits } => ClickHouseType::Integer { signed, bits },
        ElementKind::Float64 => ClickHouseType::Float64,
        _ => return Ok(None),
    };
    Ok(Some(Emitted::typed(sql, data_type, result.nullable)))
}

/// An aggregate alias hides even a same-named input. Check before a NULL test can fold away the reference.
fn references(node: &Value, name: &str) -> bool {
    match node {
        Value::Object(fields) => {
            node.pointer("/column/name/name").and_then(Value::as_str) == Some(name)
                || fields.values().any(|child| references(child, name))
        }
        Value::Array(items) => items.iter().any(|child| references(child, name)),
        _ => false,
    }
}

/// A projection item's result columns: an aliased expression, a column, or `*`.
fn projected(
    item: &Value,
    site: Site<'_>,
    single: bool,
    filter: Option<&Value>,
) -> Result<Vec<(String, Emitted)>, Refusal> {
    let mut item = item;
    while let Some(("annotated", payload)) = node_kind(item) {
        let annotation = understood(payload, "annotated", &["this"])?;
        item = field(annotation, "this");
    }
    match node_kind(item) {
        Some(("alias", payload)) => {
            let alias = understood(payload, "alias", &["this", "alias"])?;
            let name = identifier(field(alias, "alias"))?;
            let value = field(alias, "this");
            let filtered_alias = single && filter.is_some_and(|node| references(node, &name));
            let reduced = match (single, node_kind(value)) {
                (true, Some(("parameterized_agg", payload))) => Some(aggregate(payload, site)?),
                (true, Some(("function", payload))) => column_call(payload, site, filtered_alias)?,
                _ => None,
            };
            if let Some(reduced) = reduced {
                if filtered_alias {
                    if matches!(reduced.data_type, ClickHouseType::Integer { bits: 128, .. }) {
                        return Err(refused(
                            "where",
                            "no rule filters on a wide integer alias".to_owned(),
                        ));
                    }
                    return Err(refused(
                        "parameterized_agg",
                        "WHERE cannot reference an aggregate alias".to_owned(),
                    ));
                }
                return Ok(vec![(name, reduced)]);
            }
            Ok(vec![(name, expression(value, site)?)])
        }
        Some(("column", payload)) => {
            let column = understood(payload, "column", &["name"])?;
            let name = identifier(field(column, "name"))?;
            Ok(vec![(name, expression(item, site)?)])
        }
        Some(("star", payload)) => {
            understood(payload, "star", &[])?;
            if site.scope.columns.is_empty() {
                return Err(refused(
                    "star",
                    "`*` reads no relation's columns".to_owned(),
                ));
            }
            site.scope
                .columns
                .iter()
                .map(|column| {
                    Ok((
                        column.name.clone(),
                        Emitted {
                            bounds: column.bounds,
                            ..Emitted::typed(
                                quoted(&column.name),
                                column.data_type.clone(),
                                column.nullable,
                            )
                        },
                    ))
                })
                .collect()
        }
        _ => {
            let emitted = expression(item, site)?;
            match literal_name(item, &emitted) {
                Some(name) => Ok(vec![(name, emitted)]),
                None => Err(refused(
                    "select",
                    "no rule names a result column that is neither aliased nor a column, as ClickHouse names it by its text".to_owned(),
                )),
            }
        }
    }
}

/// The name ClickHouse gives an unaliased number or NULL literal, a negated one included: its value, a whole float with a trailing point.
fn literal_name(item: &Value, emitted: &Emitted) -> Option<String> {
    let literal = match node_kind(item)? {
        ("null", _) => return Some("NULL".to_owned()),
        ("neg", neg) => neg.get("this")?,
        _ => item,
    };
    match node_kind(literal)? {
        ("literal", payload)
            if matches!(
                payload.get("literal_type").and_then(Value::as_str),
                Some("number")
            ) => {}
        ("column", _) => {}
        _ => return None,
    }
    match emitted.literal.as_ref()? {
        Literal::Integer(number) => Some(number.to_string()),
        Literal::Float(bits) => {
            let value = f64::from_bits(*bits);
            match value {
                _ if value.is_nan() => Some("nan".to_owned()),
                _ if value.is_infinite() => {
                    Some(format!("{}inf", if value < 0.0 { "-" } else { "" }))
                }
                _ if (1.0e-5..1.0e15).contains(&value.abs()) => {
                    let digits = format!("{value:?}");
                    Some(
                        digits
                            .strip_suffix(".0")
                            .map_or(digits.clone(), |whole| format!("{whole}.")),
                    )
                }
                _ => None,
            }
        }
        Literal::Text(_) => None,
    }
}

/// `ORDER BY` keys: ClickHouse sorts NULLs last in either direction unless told otherwise; keys of a type whose order DuckDB may not share are refused.
fn order(order_by: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let order_by = understood(order_by, "order_by", &["expressions"])?;
    let mut keys: Vec<String> = Vec::new();
    for item in list(order_by, "expressions") {
        let item = understood(item, "ordered", &["this", "desc", "nulls_first"])?;
        let key = expression(field(item, "this"), site)?;
        if !(key.data_type.range().is_some()
            || matches!(
                key.data_type,
                ClickHouseType::String
                    | ClickHouseType::Date
                    | ClickHouseType::Date32
                    | ClickHouseType::DateTime
                    | ClickHouseType::DateTime64 { .. }
                    | ClickHouseType::Decimal { .. }
            ))
        {
            return Err(outside(
                "ordered",
                format!(
                    "no rule orders {} values as ClickHouse does",
                    key.data_type.written()
                ),
            ));
        }
        let descending = field(item, "desc").as_bool() == Some(true);
        let nulls_first = field(item, "nulls_first").as_bool() == Some(true);
        let mut text = match key.literal {
            Some(_) => {
                return Err(refused(
                    "ordered",
                    "no rule orders by a constant, which ClickHouse does not read as a position"
                        .to_owned(),
                ));
            }
            None => key.sql.clone(),
        };
        if descending {
            text.push_str(" DESC");
        }
        if key.nullable {
            text.push_str(match nulls_first {
                true => " NULLS FIRST",
                false => " NULLS LAST",
            });
        }
        keys.push(text);
    }
    Ok(keys.join(", "))
}

/// A `LIMIT` or `OFFSET` of a non-negative integer literal.
fn row_count(node: &Value, kind: &str) -> Result<String, Refusal> {
    let payload = understood(node, kind, &["this", "expression"])?;
    let value = match (field(payload, "this"), field(payload, "expression")) {
        (Value::Null, value) | (value, Value::Null) => value,
        _ => {
            return Err(refused(kind, format!("no rule converts this {kind}")));
        }
    };
    match node_kind(value) {
        Some(("literal", literal)) => {
            let literal = understood(literal, "literal", &["literal_type", "value"])?;
            match (
                field(literal, "literal_type").as_str(),
                field(literal, "value").as_str().and_then(digits_value),
            ) {
                (Some("number"), Some(count)) => Ok(count.to_string()),
                _ => Err(refused(
                    kind,
                    format!("no rule converts a {kind} other than a whole number"),
                )),
            }
        }
        _ => Err(refused(
            kind,
            format!("no rule converts a {kind} other than a whole number"),
        )),
    }
}
