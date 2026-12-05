//! Aggregates whose result follows the order they read rows in: `array_agg`, the JSON aggregates, `any_value` and `string_agg`. A call converts in its own `ORDER BY`, behind a guard that raises where rows tied on every key, or rows of an unordered call, hold different values.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::bytes::{bytea_sql, is_bytea_constant};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::json::to_json;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::strings::{is_text_like, text_sql};
use crate::postgres::conversion::_helpers::expressions::xml::as_xml;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, outside_function, refused_function, understood,
};
use crate::postgres::conversion::constants::{
    AGGREGATE_ORDER_DIVERGENCE, AGGREGATE_ORDER_ERROR, COLLECTED_AGGREGATES, DUPLICATE_KEY_ERROR,
    NULL_KEY_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// A collected call's rows: its `ORDER BY` written out, the keys' SQL, and its `FILTER` condition.
struct Order<'a> {
    clause: String,
    keys: Vec<String>,
    filter: Option<&'a str>,
}

impl Order<'_> {
    /// The rows' condition with `extra`, as a `FILTER` clause; empty when there is none.
    fn rows(&self, extra: Option<&str>) -> String {
        let conditions: Vec<&str> = self.filter.into_iter().chain(extra).collect();
        match conditions.is_empty() {
            true => String::new(),
            false => format!(" FILTER (WHERE {})", conditions.join(" AND ")),
        }
    }

    /// The test that rows the order leaves tied hold different `values`, among those passing `extra`; `None` when the order is the one value itself.
    fn ties(&self, values: &[(&str, &str)], extra: Option<&str>) -> Option<String> {
        if let [(_, value)] = values
            && self.keys.iter().map(String::as_str).eq([*value])
        {
            return None;
        }
        let keys: Vec<String> = self
            .keys
            .iter()
            .enumerate()
            .map(|(index, key)| format!("'k{}': {key}", index + 1))
            .collect();
        let held: Vec<String> = keys
            .iter()
            .cloned()
            .chain(values.iter().map(|(name, sql)| format!("'{name}': {sql}")))
            .collect();
        let rows = self.rows(extra);
        let tied = match keys.is_empty() {
            true => "1".to_owned(),
            false => format!("count(DISTINCT {{{}}}){rows}", keys.join(", ")),
        };
        Some(format!(
            "count(DISTINCT {{{}}}){rows} > {tied}",
            held.join(", ")
        ))
    }
}

/// Whether DuckDB orders and tells apart values of `data_type` as PostgreSQL does, so a key or a guarded value of it reads rows alike.
fn comparable(data_type: PostgresType) -> bool {
    use PostgresType as T;
    data_type.is_exact()
        || is_text_like(&typed(String::new(), data_type))
        || matches!(
            data_type,
            T::Boolean | T::Date | T::Timestamp | T::Uuid | T::Null
        )
}

/// The call's `ORDER BY` keys, each ascending with NULLs last unless written otherwise, as PostgreSQL sorts; `bytea` keys sort byte by byte, unsigned, a prefix first, in both engines.
fn order<'a>(
    name: &str,
    written: &[Value],
    filter: Option<&'a str>,
    site: Site<'_>,
) -> Result<Order<'a>, Refusal> {
    let mut clause: Vec<String> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    for ordered in written {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let key = expression(field(ordered, "this"), site)?;
        if !comparable(key.data_type) && key.data_type != PostgresType::Bytea {
            return Err(refused_function(
                name,
                format!(
                    "no rule orders {name} by {}, which DuckDB may sort or tell apart otherwise",
                    key.data_type.name()
                ),
            ));
        }
        let desc = flag(ordered, "desc");
        let nulls = field(ordered, "nulls_first").as_bool().unwrap_or(desc);
        let sql = text_sql(&key);
        clause.push(format!(
            "{sql} {} NULLS {}",
            if desc { "DESC" } else { "ASC" },
            if nulls { "FIRST" } else { "LAST" }
        ));
        keys.push(sql);
    }
    Ok(Order {
        clause: match clause.is_empty() {
            true => String::new(),
            false => format!(" ORDER BY {}", clause.join(", ")),
        },
        keys,
        filter,
    })
}

