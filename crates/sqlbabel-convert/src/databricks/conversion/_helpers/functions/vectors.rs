//! Vector functions of `ARRAY<FLOAT>`, which Databricks sums in DOUBLE in blocks of eight and narrows to FLOAT.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::{cast_value, typed};
use crate::databricks::conversion::_helpers::functions::arrays::{captured, element};
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::constants::{
    LAMBDA_ELEMENT, LAMBDA_INDEX, LAMBDA_TOTAL, VECTOR_BLOCK, VECTOR_DIMENSION_ERROR,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted};

/// The rewrite of the vector function `name`, `None` when no rewrite handles it.
pub(crate) fn vector_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "VECTOR_INNER_PRODUCT" => inner_product,
        "VECTOR_COSINE_SIMILARITY" => cosine_similarity,
        "VECTOR_NORM" => norm,
        "VECTOR_L2_DISTANCE" => l2_distance,
        "VECTOR_NORMALIZE" => normalize,
        _ => return None,
    };
    Some(rewrite)
}

/// `VECTOR_INNER_PRODUCT(a, b)`: the DOUBLE sum of products as Java narrows it to FLOAT, 0.0 for empty vectors, NULL for a NULL vector or element, raising for unequal dimensions.
fn inner_product(values: &[Emitted]) -> Option<Emitted> {
    let [a, b] = vectors(values)?;
    let product = narrowed(dot(a, b)?)?;
    Some(typed(checked(a, b, &product.sql), DatabricksType::Float))
}

/// `VECTOR_COSINE_SIMILARITY(a, b)`: the inner product over the square root of the product of the squared norms, all in DOUBLE, NULL for a NULL vector or element or when that root is 0, raising for unequal dimensions.
fn cosine_similarity(values: &[Emitted]) -> Option<Emitted> {
    let [a, b] = vectors(values)?;
    let sums = format!("[{}, {}, {}]", dot(a, b)?, dot(a, a)?, dot(b, b)?);
    let root = format!("sqrt({LAMBDA_ELEMENT}[2] * {LAMBDA_ELEMENT}[3])");
    let similarity = format!(
        "list_transform([{sums}], lambda {LAMBDA_ELEMENT}: CASE WHEN {root} = 0 THEN NULL \
         ELSE CAST({LAMBDA_ELEMENT}[1] / {root} AS FLOAT) END)[1]"
    );
    Some(typed(checked(a, b, &similarity), DatabricksType::Float))
}

/// `VECTOR_NORM(a)`, the L2 norm: the square root of the DOUBLE sum of squares as Java narrows it to FLOAT, 0.0 for an empty vector, NULL for a NULL vector or element.
fn norm(values: &[Emitted]) -> Option<Emitted> {
    let [a] = values else { return None };
    float_vector(a)?;
    let root = narrowed(format!("sqrt({})", dot(a, a)?))?;
    Some(typed(
        format!(
            "CASE WHEN {} THEN NULL ELSE {} END",
            holds_null(a),
            root.sql
        ),
        DatabricksType::Float,
    ))
}

/// `VECTOR_L2_DISTANCE(a, b)`: the square root of the DOUBLE sum of squared DOUBLE differences as Java narrows it to FLOAT, NULL for a NULL vector or element, raising for unequal dimensions.
fn l2_distance(values: &[Emitted]) -> Option<Emitted> {
    let [a, b] = vectors(values)?;
    let distance = narrowed(format!("sqrt({})", squared_distance(a, b)?))?;
    Some(typed(checked(a, b, &distance.sql), DatabricksType::Float))
}

/// `VECTOR_NORMALIZE(a)`: each element over the DOUBLE L2 norm, narrowed to FLOAT, NULL for a zero or empty vector and for a NULL vector or element.
fn normalize(values: &[Emitted]) -> Option<Emitted> {
    let [a] = values else { return None };
    float_vector(a)?;
    let (e, t) = (LAMBDA_ELEMENT, LAMBDA_TOTAL);
    let normalized = format!(
        "list_transform([sqrt({})], lambda {t}: CASE WHEN {t} = 0 THEN NULL \
         ELSE list_transform(CAST({} AS DOUBLE[]), lambda {e}: CAST({e} / {t} AS FLOAT)) END)[1]",
        dot(a, a)?,
        a.sql
    );
    Some(typed(
        format!(
            "CASE WHEN {} THEN NULL ELSE {normalized} END",
            holds_null(a)
        ),
        DatabricksType::Array(Element::Float),
    ))
}

