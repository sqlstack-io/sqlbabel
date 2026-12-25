//! A lone star's EXCLUDE and REPLACE, written out as the input columns a ClickHouse SELECT list names.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::unsupported;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, understood,
};

/// The SELECT list, with a lone star's EXCLUDE and REPLACE written out as the input columns it keeps, in input order, each replaced one by its replacement.
pub(crate) fn written_out(select: &Payload, columns: &Columns) -> Result<Vec<Value>, Refusal> {
    let expressions = list(select, "expressions");
    let [only] = expressions else {
        return Ok(expressions.to_vec());
    };
    let Some(star) = only.get("star") else {
        return Ok(expressions.to_vec());
    };
    let star = understood(star, "star", &["except", "replace"])?;
    if list(star, "except").is_empty() && list(star, "replace").is_empty() {
        return Ok(expressions.to_vec());
    }
    let mut items: Vec<Option<Value>> = columns
        .iter()
        .map(|(name, _)| Some(json!({"column": {"name": {"name": name, "quoted": true}}})))
        .collect();
    let mut changed: Vec<usize> = Vec::new();
    let mut position = |id: &Value| -> Result<usize, Refusal> {
        let name = identifier(id)?;
        let index = columns
            .iter()
            .position(|(column, _)| column.eq_ignore_ascii_case(&name))
            .filter(|index| !changed.contains(index))
            .ok_or_else(|| unsupported("star"))?;
        changed.push(index);
        Ok(index)
    };
    for excluded in list(star, "except") {
        items[position(excluded)?] = None;
    }
    for replacement in list(star, "replace") {
        let fields = understood(replacement, "alias", &["this", "alias"])?;
        items[position(field(fields, "alias"))?] = Some(json!({"alias": fields}));
    }
    let kept: Vec<Value> = items.into_iter().flatten().collect();
    if kept.is_empty() {
        return Err(unsupported("star"));
    }
    Ok(kept)
}
