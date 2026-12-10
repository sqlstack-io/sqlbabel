//! DuckDB's vector functions of DOUBLE lists and arrays, such as `list_distance(a, b)` or `a <=> b`, written as BigQuery sums over the paired elements wherever every product and sum is exact.

use sqlbabel_blocks::floats::constants::FLOAT_SUM_ORDER;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::lists::{following, never_null};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::strings::is_null;
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::outside_function;
use crate::duckdb::conversion::constants::{
    DOUBLE_ZERO, EXACT_VECTOR_LIMIT, EXACT_VECTOR_SCALE, LIST_RULE, VECTOR_DIMENSION_ERROR,
    VECTOR_NULL_ERROR, VECTOR_SUM_ORDER_ERROR,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// What a vector function computes from two vectors' elements.
#[derive(Clone, Copy, PartialEq)]
enum Fold {
    /// The sum of products.
    Inner,
    /// The negated sum of products.
    NegativeInner,
    /// The square root of the sum of squared differences.
    Distance,
    /// The sum of products over the square root of the product of the sums of squares, within -1 and 1.
    CosineSimilarity,
    /// 1 less the cosine similarity.
    CosineDistance,
}

/// How a function checks its arguments: a list function raises on a NULL element before it reads a NULL list, an array function after.
#[derive(Clone, Copy, PartialEq)]
enum Reading {
    /// `list_*` and the operators: lists or arrays of any lengths, raising where they differ.
    List,
    /// `array_*`: arrays of one size.
    Array,
}

/// The vector function `name` of converted arguments; `None` where `name` is no vector function.
pub(crate) fn vector_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let (fold, reading) = match name {
        "list_inner_product" | "list_dot_product" => (Fold::Inner, Reading::List),
        "array_inner_product" | "array_dot_product" => (Fold::Inner, Reading::Array),
        "list_negative_inner_product" | "list_negative_dot_product" => {
            (Fold::NegativeInner, Reading::List)
        }
        "array_negative_inner_product" | "array_negative_dot_product" => {
            (Fold::NegativeInner, Reading::Array)
        }
        "list_distance" | "<->" => (Fold::Distance, Reading::List),
        "array_distance" => (Fold::Distance, Reading::Array),
        "list_cosine_similarity" => (Fold::CosineSimilarity, Reading::List),
        "array_cosine_similarity" => (Fold::CosineSimilarity, Reading::Array),
        "list_cosine_distance" | "<=>" => (Fold::CosineDistance, Reading::List),
        "array_cosine_distance" => (Fold::CosineDistance, Reading::Array),
        "array_cross_product" => {
            return Some(match args {
                [a, b] => cross_product(name, a, b, site),
                _ => Err(arity(name, args.len())),
            });
        }
        _ => return None,
    };
    Some(match args {
        [a, b] => folded(name, (fold, reading), (a, b), site),
        _ => Err(arity(name, args.len())),
    })
}

/// One argument: its SQL, its elements when known, and whether it may be NULL.
struct Side<'a> {
    value: &'a Emitted,
    items: Option<Vec<Option<f64>>>,
    nullable: bool,
}

impl<'a> Side<'a> {
    /// The argument `value` of `name`, refused unless a DOUBLE list or array.
    fn of(name: &str, value: &'a Emitted, site: Site<'_>) -> Result<Self, Refusal> {
        let element = match value.data_type {
            DuckdbType::List(element) | DuckdbType::Array { element, .. } => element.get(),
            other => {
                return Err(outside_function(
                    name,
                    format!("no rule converts {name} of a {}", other.name()),
                ));
            }
        };
        if element != DuckdbType::Double {
            return Err(outside_function(
                name,
                format!(
                    "no rule converts {name} of {} elements, which DuckDB reads as DOUBLE or FLOAT",
                    element.name()
                ),
            ));
        }
        let items = match &value.constant {
            Some(Constant::List(items)) => items
                .iter()
                .map(|item| match item {
                    Constant::Double(x) => Some(Some(*x)),
                    Constant::Null => Some(None),
                    _ => None,
                })
                .collect(),
            _ => None,
        };
        Ok(Self {
            value,
            nullable: !never_null(value, site),
            items,
        })
    }