/// The DOUBLE `sql`, evaluated once, narrowed to FLOAT as Java's cast narrows it, infinite past FLOAT's range.
fn narrowed(sql: String) -> Option<Emitted> {
    let value = cast_value(
        &typed(LAMBDA_TOTAL.to_owned(), DatabricksType::Double),
        DatabricksType::Float,
    )?;
    Some(typed(
        format!(
            "list_transform([{sql}], lambda {LAMBDA_TOTAL}: {})[1]",
            value.sql
        ),
        DatabricksType::Float,
    ))
}

/// The two arguments of a two-vector function, `None` unless both are `ARRAY<FLOAT>`.
fn vectors(values: &[Emitted]) -> Option<[&Emitted; 2]> {
    let [a, b] = values else { return None };
    float_vector(a)?;
    float_vector(b)?;
    Some([a, b])
}

/// `Some` for an `ARRAY<FLOAT>` argument, the only vector type Databricks takes.
fn float_vector(value: &Emitted) -> Option<()> {
    (element(value)? == Element::Float).then_some(())
}

/// Whether the vector is NULL or holds a NULL element.
fn holds_null(vector: &Emitted) -> String {
    format!("{v} IS NULL OR list_count({v}) < len({v})", v = vector.sql)
}

/// `result` for two vectors as Databricks checks them: NULL for a NULL vector, then a raise for unequal dimensions, then NULL for a NULL element.
fn checked(a: &Emitted, b: &Emitted, result: &str) -> String {
    format!(
        "CASE WHEN {a} IS NULL OR {b} IS NULL THEN NULL \
         WHEN len({a}) <> len({b}) THEN error('{ARGUMENT_REJECTED}: {VECTOR_DIMENSION_ERROR}') \
         WHEN list_count({a}) < len({a}) OR list_count({b}) < len({b}) THEN NULL ELSE {result} END",
        a = a.sql,
        b = b.sql
    )
}

/// The inner product of two FLOAT vectors in DOUBLE, summed as [`blocked_sum`] sums it; `None` when a vector's SQL may name a lambda parameter.
fn dot(a: &Emitted, b: &Emitted) -> Option<String> {
    if captured(&a.sql) || captured(&b.sql) {
        return None;
    }
    Some(blocked_sum(&format!(
        "list_transform(CAST({a} AS DOUBLE[]), lambda {LAMBDA_ELEMENT}, {LAMBDA_INDEX}: \
         {LAMBDA_ELEMENT} * (CAST({b} AS DOUBLE[]))[{LAMBDA_INDEX}])",
        a = a.sql,
        b = b.sql
    )))
}

/// The sum of squared DOUBLE differences of two FLOAT vectors, summed as [`blocked_sum`] sums it; `None` when a vector's SQL may name a lambda parameter.
fn squared_distance(a: &Emitted, b: &Emitted) -> Option<String> {
    if captured(&a.sql) || captured(&b.sql) {
        return None;
    }
    let difference = format!(
        "({LAMBDA_ELEMENT} - (CAST({b} AS DOUBLE[]))[{LAMBDA_INDEX}])",
        b = b.sql
    );
    Some(blocked_sum(&format!(
        "list_transform(CAST({a} AS DOUBLE[]), lambda {LAMBDA_ELEMENT}, {LAMBDA_INDEX}: {difference} * {difference})",
        a = a.sql
    )))
}

/// The DOUBLE list `terms` summed as Databricks sums it: each block of [`VECTOR_BLOCK`] terms left to right, then the blocks and the remaining terms in turn from 0.0.
fn blocked_sum(terms: &str) -> String {
    let block: Vec<String> = (1..=VECTOR_BLOCK)
        .map(|k| format!("{LAMBDA_ELEMENT}[{VECTOR_BLOCK} * {LAMBDA_INDEX} + {k}]"))
        .collect();
    format!(
        "list_transform([{terms}], lambda {LAMBDA_ELEMENT}: \
         list_reduce(list_concat(list_transform(range(0, len({LAMBDA_ELEMENT}) // {VECTOR_BLOCK}), \
         lambda {LAMBDA_INDEX}: {}), {LAMBDA_ELEMENT}[len({LAMBDA_ELEMENT}) // {VECTOR_BLOCK} * {VECTOR_BLOCK} + 1:]), \
         lambda {LAMBDA_TOTAL}, {LAMBDA_INDEX}: {LAMBDA_TOTAL} + {LAMBDA_INDEX}, 0.0))[1]",
        block.join(" + "),
    )
}
