//! STRUCT values: DuckDB structs whose fields are named `f1`, `f2` and on by position, the BigQuery names kept in the type. Construction, typed construction and casts, field access by name and by position, and equality field by field.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::casts::cast_value;
use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    coerced, expression, is_null, rendered, supertype,
};
use crate::bigquery::conversion::_helpers::expressions::operators::{compared, null_of};
use crate::bigquery::conversion::_helpers::support::guards::{quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, understood,
};
use crate::bigquery::conversion::constants::STRUCT_RULE;
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted, StructShape};

/// STRUCT fields inherit aliases or column names. Tuple fields are always anonymous.
pub(crate) fn struct_call(
    arguments: &[Value],
    site: Site<'_>,
    anonymous: bool,
) -> Result<Emitted, Refusal> {
    let items = struct_items(arguments, site)?;
    let _rule = site.log.rule(STRUCT_RULE);
    let fields: Vec<(Option<String>, BigqueryType)> = items
        .iter()
        .map(|(name, value)| {
            let data_type = match value.data_type {
                BigqueryType::Null => BigqueryType::Int64,
                other => other,
            };
            (if anonymous { None } else { name.clone() }, data_type)
        })
        .collect();
    let values: Vec<Emitted> = items.into_iter().map(|(_, value)| value).collect();
    Ok(packed(&values, StructShape::of(fields)))
}

/// A STRUCT of `target`'s type from `this`: the typed constructor `STRUCT<...>(...)` with `coerce`, where each value must coerce to its field's type, or `CAST(this AS STRUCT<...>)`, which casts each field.
pub(crate) fn struct_cast(
    this: &Value,
    target: BigqueryType,
    coerce: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let BigqueryType::Struct(shape) = target else {
        return Err(outside("cast", format!("{} is no STRUCT", target.name())));
    };
    let call = match node_kind(this) {
        Some(("function", call)) => Some(understood(
            call,
            "function",
            &["name", "args", "qualified_name", "set_quantifier"],
        )?),
        _ => None,
    };
    let arguments = match call {
        Some(call)
            if field(call, "name")
                .as_str()
                .is_some_and(|name| name.eq_ignore_ascii_case("STRUCT"))
                && list(call, "qualified_name").is_empty()
                && matches!(field(call, "set_quantifier").as_str(), None | Some("none")) =>
        {
            list(call, "args")
        }
        _ if coerce => {
            return Err(outside(
                "cast",
                "a typed STRUCT constructor takes its values".to_owned(),
            ));
        }
        _ => {
            let value = expression(this, site)?;
            let _rule = site.log.rule(STRUCT_RULE);
            return recast(&value, target);
        }
    };
    let items = struct_items(arguments, site)?;
    if items.len() != shape.fields.len() {
        return Err(outside(
            "cast",
            format!(
                "{} values for the {} fields of {}",
                items.len(),
                shape.fields.len(),
                target.name()
            ),
        ));
    }
    let _rule = site.log.rule(STRUCT_RULE);
    let values = items
        .iter()
        .zip(&shape.fields)
        .map(|((_, value), (_, data_type))| match coerce {
            true if supertype(value.data_type, *data_type) == Some(*data_type) => {
                Ok(coerced(value, *data_type))
            }
            true => Err(outside(
                "cast",
                format!(
                    "BigQuery coerces no {} to the STRUCT field's {}",
                    value.data_type.name(),
                    data_type.name()
                ),
            )),
            false => cast_value(value, *data_type, false, (site.log, "node:cast")),
        })
        .collect::<Result<Vec<Emitted>, Refusal>>()?;
    Ok(packed(&values, target))
}

/// `value`, a STRUCT or NULL, as a STRUCT of `target`'s type: the same fields under other names keep their DuckDB value.
fn recast(value: &Emitted, target: BigqueryType) -> Result<Emitted, Refusal> {
    if is_null(value) {
        return Ok(null_of(target));
    }
    match (value.data_type, target) {
        (BigqueryType::Struct(from), BigqueryType::Struct(to))
            if from.fields.len() == to.fields.len()
                && from
                    .fields
                    .iter()
                    .zip(&to.fields)
                    .all(|((_, a), (_, b))| a == b) =>
        {
            Ok(typed(value.sql.clone(), target))
        }
        _ => Err(outside(
            "cast",
            format!(
                "no rule casts {} to {} outside a STRUCT constructor",
                value.data_type.name(),
                target.name()
            ),
        )),
    }
}

