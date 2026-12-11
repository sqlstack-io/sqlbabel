//! Functions taking a 1-based index, raising as Databricks does for an index of 0 or out of bounds.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::expressions::operators::as_type;
use crate::databricks::conversion::_helpers::functions::arrays::{
    captured, element, known, small_index,
};
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::_helpers::support::typing::same_cast;
use crate::databricks::conversion::constants::{
    INDEX_BOUNDS_ERROR, INDEX_ZERO_ERROR, INSERT_LENGTH_ERROR, INT_RANGE, LAMBDA_ELEMENT,
    MAP_KEY_TEXT_ERROR, MAX_ARRAY_LENGTH, SLICE_LENGTH_ERROR, SLICE_START_ERROR, WIDE_INDEX_ERROR,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// The rewrite of the indexing function `name`, `None` when no rewrite handles it.
pub(crate) fn index_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "SPLIT_PART" => split_part,
        "ELEMENT_AT" => element_at,
        "TRY_ELEMENT_AT" => try_element_at,
        "ELT" => elt,
        "SLICE" => slice,
        "ARRAY_INSERT" => array_insert,
        _ => return None,
    };
    Some(rewrite)
}

/// `SPLIT_PART(s, d, n)`: the `n`th part counting from the end when negative, empty out of bounds; an empty `d` splits nothing.
fn split_part(values: &[Emitted]) -> Option<Emitted> {
    let [text, delimiter, index] = values else {
        return None;
    };
    if text.data_type != DatabricksType::String || delimiter.data_type != DatabricksType::String {
        return None;
    }
    small_index(index)?;
    Some(typed(
        format!(
            "CASE WHEN {s} IS NULL OR {d} IS NULL OR {n} IS NULL THEN NULL \
             WHEN {n} = 0 THEN error('{ARGUMENT_REJECTED}: {INDEX_ZERO_ERROR}') \
             ELSE coalesce(list_extract(CASE WHEN {d} = '' THEN [{s}] ELSE string_split({s}, {d}) END, {n}), '') END",
            s = text.sql,
            d = delimiter.sql,
            n = index.sql
        ),
        DatabricksType::String,
    ))
}

/// `SLICE(a, start, length)` as Spark slices: a negative `start` counts from the end, a start outside the array gives `[]`; a `start` of 0 or a negative `length` raises.
fn slice(values: &[Emitted]) -> Option<Emitted> {
    let [array, start, length] = values else {
        return None;
    };
    element(array)?;
    small_index(start)?;
    small_index(length)?;
    let (a, s, l) = (&array.sql, &start.sql, &length.sql);
    let from = format!(
        "(CASE WHEN {s} < 0 THEN CAST({s} AS BIGINT) + len({a}) ELSE CAST({s} AS BIGINT) - 1 END)"
    );
    Some(typed(
        format!(
            "(CASE WHEN {a} IS NULL OR {s} IS NULL OR {l} IS NULL THEN NULL \
             WHEN {s} = 0 THEN error('{ARGUMENT_REJECTED}: {SLICE_START_ERROR}') \
             WHEN {l} < 0 THEN error('{ARGUMENT_REJECTED}: {SLICE_LENGTH_ERROR}') \
             WHEN {from} < 0 OR {from} >= len({a}) THEN list_slice({a}, 1, 0) \
             ELSE list_slice({a}, {from} + 1, least({from} + {l}, len({a}))) END)"
        ),
        array.data_type,
    ))
}

/// `ARRAY_INSERT(a, p, v)` at the 1-based `p`, a negative `p` counting from after the last element, NULLs padding a `p` beyond either end; 0 or a result longer than Databricks's limit raises.
fn array_insert(values: &[Emitted]) -> Option<Emitted> {
    let [array, position, value] = values else {
        return None;
    };
    let element = known(element(array)?)?;
    small_index(position)?;
    let fits = value.data_type == DatabricksType::Null || value.data_type == element.scalar();
    if !fits || captured(&array.sql) {
        return None;
    }
    let (a, n) = (&array.sql, format!("CAST(len({}) AS BIGINT)", array.sql));
    let p = format!("CAST({} AS BIGINT)", position.sql);
    let item = format!("[{}]", as_type(value, element.scalar()));
    let nulls = |count: &str| {
        format!(
            "list_transform(range({count}), lambda {LAMBDA_ELEMENT}: CAST(NULL AS {}))",
            element.scalar().duckdb_name()
        )
    };
    Some(typed(
        format!(
            "(CASE WHEN {a} IS NULL OR {p} IS NULL THEN NULL \
             WHEN {p} = 0 THEN error('{ARGUMENT_REJECTED}: {INDEX_ZERO_ERROR}') \
             WHEN greatest(abs({p}), {n} + 1) > {MAX_ARRAY_LENGTH} THEN error('{ARGUMENT_REJECTED}: {INSERT_LENGTH_ERROR}') \
             WHEN {p} > {n} + 1 THEN list_concat({a}, {before}, {item}) \
             WHEN {p} > 0 THEN list_concat(list_slice({a}, 1, {p} - 1), {item}, list_slice({a}, {p}, {n})) \
             WHEN -{p} <= {n} THEN list_concat(list_slice({a}, 1, {n} + {p} + 1), {item}, list_slice({a}, {n} + {p} + 2, {n})) \
             ELSE list_concat({item}, {after}, {a}) END)",
            before = nulls(&format!("{p} - 1 - {n}")),
            after = nulls(&format!("-{p} - 1 - {n}")),
        ),
        array.data_type,
    ))
}

