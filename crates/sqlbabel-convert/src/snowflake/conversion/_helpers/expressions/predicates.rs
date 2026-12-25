//! IS NULL, IN, BETWEEN and EXISTS.

use crate::snowflake::conversion::_helpers::support::steps::varchar_of_variant;
use serde_json::Value;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_blocks::text::constants::TEXT_COMPARED_WHOLE_DIGITS;
use sqlbabel_diagnostics::diagnostics::constants::NOT_IN_NULLABLE_REASON;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::atoms::lateral_sequence;
use crate::snowflake::conversion::_helpers::expressions::geometry::geometry;
use crate::snowflake::conversion::_helpers::expressions::ip_addresses::ip_text;
use crate::snowflake::conversion::_helpers::expressions::operators::{
    comparable, same_family, temporal_text_literal,
};
use crate::snowflake::conversion::_helpers::expressions::scalar::{
    calls_volatile, convert_expression, convert_held,
};
use crate::snowflake::conversion::_helpers::queries::query::convert_query;
use crate::snowflake::conversion::_helpers::support::divergence::{allows, diverge};
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier_name, integer_literal, list, node_construct, node_kind,
    payload_object, require_understood, unexpected_fields,
};
use crate::snowflake::conversion::constants::{
    BETWEEN, EXISTS, IN_LIST, IN_SUBQUERY, IS_NULL, NOT_IN_CONSTANT_SET, NOT_IN_NULLABLE,
    NOT_IN_SUBQUERY, TUPLE_IN_MINIMUM_VALUES, TUPLE_KIND, VARIANT_EQUALITY, VARIANT_HELD_UNREAD,
};

fn negated(payload: &serde_json::Map<String, Value>, keyword: &str) -> String {
    match flag(payload, "not") {
        true => format!("NOT {keyword}"),
        false => keyword.to_owned(),
    }
}

/// IS [NOT] NULL.
pub(crate) fn null_test(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("is_null");
    let _rule = site.context.log.rule(IS_NULL);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "not"], &construct)?;
    let value = field(payload, "this", &construct)?;
    if lateral_sequence(value, site) {
        return Ok(Emitted::new(
            flag(payload, "not").to_string(),
            SnowflakeType::Boolean,
        ));
    }
    let inner = if let Some(sql) = geometry(value, site, true)? {
        sql
    } else if let Some(result) = super::spatial_readers::read("IS_NULL", value, site)? {
        result.sql
    } else if let Some(result) = super::h3::read("IS_NULL", std::slice::from_ref(value), site)? {
        result.sql
    } else if let Some(map) = super::maps::as_variant(value, site)? {
        map.sql
    } else if let Some(sql) = ip_text(value, site)? {
        sql
    } else if let Some(sql) = super::casts::uuid_text(value, site)? {
        sql
    } else if let Some(sql) = super::casts::decfloat_text(value, site)? {
        sql
    } else if let Some(sql) = super::project_functions::message_object(value, true, site)? {
        sql
    } else if let Some(vector) = super::numeric_functions::vector_array(value, site)? {
        vector.sql
    } else if let Some([name]) = super::temporal_functions::builtin(value, "GETVARIABLE", site)
        && let Some(("cast", cast)) = node_kind(name)
        && matches!(cast.get("this").and_then(node_kind), Some(("null", _)))
        && convert_expression(name, site)?.data_type == SnowflakeType::Varchar
    {
        "NULL".to_owned()
    } else if let Some(args) = super::temporal_functions::builtin(value, "CHECK_JSON", site) {
        let check = super::super::support::tree::function_construct("CHECK_JSON");
        super::semi_structured::parse_json(args, &check, site)?.sql
    } else {
        convert_held(value, site)?.sql
    };
    let test = match flag(payload, "not") {
        true => "IS NOT NULL",
        false => "IS NULL",
    };
    Ok(Emitted::new(
        format!("({inner} {test})"),
        SnowflakeType::Boolean,
    ))
}