    /// Whether the elements are known to hold a NULL: `Some(true)` or `Some(false)` for a constant, `None` otherwise.
    fn holds_null(&self) -> Option<bool> {
        self.items
            .as_ref()
            .map(|items| items.iter().any(Option::is_none))
    }

    /// Whether every element is known to be a whole multiple of 2^-16.
    fn known_scaled(&self) -> bool {
        self.items.as_ref().is_some_and(|items| {
            items
                .iter()
                .all(|item| item.is_some_and(|x| scaled(x * EXACT_VECTOR_SCALE)))
        })
    }
}

/// Whether `x`, an element times 2^16, is whole: finite with no fraction, or infinite, which the sum bound then rejects.
fn scaled(x: f64) -> bool {
    x == x.trunc()
}

/// A fold of two vectors, as DuckDB's list or array function `name` computes it.
fn folded(
    name: &str,
    (fold, reading): (Fold, Reading),
    (a, b): (&Emitted, &Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(LIST_RULE);
    let (left, right) = (Side::of(name, a, site)?, Side::of(name, b, site)?);
    let sizes = (array_size(a), array_size(b));
    if reading == Reading::Array && (sizes.0.is_none() || sizes.0 != sizes.1) {
        return Err(outside_function(
            name,
            "DuckDB reads only two arrays of one size here".to_owned(),
        ));
    }
    if is_null(a) || is_null(b) {
        return Ok(constant(Constant::Null, DuckdbType::Double));
    }
    if let (Some(x), Some(y)) = (&left.items, &right.items)
        && let Some(value) = known(fold, x, y)
    {
        return Ok(value);
    }
    let raise = |message: &str| format!("ERROR({})", string_literal(message));
    let known_null = [&left, &right]
        .iter()
        .any(|side| side.holds_null() == Some(true));
    if known_null && reading == Reading::List {
        return Ok(computed(raise(VECTOR_NULL_ERROR), DuckdbType::Double, true));
    }
    let v = site.scope.fresh("v");
    let nulls = [&left, &right]
        .iter()
        .filter(|side| side.holds_null() != Some(false))
        .map(|side| match side.holds_null() {
            Some(true) => "TRUE".to_owned(),
            _ => format!(
                "EXISTS(SELECT 1 FROM UNNEST({}) AS {v} WHERE {v} IS NULL)",
                side.value.sql
            ),
        })
        .collect::<Vec<String>>()
        .join(" OR ");
    let null_rows = [&left, &right]
        .iter()
        .filter(|side| side.nullable)
        .map(|side| format!("{} IS NULL", side.value.operand()))
        .collect::<Vec<String>>()
        .join(" OR ");
    let mut arms: Vec<String> = Vec::new();
    let null_element =
        (!nulls.is_empty()).then(|| format!("WHEN {nulls} THEN {}", raise(VECTOR_NULL_ERROR)));
    let null_row = (!null_rows.is_empty()).then(|| format!("WHEN {null_rows} THEN NULL"));
    match reading {
        Reading::List => arms.extend(null_element.into_iter().chain(null_row)),
        Reading::Array => arms.extend(null_row.into_iter().chain(null_element)),
    }
    let (length_a, length_b) = (length(&left), length(&right));
    if reading == Reading::List && !(sizes.0.is_some() && sizes.0 == sizes.1) {
        arms.push(format!(
            "WHEN {length_a} <> {length_b} THEN {}",
            raise(VECTOR_DIMENSION_ERROR)
        ));
    }
    let cosine = matches!(fold, Fold::CosineSimilarity | Fold::CosineDistance);
    if cosine && reading == Reading::List && sizes.0.is_none() {
        arms.push(format!("WHEN {length_a} = 0 THEN NULL"));
    }
    site.log.divergence(FLOAT_SUM_ORDER, name);
    let (x, y, i) = (
        site.scope.fresh("x"),
        site.scope.fresh("y"),
        site.scope.fresh("i"),
    );
    let checks: Vec<String> = [(&left, &x), (&right, &y)]
        .iter()
        .filter(|(side, _)| !side.known_scaled())
        .map(|(_, e)| format!("{e} * {EXACT_VECTOR_SCALE} <> TRUNC({e} * {EXACT_VECTOR_SCALE})"))
        .collect();
    let (bounds, value) = sums(fold, &x, &y);
    let exact = match checks.is_empty() {
        true => bounds,
        false => format!("COUNTIF({}) = 0 AND {bounds}", checks.join(" OR ")),
    };
    arms.push(format!(
        "ELSE (SELECT IF({exact}, {value}, {}) FROM UNNEST({}) AS {x} WITH OFFSET AS {i}, UNNEST([{}[OFFSET({i})]]) AS {y})",
        raise(VECTOR_SUM_ORDER_ERROR),
        a.sql,
        b.operand()
    ));
    Ok(computed(
        format!("CASE {} END", arms.join(" ")),
        DuckdbType::Double,
        true,
    ))
}

/// The bound that keeps every sum exact, and the value, over elements `x` and `y` of one row each.
fn sums(fold: Fold, x: &str, y: &str) -> (String, String) {
    let limit = EXACT_VECTOR_LIMIT;
    let bound = |term: &str| format!("IFNULL(SUM({term}), 0) < {limit}");
    let product = format!("{x} * {y}");
    let similarity = || {
        let (xx, yy) = (format!("SUM({x} * {x})"), format!("SUM({y} * {y})"));
        format!(
            "IF({xx} * {yy} = 0, CAST('nan' AS FLOAT64), LEAST(GREATEST(SUM({product}) / SQRT({xx} * {yy}), -1), 1))"
        )
    };
    match fold {
        Fold::Inner => (
            bound(&format!("ABS({product})")),
            format!("IFNULL(SUM({product}), 0)"),
        ),
        Fold::NegativeInner => (
            bound(&format!("ABS({product})")),
            format!("-IFNULL(SUM({product}), 0)"),
        ),
        Fold::Distance => {
            let square = format!("({x} - {y}) * ({x} - {y})");
            (bound(&square), format!("SQRT(IFNULL(SUM({square}), 0))"))
        }
        Fold::CosineSimilarity | Fold::CosineDistance => {
            let bounds = format!(
                "{} AND {}",
                bound(&format!("{x} * {x}")),
                bound(&format!("{y} * {y}"))
            );
            let value = match fold {
                Fold::CosineDistance => format!("1 - {}", similarity()),
                _ => similarity(),
            };
            (bounds, value)
        }
    }
}

/// The fold of two constant vectors as DuckDB computes it, written as a constant; `None` where a value needs the converted SQL's guard.
fn known(fold: Fold, x: &[Option<f64>], y: &[Option<f64>]) -> Option<Emitted> {
    let x: Vec<f64> = x.iter().copied().collect::<Option<_>>()?;
    let y: Vec<f64> = y.iter().copied().collect::<Option<_>>()?;
    let exact = x.len() == y.len()
        && x.iter().chain(&y).all(|v| scaled(v * EXACT_VECTOR_SCALE))
        && [x.as_slice(), y.as_slice()]
            .iter()
            .all(|v| squares(v) < EXACT_VECTOR_LIMIT)
        && x.iter()
            .zip(&y)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f64>()
            < EXACT_VECTOR_LIMIT;
    if !exact {
        return None;
    }
    let sum = |term: &dyn Fn(f64, f64) -> f64| {
        x.iter()
            .zip(&y)
            .fold(0.0, |total, (a, b)| total + term(*a, *b))
    };
    let (xy, xx, yy) = (sum(&|a, b| a * b), sum(&|a, _| a * a), sum(&|_, b| b * b));
    let product = xx * yy;
    let similarity = match product == DOUBLE_ZERO {
        true => f64::NAN,
        false => (xy / product.sqrt()).clamp(-1.0, 1.0),
    };
    let value = match fold {
        Fold::Inner => xy,
        Fold::NegativeInner => -xy,
        Fold::Distance => sum(&|a, b| (a - b) * (a - b)).sqrt(),
        Fold::CosineSimilarity | Fold::CosineDistance if x.is_empty() => {
            return Some(constant(Constant::Null, DuckdbType::Double));
        }
        Fold::CosineSimilarity => similarity,
        Fold::CosineDistance => 1.0 - similarity,
    };
    Some(constant(Constant::Double(value), DuckdbType::Double))
}

/// The sum of the squares of `v`'s elements, in order.
fn squares(v: &[f64]) -> f64 {
    v.iter().map(|e| e * e).sum()
}

/// The size of an array type; `None` for a list.
fn array_size(value: &Emitted) -> Option<u32> {
    match value.data_type {
        DuckdbType::Array { size, .. } => Some(size),
        _ => None,
    }
}

/// The SQL of a side's length.
fn length(side: &Side<'_>) -> String {
    match &side.items {
        Some(items) => items.len().to_string(),
        None => format!("ARRAY_LENGTH({})", side.value.sql),
    }
}

/// `array_cross_product(a, b)` of two DOUBLE[3] arrays: NULL for a NULL array, raising on a NULL element, and computed where every product and difference is exact.
fn cross_product(name: &str, a: &Emitted, b: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(LIST_RULE);
    let (left, right) = (Side::of(name, a, site)?, Side::of(name, b, site)?);
    if array_size(a) != Some(3) || array_size(b) != Some(3) {
        return Err(outside_function(
            name,
            "DuckDB reads only two arrays of 3 elements here".to_owned(),
        ));
    }
    let data_type = a.data_type;
    if is_null(a) || is_null(b) {
        return Ok(constant(Constant::Null, data_type));
    }
    let raise = |message: &str| format!("ERROR({})", string_literal(message));
    let at = |side: &Emitted, index: usize| format!("{}[OFFSET({index})]", side.operand());
    let components: Vec<String> = [(1, 2), (2, 0), (0, 1)]
        .iter()
        .map(|&(j, k)| format!("{} * {} - {} * {}", at(a, j), at(b, k), at(a, k), at(b, j)))
        .collect();
    let mut arms: Vec<String> = Vec::new();
    let null_rows: Vec<String> = [&left, &right]
        .iter()
        .filter(|side| side.nullable)
        .map(|side| format!("{} IS NULL", side.value.operand()))
        .collect();
    if !null_rows.is_empty() {
        arms.push(format!("WHEN {} THEN NULL", null_rows.join(" OR ")));
    }
    site.log.divergence(FLOAT_SUM_ORDER, name);
    let limit = EXACT_VECTOR_LIMIT.sqrt();
    let e = site.scope.fresh("e");
    arms.push(format!(
        "WHEN EXISTS(SELECT 1 FROM UNNEST(ARRAY_CONCAT({}, {})) AS {e} WHERE {e} IS NULL) THEN {}",
        a.sql,
        b.sql,
        raise(VECTOR_NULL_ERROR)
    ));
    arms.push(format!(
        "WHEN EXISTS(SELECT 1 FROM UNNEST(ARRAY_CONCAT({}, {})) AS {e} WHERE {e} * {EXACT_VECTOR_SCALE} <> TRUNC({e} * {EXACT_VECTOR_SCALE}) OR NOT ABS({e}) < {limit}) THEN {}",
        a.sql,
        b.sql,
        raise(VECTOR_SUM_ORDER_ERROR)
    ));
    arms.push(format!("ELSE [{}]", components.join(", ")));
    let value = computed(format!("CASE {} END", arms.join(" ")), data_type, true);
    Ok(following(value, &[a, b], site))
}
