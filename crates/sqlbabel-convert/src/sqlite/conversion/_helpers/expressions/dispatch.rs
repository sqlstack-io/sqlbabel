//! An expression to DuckDB: the node dispatch, unary operators, logic, `CASE`, `CAST`, `COLLATE`, and how SQLite reads a value as a number, an integer, text or a truth value.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::expressions::functions::call;
use crate::sqlite::conversion::_helpers::expressions::json::arrow;
use crate::sqlite::conversion::_helpers::expressions::operators::{
    arithmetic, between, bitwise, comparison, concatenation, equality, in_list, is, pattern,
};
use crate::sqlite::conversion::_helpers::queries::aggregates::{aggregate_node, window};
use crate::sqlite::conversion::_helpers::queries::relations::subquery_value;
use crate::sqlite::conversion::_helpers::support::numbers::{
    arithmetic_number, leading_number_sql, number_text,
};
use crate::sqlite::conversion::_helpers::support::scope::Site;
use crate::sqlite::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside, refused, understood,
};
use crate::sqlite::conversion::_helpers::support::values::{
    literal_emitted, literal_sql, literal_value, reads_alike, real_text, single, text_sql,
    writes_alike,
};
use crate::sqlite::conversion::constants::{
    ASCII_LOWER, ASCII_UPPER, BOUND_PARAMETER_KIND, CAST_RULE, COLUMN_RULE, INTEGER_REAL_LIMIT,
    JSON_ARROW_KIND, JSON_DOUBLE_ARROW_KIND, LITERAL_RULE, LOGIC_RULE, NULL_SAFE_NEQ_KIND,
    NUMBER_TEXT_RULE, PARAMETER_RULE, TEXT_RULE, WHOLE_REAL_LIMIT,
};
use crate::sqlite::conversion::models::{Collation, Emitted, Literal, StorageClass};

/// Converts one expression node.
pub(crate) fn expression(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "expression",
            "the expression is no single node".to_owned(),
        ));
    };
    match kind {
        "null" => Ok(literal_emitted(None)),
        "literal" => {
            let _rule = site.log.rule(LITERAL_RULE);
            Ok(literal_emitted(literal_value(payload, false)?))
        }
        "boolean" => {
            let _rule = site.log.rule(LITERAL_RULE);
            let value = understood(payload, "boolean", &["value"])?;
            Ok(literal_emitted(Some(Literal::Integer(i64::from(flag(
                value, "value",
            ))))))
        }
        "column" => column(payload, site),
        "paren" => expression(this(payload, kind)?, site),
        "neg" => negation(payload, site),
        "pos" => unary_plus(this(payload, kind)?, site),
        "not" => not(payload, site),
        "bitwise_not" => {
            let operand = expression(this(payload, kind)?, site)?;
            let operand = integer_value(&operand, kind)?;
            Ok(Emitted {
                bound: None,
                ..Emitted::of(format!("(~ {})", operand.sql), operand.class)
            })
        }
        "and" | "or" => logic(kind, payload, site),
        "is_null" => {
            let payload = understood(payload, kind, &["this", "not"])?;
            let operand = expression(field(payload, "this"), site)?;
            let test = match flag(payload, "not") {
                true => "IS NOT NULL",
                false => "IS NULL",
            };
            Ok(boolean(format!("({} {test})", operand.sql)))
        }
        "case" => case(payload, site),
        "cast" => cast(payload, site),
        "collation" => collation(payload, site),
        "add" | "sub" | "mul" | "div" | "mod" => {
            let (left, right) = operands(payload, kind, site)?;
            arithmetic(kind, &left, &right, site)
        }
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" => {
            let (left, right) = operands(payload, kind, site)?;
            comparison(kind, &left, &right, site)
        }
        "is" | "null_safe_eq" | "null_safe_neq" => {
            let (left, right) = operands(payload, kind, site)?;
            is(&left, &right, kind == NULL_SAFE_NEQ_KIND, site)
        }
        "between" => between(payload, site),
        "in" if payload.get("query").is_some_and(|query| !query.is_null()) => {
            subquery_value(kind, payload, site)
        }
        "in" => in_list(payload, site),
        "exists" | "subquery" => subquery_value(kind, payload, site),
        "like" | "glob" => pattern(kind, payload, site),
        "concat" => {
            let (left, right) = operands(payload, kind, site)?;
            concatenation(&left, &right, site)
        }
        "bitwise_and" | "bitwise_or" | "bitwise_left_shift" | "bitwise_right_shift" => {
            let (left, right) = operands(payload, kind, site)?;
            bitwise(kind, &left, &right, site)
        }
        JSON_ARROW_KIND | JSON_DOUBLE_ARROW_KIND => {
            let payload = understood(payload, kind, &["this", "expression"])?;
            let document = expression(field(payload, "this"), site)?;
            let path = expression(field(payload, "expression"), site)?;
            arrow(kind, &document, &path, site)
        }
        "function" => call(payload, site),
        "aggregate_function" => aggregate_node(payload, site),
        "window_function" => window(payload, site),
        BOUND_PARAMETER_KIND => bound_parameter(payload, site),
        _ => Err(refused(kind, format!("no rule converts {kind}"))),
    }
}

