//! WHERE-style conditions, GROUP BY, ORDER BY and LIMIT.

use serde_json::Value;
use sqlbabel_blocks::raises::main::may_raise::may_raise;
use sqlbabel_blocks::steps::main::query_order::query_order;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::main::unresolved::unresolved;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::dialects::constants::SNOWFLAKE_TO_DUCKDB;
use sqlbabel_semantics::scopes::main::resolve_name::resolve_name;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::operators::boolean_operand;
use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::expressions::windows::{
    canonical_variant, grouping_key, order_key as sort_key,
};
use crate::snowflake::conversion::_helpers::queries::flatten::empty_path_order;
use crate::snowflake::conversion::_helpers::queries::group_all::group_all_positions;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Scope, resolve};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, column, field, flag, function_construct, identifier_name, integer_literal, list,
    node_construct, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::{
    AGGREGATE_NODE_KINDS, AMBIGUOUS_SUFFIX, CALL_KIND, GROUP_BY_ALIAS_RULE, GROUP_BY_ALL_RULE,
    LIMIT, ORDER_BY, SYSTEM_TYPEOF_NAME, TYPE_SUFFIX_UNREMOVED, VARIANT_HELD_UNREAD,
};

/// The clauses that keep a query's first rows, by field.
const ROW_LIMIT_CLAUSES: [&str; 3] = ["limit", "top", "fetch"];
/// Parenthesized grouping alternatives.
const GROUPING_SETS: &str = "GROUPING SETS";

/// A clause's condition node, such as WHERE's.
pub(crate) fn clause_condition<'a>(select: &'a Payload, clause: &str) -> Option<&'a Value> {
    select
        .get(clause)
        .filter(|value| !value.is_null())
        .map(|value| value.get("this").unwrap_or(value))
}

/// A BOOLEAN filter condition's SQL, conjuncts holding a raise gated behind the others.
pub(crate) fn condition_sql(condition: &Value, site: Site<'_>) -> Result<String, Refusal> {
    join_condition_sql(condition, site, |_| false)
}

/// A join's ON condition as `condition_sql`; a join key named by `is_key` that may raise is no gate.
pub(crate) fn join_condition_sql(
    condition: &Value,
    site: Site<'_>,
    is_key: impl Fn(&Value) -> bool,
) -> Result<String, Refusal> {
    let emitted = convert_expression(condition, site)?;
    if !matches!(
        emitted.data_type,
        SnowflakeType::Boolean | SnowflakeType::Null
    ) {
        return Err(outside_conditions(
            node_construct("where"),
            format!(
                "a condition of type {} needs an implicit conversion",
                emitted.data_type
            ),
        ));
    }
    if !may_raise(&emitted.sql) {
        return Ok(emitted.sql);
    }
    let conjuncts = conjuncts_of(condition);
    if conjuncts.iter().any(|conjunct| is_key(conjunct)) {
        let key_site = site.placed(Placement {
            join_key: true,
            ..site.placement
        });
        let mut keys: Vec<String> = Vec::new();
        let mut others: Vec<String> = Vec::new();
        for conjunct in conjuncts {
            match is_key(conjunct) {
                true => keys.push(boolean_operand(conjunct, key_site)?),
                false => others.push(boolean_operand(conjunct, site)?),
            }
        }
        let (ungated, mut gates): (Vec<String>, Vec<String>) =
            keys.into_iter().partition(|sql| may_raise(sql));
        gates.extend(others);
        return Ok(match (ungated.is_empty(), gates.is_empty()) {
            (_, true) => format!("({})", ungated.join(" AND ")),
            (true, false) => split_conjunction(gates),
            (false, false) => format!(
                "({} AND {})",
                ungated.join(" AND "),
                split_conjunction(gates)
            ),
        });
    }
    let mut conjuncts: Vec<String> = Vec::new();
    for conjunct in conjuncts_of(condition) {
        conjuncts.push(boolean_operand(conjunct, site)?);
    }
    if conjuncts.iter().all(|sql| may_raise(sql)) {
        return Ok(emitted.sql);
    }
    Ok(split_conjunction(conjuncts))
}

