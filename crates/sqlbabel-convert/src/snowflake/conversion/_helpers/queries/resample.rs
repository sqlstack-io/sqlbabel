//! RESAMPLE keeps every observation and adds missing bucket starts before it.

use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::{ColumnSpec, ScopeRelation};

use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, column, identifier_name, integer_literal, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::{GENERATOR_MAX_ROWS, RESAMPLE_RULE};

pub(super) fn fill(
    clause: &Payload,
    (sql, mut input): (String, ScopeRelation),
    context: &Context<'_>,
) -> Option<(String, ScopeRelation)> {
    let log = context.log;
    let _rule = log.rule(RESAMPLE_RULE);
    let quote = |name: &str| quoted_identifier(name, log);
    let key = identifier_name(clause.get("using")?)?;
    let ty = input.columns.iter().find(|c| c.name == key)?.data_type;
    let increment = clause.get("increment")?;
    let k = quote(&key);
    let (step, bucket, generated) = match ty {
        SnowflakeType::Number {
            precision,
            scale: 0,
        } => {
            let step = integer_literal(increment).filter(|n| *n > 0)?;
            let n = format!("CAST({k} AS HUGEINT)");
            let bucket = format!("({n} - (({n} % {step} + {step}) % {step}))");
            (
                step,
                bucket,
                format!(
                    "CAST(__rs_bucket - (CAST(__rs_index AS HUGEINT) - CAST(t.{k} <> __rs_bucket AS INTEGER)) * {step} AS DECIMAL({precision},0))"
                ),
            )
        }
        SnowflakeType::Date => {
            let interval = increment.get("interval")?.as_object()?;
            if !unexpected_fields(interval, &["this"]).is_empty()
                || !interval
                    .get("this")?
                    .pointer("/literal/value")?
                    .as_str()?
                    .eq_ignore_ascii_case("1 day")
            {
                return None;
            }
            (
                1,
                k.clone(),
                "__rs_bucket - CAST(__rs_index AS INTEGER)".to_owned(),
            )
        }
        _ => return None,
    };
    let partition = match list(clause, "partition_by") {
        [] => None,
        [part] => {
            let name = column(part)?;
            let col = input.columns.iter().find(|c| c.name == name)?;
            if name == key
                || !matches!(
                    col.data_type,
                    SnowflakeType::Varchar | SnowflakeType::Number { scale: 0, .. }
                )
            {
                return None;
            }
            Some(name)
        }
        _ => return None,
    };
    let by = partition
        .as_ref()
        .map(|p| format!("PARTITION BY {} ", quote(p)))
        .unwrap_or_default();
    let mut outputs: Vec<String> = Vec::new();
    for col in &mut input.columns {
        if col.name.to_ascii_lowercase().starts_with("__rs_") {
            return None;
        }
        let name = quote(&col.name);
        let value = if col.name == key {
            format!("CASE WHEN __rs_index = 0 THEN t.{name} ELSE {generated} END")
        } else if partition.as_ref() == Some(&col.name) {
            format!("t.{name}")
        } else {
            col.not_null = false;
            format!("CASE WHEN __rs_index = 0 THEN t.{name} END")
        };
        outputs.push(format!("{value} AS {name}"));
    }
    for pair in list(clause, "metadata_columns") {
        let call = pair[0].get("function")?.as_object()?;
        if !unexpected_fields(call, &["name"]).is_empty() {
            return None;
        }
        let function = call.get("name")?.as_str()?.to_ascii_uppercase();
        let (value, data_type) = match function.as_str() {
            "IS_GENERATED" => ("__rs_index > 0".to_owned(), SnowflakeType::Boolean),
            "BUCKET_START" => (
                format!(
                    "CASE WHEN __rs_index = 0 THEN cast_to_type(__rs_bucket, t.{k}) ELSE {generated} END"
                ),
                ty,
            ),
            _ => return None,
        };
        let name = identifier_name(&pair[1]).unwrap_or(function);
        if input
            .columns
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(&name))
        {
            return None;
        }
        outputs.push(format!("{value} AS {}", quote(&name)));
        input.columns.push(ColumnSpec::new(name, data_type));
    }
    let select = outputs.join(", ");
    let alias = quote(&input.alias);
    let sql = format!("(SELECT {select} FROM (
        SELECT *, CASE WHEN {k} IS NULL OR __rs_prev = __rs_bucket THEN 0 ELSE
          coalesce((__rs_bucket - __rs_prev) // {step} - 1, 0) + CAST({k} <> __rs_bucket AS INTEGER) END AS __rs_count
        FROM (SELECT *, lag(__rs_bucket) OVER ({by}ORDER BY {k} NULLS LAST) AS __rs_prev
        FROM (SELECT *, {bucket} AS __rs_bucket FROM {sql}))) t
        CROSS JOIN LATERAL range(0, CASE WHEN __rs_count > {GENERATOR_MAX_ROWS} THEN error('RESAMPLE gap too large')
        ELSE CAST(__rs_count + 1 AS BIGINT) END) AS gaps(__rs_index)) AS {alias}");
    Some((sql, input))
}