/// `body` behind `checks`, each a test and its quoted message, as one CASE of type `duckdb_type`.
fn behind(checks: &[(String, String)], body: &str, duckdb_type: &str) -> String {
    if checks.is_empty() {
        return body.to_owned();
    }
    let raises: String = checks
        .iter()
        .map(|(test, message)| format!("WHEN {test} THEN CAST(error({message}) AS {duckdb_type}) "))
        .collect();
    format!("(CASE {raises}ELSE {body} END)")
}

/// The row-order guard of `ties`, logged as the divergence it raises.
fn order_check(name: &str, ties: Option<String>, site: Site<'_>) -> Vec<(String, String)> {
    let Some(ties) = ties else {
        return Vec::new();
    };
    site.log.divergence(
        AGGREGATE_ORDER_DIVERGENCE,
        &format!("fn:{}", name.to_ascii_uppercase()),
    );
    vec![(
        ties,
        quoted_text(&format!(
            "{AGGREGATE_ORDER_DIVERGENCE}: {AGGREGATE_ORDER_ERROR}"
        )),
    )]
}

/// `value` as text JSON writes, or the refusal of a type no rule writes as PostgreSQL does.
fn json_value(name: &str, value: &Emitted, target: PostgresType) -> Result<Emitted, Refusal> {
    to_json(value, target).ok_or_else(|| {
        refused_function(
            name,
            format!(
                "no rule writes {} as {name} writes it",
                value.data_type.name()
            ),
        )
    })
}

/// A collected aggregate's call; `None` for another aggregate.
pub(crate) fn collected(
    name: &str,
    args: &[Emitted],
    (written, filter, distinct): (&[Value], Option<&str>, bool),
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if !COLLECTED_AGGREGATES.contains(&name) {
        return None;
    }
    Some(
        order(name, written, filter, site).and_then(|order| match distinct {
            false => collect(name, args, &order, site),
            true => distinct_string_agg(name, args, &order),
        }),
    )
}

/// `string_agg(DISTINCT)` with a literal separator, ordered by its value alone, so its order has no ties; every other DISTINCT call is refused.
fn distinct_string_agg(
    name: &str,
    args: &[Emitted],
    order: &Order<'_>,
) -> Result<Emitted, Refusal> {
    if let ("string_agg", [value, separator]) = (name, args)
        && is_text_like(value)
        && matches!(separator.literal, Some(Literal::Text(_)))
    {
        let x = text_sql(value);
        if order.ties(&[("v", &x)], None).is_none() {
            let body = format!(
                "string_agg(DISTINCT {x}, {}{}){}",
                text_sql(separator),
                order.clause,
                order.rows(None)
            );
            return Ok(typed(body, PostgresType::Text));
        }
    }
    Err(refused_function(
        name,
        format!(
            "no rule converts {name} with DISTINCT but string_agg with a literal separator ordered by its value alone"
        ),
    ))
}