/// [NOT] BETWEEN reads text with room for both integer bounds.
pub(crate) fn between(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("between");
    let _rule = site.context.log.rule(BETWEEN);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "low", "high", "not"], &construct)?;
    let value = convert_expression(field(payload, "this", &construct)?, site)?;
    let low = convert_expression(field(payload, "low", &construct)?, site)?;
    let high = convert_expression(field(payload, "high", &construct)?, site)?;
    let (low, high) = match (value.data_type, low.data_type, high.data_type) {
        (
            SnowflakeType::Varchar,
            SnowflakeType::Number {
                precision: a,
                scale: 0,
            },
            SnowflakeType::Number {
                precision: b,
                scale: 0,
            },
        ) => {
            let data_type = SnowflakeType::Number {
                precision: a.max(b).max(TEXT_COMPARED_WHOLE_DIGITS),
                scale: 0,
            };
            (Emitted { data_type, ..low }, Emitted { data_type, ..high })
        }
        _ => (low, high),
    };
    let (low_value, high_value, low, high) = match (
        same_family(value.data_type, low.data_type, &construct),
        same_family(value.data_type, high.data_type, &construct),
    ) {
        (Ok(()), Ok(())) => (value.clone(), value, low, high),
        _ => {
            let (low_value, low) = comparable(value.clone(), low, &construct, site.context)?;
            let (high_value, high) = comparable(value, high, &construct, site.context)?;
            (low_value, high_value, low, high)
        }
    };
    let sql = match low_value.sql == high_value.sql {
        true => format!(
            "({} {} {} AND {})",
            low_value.sql,
            negated(payload, "BETWEEN"),
            low.sql,
            high.sql
        ),
        false => format!(
            "({}({} >= {} AND {} <= {}))",
            negated(payload, ""),
            low_value.sql,
            low.sql,
            high_value.sql,
            high.sql
        ),
    };
    Ok(Emitted::new(sql, SnowflakeType::Boolean))
}

/// [NOT] EXISTS.
pub(crate) fn exists(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("exists");
    let _rule = site.context.log.rule(EXISTS);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "not"], &construct)?;
    let (sql, _) = convert_query(
        field(payload, "this", &construct)?,
        Some(site.scope),
        &site.context.projecting(false),
        false,
    )?;
    let sql = format!("({} ({sql}))", negated(payload, "EXISTS"));
    Ok(Emitted::new(sql, SnowflakeType::Boolean))
}

/// [NOT] IN with a list, or IN with a subquery.
pub(crate) fn in_predicate(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("in");
    let payload = payload_object(payload, &construct)?;
    require_understood(
        payload,
        &["this", "expressions", "query", "not"],
        &construct,
    )?;
    let this = field(payload, "this", &construct)?;
    if let Some((TUPLE_KIND, tuple)) = node_kind(this) {
        return tuple_in(tuple, payload, site);
    }
    let value = convert_expression(this, site)?;
    if let Some(query) = payload.get("query").filter(|query| !query.is_null()) {
        return in_subquery(value, (query, flag(payload, "not")), site);
    }
    let _rule = site.context.log.rule(IN_LIST);
    let items: Vec<Emitted> = list(payload, "expressions")
        .iter()
        .map(|item| convert_expression(item, site))
        .collect::<Result<_, _>>()?;
    let value = match value.data_type {
        SnowflakeType::SemiStructured
            if !items.is_empty()
                && items
                    .iter()
                    .all(|item| item.data_type == SnowflakeType::Varchar) =>
        {
            let _variant = site.context.log.rule(VARIANT_EQUALITY);
            diverge(site.context, JSON_FIDELITY, &construct)?;
            Emitted::new(
                varchar_of_variant(&value.sql, &construct, site.context.log)?,
                SnowflakeType::Varchar,
            )
        }
        _ => value,
    };
    let mut items_sql: Vec<String> = Vec::new();
    for item in items {
        let item = temporal_text_literal(item, value.data_type, &construct, site.context)?;
        same_family(value.data_type, item.data_type, &construct)?;
        items_sql.push(item.sql);
    }
    let items = items_sql;
    if items.is_empty() {
        return Err(missing(construct, "IN with no items".to_owned()));
    }
    Ok(Emitted::new(
        format!(
            "({} {} ({}))",
            value.sql,
            negated(payload, "IN"),
            items.join(", ")
        ),
        SnowflakeType::Boolean,
    ))
}