/// `conjuncts` joined by AND, those that may raise read only where the others that cannot hold.
fn split_conjunction(conjuncts: Vec<String>) -> String {
    let (guarded, free): (Vec<String>, Vec<String>) =
        conjuncts.into_iter().partition(|sql| may_raise(sql));
    match (free.is_empty(), guarded.is_empty()) {
        (true, _) => format!("({})", guarded.join(" AND ")),
        (false, true) => format!("({})", free.join(" AND ")),
        (false, false) => {
            let free = free.join(" AND ");
            format!(
                "({free} AND CASE WHEN {free} THEN {} ELSE FALSE END)",
                guarded.join(" AND ")
            )
        }
    }
}

/// The operands of nested ANDs, through parentheses.
fn conjuncts_of(condition: &Value) -> Vec<&Value> {
    match node_kind(condition) {
        Some(("and", payload)) => ["left", "right"]
            .iter()
            .filter_map(|side| payload.get(*side))
            .flat_map(conjuncts_of)
            .collect(),
        Some(("paren", payload)) if payload.get("this").is_some_and(is_and) => {
            conjuncts_of(&payload["this"])
        }
        _ => vec![condition],
    }
}

fn is_and(node: &Value) -> bool {
    matches!(node_kind(node), Some(("and", _)))
}

fn multidimensional_key(key: &Value) -> Option<(&Value, String)> {
    let (CALL_KIND, call) = node_kind(key)? else {
        return None;
    };
    let name = call_name(call);
    matches!(name.as_str(), "ROLLUP" | "CUBE" | GROUPING_SETS).then_some((call, name))
}

/// Keep subtotal keys and grouping bits on the same unmodified FROM columns.
pub(crate) fn grouping_columns(
    args: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    if args.is_empty()
        || !args
            .iter()
            .all(|arg| matches!(node_kind(arg), Some(("column", _))))
    {
        return Err(outside_conditions(
            construct.clone(),
            "expected grouping columns".to_owned(),
        ));
    }
    let mut columns: Vec<String> = Vec::new();
    for arg in args {
        let value = convert_expression(arg, site.placed(Placement::ROW))?;
        columns.push(grouping_key(value, construct)?.sql);
    }
    Ok(columns.join(", "))
}

/// GROUP BY and whether every item can contribute an empty set, producing a grand total.
pub(crate) fn group_by(
    select: &Payload,
    site: Site<'_>,
    held: &[bool],
) -> Result<(String, bool), Refusal> {
    let construct = node_construct("group_by");
    let group = payload_object(field(select, "group_by", &construct)?, &construct)?;
    if group.get("all").and_then(Value::as_bool) == Some(true)
        && list(group, "expressions").is_empty()
    {
        require_understood(group, &["expressions", "all"], &construct)?;
        let _all = site.context.log.rule(GROUP_BY_ALL_RULE);
        let keys = group_all_positions(select)?
            .into_iter()
            .map(|position| position_key(position, held, "GROUP BY ALL"))
            .collect::<Result<Vec<String>, Refusal>>()?;
        return Ok((format!(" GROUP BY {}", keys.join(", ")), false));
    }
    require_understood(group, &["expressions"], &construct)?;
    let names = select_alias_names(select);
    let aliases: Vec<&str> = names.iter().map(String::as_str).collect();
    let without_aliases = Scope::new(site.scope.relations.clone(), site.scope.outer);
    let site = site.scoped(&without_aliases).placed(Placement::ROW);
    let mut keys: Vec<String> = Vec::new();
    let mut grand_total = true;
    for key in list(group, "expressions") {
        if let Some((call, name)) = multidimensional_key(key) {
            let function = function_construct(&name);
            let payload = payload_object(call, &function)?;
            require_understood(payload, &["name", "args"], &function)?;
            let args = list(payload, "args");
            let columns = if name == GROUPING_SETS {
                let mut sets: Vec<String> = Vec::new();
                let mut includes_empty = false;
                for arg in args {
                    let Some(("tuple", tuple)) = node_kind(arg) else {
                        return Err(outside_conditions(
                            function,
                            "expected parenthesized grouping sets".to_owned(),
                        ));
                    };
                    let members = list(payload_object(tuple, &function)?, "expressions");
                    if members.is_empty() {
                        includes_empty = true;
                        sets.push("()".to_owned());
                    } else {
                        sets.push(format!("({})", grouping_columns(members, &function, site)?));
                    }
                }
                grand_total &= includes_empty;
                sets.join(", ")
            } else {
                grouping_columns(args, &function, site)?
            };
            keys.push(format!("{name}({columns})"));
            continue;
        }
        grand_total = false;
        let aliased = alias_position(key, select, site.scope);
        let _rule = aliased.map(|_| site.context.log.rule(GROUP_BY_ALIAS_RULE));
        match integer_literal(key).or(aliased) {
            Some(position) => keys.push(position_key(position, held, "GROUP BY")?),
            None => {
                alias_only_key(key, &aliases, site)?;
                let converted = convert_expression(key, site)?;
                keys.push(group_key(converted, &construct, site)?.sql);
            }
        }
    }
    if keys.is_empty() {
        return Err(missing(construct, "GROUP BY without keys".to_owned()));
    }
    Ok((format!(" GROUP BY {}", keys.join(", ")), grand_total))
}

