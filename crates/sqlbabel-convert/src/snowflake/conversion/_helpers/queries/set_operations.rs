//! UNION, UNION ALL, EXCEPT, MINUS and INTERSECT.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_blocks::held::main::variant_json_branch::variant_json_branch;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::main::text_reading::text_reading;
use sqlbabel_semantics::snowflake::typing::main::unify::unify;
use sqlbabel_semantics::snowflake::typing::models::{CastTarget, SnowflakeType};

use crate::snowflake::conversion::_helpers::expressions::conditionals::read_text;
use crate::snowflake::conversion::_helpers::expressions::semi_structured::{
    held_cast, variant_cast,
};
use crate::snowflake::conversion::_helpers::expressions::temporal::unified_cast;
use crate::snowflake::conversion::_helpers::expressions::windows::canonical_variant;
use crate::snowflake::conversion::_helpers::queries::clauses::order_and_limit;
use crate::snowflake::conversion::_helpers::queries::query::{
    ConvertedQuery, Output, QueryRequest, convert_output, convert_with, integer_item, is_bare,
    position_bit, require_distinct_names,
};
use crate::snowflake::conversion::_helpers::support::declared::merged;
use crate::snowflake::conversion::_helpers::support::divergence::{
    diverge, require_widening_range,
};
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted, Scope};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, column, field, flag, identifier_name, list, node_construct, node_kind, payload_object,
    require_understood, unexpected_fields,
};
use crate::snowflake::conversion::_helpers::support::typed_leaves::shared_kind;
use crate::snowflake::conversion::constants::DUPLICATE_VARIANTS;
use crate::snowflake::conversion::constants::{
    FROM_SUBQUERY, NULL_BRANCHES, SEMI_STRUCTURED_HOLDING, SET_OPERATION, TEXT_BRANCHES,
    UNALIASED_SUBQUERY_PREFIX, UNION_BY_NAME, VARCHAR_NAME, VARIANT_NAME, VARIANT_TEXT_BRANCHES,
};
use sqlbabel_semantics::schemas::models::{Holding, LeafKind};
use sqlbabel_semantics::snowflake::typing::types::ColumnSpec;
use sqlbabel_semantics::snowflake::typing::types::ScopeRelation;

/// The relation name for the result of a set operation that is then ordered or limited.
const SET_RESULT: &str = "_SET";
/// Why a repeated name in a set operation's result is refused.
const SET_REPEAT: &str =
    "in a set operation the converted SQL wraps, where DuckDB renames the second column";
/// The relation name for a branch cast to the unified column types.
const BRANCH: &str = "_BRANCH";
const UNPROVEN_KEY: &str = "a set key without a proven constructor type";

/// The node kind of a UNION.
const UNION_KIND: &str = "union";
/// The keyword of a UNION that keeps duplicates.
const UNION_ALL: &str = "UNION ALL";
/// The bytes a cast of an integer literal adds at the least: `CAST(`, ` AS DECIMAL(` and `1,0))`.
const LITERAL_CAST: usize = 22;
/// The most bytes one cast written once adds beside its name twice, quotes doubled included.
const CAST_ONCE_ITEM: usize = 40;
/// The bytes of `SELECT * REPLACE (`, `) FROM (` and `)`.
const CAST_ONCE_WRAPPER: usize = 27;