fn element_at(values: &[Emitted]) -> Option<Emitted> {
    indexed(
        values,
        &format!("error('{ARGUMENT_REJECTED}: {INDEX_BOUNDS_ERROR}')"),
    )
}

fn try_element_at(values: &[Emitted]) -> Option<Emitted> {
    indexed(values, "NULL")
}

/// `ELEMENT_AT(a, i)` or `TRY_ELEMENT_AT(a, i)` of an array: raising for `i` of 0, `beyond` past either end.
fn indexed(values: &[Emitted], beyond: &str) -> Option<Emitted> {
    let [array, index] = values else { return None };
    let element = known(element(array)?)?;
    small_index(index)?;
    Some(typed(
        format!(
            "CASE WHEN {a} IS NULL OR {i} IS NULL THEN NULL \
             WHEN {i} = 0 THEN error('{ARGUMENT_REJECTED}: {INDEX_ZERO_ERROR}') \
             WHEN abs(CAST({i} AS BIGINT)) > len({a}) THEN {beyond} \
             ELSE list_extract({a}, {i}) END",
            a = array.sql,
            i = index.sql
        ),
        element.scalar(),
    ))
}

/// `ELT(n, a, b, ...)`: the `n`th argument as a string, NULL for a NULL `n`, raising for `n` outside the arguments.
fn elt(values: &[Emitted]) -> Option<Emitted> {
    let [index, choices @ ..] = values else {
        return None;
    };
    small_index(index)?;
    let texts = choices
        .iter()
        .map(|choice| {
            same_cast(choice.data_type, DatabricksType::String)
                .then(|| as_type(choice, DatabricksType::String))
        })
        .collect::<Option<Vec<String>>>()?;
    if texts.is_empty() {
        return None;
    }
    let mut sql = format!(
        "CASE WHEN {n} IS NULL THEN NULL WHEN {n} < 1 OR {n} > {count} \
         THEN error('{ARGUMENT_REJECTED}: {INDEX_BOUNDS_ERROR}')",
        n = index.sql,
        count = texts.len()
    );
    for (position, text) in texts.iter().enumerate() {
        sql.push_str(&format!(
            " WHEN {} = {} THEN {text}",
            index.sql,
            position + 1
        ));
    }
    sql.push_str(" END");
    Some(typed(sql, DatabricksType::String))
}

/// `a[i]` of an array by an integer of at most INT, or a BIGINT raising outside INT's range, counting from 0 and raising past either end as Databricks does; `m[k]` of a map by a key of its type, NULL for a key it lacks, or of a STRING-keyed map by an integer, NULL where its text is no key and raising otherwise; `None` outside those.
pub(crate) fn subscripted(value: &Emitted, index: &Emitted) -> Option<Emitted> {
    match value.data_type {
        DatabricksType::Array(element) => {
            let element = known(element)?;
            let wide = match index.data_type {
                DatabricksType::BigInt => format!(
                    "WHEN {i} < -{INT_RANGE} OR {i} >= {INT_RANGE} THEN error('{WIDE_INDEX_ERROR}') ",
                    i = index.sql
                ),
                _ => {
                    small_index(index)?;
                    String::new()
                }
            };
            Some(typed(
                format!(
                    "CASE WHEN {a} IS NULL OR {i} IS NULL THEN NULL {wide}\
                     WHEN {i} < 0 OR {i} >= len({a}) THEN error('{ARGUMENT_REJECTED}: {INDEX_BOUNDS_ERROR}') \
                     ELSE list_extract({a}, {i} + 1) END",
                    a = value.sql,
                    i = index.sql
                ),
                element.scalar(),
            ))
        }
        DatabricksType::Map(key, entry) => {
            let (key, entry) = (known(key)?, known(entry)?);
            if index.data_type == key.scalar() {
                return Some(typed(
                    format!("map_extract_value({}, {})", value.sql, index.sql),
                    entry.scalar(),
                ));
            }
            if key.scalar() != DatabricksType::String || !index.data_type.is_integral() {
                return None;
            }
            Some(typed(
                format!(
                    "CASE WHEN map_contains({m}, CAST({i} AS VARCHAR)) THEN error('{MAP_KEY_TEXT_ERROR}') END::{t}",
                    m = value.sql,
                    i = index.sql,
                    t = entry.scalar().duckdb_name()
                ),
                entry.scalar(),
            ))
        }
        _ => None,
    }
}