/// A GROUP BY key; a JSON-held VARIANT groups by the text Snowflake writes for it.
fn group_key(key: Emitted, construct: &Construct, site: Site<'_>) -> Result<Emitted, Refusal> {
    match key.data_type == SnowflakeType::SemiStructured && !key.is_variant_held() {
        true => canonical_variant(key, construct, site.context),
        false => grouping_key(key, construct),
    }
}

/// Each GROUP BY expression that is a JSON-held VARIANT, as converted and as grouped.
pub(crate) fn variant_group_keys(
    select: &Payload,
    site: Site<'_>,
) -> Result<Vec<(String, String)>, Refusal> {
    let construct = node_construct("group_by");
    let Some(group) = select.get("group_by").filter(|group| !group.is_null()) else {
        return Ok(Vec::new());
    };
    let _muted = site.context.log.muted();
    let names = select_alias_names(select);
    let aliases: Vec<&str> = names.iter().map(String::as_str).collect();
    let without_aliases = Scope::new(site.scope.relations.clone(), site.scope.outer);
    let site = site.scoped(&without_aliases).placed(Placement::ROW);
    let mut keys: Vec<(String, String)> = Vec::new();
    for key in list(payload_object(group, &construct)?, "expressions") {
        if multidimensional_key(key).is_some() {
            continue;
        }
        if integer_literal(key)
            .or_else(|| alias_position(key, select, site.scope))
            .is_some()
        {
            continue;
        }
        alias_only_key(key, &aliases, site)?;
        let converted = convert_expression(key, site)?;
        if converted.data_type == SnowflakeType::SemiStructured && !converted.is_variant_held() {
            let sql = converted.sql.clone();
            keys.push((
                sql,
                canonical_variant(converted, &construct, site.context)?.sql,
            ));
        }
    }
    Ok(keys)
}

/// The output positions GROUP BY names, by number or by a select alias no FROM column shadows.
pub(crate) fn group_positions(select: &Payload, scope: &Scope) -> Vec<u64> {
    let group = select.get("group_by").and_then(Value::as_object);
    group
        .map(|group| list(group, "expressions"))
        .unwrap_or_default()
        .iter()
        .filter_map(|key| integer_literal(key).or_else(|| alias_position(key, select, scope)))
        .collect()
}