/// One collected aggregate over its converted arguments.
fn collect(
    name: &str,
    args: &[Emitted],
    order: &Order<'_>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let strict = name.ends_with("_strict");
    if let [value] = args
        && matches!(
            name,
            "array_agg"
                | "any_value"
                | "json_agg"
                | "json_agg_strict"
                | "jsonb_agg"
                | "jsonb_agg_strict"
        )
    {
        if value.data_type == T::Null || matches!(value.literal, Some(Literal::Text(_))) {
            return Err(refused_function(
                name,
                format!(
                    "no rule converts {name} of an untyped literal, whose type PostgreSQL cannot resolve"
                ),
            ));
        }
        if matches!(value.data_type, T::Bpchar { .. }) && !name.starts_with("json") {
            return Err(refused_function(
                name,
                format!("no rule keeps the padding of a character(n) value in {name}"),
            ));
        }
    }
    match (name, args) {
        ("array_agg", [value]) => {
            let result = match value.data_type {
                T::Integer => T::IntegerArray,
                data_type if is_text_like(&typed(String::new(), data_type)) => T::TextArray,
                _ => return Err(wrong(name, args)),
            };
            let x = text_sql(value);
            let checks = order_check(name, order.ties(&[("v", &x)], None), site);
            let body = format!("list({x}{}){}", order.clause, order.rows(None));
            Ok(typed(behind(&checks, &body, &result.duckdb_name()), result))
        }
        ("any_value", [value]) if order.keys.is_empty() && comparable(value.data_type) => {
            let x = text_sql(value);
            let not_null = format!("{x} IS NOT NULL");
            let checks = order_check(name, order.ties(&[("v", &x)], Some(&not_null)), site);
            let body = format!("any_value({x}){}", order.rows(None));
            let result = match value.data_type {
                T::Bpchar { .. } => T::Text,
                data_type => data_type,
            };
            Ok(typed(behind(&checks, &body, &result.duckdb_name()), result))
        }
        ("string_agg", [value, separator]) if is_text_like(value) && is_text_like(separator) => {
            let (x, s) = (text_sql(value), text_sql(separator));
            let not_null = format!("{x} IS NOT NULL");
            let literal = matches!(separator.literal, Some(Literal::Text(_)));
            let values: Vec<(&str, &str)> = match literal {
                true => vec![("v", &x)],
                false => vec![("v", &x), ("s", &s)],
            };
            let checks = order_check(name, order.ties(&values, Some(&not_null)), site);
            let body = match literal {
                true => format!("string_agg({x}, {s}{}){}", order.clause, order.rows(None)),
                false => format!(
                    "array_to_string(list_transform(list({{'v': {x}, 's': {s}}}{}){}, \
                     lambda e, i: CASE WHEN i = 1 THEN e['v'] ELSE coalesce(e['s'], '') || e['v'] END), '')",
                    order.clause,
                    order.rows(Some(&not_null))
                ),
            };
            Ok(typed(behind(&checks, &body, "VARCHAR"), T::Text))
        }
        ("string_agg", [value, separator])
            if value.data_type == T::Bytea
                && let Some(s) = bytea_sql(separator) =>
        {
            let x = value.sql.clone();
            let not_null = format!("{x} IS NOT NULL");
            let literal = is_bytea_constant(&s);
            let values: Vec<(&str, &str)> = match literal {
                true => vec![("v", &x)],
                false => vec![("v", &x), ("s", &s)],
            };
            let checks = order_check(name, order.ties(&values, Some(&not_null)), site);
            let body = match literal {
                true => format!(
                    "unhex(string_agg(hex({x}), hex({s}){}){})",
                    order.clause,
                    order.rows(None)
                ),
                false => format!(
                    "unhex(array_to_string(list_transform(list({{'v': hex({x}), 's': hex({s})}}{}){}, \
                     lambda e, i: CASE WHEN i = 1 THEN e['v'] ELSE coalesce(e['s'], '') || e['v'] END), ''))",
                    order.clause,
                    order.rows(Some(&not_null))
                ),
            };
            Ok(typed(behind(&checks, &body, "BLOB"), T::Bytea))
        }
        ("json_agg" | "json_agg_strict" | "jsonb_agg" | "jsonb_agg_strict", [value]) => {
            let jsonb = name.starts_with("jsonb");
            let target = if jsonb { T::Jsonb } else { T::Json };
            let element = json_value(name, value, target)?;
            let x = text_sql(value);
            let not_null = format!("{x} IS NOT NULL");
            let kept = strict.then_some(not_null.as_str());
            let checks = order_check(name, order.ties(&[("v", &x)], kept), site);
            let rows = order.rows(kept);
            let listed = match jsonb {
                true => format!("to_json(list({}{}){rows})", element.sql, order.clause),
                false => format!(
                    "'[' || array_to_string(list(coalesce(CAST({} AS VARCHAR), 'null'){}){rows}, ', ') || ']'",
                    element.sql, order.clause
                ),
            };
            let body = match (strict, jsonb) {
                (false, _) => listed,
                (true, true) => format!(
                    "CASE WHEN count(*){} > 0 THEN coalesce({listed}, CAST('[]' AS JSON)) END",
                    order.rows(None)
                ),
                (true, false) => format!(
                    "CASE WHEN count(*){} > 0 THEN coalesce({listed}, '[]') END",
                    order.rows(None)
                ),
            };
            let result = if jsonb { T::Jsonb } else { T::JsonText };
            Ok(typed(behind(&checks, &body, &result.duckdb_name()), result))
        }
        ("xmlagg", [value]) => {
            let x = as_xml(name, value)?.sql;
            let not_null = format!("{x} IS NOT NULL");
            let checks = order_check(name, order.ties(&[("v", &x)], Some(&not_null)), site);
            let body = format!("string_agg({x}, ''{}){}", order.clause, order.rows(None));
            Ok(typed(behind(&checks, &body, "VARCHAR"), T::Xml))
        }
        (_, [key, value]) if name.contains("object_agg") => {
            object_agg(name, (key, value), order, site)
        }
        _ => Err(wrong(name, args)),
    }
}

