//! One expression to DuckDB: each node kind a rule handles, every other kind refused.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::expressions::conversions::cast;
use crate::clickhouse::conversion::_helpers::expressions::literals::{
    boolean, literal, null, predicate,
};
use crate::clickhouse::conversion::_helpers::expressions::operators::{
    ZeroDivisor, arithmetic, between, case, comparable, comparison, conditional, divide, in_list,
    integer_division, logical, negated, not, null_test, operands,
};
use crate::clickhouse::conversion::_helpers::expressions::strings::{concat, like};
use crate::clickhouse::conversion::_helpers::functions::calls::call;
use crate::clickhouse::conversion::_helpers::functions::dates::extract;
use crate::clickhouse::conversion::_helpers::functions::numbers::may_be_nan;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::clickhouse::conversion::constants::{COLUMN_RULE, COMPARISON_RULE};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

/// `node` as DuckDB SQL with its ClickHouse type, or the refusal of the first unhandled part.
pub(crate) fn expression(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Err(refused(
            "expression",
            "the expression is no single node".to_owned(),
        ));
    };
    match kind {
        "array" => {
            let array = understood(payload, kind, &["expressions"])?;
            let items = list(array, "expressions")
                .iter()
                .map(|item| expression(item, site))
                .collect::<Result<Vec<_>, _>>()?;
            constructor(&items, site).map_err(|reason| outside(kind, reason))
        }
        "column" => column(payload, site),
        "literal" => literal(payload, site),
        "heredoc" => {
            let heredoc = understood(payload, kind, &["this", "tag"])?;
            expression(field(heredoc, "this"), site)
        }
        "boolean" => boolean(payload, site),
        "null" => Ok(null(site)),
        "cast" => cast(payload, site),
        "paren" => {
            let paren = understood(payload, "paren", &["this"])?;
            let inner = expression(field(paren, "this"), site)?;
            Ok(Emitted {
                sql: format!("({})", inner.sql),
                ..inner
            })
        }
        "neg" => {
            let neg = understood(payload, "neg", &["this"])?;
            negated(expression(field(neg, "this"), site)?, site)
        }
        "add" | "sub" | "mul" => {
            let symbol = match kind {
                "add" => "+",
                "sub" => "-",
                _ => "*",
            };
            arithmetic((symbol, kind), operands(kind, payload, site)?, site)
        }
        "div" => divide(kind, operands(kind, payload, site)?, site),
        "mod" => integer_division(
            ("%", kind),
            operands(kind, payload, site)?,
            ZeroDivisor::Raises,
            site,
        ),
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" => {
            let symbol = match kind {
                "eq" => "=",
                "neq" => "<>",
                "lt" => "<",
                "lte" => "<=",
                "gt" => ">",
                _ => ">=",
            };
            comparison((symbol, kind), operands(kind, payload, site)?, site)
        }
        "null_safe_eq" | "null_safe_neq" => {
            let (left, right) = operands(kind, payload, site)?;
            distinct(matches!(kind, "null_safe_neq"), (left, right), site)
        }
        "and" | "or" => {
            let (left, right) = operands(kind, payload, site)?;
            logical(kind, &[left, right], site)
        }
        "not" => {
            let negation = understood(payload, "not", &["this"])?;
            not(&expression(field(negation, "this"), site)?, site)
        }
        "is_null" => {
            let test = understood(payload, "is_null", &["this", "not"])?;
            let value = expression(field(test, "this"), site)?;
            Ok(null_test(&value, flag(test, "not"), site))
        }
        "between" => between(payload, site),
        "in" => in_list(payload, site),
        "case" => case(payload, site),
        "if_func" => {
            let ternary = understood(payload, kind, &["condition", "true_value", "false_value"])?;
            let test = expression(field(ternary, "condition"), site)?;
            let then = expression(field(ternary, "true_value"), site)?;
            let otherwise = expression(field(ternary, "false_value"), site)?;
            conditional(&[(test, then)], Some(otherwise), site, "if")
        }
        "like" => like(payload, site),
        "concat" => concat(payload, site),
        "extract" => extract(payload, site),
        "function" => call(payload, site),
        _ => Err(refused(kind, format!("no rule converts {kind}"))),
    }
}