/// The position of the one SELECT item a bare key names by alias, unshadowed and after no star.
fn alias_position(key: &Value, select: &Payload, scope: &Scope) -> Option<u64> {
    let Some(("column", column)) = node_kind(key) else {
        return None;
    };
    if !column.get("table").is_none_or(Value::is_null) {
        return None;
    }
    let name = column.get("name").and_then(identifier_name)?;
    let from_only = Scope::new(scope.relations.clone(), scope.outer);
    resolve_name(&from_only, (None, &name), SNOWFLAKE_TO_DUCKDB)
        .is_err()
        .then_some(())?;
    let items = list(select, "expressions");
    let named: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| match node_kind(item) {
            Some(("alias", payload)) => {
                payload.get("alias").and_then(identifier_name) == Some(name.clone())
            }
            _ => false,
        })
        .map(|(index, _)| index)
        .collect();
    let [index] = named.as_slice() else {
        return None;
    };
    let starred = items[..*index]
        .iter()
        .any(|item| matches!(node_kind(item), Some(("star", _))));
    (!starred).then(|| u64::try_from(index + 1).unwrap_or(u64::MAX))
}

/// A key by output position; an output held as a DuckDB VARIANT is refused, as its order is.
fn position_key(position: u64, held: &[bool], clause: &str) -> Result<String, Refusal> {
    let output = held
        .iter()
        .zip(1_u64..)
        .find(|(_, output)| *output == position);
    match output.map(|(held, _)| held) {
        Some(false) => Ok(position.to_string()),
        Some(true) => Err(outside_conditions(
            node_construct("ordered"),
            VARIANT_HELD_UNREAD.to_owned(),
        )),
        None => Err(unresolved(format!(
            "{clause} position {position} is out of range"
        ))),
    }
}

/// ORDER BY with Snowflake's NULL placement, `tie_keys` after the written keys or alone, then LIMIT and OFFSET.
pub(crate) fn order_and_limit(
    query: &Payload,
    site: Site<'_>,
    (outputs, tie_keys): (&[(String, Emitted)], &[String]),
) -> Result<String, Refusal> {
    let mut sql = String::new();
    if let Some(order) = query.get("order_by").filter(|order| !order.is_null()) {
        let _muted = fixture_ordering(order, site).then(|| site.context.log.muted());
        let _rule = site.context.log.rule(ORDER_BY);
        let construct = node_construct("order_by");
        let order = payload_object(order, &construct)?;
        require_understood(order, &["expressions", "all"], &construct)?;
        let suffixed = matches!(outputs, [(_, output)] if output.suffixed);
        let grouped_names = unchecked_group_names(query);
        let mut items: Vec<String> = Vec::new();
        if let Some(all) = order.get("all").and_then(Value::as_object) {
            if outputs.is_empty()
                || site.scope.grouped
                || outputs
                    .iter()
                    .any(|(_, value)| value.suffixed || value.is_variant_held())
            {
                return Err(outside_conditions(
                    construct,
                    "ORDER BY ALL requires ungrouped scalar outputs".to_owned(),
                ));
            }
            for ((_, value), position) in outputs.iter().zip(1_u64..) {
                grouping_key(value.clone(), &construct)?;
                items.push(query_order(
                    &position.to_string(),
                    flag(all, "desc"),
                    all.get("nulls_first").and_then(Value::as_bool),
                    site.context.log,
                ));
            }
        }
        for item in list(order, "expressions") {
            items.push(order_key(
                item,
                site.placed(Placement::PROJECTION).suffix_free(suffixed),
                (outputs, &grouped_names),
            )?);
        }
        items.extend(empty_path_order(
            query,
            list(order, "expressions"),
            site.context,
        )?);
        items.extend(tie_keys.iter().cloned());
        sql.push_str(&format!(" ORDER BY {}", items.join(", ")));
    } else if !tie_keys.is_empty() {
        sql.push_str(&format!(" ORDER BY {}", tie_keys.join(", ")));
    }
    if let Some(count) = row_limit(query, site)? {
        sql.push_str(&format!(" LIMIT {count}"));
    }
    if let Some(value) = query.get("offset").filter(|value| !value.is_null()) {
        let _rule = site.context.log.rule(LIMIT);
        let offset = value.get("this").unwrap_or(value);
        if offset.get("null").is_some() {
            return Ok(sql);
        }
        let count = integer_literal(offset).ok_or_else(|| {
            outside_conditions(
                node_construct("offset"),
                "OFFSET must be an integer literal".to_owned(),
            )
        })?;
        sql.push_str(&format!(" OFFSET {count}"));
    }
    Ok(sql)
}