/// A marker bound to a value: DuckDB's `$n`, or the value's typed literal where it is written in place, of the storage class of the value bound, which DuckDB types the parameter by. An integer written in place is a known value, so arithmetic over it relies on no divergence its value cannot reach.
fn bound_parameter(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let payload = understood(
        payload,
        BOUND_PARAMETER_KIND,
        &["number", "class", "value", "known"],
    )?;
    let class = match field(payload, "class").as_str() {
        Some("integer") => StorageClass::Integer,
        Some("real") => StorageClass::Real,
        Some("text") => StorageClass::Text,
        Some("blob") => StorageClass::Blob,
        Some("null") => StorageClass::Null,
        _ => {
            return Err(refused(
                "parameter",
                "the bound value has no storage class".to_owned(),
            ));
        }
    };
    let Some(number) = field(payload, "number").as_u64() else {
        return Err(refused(
            "parameter",
            "the parameter has no number".to_owned(),
        ));
    };
    let _rule = site.log.rule(PARAMETER_RULE);
    let sql = match field(payload, "value").as_str() {
        Some(value) => value.to_owned(),
        None => format!("${number}"),
    };
    let emitted = Emitted::of(sql, class);
    Ok(match field(payload, "known").as_i64() {
        Some(integer) => emitted.with_values(vec![Some(Literal::Integer(integer))]),
        None => emitted,
    })
}

/// The `this` operand of a one-operand node.
fn this<'a>(payload: &'a Value, kind: &str) -> Result<&'a Value, Refusal> {
    Ok(field(understood(payload, kind, &["this"])?, "this"))
}

/// The converted `left` and `right` operands of a binary node.
fn operands(payload: &Value, kind: &str, site: Site<'_>) -> Result<(Emitted, Emitted), Refusal> {
    let payload = understood(payload, kind, &["left", "right"])?;
    Ok((
        expression(field(payload, "left"), site)?,
        expression(field(payload, "right"), site)?,
    ))
}

/// A column of the relation the block reads, with the cells the fixture gives it.
fn column(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let column = understood(payload, "column", &["name", "table"])?;
    let name = identifier(field(column, "name"))?;
    let _rule = site.log.rule(COLUMN_RULE);
    let found = match field(column, "table") {
        Value::Null => site.scope.column(&name),
        table => site.scope.qualified(&identifier(table)?, &name),
    };
    match found {
        Some((_, emitted)) => Ok(emitted),
        None => Err(refused(
            "column",
            format!("`{name}` names no one column of the relations read"),
        )),
    }
}

/// `-x`, which SQLite computes as `0 - x`; a literal negated is read whole, so `-9223372036854775808` stays an integer.
fn negation(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let operand = this(payload, "neg")?;
    if let Some(("literal", literal)) = node_kind(operand) {
        let _rule = site.log.rule(LITERAL_RULE);
        return Ok(literal_emitted(literal_value(literal, true)?));
    }
    let operand = expression(operand, site)?;
    arithmetic(
        "sub",
        &literal_emitted(Some(Literal::Integer(0))),
        &operand,
        site,
    )
}