/// `(a, b, ...) [NOT] IN` a list of tuples, each compared element by element as SQL's row equality; against a subquery it refuses.
fn tuple_in(tuple: &Value, payload: &Payload, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("in");
    let values = tuple_items(tuple, site)?;
    if values.len() < TUPLE_IN_MINIMUM_VALUES {
        return Err(missing(construct, "IN of a tuple of one value".to_owned()));
    }
    let negated = flag(payload, "not");
    if payload.get("query").is_some_and(|query| !query.is_null()) {
        return Err(outside_conditions(
            construct,
            "IN of a tuple against a subquery, whose NULLs Snowflake compares as no recording shows"
                .to_owned(),
        ));
    }
    let _rule = site.context.log.rule(IN_LIST);
    let items = list(payload, "expressions");
    if items.len() > 1 && calls_volatile(tuple, site.context) {
        return Err(outside_conditions(
            construct,
            "IN of a tuple calling a volatile function, which the converted SQL calls once per item"
                .to_owned(),
        ));
    }
    let mut alternatives: Vec<String> = Vec::new();
    for item in items {
        let row = match node_kind(item) {
            Some((TUPLE_KIND, row)) => tuple_items(row, site)?,
            _ => Vec::new(),
        };
        if row.len() != values.len() {
            return Err(outside_conditions(
                construct,
                "IN of a tuple against an item that is no tuple of as many values".to_owned(),
            ));
        }
        let mut pairs: Vec<String> = Vec::new();
        for (value, item) in values.iter().zip(row) {
            let item = temporal_text_literal(item, value.data_type, &construct, site.context)?;
            same_family(value.data_type, item.data_type, &construct)?;
            pairs.push(format!("{} = {}", value.sql, item.sql));
        }
        alternatives.push(format!("({})", pairs.join(" AND ")));
    }
    if alternatives.is_empty() {
        return Err(missing(construct, "IN with no items".to_owned()));
    }
    let not = if negated { "NOT " } else { "" };
    Ok(Emitted::new(
        format!("({not}({}))", alternatives.join(" OR ")),
        SnowflakeType::Boolean,
    ))
}

/// The values of a tuple node, each converted.
fn tuple_items(tuple: &Value, site: Site<'_>) -> Result<Vec<Emitted>, Refusal> {
    tuple
        .get("expressions")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|item| convert_expression(item, site))
        .collect()
}

/// Two probes of the same subquery joined by OR. The session tree has no source positions.
pub(crate) fn paired_not_in(node: &Value) -> bool {
    fn unwrapped(mut node: &Value) -> Option<(&str, &Value)> {
        loop {
            match node_kind(node)? {
                ("alias" | "paren" | "annotated", payload) => node = payload.get("this")?,
                other => return Some(other),
            }
        }
    }
    fn excluded(node: &Value) -> Option<&Value> {
        let ("in", payload) = unwrapped(node)? else {
            return None;
        };
        if !flag(payload.as_object()?, "not") {
            return None;
        }
        payload.get("query").filter(|query| !query.is_null())
    }
    let Some(("or", pair)) = unwrapped(node) else {
        return false;
    };
    pair.get("left")
        .and_then(excluded)
        .zip(pair.get("right").and_then(excluded))
        .is_some_and(|(left, right)| same_subquery(left, right))
}

/// Compare identifier spellings as Snowflake resolves them, without folding string literals.
fn same_subquery(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Object(a), Value::Object(b)) => {
            if a.keys()
                .chain(b.keys())
                .all(|key| matches!(key.as_str(), "name" | "quoted"))
                && let (Some(x), Some(y)) = (identifier_name(left), identifier_name(right))
            {
                return x == y;
            }
            a.len() == b.len()
                && a.iter()
                    .all(|(key, value)| b.get(key).is_some_and(|other| same_subquery(value, other)))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_subquery(x, y))
        }
        _ => left == right,
    }
}

pub(super) fn quantified(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let _rule = site.context.log.rule(IN_SUBQUERY);
    let fields = payload_object(payload, &construct)?;
    require_understood(fields, &["this", "op", "subquery"], &construct)?;
    let refuse = || {
        outside_conditions(
            construct.clone(),
            "expected a quantified filter over a single fixed-point column".to_owned(),
        )
    };
    let symbol = match payload["op"].as_str() {
        Some("Eq") => "=",
        Some("Neq") => "<>",
        Some("Lt") => "<",
        Some("Lte") => "<=",
        Some("Gt") => ">",
        Some("Gte") => ">=",
        _ => return Err(refuse()),
    };
    let query = payload
        .pointer("/subquery/subquery/this/select")
        .ok_or_else(refuse)?;
    if !site.placement.quantified {
        return Err(outside_conditions(
            construct,
            "ANY and ALL require a WHERE filter outside OR".to_owned(),
        ));
    }
    if query.get("from").is_none_or(Value::is_null) {
        return Err(refuse());
    }
    let value = convert_expression(field(fields, "this", &construct)?, site)?;
    let (sql, columns) = convert_query(
        &payload["subquery"]["subquery"]["this"],
        Some(site.scope),
        &site.context.projecting(false),
        false,
    )?;
    let [column] = columns.as_slice() else {
        return Err(refuse());
    };
    if !matches!(value.data_type, SnowflakeType::Number { .. })
        || value.data_type != column.data_type
    {
        return Err(refuse());
    }
    Ok(Emitted::new(
        format!("({} {symbol} {kind} ({sql}))", value.sql),
        SnowflakeType::Boolean,
    ))
}