/// The count of rows a query keeps from LIMIT, TOP or FETCH, which Snowflake reads alike, as recorded; None without one.
fn row_limit(query: &Payload, site: Site<'_>) -> Result<Option<u64>, Refusal> {
    let mut written = ROW_LIMIT_CLAUSES
        .into_iter()
        .filter(|clause| query.get(*clause).is_some_and(|value| !value.is_null()));
    let Some(clause) = written.next() else {
        return Ok(None);
    };
    let construct = node_construct(clause);
    if written.next().is_some() {
        return Err(outside_conditions(
            construct,
            "more than one of LIMIT, TOP and FETCH, which no recording shows".to_owned(),
        ));
    }
    let _rule = site.context.log.rule(LIMIT);
    let keyword = clause.to_ascii_uppercase();
    let object = payload_object(&query[clause], &construct)?;
    if flag(object, "percent") || flag(object, "with_ties") {
        return Err(outside_conditions(
            construct,
            format!("{keyword} with PERCENT or WITH TIES, which LIMIT does not express"),
        ));
    }
    let count_field = match clause {
        "fetch" => "count",
        _ => "this",
    };
    let value = object.get(count_field).unwrap_or(&query[clause]);
    if matches!(clause, "limit") && value.get("null").is_some() {
        return Ok(None);
    }
    let count = integer_literal(value).ok_or_else(|| {
        outside_conditions(construct, format!("{keyword} must be an integer literal"))
    })?;
    Ok(Some(count))
}

/// Whether an ORDER BY only keeps the input fixture's rows in order, by its ordering column.
fn fixture_ordering(order: &Value, site: Site<'_>) -> bool {
    let Some(fixture) = &site.context.options.fixture else {
        return false;
    };
    let Some(order) = order.as_object() else {
        return false;
    };
    let keys = list(order, "expressions");
    !keys.is_empty()
        && keys.iter().all(|item| {
            let key = item.get("this").unwrap_or(&Value::Null);
            matches!(node_kind(key), Some(("column", column))
            if column.get("name").and_then(identifier_name).is_some_and(|name| {
                name.eq_ignore_ascii_case(&fixture.ordering_column)
            }))
        })
}

/// HAVING reads the input before a same-named alias, even when the input is not grouped.
pub(crate) fn check_having_names(
    select: &Payload,
    condition: &Value,
    site: Site<'_>,
    outputs: &[(String, Emitted)],
) -> Result<(), Refusal> {
    let Some(group) = select.get("group_by").and_then(Value::as_object) else {
        return Ok(());
    };
    let keys = list(group, "expressions");
    if keys.is_empty() || keys.iter().any(|key| column(key).is_none()) {
        return Ok(());
    }
    let Some(("eq" | "neq" | "gt" | "gte" | "lt" | "lte", comparison)) = node_kind(condition)
    else {
        return Ok(());
    };
    for side in ["left", "right"] {
        if let Some(("column", input)) = comparison.get(side).and_then(node_kind)
            && let Some(name) = shadowing_column(input, (site, outputs))
            && !keys.iter().any(|key| column(key).as_ref() == Some(&name))
        {
            return Err(unresolved(format!(
                "HAVING reads the ungrouped input column `{name}` before the select alias"
            )));
        }
    }
    Ok(())
}

/// Input keys whose ORDER BY alias might still read an ungrouped column, as in YEAR(ts) AS c GROUP BY c.
fn unchecked_group_names(query: &Payload) -> Vec<String> {
    let group = query.get("group_by").and_then(Value::as_object);
    group
        .map(|group| list(group, "expressions"))
        .unwrap_or_default()
        .iter()
        .filter_map(|key| match node_kind(key) {
            Some(("column", column)) if column.get("table").is_none_or(Value::is_null) => {
                column.get("name").and_then(identifier_name)
            }
            _ => None,
        })
        .filter(|name| !grouped_alias(query, name))
        .collect()
}