/// `NOT x` and `x IS NOT y`.
fn not(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let operand = this(payload, "not")?;
    if let Some(("is", is_payload)) = node_kind(operand) {
        let (left, right) = operands(is_payload, "is", site)?;
        return is(&left, &right, true, site);
    }
    let operand = expression(operand, site)?;
    let _rule = site.log.rule(LOGIC_RULE);
    Ok(boolean(format!("(NOT {})", truth(&operand, "not")?)))
}

/// `AND` and `OR` of two values read as conditions.
fn logic(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(payload, kind, site)?;
    let _rule = site.log.rule(LOGIC_RULE);
    let word = match kind {
        "and" => "AND",
        _ => "OR",
    };
    Ok(boolean(format!(
        "({} {word} {})",
        truth(&left, kind)?,
        truth(&right, kind)?
    )))
}

/// A DuckDB BOOLEAN holding SQLite's integer 1 or 0.
pub(crate) fn boolean(sql: String) -> Emitted {
    Emitted {
        boolean: true,
        bound: Some(1),
        ..Emitted::of(sql, StorageClass::Integer)
    }
}

/// A value read as a condition, as SQLite's `sqlite3VdbeBooleanValue` reads it: a number other than 0, text by its leading number.
pub(crate) fn truth(value: &Emitted, kind: &str) -> Result<String, Refusal> {
    if value.boolean {
        return Ok(value.sql.clone());
    }
    match value.class {
        StorageClass::Null => Ok("CAST(NULL AS BOOLEAN)".to_owned()),
        StorageClass::Integer | StorageClass::Real => Ok(format!("({} <> 0)", value.sql)),
        StorageClass::Text => Ok(format!("({} <> 0)", real_value(value, kind)?.sql)),
        StorageClass::Blob => Err(outside(
            kind,
            "no rule reads a blob as a condition".to_owned(),
        )),
    }
}