/// A set operation, whose branches are cast to their unified column types where they differ.
pub(crate) fn convert_set_operation(
    kind: &str,
    payload: &Value,
    request: QueryRequest<'_>,
) -> Result<ConvertedQuery, Refusal> {
    let QueryRequest {
        outer,
        context,
        output,
    } = request;
    let construct = node_construct(kind);
    let operation = payload_object(payload, &construct)?;
    require_understood(
        operation,
        &[
            "left",
            "right",
            "all",
            "distinct",
            "order_by",
            "limit",
            "offset",
            "with",
            "by_name",
            "corresponding",
            "strict",
        ],
        &construct,
    )?;
    let _rule = context.log.rule(SET_OPERATION);
    let by_name = flag(operation, "by_name");
    if flag(operation, "corresponding")
        || flag(operation, "strict")
        || (by_name && kind != UNION_KIND)
    {
        return Err(missing(
            construct,
            "CORRESPONDING, STRICT and BY NAME outside UNION".to_owned(),
        ));
    }
    let _by_name_rule = by_name.then(|| context.log.rule(UNION_BY_NAME));
    let keyword = match (kind, flag(operation, "all")) {
        ("union", true) => UNION_ALL,
        ("union", false) => "UNION",
        ("except", false) => "EXCEPT",
        ("intersect", false) => "INTERSECT",
        _ => {
            return Err(missing(
                construct,
                format!("{} ALL", kind.to_ascii_uppercase()),
            ));
        }
    };
    let context = &context.projecting(context.free_projections && keyword == UNION_ALL);
    let (with_sql, context) = convert_with(operation, outer, context)?;
    let ordered = ["order_by", "limit", "offset"]
        .iter()
        .any(|clause| operation.get(*clause).is_some_and(|value| !value.is_null()));
    let (left_node, right_node) = (
        field(operation, "left", &construct)?,
        field(operation, "right", &construct)?,
    );
    let chain = keyword == UNION_ALL && chain_member(operation);
    let (bare, root) = match (chain, output.bare) {
        (true, 0) => {
            let bare = hoisted(operation);
            (bare, bare != 0)
        }
        (true, bare) => (bare, false),
        (false, _) => (0, false),
    };
    let left = convert_output(
        left_node,
        outer,
        &context,
        Output {
            written: output.written || by_name || ordered || root,
            bare,
            ..output
        },
    )?;
    let right = convert_output(
        right_node,
        outer,
        &context,
        Output {
            named: false,
            written: by_name,
            order_only: false,
            key_only: output.key_only,
            bare,
        },
    )?;
    let (left_columns, right_columns) = (left.1.clone(), right.1.clone());
    let left_written = output.written || ordered || root;
    let (left_sql, right_sql, columns) = match by_name {
        true => {
            let columns = named_columns((&left.1, &right.1), &construct, &context)?;
            (
                conform_by_name(left, (&columns, left_written), (&construct, &context))?,
                conform_by_name(right, (&columns, false), (&construct, &context))?,
                columns,
            )
        }
        false => {
            let columns = unified_columns((&left.1, &right.1), &construct, &context)?;
            let left_plain = plain_select(left_node) || chained(left_node, kind, operation);
            (
                conform(
                    left,
                    &columns,
                    (left_written, left_plain, bare),
                    (&construct, &context),
                )?,
                conform(
                    right,
                    &columns,
                    (false, plain_select(right_node), bare),
                    (&construct, &context),
                )?,
                columns,
            )
        }
    };
    let columns = proven_columns(columns, (&left_columns, &right_columns), by_name);
    let (left_sql, right_sql) = match keyword != UNION_ALL
        && columns
            .iter()
            .any(|column| column.data_type == SnowflakeType::SemiStructured)
    {
        true => (
            canonical_branch(
                (left_sql, left_written),
                (&left_columns, &columns),
                (&construct, &context),
            )?,
            canonical_branch(
                (right_sql, false),
                (&right_columns, &columns),
                (&construct, &context),
            )?,
        ),
        false => (left_sql, right_sql),
    };
    let sql = format!("{with_sql}{left_sql} {keyword} {right_sql}");
    let sql = match root {
        true => cast_once((&sql, &columns, bare), (&construct, &context))?,
        false => sql,
    };
    let wrapped = ordered
        || columns.iter().any(|column| {
            matches!(
                column.data_type,
                SnowflakeType::SemiStructured | SnowflakeType::Null
            )
        });
    if wrapped {
        require_distinct_names(&columns, Some(SET_REPEAT))?;
    }
    if !ordered {
        return Ok((sql, columns));
    }
    let log = context.log;
    let scope = Scope::new(
        vec![ScopeRelation {
            alias: SET_RESULT.to_owned(),
            columns: columns.clone(),
            merged: Vec::new(),
            flatten: false,
        }],
        outer,
    );
    let outputs: Vec<(String, Emitted)> = columns
        .iter()
        .map(|column| {
            let sql = quoted_identifier(&column.name, log);
            let emitted = Emitted {
                suffixed: column.suffixed,
                varchar_name: column.varchar_name.clone(),
                ..Emitted::new(sql, column.data_type)
            };
            (column.name.clone(), emitted)
        })
        .collect();
    let site = Site {
        scope: &scope,
        context: &context,
        placement: Placement::PROJECTION,
    };
    let tail = order_and_limit(operation, site, (&outputs, &[]))?;
    Ok((
        format!(
            "SELECT * FROM ({sql}) AS {}{tail}",
            quoted_identifier(SET_RESULT, log)
        ),
        columns,
    ))
}