/// A direct aggregate or the negation of the grouped input itself.
fn grouped_alias(query: &Payload, name: &str) -> bool {
    list(query, "expressions").iter().any(|item| {
        if item
            .pointer("/alias/alias")
            .and_then(identifier_name)
            .as_deref()
            != Some(name)
        {
            return false;
        }
        match item.pointer("/alias/this").and_then(node_kind) {
            Some((kind, _)) if AGGREGATE_NODE_KINDS.contains(&kind) => true,
            Some(("neg", neg)) => neg.get("this").and_then(column).as_deref() == Some(name),
            _ => false,
        }
    })
}

/// An ORDER BY key; a name both an alias and a FROM column means the alias, grouped or not, as recorded.
fn order_key(
    item: &Value,
    site: Site<'_>,
    (outputs, grouped_names): (&[(String, Emitted)], &[String]),
) -> Result<String, Refusal> {
    let key = item.get("this").unwrap_or(&Value::Null);
    let object = payload_object(item, &node_construct("ordered"))?;
    if let Some(position) = integer_literal(key) {
        let held: Vec<bool> = outputs
            .iter()
            .map(|(_, emitted)| emitted.is_variant_held())
            .collect();
        let position_sql = position_key(position, &held, "ORDER BY")?;
        let ordered = outputs.iter().zip(1_u64..).find(|(_, at)| *at == position);
        if ordered.is_some_and(|((_, output), _)| output.suffixed) && !site.placement.suffixed {
            return Err(outside_conditions(
                function_construct(SYSTEM_TYPEOF_NAME),
                TYPE_SUFFIX_UNREMOVED.to_owned(),
            ));
        }
        if let Some(((_, output), _)) = ordered {
            grouping_key(output.clone(), &node_construct("ordered"))?;
        }
        let position = position_sql;
        return Ok(query_order(
            &position,
            flag(object, "desc"),
            object.get("nulls_first").and_then(Value::as_bool),
            site.context.log,
        ));
    }
    if let Some(name) = ambiguous_shadow(key, (site, outputs)) {
        return Err(site.context.locator.placed(
            outside_conditions(
                node_construct("ordered"),
                format!(
                    "ORDER BY `{name}` names an alias over a column several FROM relations hold, \
                     whose resolution no recording shows"
                ),
            ),
            key,
        ));
    }
    let shadowing = shadowing_names(key, (site, outputs));
    if site.placement.suffixed && shadowing.is_empty() && names_sole_output(key, outputs) {
        return Ok(query_order(
            "1",
            flag(object, "desc"),
            object.get("nulls_first").and_then(Value::as_bool),
            site.context.log,
        ));
    }
    let Some(name) = shadowing.first() else {
        return query_item(item, site);
    };
    if needs_unrecorded_resolution(key) {
        return Err(unresolved(format!(
            "ORDER BY `{name}` names an alias shadowing a FROM column beside an aggregate, \
             window or subquery, whose resolution no recording shows"
        )));
    }
    if grouped_names.contains(name) {
        return Err(unresolved(format!(
            "ORDER BY `{name}` names an alias shadowing the FROM column GROUP BY keys on, \
             and no rule checks the alias's expression is grouped"
        )));
    }
    let mut aliases_first = site.scope.clone();
    aliases_first.aliases_first = true;
    query_item(item, site.scoped(&aliases_first))
}

/// Sort a query result, leaving WITHIN GROUP and window keys to their own writers.
fn query_item(item: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let construct = node_construct("ordered");
    let object = payload_object(item, &construct)?;
    require_understood(object, &["this", "desc", "nulls_first"], &construct)?;
    Ok(query_order(
        &sort_key(item, site)?,
        flag(object, "desc"),
        object.get("nulls_first").and_then(Value::as_bool),
        site.context.log,
    ))
}

/// Whether `expression` holds an aggregate, a window call or a subquery.
fn needs_unrecorded_resolution(expression: &Value) -> bool {
    match node_kind(expression) {
        Some((
            "subquery" | "select" | "exists" | "count" | "sum" | "avg" | "min" | "max"
            | "window_function" | "within_group" | "aggregate_function",
            _,
        )) => true,
        _ => match expression {
            Value::Object(fields) => fields.values().any(needs_unrecorded_resolution),
            Value::Array(items) => items.iter().any(needs_unrecorded_resolution),
            _ => false,
        },
    }
}