/// Text whose known values all satisfy `check`; a refusal when they are unknown or one fails it.
fn known_text<'a>(
    value: &'a Emitted,
    kind: &str,
    check: impl Fn(&str) -> bool,
) -> Result<Vec<&'a str>, Refusal> {
    let texts: Option<Vec<&str>> = value.known().and_then(|values| {
        values
            .into_iter()
            .map(|value| match value {
                Literal::Text(text) if check(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    });
    texts.ok_or_else(|| {
        outside(
            kind,
            "no rule shows each text value reads as a number alike in both engines".to_owned(),
        )
    })
}

/// Whether some value may be NULL: unknown values, or a known NULL.
pub(crate) fn nullable(value: &Emitted) -> bool {
    value
        .values
        .as_ref()
        .is_none_or(|values| values.iter().any(Option::is_none))
}

/// A known value as SQLite's `sqlite3VdbeRealValue` reads it: an integer converted, text by its leading number, a blob as 0.
fn real_literal(value: &Literal) -> Literal {
    match value {
        Literal::Integer(integer) => Literal::Real(*integer as f64),
        Literal::Real(real) => Literal::Real(*real),
        Literal::Text(text) => Literal::Real(number_text(text).value),
        Literal::Blob(_) => Literal::Real(0.0),
    }
}

/// Known values, NULL staying NULL, as `sqlite3VdbeRealValue` reads each.
fn real_literals(values: &[Option<Literal>]) -> Vec<Option<Literal>> {
    values
        .iter()
        .map(|value| value.as_ref().map(real_literal))
        .collect()
}

/// A value as SQLite's `sqlite3VdbeRealValue` reads it: an integer converted, text by its leading number, else 0.
pub(crate) fn real_value(value: &Emitted, kind: &str) -> Result<Emitted, Refusal> {
    let values = value.values.as_deref().map(real_literals);
    let sql = match (value.class, value.boolean) {
        (StorageClass::Real, _) => value.sql.clone(),
        (StorageClass::Integer, _) => match single(value) {
            Some(Literal::Integer(integer)) => literal_sql(&Literal::Real(*integer as f64)),
            _ => format!("CAST({} AS DOUBLE)", value.sql),
        },
        (StorageClass::Text, _) => {
            known_text(value, kind, reads_alike)?;
            leading_number_sql(&value.sql, true, nullable(value))
        }
        (StorageClass::Null, _) => "CAST(NULL AS DOUBLE)".to_owned(),
        (StorageClass::Blob, _) => {
            return Err(outside(kind, "no rule reads a blob as a number".to_owned()));
        }
    };
    let emitted = Emitted::of(sql, StorageClass::Real);
    Ok(match values {
        Some(values) => emitted.derived(value).with_values(values),
        None => emitted,
    })
}

/// A value as SQLite's arithmetic reads it: integers and reals as they are, text by its leading number, which must give one class across the known values.
pub(crate) fn number_value(
    value: &Emitted,
    kind: &str,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if value.boolean {
        return Ok(Emitted {
            narrow: false,
            ..Emitted::of(
                format!("CAST({} AS BIGINT)", value.sql),
                StorageClass::Integer,
            )
        }
        .bounded(1));
    }
    match value.class {
        StorageClass::Integer | StorageClass::Real | StorageClass::Null => Ok(value.clone()),
        StorageClass::Blob => Err(outside(kind, "no rule reads a blob as a number".to_owned())),
        StorageClass::Text => {
            let texts = known_text(value, kind, reads_alike)?;
            let _rule = site.log.rule(NUMBER_TEXT_RULE);
            let numbers: Vec<Literal> = texts.iter().map(|text| arithmetic_number(text)).collect();
            let real = match numbers
                .iter()
                .map(Literal::class)
                .collect::<Vec<_>>()
                .as_slice()
            {
                [] => false,
                [first, rest @ ..] if rest.iter().all(|class| class == first) => {
                    *first == StorageClass::Real
                }
                _ => {
                    return Err(outside(
                        kind,
                        "the text values read as numbers of several storage classes".to_owned(),
                    ));
                }
            };
            let values = value.values.as_deref().map(text_numbers);
            let class = match real {
                true => StorageClass::Real,
                false => StorageClass::Integer,
            };
            let emitted = Emitted::of(leading_number_sql(&value.sql, real, nullable(value)), class);
            Ok(match values {
                Some(values) => emitted.derived(value).with_values(values),
                None => emitted,
            })
        }
    }
}

/// Known text values as SQLite's arithmetic reads each, by its leading number; any other value unknown.
fn text_numbers(values: &[Option<Literal>]) -> Vec<Option<Literal>> {
    values
        .iter()
        .map(|value| match value {
            Some(Literal::Text(text)) => Some(arithmetic_number(text)),
            _ => None,
        })
        .collect()
}

/// A value as SQLite's `sqlite3VdbeIntValue` reads it: a real truncated toward zero, text by its leading digits.
pub(crate) fn integer_value(value: &Emitted, kind: &str) -> Result<Emitted, Refusal> {
    if value.boolean {
        return Ok(Emitted::of(
            format!("CAST({} AS BIGINT)", value.sql),
            StorageClass::Integer,
        )
        .bounded(1));
    }
    let convert = |literal: &Literal| -> Option<Literal> {
        match literal {
            Literal::Integer(integer) => Some(Literal::Integer(*integer)),
            Literal::Real(real) if real.abs() < INTEGER_REAL_LIMIT => {
                Some(Literal::Integer(real.trunc() as i64))
            }
            Literal::Text(text) => {
                match arithmetic_number(text.split(['.', 'e', 'E']).next().unwrap_or(text)) {
                    Literal::Integer(integer) => Some(Literal::Integer(integer)),
                    _ => None,
                }
            }
            _ => None,
        }
    };
    let values: Option<Vec<Option<Literal>>> = value.values.as_ref().and_then(|values| {
        values
            .iter()
            .map(|value| match value {
                None => Some(None),
                Some(literal) => convert(literal).map(Some),
            })
            .collect()
    });
    let sql = match value.class {
        StorageClass::Integer | StorageClass::Null => return Ok(value.clone()),
        StorageClass::Blob => {
            return Err(outside(
                kind,
                "no rule reads a blob as an integer".to_owned(),
            ));
        }
        _ if values.is_none() => {
            return Err(outside(
                kind,
                "no rule shows each value reads as a 64-bit integer alike in both engines"
                    .to_owned(),
            ));
        }
        StorageClass::Real => format!("CAST(trunc({}) AS BIGINT)", value.sql),
        StorageClass::Text => leading_number_sql(&value.sql, false, nullable(value)),
    };
    let emitted = Emitted::of(sql, StorageClass::Integer);
    Ok(match values {
        Some(values) => emitted.derived(value).with_values(values),
        None => emitted,
    })
}

/// Known values as SQLite's `sqlite3_value_text` writes each: an integer's digits, a real where DuckDB writes it alike; any other value unknown.
fn text_literals(values: &[Option<Literal>]) -> Vec<Option<Literal>> {
    values
        .iter()
        .map(|value| match value {
            Some(Literal::Integer(integer)) => Some(Literal::Text(integer.to_string())),
            Some(Literal::Real(real)) => real_text(*real).map(Literal::Text),
            Some(Literal::Text(text)) => Some(Literal::Text(text.clone())),
            _ => None,
        })
        .collect()
}

/// A value as SQLite's `sqlite3_value_text` writes it: an integer's digits, a real as SQLite writes it where DuckDB writes it alike.
pub(crate) fn text_value(value: &Emitted, kind: &str) -> Result<Emitted, Refusal> {
    if value.boolean {
        return Ok(Emitted::of(
            format!("CAST(CAST({} AS BIGINT) AS VARCHAR)", value.sql),
            StorageClass::Text,
        ));
    }
    let values = value.values.as_deref().map(text_literals);
    match value.class {
        StorageClass::Text => Ok(value.clone()),
        StorageClass::Null => Ok(Emitted {
            sql: format!("CAST({} AS VARCHAR)", value.sql),
            ..value.clone()
        }),
        StorageClass::Integer => match single(value) {
            Some(Literal::Integer(integer)) => {
                Ok(literal_emitted(Some(Literal::Text(integer.to_string()))))
            }
            _ => {
                let emitted = Emitted::of(
                    format!("CAST({} AS VARCHAR)", value.sql),
                    StorageClass::Text,
                );
                Ok(match values {
                    Some(values) => emitted.derived(value).with_values(values),
                    None => emitted,
                })
            }
        },
        StorageClass::Real => match (
            value
                .known()
                .is_some_and(|values| values.into_iter().all(writes_alike)),
            values,
        ) {
            (true, Some(values)) => {
                let negative_zero = value.known().is_some_and(|known| {
                    known.into_iter().any(
                        |value| matches!(value, Literal::Real(real) if *real == 0.0 && real.is_sign_negative()),
                    )
                });
                let sql = match negative_zero {
                    true => format!("CAST({} + 0.0 AS VARCHAR)", value.sql),
                    false => format!("CAST({} AS VARCHAR)", value.sql),
                };
                Ok(Emitted::of(sql, StorageClass::Text)
                    .derived(value)
                    .with_values(values))
            }
            _ => Err(outside(
                kind,
                "no rule shows each real value is written as text alike in both engines".to_owned(),
            )),
        },
        StorageClass::Blob => Err(outside(kind, "no rule reads a blob as text".to_owned())),
    }
}

/// `CASE [operand] WHEN ... THEN ... [ELSE ...] END`; every result of one storage class.
fn case(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let case = understood(payload, "case", &["operand", "whens", "else_"])?;
    let operand = match field(case, "operand") {
        Value::Null => None,
        operand => Some(expression(operand, site)?),
    };
    let mut branches: Vec<(String, Emitted)> = Vec::new();
    for when in list(case, "whens") {
        let [condition, result] = when.as_array().map(Vec::as_slice).unwrap_or_default() else {
            return Err(refused(
                "case",
                "a WHEN has no condition and result".to_owned(),
            ));
        };
        let condition = expression(condition, site)?;
        let test = match &operand {
            Some(operand) => equality(operand, &condition, site)?,
            None => truth(&condition, "case")?,
        };
        branches.push((test, expression(result, site)?));
    }
    let otherwise = match field(case, "else_") {
        Value::Null => None,
        otherwise => Some(expression(otherwise, site)?),
    };
    let _rule = site.log.rule(LOGIC_RULE);
    let results: Vec<&Emitted> = branches
        .iter()
        .map(|(_, result)| result)
        .chain(otherwise.iter())
        .collect();
    let class = one_class(&results, "case")?;
    let writes = |result: &Emitted| match result.boolean {
        true => format!("CAST({} AS BIGINT)", result.sql),
        false => result.sql.clone(),
    };
    let mut sql = "CASE".to_owned();
    for (test, result) in &branches {
        sql.push_str(&format!(" WHEN {test} THEN {}", writes(result)));
    }
    if let Some(otherwise) = &otherwise {
        sql.push_str(&format!(" ELSE {}", writes(otherwise)));
    }
    sql.push_str(" END");
    Ok(Emitted {
        narrow: results.iter().any(|result| result.narrow),
        ..Emitted::of(sql, class)
    })
}

/// The one storage class of `values`' non-NULL values; a refusal when they have several.
pub(crate) fn one_class(values: &[&Emitted], kind: &str) -> Result<StorageClass, Refusal> {
    let mut classes = values
        .iter()
        .map(|value| value.class)
        .filter(|class| *class != StorageClass::Null);
    let first = classes.next().unwrap_or(StorageClass::Null);
    match classes.all(|class| class == first) {
        true => Ok(first),
        false => Err(outside(
            kind,
            "its results have several storage classes, which a DuckDB column cannot hold"
                .to_owned(),
        )),
    }
}

/// The affinity SQLite gives a declared type name, by the rules of its section 3.1.
pub(crate) fn affinity(to: &Value) -> Result<StorageClass, Refusal> {
    let to = understood(
        to,
        "data_type",
        &[
            "data_type",
            "name",
            "length",
            "precision",
            "scale",
            "parenthesized_length",
            "real_spelling",
        ],
    )?;
    let name = match field(to, "data_type").as_str() {
        Some("custom") => field(to, "name")
            .as_str()
            .unwrap_or_default()
            .to_ascii_uppercase(),
        Some(tag) => tag.to_ascii_uppercase().replace('_', ""),
        None => return Err(refused("cast", "the cast has no type".to_owned())),
    };
    let rename = match name.as_str() {
        "FLOAT" => "REAL".to_owned(),
        "DECIMAL" => "NUMERIC".to_owned(),
        _ => name,
    };
    Ok(match rename.as_str() {
        written if written.contains("INT") => StorageClass::Integer,
        written
            if ["CHAR", "CLOB", "TEXT"]
                .iter()
                .any(|part| written.contains(part)) =>
        {
            StorageClass::Text
        }
        written if written.contains("BLOB") || written.is_empty() => StorageClass::Blob,
        written
            if ["REAL", "FLOA", "DOUB"]
                .iter()
                .any(|part| written.contains(part)) =>
        {
            StorageClass::Real
        }
        _ => StorageClass::Null,
    })
}

/// `CAST(x AS type)`, by the affinity SQLite gives the type: INTEGER, REAL, TEXT, BLOB or NUMERIC (here `Null`).
fn cast(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let cast = understood(payload, "cast", &["this", "to"])?;
    let target = affinity(field(cast, "to"))?;
    let value = expression(field(cast, "this"), site)?;
    let _rule = site.log.rule(CAST_RULE);
    let converted = match target {
        StorageClass::Integer => match value.class {
            StorageClass::Real => {
                let integer = integer_value(&value, "cast")?;
                match value.known().is_some_and(|values| {
                    values
                        .iter()
                        .all(|value| matches!(value, Literal::Real(real) if real.abs() < 9.2e18))
                }) {
                    true => integer,
                    false => {
                        return Err(outside(
                            "cast",
                            "no rule shows each real value lies inside 64 bits".to_owned(),
                        ));
                    }
                }
            }
            _ => integer_value(&value, "cast")?,
        },
        StorageClass::Real => real_value(&value, "cast")?,
        StorageClass::Text => text_value(&value, "cast")?,
        StorageClass::Blob => match value.class {
            StorageClass::Blob | StorageClass::Null => value.clone(),
            _ => {
                let text = text_value(&value, "cast")?;
                Emitted::of(format!("encode({})", text.sql), StorageClass::Blob)
            }
        },
        StorageClass::Null => numeric(&value, site)?,
    };
    Ok(Emitted {
        affinity: true,
        collation: None,
        ..converted
    })
}

/// `+x`: its operand without affinity, as sqlite3ExprAffinity has no TK_UPLUS arm, which is how a query strips a column's.
fn unary_plus(operand: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    Ok(Emitted {
        affinity: false,
        ..expression(operand, site)?
    })
}

/// `CAST(x AS NUMERIC)`: numbers unchanged, text by its leading number as an integer when it has no fraction or exponent and fits 64 bits, or when its value is a whole number SQLite stores as one.
fn numeric(value: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    match value.class {
        StorageClass::Text => {
            let texts = known_text(value, "cast", reads_alike)?;
            let classes: Vec<StorageClass> = texts
                .iter()
                .map(|text| match arithmetic_number(text) {
                    Literal::Real(real)
                        if real == real.trunc() && real.abs() < WHOLE_REAL_LIMIT =>
                    {
                        match number_text(text).fraction {
                            true => StorageClass::Null,
                            false => StorageClass::Integer,
                        }
                    }
                    number => number.class(),
                })
                .collect();
            match classes.as_slice() {
                [] => number_value(value, "cast", site),
                [first, rest @ ..]
                    if *first != StorageClass::Null && rest.iter().all(|class| class == first) =>
                {
                    number_value(value, "cast", site)
                }
                _ => Err(outside(
                    "cast",
                    "the text values read as numbers of several storage classes".to_owned(),
                )),
            }
        }
        StorageClass::Blob => Err(outside(
            "cast",
            "no rule reads a blob as a number".to_owned(),
        )),
        _ => number_value(value, "cast", site),
    }
}

/// `x COLLATE name` for SQLite's built-in BINARY, NOCASE and RTRIM.
fn collation(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let payload = understood(payload, "collation", &["this", "collation"])?;
    let collation = collation_named(field(payload, "collation").as_str().unwrap_or_default())?;
    let _rule = site.log.rule(TEXT_RULE);
    let value = expression(field(payload, "this"), site)?;
    Ok(Emitted {
        collation: Some(collation),
        ..value
    })
}

/// SQLite's built-in collating sequence called `name`.
pub(crate) fn collation_named(name: &str) -> Result<Collation, Refusal> {
    match name.to_ascii_uppercase().as_str() {
        "BINARY" => Ok(Collation::Binary),
        "NOCASE" => Ok(Collation::NoCase),
        "RTRIM" => Ok(Collation::Rtrim),
        _ => Err(refused(
            "collation",
            format!("`{name}` is no built-in collating sequence"),
        )),
    }
}

/// Text as `collation` compares it: unchanged, its ASCII capitals folded, or its trailing spaces removed; a constant is folded to the text it compares as.
pub(crate) fn collated(value: &Emitted, collation: Collation) -> String {
    if let (true, Some([Literal::Text(text)])) = (value.constant, value.known().as_deref()) {
        return match collation {
            Collation::Binary => value.sql.clone(),
            Collation::NoCase => text_sql(&text.to_ascii_lowercase()),
            Collation::Rtrim => text_sql(text.trim_end_matches(' ')),
        };
    }
    match collation {
        Collation::Binary => value.sql.clone(),
        Collation::NoCase => match value.known().is_some_and(|values| {
            values
                .iter()
                .all(|value| matches!(value, Literal::Text(text) if text.is_ascii()))
        }) {
            true => format!("lower({})", value.sql),
            false => format!("translate({}, '{ASCII_UPPER}', '{ASCII_LOWER}')", value.sql),
        },
        Collation::Rtrim => format!("rtrim({}, ' ')", value.sql),
    }
}