/// The refusal of `name` over arguments of these types.
fn wrong(name: &str, args: &[Emitted]) -> Refusal {
    outside_function(
        name,
        format!(
            "no rule converts {name} of {}",
            args.iter()
                .map(|value| value.data_type.name())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    )
}

/// `json_object_agg` or `jsonb_object_agg`, strict, unique or both: raising for a NULL key and, when unique, a repeated one; `json` writes the pairs in row order, `jsonb` keeps one per key in its key order.
fn object_agg(
    name: &str,
    (key, value): (&Emitted, &Emitted),
    order: &Order<'_>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    if !(key.data_type.is_integral() || is_text_like(key)) {
        return Err(wrong(name, &[key.clone(), value.clone()]));
    }
    if matches!(key.data_type, T::Bpchar { .. }) {
        return Err(refused_function(
            name,
            format!("no rule keeps the padding of a character(n) key in {name}"),
        ));
    }
    let jsonb = name.starts_with("jsonb");
    let (strict, unique) = (name.ends_with("_strict"), name.contains("_unique"));
    let k = format!("CAST({} AS VARCHAR)", text_sql(key));
    let key_json = json_value(name, &typed(k.clone(), T::Text), T::Json)?;
    let target = if jsonb { T::Jsonb } else { T::Json };
    let v = json_value(name, value, target)?;
    let v_text = format!("CAST({} AS VARCHAR)", v.sql);
    let not_null = format!("{} IS NOT NULL", value.sql);
    let kept = strict.then_some(not_null.as_str());
    let all = order.rows(None);
    let mut checks: Vec<(String, String)> = vec![(
        format!("count(*){all} > count({k}){all}"),
        rejected(NULL_KEY_ERROR),
    )];
    if unique {
        checks.push((
            format!("count({k}){all} > count(DISTINCT {k}){all}"),
            rejected(DUPLICATE_KEY_ERROR),
        ));
    }
    let rows = order.rows(kept);
    let (body, result) = match jsonb {
        true => {
            let per_key = Order {
                clause: String::new(),
                keys: vec![k.clone()],
                filter: order.filter,
            };
            checks.extend(order_check(
                name,
                per_key.ties(&[("k", &k), ("v", &v_text)], kept),
                site,
            ));
            let entries = format!(
                "list_sort(list(DISTINCT {{'n': strlen({k}), 'key': {k}, 'value': coalesce({}, CAST('null' AS JSON))}}){rows})",
                v.sql
            );
            (
                format!(
                    "CASE WHEN count(*){all} > 0 THEN coalesce(to_json(map_from_entries(list_transform({entries}, \
                     lambda e: {{'key': e['key'], 'value': e['value']}}))), CAST('{{}}' AS JSON)) END"
                ),
                T::Jsonb,
            )
        }
        false => {
            checks.extend(order_check(
                name,
                order.ties(&[("k", &k), ("v", &v_text)], kept),
                site,
            ));
            let pair = format!(
                "CAST({} AS VARCHAR) || ' : ' || coalesce({v_text}, 'null')",
                key_json.sql
            );
            (
                format!(
                    "CASE WHEN count(*){all} > 0 THEN '{{ ' || coalesce(array_to_string(list({pair}{}){rows}, ', '), '') || ' }}' END",
                    order.clause
                ),
                T::JsonText,
            )
        }
    };
    Ok(typed(behind(&checks, &body, &result.duckdb_name()), result))
}
