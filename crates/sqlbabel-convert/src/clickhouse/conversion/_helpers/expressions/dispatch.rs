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
use crate::clickhouse::conversion::_helpers::functions::collections::map_access;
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
        "subscript" => {
            let sub = understood(payload, kind, &["this", "index"])?;
            let operands = [
                expression(field(sub, "this"), site)?,
                expression(field(sub, "index"), site)?,
            ];
            map_access(kind, &operands, site).ok_or_else(|| {
                outside(kind, "expected a map and a key of the same type".to_owned())
            })
        }
        "array" | "tuple" => {
            let constructor_node = understood(payload, kind, &["expressions"])?;
            let items = list(constructor_node, "expressions")
                .iter()
                .map(|item| expression(item, site))
                .collect::<Result<Vec<_>, _>>()?;
            constructor(kind, &items, site).map_err(|reason| outside(kind, reason))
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
        "add" | "sub"
            if payload
                .get("right")
                .and_then(node_kind)
                .is_some_and(|(k, _)| matches!(k, "interval")) =>
        {
            shift(kind, payload, site)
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

/// Bind a fixed literal interval to the original temporal type. Never use DuckDB calendar arithmetic.
fn shift(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    use sqlbabel_blocks::steps::models::{ShiftClock, ShiftStep};

    let binary = understood(payload, kind, &["left", "right"])?;
    let value = expression(field(binary, "left"), site)?;
    let clock = match value.data_type {
        ClickHouseType::Date => ShiftClock::Date,
        ClickHouseType::DateTime => ShiftClock::DateTime,
        _ => {
            return Err(outside(
                "interval",
                "only Date and UTC DateTime shifts are proven".to_owned(),
            ));
        }
    };
    let interval = understood(
        &field(binary, "right")["interval"],
        "interval",
        &["this", "unit"],
    )?;
    let unit = understood(
        field(interval, "unit"),
        "interval",
        &["type", "unit", "use_plural"],
    )?;
    let unsupported = || {
        outside(
            "interval",
            format!(
                "{}: expected a simple unit and signed Int64 literal",
                clock.id()
            ),
        )
    };
    if !matches!(field(unit, "type").as_str(), Some("simple")) {
        return Err(unsupported());
    }
    let unit = field(unit, "unit").as_str().ok_or_else(unsupported)?;
    let amount = field(interval, "this");
    let (negative, literal) = match node_kind(amount) {
        Some(("neg", neg)) => (true, field(understood(neg, "neg", &["this"])?, "this")),
        _ => (false, amount),
    };
    let Some(("literal", number)) = node_kind(literal) else {
        return Err(unsupported());
    };
    let number = understood(number, "literal", &["literal_type", "value"])?;
    if field(number, "literal_type") != crate::clickhouse::conversion::constants::NUMBER_LITERAL {
        return Err(unsupported());
    }
    let digits = field(number, "value").as_str().ok_or_else(unsupported)?;
    let mut count = digits.parse::<i64>().map_err(|_| unsupported())?;
    if negative != matches!(kind, "sub") {
        count = count.checked_neg().ok_or_else(unsupported)?;
    }
    let step = ShiftStep::resolve(clock, value.nullable, unit, count)
        .map_err(|reason| outside("interval", reason))?;
    Ok(Emitted::typed(
        step.marked(&value.sql, site.log),
        value.data_type,
        value.nullable,
    ))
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
    match (&left.data_type, &right.data_type) {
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
            ..Emitted::typed(
                quoted(&column.name),
                column.data_type.clone(),
                column.nullable,
            )
        }),
        None => Err(refused(
            "column",
            format!("`{name}` names no column or earlier alias the query reads"),
        )),
    }
}

/// Bind each expression to its original type before the shared step chooses an element type.
pub(crate) fn constructor(
    name: &str,
    items: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, String> {
    use sqlbabel_blocks::steps::models::{
        ArrayStep, ElementKind, MapStep, ScalarOperand, TupleStep,
    };
    let mut types = Vec::with_capacity(items.len());
    for item in items {
        let kind = match item.data_type {
            ClickHouseType::Integer { signed, bits } => ElementKind::Integer { signed, bits },
            ClickHouseType::Float32 => ElementKind::Float32,
            ClickHouseType::Float64 => ElementKind::Float64,
            ClickHouseType::String => ElementKind::String,
            ClickHouseType::Bool => ElementKind::Bool,
            ClickHouseType::Nothing => ElementKind::Nothing,
            ref other => {
                return Err(format!(
                    "clickhouse.{name}: unproved operand type {}",
                    other.written()
                ));
            }
        };
        types.push(ScalarOperand {
            kind,
            nullable: item.nullable,
        });
    }
    let operands: Vec<_> = items
        .iter()
        .map(|item| item.sql.as_str())
        .zip(types.iter().copied())
        .collect();
    if matches!(name, "map") {
        let step = MapStep::resolve(&operands)?;
        return Ok(Emitted::typed(
            step.marked(&operands, site.log)?,
            ClickHouseType::Map(Box::new(step.result())),
            false,
        ));
    }
    if matches!(name, "tuple") {
        let step = TupleStep::resolve(&types)?;
        let fields: Box<[(ClickHouseType, bool)]> = items
            .iter()
            .map(|item| (item.data_type.clone(), item.nullable))
            .collect();
        return Ok(Emitted::typed(
            step.marked(&operands, site.log)?,
            ClickHouseType::Tuple(fields),
            false,
        ));
    }
    let step = ArrayStep::resolve(&types)?;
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