/// `a IS [NOT] DISTINCT FROM b`, a `UInt8` never NULL; a float that may be NaN, which ClickHouse finds distinct from itself as IEEE 754 compares it and DuckDB does not, is refused.
pub(crate) fn distinct(
    negated: bool,
    (left, right): (Emitted, Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let kind = match negated {
        true => "null_safe_neq",
        false => "null_safe_eq",
    };
    match (left.data_type, right.data_type) {
        (ClickHouseType::Nothing, ClickHouseType::Nothing) => {
            return Ok(predicate((!negated).to_string(), false));
        }
        (ClickHouseType::Nothing, _) => return Ok(null_test(&right, negated, site)),
        (_, ClickHouseType::Nothing) => return Ok(null_test(&left, negated, site)),
        _ => {}
    }
    if may_be_nan(&left) || may_be_nan(&right) {
        return Err(outside(
            kind,
            "no rule shows how ClickHouse tells NaN apart here".to_owned(),
        ));
    }
    let (left_sql, right_sql) = comparable(kind, &left, &right)?;
    let _rule = site.log.rule(COMPARISON_RULE);
    let keyword = match negated {
        true => "IS DISTINCT FROM",
        false => "IS NOT DISTINCT FROM",
    };
    Ok(predicate(
        format!("({left_sql} {keyword} {right_sql})"),
        false,
    ))
}

/// A column of the relation the block reads, or a select-list alias, which ClickHouse reads before a column of the same name.
fn column(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let column = understood(payload, "column", &["name", "table"])?;
    let name = identifier(field(column, "name"))?;
    let _rule = site.log.rule(COLUMN_RULE);
    if !field(column, "table").is_null() {
        return Err(refused(
            "column",
            format!("no rule converts a qualified reference to `{name}`"),
        ));
    }
    if let Some(alias) = site.scope.alias(&name) {
        return Ok(Emitted {
            sql: format!("({})", alias.sql),
            ..alias.clone()
        });
    }
    match site.scope.column(&name) {
        Some(column) => Ok(Emitted {
            bounds: column.bounds,
            ..Emitted::typed(quoted(&column.name), column.data_type, column.nullable)
        }),
        None => Err(refused(
            "column",
            format!("`{name}` names no column or earlier alias the query reads"),
        )),
    }
}

/// Bind each expression to its original type before the shared step chooses an element type.
pub(crate) fn constructor(items: &[Emitted], site: Site<'_>) -> Result<Emitted, String> {
    use sqlbabel_blocks::steps::models::{ArrayOperand, ArrayStep, ElementKind};
    let mut types = Vec::with_capacity(items.len());
    for item in items {
        let kind = match item.data_type {
            ClickHouseType::Integer { signed, bits } => ElementKind::Integer { signed, bits },
            ClickHouseType::Float32 => ElementKind::Float32,
            ClickHouseType::Float64 => ElementKind::Float64,
            ClickHouseType::String => ElementKind::String,
            ClickHouseType::Bool => ElementKind::Bool,
            ClickHouseType::Nothing => ElementKind::Nothing,
            other => {
                return Err(format!(
                    "clickhouse.array: unproved operand type {}",
                    other.written()
                ));
            }
        };
        types.push(ArrayOperand {
            kind,
            nullable: item.nullable,
        });
    }
    let step = ArrayStep::resolve(&types)?;
    let operands: Vec<_> = items
        .iter()
        .map(|item| item.sql.as_str())
        .zip(types)
        .collect();
    let (element, nullable, target) = step.result();
    let result = ClickHouseType::Array {
        element,
        nullable,
        target,
    };
    Ok(Emitted::typed(
        step.marked(&operands, site.log)?,
        result,
        false,
    ))
}
