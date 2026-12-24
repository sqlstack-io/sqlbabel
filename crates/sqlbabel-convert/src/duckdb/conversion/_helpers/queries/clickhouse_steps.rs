//! How ClickHouse lowers each named step it proves, over the reader's VARIANT values held as canonical JSON text; `{name}` stands for the operand of that name.

use crate::duckdb::conversion::models::StepInputs;

/// ClickHouse's lowering of step `id`, or `None` when it has none.
pub(crate) fn clickhouse_step(id: &str) -> Option<&'static str> {
    match id {
        "snowflake.array_size" => {
            Some("if(JSONType({array}) = 'Array', toDecimal32(JSONLength({array}), 0), NULL)")
        }
        _ => None,
    }
}

/// The ClickHouse column type holding an operand of `family`, or why ClickHouse cannot take one yet.
fn column_type(family: &str) -> Result<&'static str, String> {
    match family {
        "variant" => Ok("Nullable(String)"),
        other => Err(format!(
            "ClickHouse takes no step operand of family {other} yet"
        )),
    }
}

/// A ClickHouse string literal of `text`.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// A ClickHouse query giving `lowering` over each input row as text, in row order, one JSON array a line.
pub(crate) fn clickhouse_step_script(
    lowering: &str,
    inputs: &StepInputs<'_>,
) -> Result<String, String> {
    let StepInputs { operands, rows } = *inputs;
    let mut columns: Vec<String> = vec!["ordinal UInt32".to_owned()];
    let mut bound = lowering.to_owned();
    for (k, (name, family)) in operands.iter().enumerate() {
        columns.push(format!("c{k} {}", column_type(family)?));
        bound = bound.replace(&format!("{{{name}}}"), &format!("c{k}"));
    }
    let mut values: Vec<String> = Vec::with_capacity(rows.len());
    for (ordinal, row) in rows.iter().enumerate() {
        let mut cells: Vec<String> = vec![ordinal.to_string()];
        cells.extend(
            row.iter()
                .map(|value| value.as_deref().map_or("NULL".to_owned(), quoted)),
        );
        values.push(format!("({})", cells.join(", ")));
    }
    Ok(format!(
        "SELECT toString({bound}) FROM values({}, {}) ORDER BY ordinal FORMAT JSONCompactEachRow",
        quoted(&columns.join(", ")),
        values.join(", ")
    ))
}