fn in_subquery(
    value: Emitted,
    (query, negated): (&Value, bool),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct("in");
    let _rule = site.context.log.rule(IN_SUBQUERY);
    let _negated = negated.then(|| site.context.log.rule(NOT_IN_SUBQUERY));
    let query = match node_kind(query) {
        Some(("subquery", inner)) => inner.get("this").unwrap_or(query),
        _ => query,
    };
    let (mut sql, columns) = convert_query(
        query,
        Some(site.scope),
        &site.context.projecting(false),
        false,
    )?;
    let [column] = columns.as_slice() else {
        return Err(outside_conditions(
            construct,
            "IN needs a one-column subquery".to_owned(),
        ));
    };
    let mut non_null = column.not_null;
    if negated && has_constant_branch(query) {
        let constants = match column.data_type {
            SnowflakeType::Number { scale: 0, .. } => integer_union(query),
            _ => None,
        };
        if constants == Some(false) {
            non_null = true;
        } else if constants == Some(true) && site.placement.filter {
            sql = format!("SELECT v FROM ({sql}) AS members(v) WHERE v IS NOT NULL");
        } else if !allows(site.context, NOT_IN_CONSTANT_SET, &construct) {
            return Err(outside_conditions(
                construct,
                "NOT IN a set operation with a branch without FROM, which recordings show \
                 Snowflake answering as if its NULLs were absent"
                    .to_owned(),
            ));
        }
    }
    if negated
        && !site.placement.filter
        && !non_null
        && !allows(site.context, NOT_IN_NULLABLE, &construct)
    {
        return Err(outside_conditions(
            construct,
            NOT_IN_NULLABLE_REASON.to_owned(),
        ));
    }
    if !column.holding.is_json() {
        return Err(outside_conditions(
            construct,
            VARIANT_HELD_UNREAD.to_owned(),
        ));
    }
    same_family(value.data_type, column.data_type, &construct)?;
    let probe = Emitted::new(String::new(), column.data_type);
    let (value, _) = comparable(value, probe, &construct, site.context)?;
    let sql = format!(
        "({} {} ({sql}))",
        value.sql,
        if negated { "NOT IN" } else { "IN" }
    );
    Ok(Emitted::new(sql, SnowflakeType::Boolean))
}

/// Whether a two-branch integer UNION contains one NULL. Two NULLs have no nonempty witness.
fn integer_union(query: &Value) -> Option<bool> {
    let union = query.get("union")?.as_object()?;
    if !unexpected_fields(union, &["left", "right", "all"]).is_empty() {
        return None;
    }
    let is_null = |branch: &str| {
        let select = union.get(branch)?.get("select")?.as_object()?;
        if !unexpected_fields(select, &["expressions"]).is_empty() {
            return None;
        }
        let [item] = list(select, "expressions") else {
            return None;
        };
        let item = item.pointer("/alias/this").unwrap_or(item);
        let item = item.pointer("/cast/this").unwrap_or(item);
        match node_kind(item)? {
            ("null", _) => Some(true),
            _ if integer_literal(item).is_some() => Some(false),
            _ => None,
        }
    };
    match (is_null("left")?, is_null("right")?) {
        (true, true) => None,
        (left, right) => Some(left || right),
    }
}

/// Whether `query` is a set operation with a branch selecting without FROM.
fn has_constant_branch(query: &Value) -> bool {
    match node_kind(query) {
        Some(("union" | "intersect" | "except", payload)) => ["left", "right"]
            .iter()
            .filter_map(|side| payload.get(*side))
            .any(|branch| has_constant_branch(branch) || is_constant_select(branch)),
        _ => false,
    }
}

/// Whether `branch` is a SELECT without FROM.
fn is_constant_select(branch: &Value) -> bool {
    match node_kind(branch) {
        Some(("select", select)) => select.get("from").is_none_or(Value::is_null),
        Some(("subquery", inner)) => inner.get("this").is_some_and(is_constant_select),
        _ => false,
    }
}