/// The values of a STRUCT constructor, each with its field's name: its alias, or the name of a column it reads.
fn struct_items(
    arguments: &[Value],
    site: Site<'_>,
) -> Result<Vec<(Option<String>, Emitted)>, Refusal> {
    if arguments.is_empty() {
        return Err(outside(
            "STRUCT",
            "DuckDB holds no STRUCT without fields".to_owned(),
        ));
    }
    arguments
        .iter()
        .map(|argument| match node_kind(argument) {
            Some(("alias", payload)) => {
                let alias = understood(payload, "alias", &["this", "alias", "alias_explicit_as"])?;
                Ok((
                    Some(identifier(field(alias, "alias"))?),
                    expression(field(alias, "this"), site)?,
                ))
            }
            Some(("column", payload)) => Ok((
                Some(identifier(field(
                    understood(payload, "column", &["name", "table"])?,
                    "name",
                ))?),
                expression(argument, site)?,
            )),
            _ => Ok((None, expression(argument, site)?)),
        })
        .collect()
}

/// A DuckDB struct of `values` in order, of the STRUCT type `data_type`.
fn packed(values: &[Emitted], data_type: BigqueryType) -> Emitted {
    let fields: Vec<String> = (1..)
        .zip(values)
        .map(|(position, value)| format!("f{position} := {}", rendered(value)))
        .collect();
    let constants: Option<Vec<Constant>> =
        values.iter().map(|value| value.constant.clone()).collect();
    Emitted {
        constant: constants.map(Constant::Struct),
        ..typed(format!("struct_pack({})", fields.join(", ")), data_type)
    }
}

/// The field of the STRUCT `value` BigQuery names `name` in any case.
pub(crate) fn field_named(value: &Emitted, name: &str) -> Result<Emitted, Refusal> {
    let BigqueryType::Struct(shape) = value.data_type else {
        return Err(outside(
            "dot",
            format!("no rule reads a field of {}", value.data_type.name()),
        ));
    };
    let mut matches = shape.fields.iter().enumerate().filter(|(_, (field, _))| {
        field
            .as_deref()
            .is_some_and(|field| field.eq_ignore_ascii_case(name))
    });
    match (matches.next(), matches.next()) {
        (Some((position, _)), None) => Ok(field_at(value, position)),
        (Some(_), Some(_)) => Err(outside(
            "dot",
            format!("BigQuery rejects the ambiguous field name {name}"),
        )),
        (None, _) => Err(outside(
            "dot",
            format!("{} has no field {name}", value.data_type.name()),
        )),
    }
}

/// The field at 0-based `position` of the STRUCT `value`, which must hold it.
pub(crate) fn field_at(value: &Emitted, position: usize) -> Emitted {
    let data_type = match value.data_type {
        BigqueryType::Struct(shape) => shape.fields[position].1,
        other => other,
    };
    let known_null = match &value.constant {
        Some(Constant::Struct(fields)) => fields[position] == Constant::Null,
        _ => is_null(value),
    };
    if known_null {
        return null_of(data_type);
    }
    typed(
        format!(
            "struct_extract({}, {})",
            value.sql,
            quoted_text(&format!("f{}", position + 1))
        ),
        data_type,
    )
}

/// `left = right` or `left != right` of two STRUCTs, field by field as BigQuery compares them: false where a pair of fields differs, else NULL where one is NULL.
pub(crate) fn struct_compared(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
) -> Result<Emitted, Refusal> {
    let (BigqueryType::Struct(a), BigqueryType::Struct(b)) = (left.data_type, right.data_type)
    else {
        return Err(outside(
            kind,
            "BigQuery compares a STRUCT only with a STRUCT".to_owned(),
        ));
    };
    if !matches!(kind, "eq" | "neq") {
        return Err(outside(
            kind,
            "BigQuery compares STRUCTs only for equality".to_owned(),
        ));
    }
    if a.fields.len() != b.fields.len() {
        return Err(outside(
            kind,
            "BigQuery compares no STRUCTs of different numbers of fields".to_owned(),
        ));
    }
    let mut terms: Vec<String> = Vec::new();
    for position in 0..a.fields.len() {
        terms.push(compared("eq", &field_at(left, position), &field_at(right, position))?.sql);
    }
    let all = terms.join(" AND ");
    Ok(typed(
        match kind {
            "eq" => format!("({all})"),
            _ => format!("(NOT ({all}))"),
        },
        BigqueryType::Bool,
    ))
}
