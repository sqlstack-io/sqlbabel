//! Typed VARIANT leaves: DATEs and timestamps Snowflake keeps typed, which DuckDB writes as text.

use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::types::models::TypedLeaves;

use sqlbabel_blocks::semi_structured::constants::SOURCE_VARIANT_JSON;
use sqlbabel_blocks::semi_structured::main::json_output::json_output;

use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted};

use sqlbabel_semantics::schemas::models::LeafKind;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::ColumnSpec;

/// A converted query's SQL and result columns, or its refusal.
pub(crate) type ConvertedQuery = Result<(String, Vec<ColumnSpec>), Refusal>;

/// Keep tags outside the JSON domain so no user string or object can impersonate one.
pub(crate) fn comparison_key(value: &Emitted, context: &Context<'_>) -> Option<String> {
    if value.data_type != SnowflakeType::SemiStructured || value.is_variant_held() {
        return None;
    }
    if let Some(sql) = &value.temporal_scalar {
        let tag = match value.leaf_kind? {
            LeafKind::Date => "D",
            LeafKind::Timestamp => "N",
            LeafKind::TimestampLocal => "L",
            _ => return None,
        };
        return Some(format!("('{tag}' || CAST({sql} AS VARCHAR))"));
    }
    value.tagged_key.clone().or_else(|| {
        value.untainted.then(|| {
            format!(
                "('J' || CAST({} AS VARCHAR))",
                json_output(&value.sql, context.log)
            )
        })
    })
}

/// A converted query, refused when it compares by text where a typed leaf entered.
pub(crate) fn checked(typed: &TypedLeaves, converted: ConvertedQuery) -> ConvertedQuery {
    let (sql, columns) = converted?;
    match typed.refusal() {
        Some(refusal) => Err(refusal),
        None => Ok((sql, typed.marked(columns))),
    }
}

/// A comparison by text at `construct`, of values proven `(untainted, sourced)`, as recorded.
pub(crate) fn compared_by_text(
    (untainted, sourced): (bool, bool),
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(), Refusal> {
    if !untainted {
        context.typed.compare(construct);
    }
    match sourced {
        true => diverge(context, SOURCE_VARIANT_JSON, construct),
        false => Ok(()),
    }
}

/// A VARIANT `value` told apart from others by its text at `construct`.
pub(crate) fn compared_value(
    value: &Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(), Refusal> {
    match value.data_type == SnowflakeType::SemiStructured {
        true => compared_by_text((value.untainted, value.sourced), construct, context),
        false => Ok(()),
    }
}

/// The leaf kind every one of `kinds` is proven to be, when each is proven and all agree.
pub(crate) fn shared_kind(kinds: &[Option<LeafKind>]) -> Option<LeafKind> {
    let (first, rest) = kinds.split_first()?;
    rest.iter()
        .all(|kind| kind == first)
        .then_some(*first)
        .flatten()
}

/// Only direct FLOAT constructors prove a uniform native comparison domain.
pub(crate) fn container_kind(values: &[Emitted]) -> Option<LeafKind> {
    if !values.is_empty() && values.iter().all(|v| v.data_type == SnowflakeType::Float) {
        Some(LeafKind::FloatContainer)
    } else {
        built_kind(values)
    }
}

/// The one DATE, NTZ or LTZ kind of every string leaf in `values`; NULLs, whole numbers and booleans add none.
pub(crate) fn built_kind(values: &[Emitted]) -> Option<LeafKind> {
    let mut kinds: Vec<Option<LeafKind>> = Vec::new();
    for value in values {
        let kind = match value.data_type {
            SnowflakeType::Null
            | SnowflakeType::Boolean
            | SnowflakeType::Number { scale: 0, .. } => {
                continue;
            }
            SnowflakeType::Date => Some(LeafKind::Date),
            SnowflakeType::TimestampNtz { .. } => Some(LeafKind::Timestamp),
            SnowflakeType::TimestampLtz { .. } => Some(LeafKind::TimestampLocal),
            SnowflakeType::SemiStructured => value
                .leaf_kind
                .filter(|k| !matches!(k, LeafKind::FloatContainer | LeafKind::XmlFields)),
            _ => None,
        };
        kinds.push(kind);
    }
    shared_kind(&kinds)
}