/// The branches' common column types.
fn unified_columns(
    (left, right): (&[ColumnSpec], &[ColumnSpec]),
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Vec<ColumnSpec>, Refusal> {
    if left.len() != right.len() {
        return Err(outside_conditions(
            construct.clone(),
            "set operation branches differ in column count".to_owned(),
        ));
    }
    let mut columns: Vec<ColumnSpec> = Vec::new();
    for (left_column, right_column) in left.iter().zip(right) {
        let holding = shared_holding([Some(left_column), Some(right_column)], construct, context)?;
        let variant = SnowflakeType::SemiStructured;
        let data_type = match (left_column.data_type, right_column.data_type) {
            (left_type, right_type) if left_type == variant && right_type == variant => variant,
            (left_type, right_type) => {
                set_operation_type((left_type, right_type), construct, context)?
            }
        };
        columns.push(ColumnSpec {
            holding,
            unordered: left_column.unordered || right_column.unordered,
            suffixed: left_column.suffixed || right_column.suffixed,
            varchar_name: match (left_column.data_type, right_column.data_type) {
                (SnowflakeType::Null, _) => right_column.varchar_name.clone(),
                (_, SnowflakeType::Null) => left_column.varchar_name.clone(),
                _ if left_column.varchar_name == right_column.varchar_name => {
                    left_column.varchar_name.clone()
                }
                _ => None,
            },
            ..ColumnSpec::new(left_column.name.clone(), data_type)
        });
    }
    Ok(columns)
}

/// A branch cast to the `target` column types, its names `written`; `plain` when it can stand unparenthesised.
fn conform(
    (sql, actual): ConvertedQuery,
    target: &[ColumnSpec],
    (written, plain, bare): (bool, bool, u64),
    (construct, context): (&Construct, &Context<'_>),
) -> Result<String, Refusal> {
    let same = actual
        .iter()
        .zip(target)
        .enumerate()
        .all(|(index, (actual, target))| {
            is_bare(bare, index)
                || (actual.data_type == target.data_type
                    && target.data_type != SnowflakeType::Null
                    && !joins_held(actual, target))
        });
    if same {
        return Ok(match plain {
            true => sql,
            false => format!("({sql})"),
        });
    }
    let log = context.log;
    let names: Vec<String> = (1..=actual.len())
        .map(|index| format!("C{index}"))
        .collect();
    let mut items: Vec<String> = Vec::new();
    for (index, ((name, column), own)) in names.iter().zip(target).zip(&actual).enumerate() {
        let value = match (column.data_type, own.data_type) {
            _ if is_bare(bare, index) => quoted_identifier(name, log),
            (SnowflakeType::SemiStructured, _) if joins_held(own, column) => {
                variant_json_branch(&quoted_identifier(name, log), log)
            }
            (SnowflakeType::SemiStructured, _) => quoted_identifier(name, log),
            (SnowflakeType::Varchar, SnowflakeType::SemiStructured) => {
                variant_text(quoted_identifier(name, log), own, context)?
            }
            (target_type, SnowflakeType::Varchar)
                if target_type != SnowflakeType::Varchar && target_type != SnowflakeType::Null =>
            {
                let reading = text_reading(&[SnowflakeType::Varchar, target_type], log)
                    .ok_or_else(|| {
                        outside_conditions(
                            construct.clone(),
                            format!("text beside {target_type} in a set operation"),
                        )
                    })?;
                let read = read_text(
                    &Emitted::new(quoted_identifier(name, log), SnowflakeType::Varchar),
                    (reading, target_type),
                    construct,
                    context,
                )?;
                cast(&read.sql, target_type, log)
                    .map_err(|reason| outside_conditions(construct.clone(), reason))?
            }
            (SnowflakeType::Null, _) => {
                let _rule = log.rule(NULL_BRANCHES);
                cast(&quoted_identifier(name, log), SnowflakeType::Varchar, log)
                    .map_err(|reason| outside_conditions(construct.clone(), reason))?
            }
            (data_type, own_type) => unified_cast(
                &quoted_identifier(name, log),
                (own_type, data_type),
                (context, construct),
            )
            .map_err(|reason| outside_conditions(construct.clone(), reason))?,
        };
        items.push(named_item(value, &column.name, written, log));
    }
    let column_list: Vec<String> = names
        .iter()
        .map(|name| quoted_identifier(name, log))
        .collect();
    Ok(format!(
        "SELECT {} FROM ({sql}) AS {}({})",
        items.join(", "),
        quoted_identifier(BRANCH, log),
        column_list.join(", ")
    ))
}

/// Whether a UNION ALL is one link of a chain: not BY NAME, not ordered or limited and without WITH.
fn chain_member(operation: &Payload) -> bool {
    !flag(operation, "by_name")
        && ["with", "order_by", "limit", "offset"]
            .iter()
            .all(|clause| operation.get(*clause).is_none_or(Value::is_null))
}

/// The positions, as bits, a UNION ALL chain of starless plain SELECTs writes bare and casts once, where that is shorter.
fn hoisted(operation: &Payload) -> u64 {
    let Some(branches) = chain_branches(operation) else {
        return 0;
    };
    let mut bare = u64::MAX;
    for branch in &branches {
        let items = list(branch, "expressions");
        if flag(branch, "distinct")
            || branch
                .get("connect")
                .is_some_and(|connect| !connect.is_null())
            || items.iter().any(star_item)
        {
            return 0;
        }
        let mut literals = 0_u64;
        for (index, item) in items.iter().enumerate() {
            if integer_item(item).is_some() {
                literals |= position_bit(index);
            }
        }
        bare &= literals;
    }
    let Some(names) = branches.first().and_then(|first| aliases(first)) else {
        return 0;
    };
    let positions = (0..names.len()).filter(|index| is_bare(bare, *index));
    let cost: usize = positions
        .clone()
        .map(|index| 2 * names[index].len() + CAST_ONCE_ITEM)
        .sum::<usize>()
        + CAST_ONCE_WRAPPER;
    let saved = branches.len() * positions.count() * LITERAL_CAST;
    match saved > cost {
        true => bare,
        false => 0,
    }
}

/// Whether a select item is a star, which expands to any number of columns.
fn star_item(item: &Value) -> bool {
    match node_kind(item) {
        Some(("star", _)) => true,
        Some(("annotated", annotated)) => annotated.get("this").is_some_and(star_item),
        _ => false,
    }
}

/// The plain SELECT branches of a UNION ALL chain, in order; `None` when a branch is anything else.
fn chain_branches(operation: &Payload) -> Option<Vec<&Payload>> {
    let mut branches: Vec<&Payload> = Vec::new();
    for side in ["left", "right"] {
        let node = operation.get(side)?;
        match node_kind(node).map(|(kind, payload)| (kind, payload.as_object())) {
            Some(("union", Some(inner))) if flag(inner, "all") && chain_member(inner) => {
                branches.extend(chain_branches(inner)?);
            }
            Some(("select", Some(select))) if plain_select(node) => branches.push(select),
            _ => return None,
        }
    }
    Some(branches)
}

/// A select's item names, each an alias and none repeated in any case; `None` otherwise.
fn aliases(select: &Payload) -> Option<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for item in list(select, "expressions") {
        let ("alias", alias) = node_kind(item)? else {
            return None;
        };
        let name = alias.get("alias").and_then(identifier_name)?;
        if name.is_empty() || names.iter().any(|seen| seen.eq_ignore_ascii_case(&name)) {
            return None;
        }
        names.push(name);
    }
    Some(names)
}

/// A UNION ALL chain whose `bare` columns are cast once to their unified types.
fn cast_once(
    (sql, columns, bare): (&str, &[ColumnSpec], u64),
    (construct, context): (&Construct, &Context<'_>),
) -> Result<String, Refusal> {
    let log = context.log;
    let mut items: Vec<String> = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        if is_bare(bare, index) {
            let name = quoted_identifier(&column.name, log);
            let cast = cast(&name, column.data_type, log)
                .map_err(|reason| outside_conditions(construct.clone(), reason))?;
            items.push(format!("{cast} AS {name}"));
        }
    }
    Ok(format!(
        "SELECT * REPLACE ({}) FROM ({sql})",
        items.join(", ")
    ))
}

/// A select item, `AS name` when `written`.
fn named_item(value: String, name: &str, written: bool, log: &ProvenanceLog) -> String {
    match written {
        true => format!("{value} AS {}", quoted_identifier(name, log)),
        false => value,
    }
}

/// Whether a branch is one SELECT without WITH, ORDER BY or a row limit, which stands unparenthesised.
fn plain_select(node: &Value) -> bool {
    matches!(
        node_kind(node),
        Some(("select", select)) if ["with", "order_by", "limit", "top", "fetch", "offset"]
            .iter()
            .all(|clause| select.get(*clause).is_none_or(Value::is_null))
    )
}

/// Whether a left branch is the same set operation, unordered and without WITH, which DuckDB groups the same unparenthesised.
fn chained(node: &Value, kind: &str, operation: &Payload) -> bool {
    let Some((inner, Some(branch))) =
        node_kind(node).map(|(inner, branch)| (inner, branch.as_object()))
    else {
        return false;
    };
    inner == kind
        && flag(branch, "all") == flag(operation, "all")
        && !flag(branch, "by_name")
        && ["with", "order_by", "limit", "offset"]
            .iter()
            .all(|clause| branch.get(*clause).is_none_or(Value::is_null))
}

/// An outer projection of just the first column lets the second carry type tags through comparison.
fn hidden_key(select: &Payload) -> Option<&Value> {
    let [item] = list(select, "expressions") else {
        return None;
    };
    let id = column(item)?;
    let from = select.get("from")?.as_object()?;
    let [source] = list(from, "expressions") else {
        return None;
    };
    let subquery = source.get("subquery")?.as_object()?;
    if !unexpected_fields(select, &["expressions", "from", "order_by", "with"]).is_empty()
        || !unexpected_fields(from, &["expressions"]).is_empty()
        || !unexpected_fields(subquery, &["this"]).is_empty()
    {
        return None;
    }
    if let Some(order) = select.get("order_by").and_then(Value::as_object) {
        for sort in list(order, "expressions") {
            if column(sort.get("this")?)? != id {
                return None;
            }
        }
    }
    let node = subquery.get("this")?;
    let ("intersect" | "except", op) = node_kind(node)? else {
        return None;
    };
    let op = op.as_object()?;
    if !unexpected_fields(op, &["left", "right", "distinct"]).is_empty() {
        return None;
    }
    let left = op.get("left")?.get("select")?.as_object()?;
    let right = op.get("right")?.get("select")?.as_object()?;
    let [first, key] = list(left, "expressions") else {
        return None;
    };
    let [other, choice] = list(right, "expressions") else {
        return None;
    };
    if column(first)? != id
        || column(other)? != id
        || identifier_name(key.pointer("/alias/alias")?)? == id
        || !matches!(
            key.pointer("/alias/this/function/name")?.as_str()?,
            "ARRAY_CONSTRUCT" | "OBJECT_CONSTRUCT"
        )
        || choice.get("case").is_none()
        || [left, right].iter().any(|branch| {
            !unexpected_fields(branch, &["expressions", "from", "where_clause"]).is_empty()
        })
    {
        return None;
    }
    Some(node)
}

/// When only a distinct count observes a UNION ALL, tag each object before its typed leaves become text.
fn counted_objects<'a>(select: &'a Payload, context: &Context<'_>) -> Option<&'a Value> {
    use crate::snowflake::conversion::_helpers::expressions::ordered_aggregates::unordered_array_agg_call;
    use crate::snowflake::conversion::_helpers::support::tree::is_distinct;
    let [item] = list(select, "expressions") else {
        return None;
    };
    let reader = item
        .pointer("/alias/this")
        .unwrap_or(item)
        .get("function")?
        .as_object()?;
    let [array] = list(reader, "args") else {
        return None;
    };
    let aggregate = unordered_array_agg_call(array)?;
    let [arg] = list(aggregate, "args") else {
        return None;
    };
    if !reader
        .get("name")?
        .as_str()?
        .eq_ignore_ascii_case("ARRAY_SIZE")
        || !unexpected_fields(reader, &["name", "args"]).is_empty()
        || !is_distinct(aggregate)
        || !unexpected_fields(aggregate, &["name", "args", "set_quantifier"]).is_empty()
        || !unexpected_fields(select, &["expressions", "from"]).is_empty()
        || ["ARRAY_SIZE", "ARRAY_AGG"].iter().any(|name| {
            context.schema.functions.contains_key(*name)
                || context.options.overrides.contains_key(*name)
        })
    {
        return None;
    }
    let from = select.get("from")?.as_object()?;
    let [source] = list(from, "expressions") else {
        return None;
    };
    let subquery = source.get("subquery")?.as_object()?;
    let node = subquery.get("this")?;
    let union = node.get("union")?.as_object()?;
    if !unexpected_fields(from, &["expressions"]).is_empty()
        || !unexpected_fields(subquery, &["this"]).is_empty()
        || !unexpected_fields(union, &["left", "right", "all"]).is_empty()
        || !flag(union, "all")
    {
        return None;
    }
    let left = "left";
    for side in [left, "right"] {
        let branch = union.get(side)?.get("select")?.as_object()?;
        let [output] = list(branch, "expressions") else {
            return None;
        };
        if !unexpected_fields(branch, &["expressions", "from", "where_clause"]).is_empty()
            || (side == left && identifier_name(output.pointer("/alias/alias")?)? != column(arg)?)
            || !output
                .pointer("/alias/this")
                .unwrap_or(output)
                .pointer("/function/name")?
                .as_str()?
                .eq_ignore_ascii_case("OBJECT_CONSTRUCT")
        {
            return None;
        }
    }
    Some(node)
}

/// Only the hidden column can use the key in place of the original value.
pub(super) fn tag_key(
    key_only: bool,
    outputs: &mut [(String, Emitted)],
    context: &Context<'_>,
) -> Result<(), Refusal> {
    if !key_only {
        return Ok(());
    }
    if let [(_, value)] = outputs {
        let key = super::super::support::typed_leaves::comparison_key(value, context)
            .ok_or_else(|| outside_conditions(node_construct("select"), UNPROVEN_KEY.to_owned()))?;
        *value = Emitted::new(key, SnowflakeType::Varchar);
        return Ok(());
    }
    let [_, (_, value)] = outputs else {
        return Err(outside_conditions(
            node_construct("select"),
            "a set key alongside expanded columns".to_owned(),
        ));
    };
    let key = value
        .array_keys
        .as_ref()
        .map(|keys| format!("to_json({keys})::VARCHAR"))
        .or_else(|| value.tagged_key.clone())
        .ok_or_else(|| outside_conditions(node_construct("select"), UNPROVEN_KEY.to_owned()))?;
    *value = Emitted::new(key, SnowflakeType::Varchar);
    Ok(())
}

pub(super) fn key_source(
    select: &Payload,
    context: &Context<'_>,
) -> Result<Option<(String, Vec<ScopeRelation>)>, Refusal> {
    let Some(node) = hidden_key(select).or_else(|| counted_objects(select, context)) else {
        return Ok(None);
    };
    let _source = context.log.rule(FROM_SUBQUERY);
    let converted = convert_output(
        node,
        None,
        context,
        Output {
            named: true,
            written: true,
            bare: 0,
            order_only: false,
            key_only: true,
        },
    );
    let (sql, columns) = match converted {
        Err(error) if error.reason == UNPROVEN_KEY => return Ok(None),
        result => result?,
    };
    let alias = format!("{UNALIASED_SUBQUERY_PREFIX}0");
    Ok(Some((
        format!(
            " FROM ({sql}) AS {}",
            quoted_identifier(&alias, context.log)
        ),
        vec![ScopeRelation {
            alias,
            columns,
            merged: Vec::new(),
            flatten: false,
        }],
    )))
}

/// A deduplicated branch, its JSON-held VARIANTs written as Snowflake writes them, keys sorted.
fn canonical_branch(
    (sql, written): (String, bool),
    (own, target): (&[ColumnSpec], &[ColumnSpec]),
    (construct, context): (&Construct, &Context<'_>),
) -> Result<String, Refusal> {
    let log = context.log;
    let mut items: Vec<String> = Vec::with_capacity(target.len());
    let names: Vec<String> = (1..=target.len())
        .map(|index| format!("C{index}"))
        .collect();
    for ((name, column), own) in names.iter().zip(target).zip(own) {
        let value = quoted_identifier(name, log);
        let value = match column.data_type {
            SnowflakeType::SemiStructured if column.holding != Holding::Json => {
                return Err(outside_conditions(
                    construct.clone(),
                    format!("a set operation {DUPLICATE_VARIANTS}"),
                ));
            }
            SnowflakeType::SemiStructured => {
                let emitted = Emitted {
                    untainted: own.untainted,
                    sourced: own.sourced,
                    leaf_kind: column.leaf_kind,
                    ..Emitted::new(value, SnowflakeType::SemiStructured)
                };
                canonical_variant(emitted, construct, context)?.sql
            }
            _ => value,
        };
        items.push(named_item(value, &column.name, written, log));
    }
    let column_list: Vec<String> = names
        .iter()
        .map(|name| quoted_identifier(name, log))
        .collect();
    Ok(format!(
        "(SELECT {} FROM ({sql}) AS {}({}))",
        items.join(", "),
        quoted_identifier(BRANCH, log),
        column_list.join(", ")
    ))
}

/// UNION BY NAME's columns: the left branch's, then the right's new ones, NULL-filled where absent.
fn named_columns<'a>(
    (left, right): (&'a [ColumnSpec], &'a [ColumnSpec]),
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Vec<ColumnSpec>, Refusal> {
    let mut names: Vec<&str> = left.iter().map(|column| column.name.as_str()).collect();
    for (position, column) in right.iter().enumerate() {
        let repeated = right[..position]
            .iter()
            .any(|earlier| earlier.name.eq_ignore_ascii_case(&column.name));
        if repeated {
            return Err(outside_conditions(
                construct.clone(),
                format!(
                    "UNION BY NAME columns `{}` repeat or differ only in case",
                    column.name
                ),
            ));
        }
        if !names.contains(&column.name.as_str()) {
            names.push(column.name.as_str());
        }
    }
    let mut columns: Vec<ColumnSpec> = Vec::new();
    for name in names {
        if columns
            .iter()
            .any(|column| column.name.eq_ignore_ascii_case(name))
        {
            return Err(outside_conditions(
                construct.clone(),
                format!("UNION BY NAME columns `{name}` repeat or differ only in case"),
            ));
        }
        let found = |branch: &'a [ColumnSpec]| branch.iter().find(|column| column.name == name);
        let typed = |branch: &'a [ColumnSpec]| {
            found(branch).map_or(SnowflakeType::Null, |column| column.data_type)
        };
        let holding = shared_holding([found(left), found(right)], construct, context)?;
        let data_type = set_operation_type((typed(left), typed(right)), construct, context)?;
        columns.push(ColumnSpec {
            holding,
            unordered: [found(left), found(right)]
                .into_iter()
                .flatten()
                .any(|column| column.unordered),
            suffixed: [found(left), found(right)]
                .into_iter()
                .flatten()
                .any(|column| column.suffixed),
            ..ColumnSpec::new(name, data_type)
        });
    }
    Ok(columns)
}

/// A branch projected onto UNION BY NAME's columns, NULL where it lacks one.
fn conform_by_name(
    (sql, actual): ConvertedQuery,
    (target, written): (&[ColumnSpec], bool),
    (construct, context): (&Construct, &Context<'_>),
) -> Result<String, Refusal> {
    let log = context.log;
    let mut items: Vec<String> = Vec::new();
    for column in target {
        let own = actual.iter().find(|own| own.name == column.name);
        let value = match own {
            Some(_) => quoted_identifier(&column.name, log),
            None => "NULL".to_owned(),
        };
        let value = match (
            column.data_type,
            column.holding,
            own.map(|own| own.data_type),
        ) {
            (SnowflakeType::Varchar, _, Some(SnowflakeType::SemiStructured)) => {
                variant_text(value, own.unwrap_or(column), context)?
            }
            (
                SnowflakeType::SemiStructured,
                Holding::Variant,
                Some(SnowflakeType::SemiStructured),
            ) if own.is_some_and(|own| joins_held(own, column)) => variant_json_branch(&value, log),
            (SnowflakeType::SemiStructured, Holding::Variant, _) => {
                format!("CAST({value} AS {VARIANT_NAME})")
            }
            (SnowflakeType::SemiStructured, _, _) => {
                format!("CAST({value} AS {SEMI_STRUCTURED_HOLDING})")
            }
            (SnowflakeType::Null, _, _) => {
                let _rule = log.rule(NULL_BRANCHES);
                cast(&value, SnowflakeType::Varchar, log)
                    .map_err(|reason| outside_conditions(construct.clone(), reason))?
            }
            (data_type, _, own_type) => unified_cast(
                &value,
                (own_type.unwrap_or(SnowflakeType::Null), data_type),
                (context, construct),
            )
            .map_err(|reason| outside_conditions(construct.clone(), reason))?,
        };
        items.push(named_item(value, &column.name, written, log));
    }
    Ok(format!(
        "(SELECT {} FROM ({sql}) AS {})",
        items.join(", "),
        quoted_identifier(BRANCH, log)
    ))
}

/// A branch's VARIANT column read as text, as Snowflake reads it beside text in a set operation.
fn variant_text(
    sql: String,
    column: &ColumnSpec,
    context: &Context<'_>,
) -> Result<String, Refusal> {
    let _rule = context.log.rule(VARIANT_TEXT_BRANCHES);
    let value = Emitted {
        held: column.holding,
        untainted: column.untainted,
        sourced: column.sourced,
        ..Emitted::new(sql, SnowflakeType::SemiStructured)
    };
    let target = CastTarget {
        data_type: SnowflakeType::Varchar,
        max_length: None,
    };
    let construct = &node_construct("cast");
    match value.is_variant_held() {
        true => Ok(held_cast(value, (VARCHAR_NAME, target), false, (context, construct))?.sql),
        false => variant_cast(&value, (VARCHAR_NAME, target), false, (context, construct))
            .map_err(|reason| outside_conditions(construct.clone(), reason)),
    }
}

/// The common type of two branches' columns: text beside a VARIANT is text, otherwise as unified.
fn set_operation_type(
    (left, right): (SnowflakeType, SnowflakeType),
    construct: &Construct,
    context: &Context<'_>,
) -> Result<SnowflakeType, Refusal> {
    match (left, right) {
        (SnowflakeType::Varchar, SnowflakeType::SemiStructured)
        | (SnowflakeType::SemiStructured, SnowflakeType::Varchar) => Ok(SnowflakeType::Varchar),
        (SnowflakeType::Varchar, other @ (SnowflakeType::Number { .. } | SnowflakeType::Float))
        | (other @ (SnowflakeType::Number { .. } | SnowflakeType::Float), SnowflakeType::Varchar) =>
        {
            let _rule = context.log.rule(TEXT_BRANCHES);
            let reading = text_reading(&[SnowflakeType::Varchar, other], context.log)
                .unwrap_or(SnowflakeType::Varchar);
            require_widening_range(&[reading, other], construct, context)?;
            unify(&[reading, other], context.log)
                .map_err(|reason| outside_conditions(construct.clone(), reason))
        }
        _ => {
            require_widening_range(&[left, right], construct, context)?;
            unify(&[left, right], context.log)
                .map_err(|reason| outside_conditions(construct.clone(), reason))
        }
    }
}

/// How a result column's VARIANTs are held: as both branches do, or as a VARIANT if one is JSON.
fn shared_holding(
    branches: [Option<&ColumnSpec>; 2],
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Holding, Refusal> {
    let holdings: Vec<Holding> = branches
        .into_iter()
        .flatten()
        .filter(|column| column.data_type == SnowflakeType::SemiStructured)
        .map(|column| column.holding)
        .collect();
    match holdings.as_slice() {
        [] => Ok(Holding::Json),
        [only] => Ok(*only),
        [first, second] if first == second => Ok(*first),
        [Holding::Json, Holding::Variant] | [Holding::Variant, Holding::Json] => {
            diverge(context, JSON_FIDELITY, construct)?;
            Ok(Holding::Variant)
        }
        _ => Err(outside_conditions(
            construct.clone(),
            "a set operation over a VARIANT built from a FLOAT, which DuckDB holds apart from JSON"
                .to_owned(),
        )),
    }
}

/// Whether a branch's JSON-held VARIANT `own` joins a result column held as a DuckDB VARIANT.
fn joins_held(own: &ColumnSpec, target: &ColumnSpec) -> bool {
    own.data_type == SnowflakeType::SemiStructured
        && own.holding == Holding::Json
        && target.holding == Holding::Variant
}

/// The result `columns`: proven free of typed leaves, of one leaf kind and UTC-offset where both branches are, sourced where either is.
fn proven_columns(
    columns: Vec<ColumnSpec>,
    (left, right): (&[ColumnSpec], &[ColumnSpec]),
    by_name: bool,
) -> Vec<ColumnSpec> {
    let mut proven: Vec<ColumnSpec> = Vec::with_capacity(columns.len());
    for (index, column) in columns.into_iter().enumerate() {
        let mut untainted = true;
        let mut sourced = false;
        let mut leaf_kinds: Vec<Option<LeafKind>> = Vec::new();
        let mut utc_offset = true;
        let mut not_null = matches!(
            column.data_type,
            SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Varchar
        );
        let mut declared: Vec<String> = Vec::new();
        for branch in [left, right] {
            let found = match by_name {
                true => branch.iter().find(|found| found.name == column.name),
                false => branch.get(index),
            };
            not_null &=
                found.is_some_and(|field| field.not_null && field.data_type == column.data_type);
            utc_offset &= found.is_some_and(|found| found.utc_offset);
            if let Some(found) = found {
                declared.extend(found.declared_offsets.iter().cloned());
                untainted &= found.untainted;
                sourced |= found.sourced;
            }
            leaf_kinds.push(found.and_then(|found| found.leaf_kind));
        }
        proven.push(ColumnSpec {
            untainted,
            sourced,
            not_null,
            leaf_kind: shared_kind(&leaf_kinds),
            utc_offset,
            declared_offsets: match utc_offset {
                true => merged(declared),
                false => Vec::new(),
            },
            ..column
        });
    }
    proven
}