/// Unqualified names in `expression`, outside subqueries, both an alias and a differing FROM column.
fn shadowing_names(
    expression: &Value,
    (site, outputs): (Site<'_>, &[(String, Emitted)]),
) -> Vec<String> {
    match node_kind(expression) {
        Some(("subquery" | "select" | "exists", _)) => Vec::new(),
        Some(("column", column)) => shadowing_column(column, (site, outputs))
            .into_iter()
            .collect(),
        _ => match expression {
            Value::Object(fields) => fields
                .values()
                .flat_map(|value| shadowing_names(value, (site, outputs)))
                .collect(),
            Value::Array(items) => items
                .iter()
                .flat_map(|value| shadowing_names(value, (site, outputs)))
                .collect(),
            _ => Vec::new(),
        },
    }
}

fn shadowing_column(
    column: &Value,
    (site, outputs): (Site<'_>, &[(String, Emitted)]),
) -> Option<String> {
    if !column.get("table").is_none_or(Value::is_null) {
        return None;
    }
    let name = column.get("name").and_then(identifier_name)?;
    let (_, emitted) = outputs.iter().find(|(output, _)| *output == name)?;
    let from_only = Scope::new(site.scope.relations.clone(), None);
    match resolve(&from_only, None, &name, site.context.log) {
        Ok(source) if emitted.sql != source.sql => Some(name),
        Ok(_) | Err(_) => None,
    }
}

/// Whether `key` is a bare name of the only output, which DuckDB orders by position, not as text.
fn names_sole_output(key: &Value, outputs: &[(String, Emitted)]) -> bool {
    let Some(("column", column)) = node_kind(key) else {
        return false;
    };
    column.get("table").is_none_or(Value::is_null)
        && matches!((column.get("name").and_then(identifier_name), outputs),
            (Some(name), [(output, _)]) if *output == name)
}

/// A bare ORDER BY name that is a select alias and a column of more than one FROM relation.
fn ambiguous_shadow(
    key: &Value,
    (site, outputs): (Site<'_>, &[(String, Emitted)]),
) -> Option<String> {
    let Some(("column", column)) = node_kind(key) else {
        return None;
    };
    if !column.get("table").is_none_or(Value::is_null) {
        return None;
    }
    let name = column.get("name").and_then(identifier_name)?;
    outputs.iter().find(|(output, _)| *output == name)?;
    let from_only = Scope::new(site.scope.relations.clone(), None);
    let _muted = site.context.log.muted();
    match resolve(&from_only, None, &name, site.context.log) {
        Err(refusal) if refusal.reason.ends_with(AMBIGUOUS_SUFFIX) => Some(name),
        Ok(_) | Err(_) => None,
    }
}

/// Refuses a GROUP BY key naming only a select alias, which no FROM column resolves.
fn alias_only_key(key: &Value, aliases: &[&str], site: Site<'_>) -> Result<(), Refusal> {
    let name = match node_kind(key) {
        Some(("column", payload)) if payload.get("table").is_none_or(Value::is_null) => {
            payload.get("name").and_then(identifier_name)
        }
        _ => None,
    };
    match name {
        Some(name)
            if aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(&name))
                && resolve_name(site.scope, (None, &name), SNOWFLAKE_TO_DUCKDB).is_err() =>
        {
            Err(site.context.locator.placed(
                outside_conditions(
                    node_construct("group_by"),
                    format!(
                        "GROUP BY `{name}`, which names only a select alias, a key no rule converts"
                    ),
                ),
                key,
            ))
        }
        _ => Ok(()),
    }
}

/// The aliases a select list names its items by.
fn select_alias_names(select: &Payload) -> Vec<String> {
    list(select, "expressions")
        .iter()
        .filter_map(|item| match node_kind(item) {
            Some(("alias", payload)) => payload.get("alias").and_then(identifier_name),
            _ => None,
        })
        .collect()
}
