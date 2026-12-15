//! Model-free BigQuery ML transformations over ordinary columns and arrays.

use crate::bigquery::conversion::_helpers::expressions::dispatch::int_constant;
use crate::bigquery::conversion::_helpers::support::guards::{guarded, typed};
use crate::bigquery::conversion::_helpers::support::tree::fresh;
use crate::bigquery::conversion::constants::{
    DISTANCE_NULL_ERROR, LABEL_ENCODER, ML_BAG_OF_WORDS, MULTI_HOT_ENCODER, SMALL_QUANTILE_ROWS,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted, StructShape};

/// A sparse vector or a bag of words has two named fields, stored positionally in DuckDB.
fn pairs(first: (&str, BigqueryType), second: (&str, BigqueryType)) -> Option<BigqueryType> {
    let BigqueryType::Struct(shape) = StructShape::of(vec![
        (Some(first.0.to_owned()), first.1),
        (Some(second.0.to_owned()), second.1),
    ]) else {
        return None;
    };
    Some(BigqueryType::ArrayStruct(shape))
}

/// Rank by document frequency to cut the vocabulary, then assign indices alphabetically from one.
fn encode(name: &str, column: &Emitted, options: &[Emitted]) -> Option<Emitted> {
    let x = &column.sql;
    let options = match (name, column.data_type, options) {
        (LABEL_ENCODER, BigqueryType::String, _)
        | (MULTI_HOT_ENCODER | ML_BAG_OF_WORDS, BigqueryType::ArrayString, _)
        | ("ONE_HOT_ENCODER", BigqueryType::String, []) => options,
        ("ONE_HOT_ENCODER", BigqueryType::String, [drop, rest @ ..]) if matches!(&drop.constant, Some(Constant::Text(mode)) if mode == "none") => {
            rest
        }
        _ => return None,
    };
    let (limit, threshold) = match options {
        [] => (32000, 5),
        [k] => (int_constant(k)?, 5),
        [k, n] => (int_constant(k)?, int_constant(n)?),
        _ => return None,
    };
    if !(1..1000000).contains(&limit) || threshold < 0 {
        return None;
    }
    let multi = column.data_type == BigqueryType::ArrayString;
    let frequencies = if multi {
        format!("list_histogram(flatten(list(list_distinct({x})) OVER ()))")
    } else {
        format!("histogram({x}) OVER ()")
    };
    let eligible = format!(
        "list_filter(map_entries({frequencies}), lambda e: struct_extract(e, 'value') >= {threshold})"
    );
    let ranked = format!(
        "list_sort(list_transform({eligible}, lambda e: struct_pack(freq := -CAST(struct_extract(e, 'value') AS BIGINT), term := struct_extract(e, 'key'))))[:{limit}]"
    );
    let vocabulary =
        format!("list_sort(list_transform({ranked}, lambda e: struct_extract(e, 'term')))");
    let index = format!("coalesce(list_position({vocabulary}, {x}), 0::BIGINT)");
    if name == LABEL_ENCODER {
        return Some(typed(index, BigqueryType::Int64));
    }
    let vector = if multi {
        let vocab = fresh(&x.to_ascii_lowercase(), "vocab");
        let mapped = format!(
            "list_transform([{vocabulary}], lambda {vocab}: list_transform({x}, lambda token: coalesce(list_position({vocab}, token), 0::BIGINT)))[1]"
        );
        if name == ML_BAG_OF_WORDS {
            format!(
                "list_transform([{mapped}], lambda ids: CASE WHEN ids IS NOT NULL THEN list_transform(coalesce(map_entries(list_histogram(ids)), []), lambda e: struct_pack(f1 := struct_extract(e, 'key'), f2 := CAST(struct_extract(e, 'value') AS DOUBLE))) END)[1]"
            )
        } else {
            format!(
                "list_transform([{mapped}], lambda ids: list_transform(list_filter(ids, lambda id, pos: list_position(ids, id) = pos), lambda id: struct_pack(f1 := id, f2 := CAST(1 AS DOUBLE))))[1]"
            )
        }
    } else {
        format!("[struct_pack(f1 := {index}, f2 := CAST(1 AS DOUBLE))]")
    };
    Some(typed(
        vector,
        pairs(
            ("index", BigqueryType::Int64),
            ("value", BigqueryType::Float64),
        )?,
    ))
}

/// BigQuery counts NULL as a separate first term. DuckDB's histogram omits it.
fn bag_of_words(words: &str) -> Option<Emitted> {
    let entries = "list_transform(coalesce(map_entries(list_histogram(tokens)), []), lambda e: struct_pack(f1 := struct_extract(e, 'key'), f2 := CAST(struct_extract(e, 'value') AS BIGINT)))";
    let missing = "CASE WHEN len(tokens) > list_count(tokens) THEN [struct_pack(f1 := NULL::VARCHAR, f2 := len(tokens) - list_count(tokens))] ELSE [] END";
    Some(typed(
        format!(
            "list_transform([{words}], lambda tokens: CASE WHEN tokens IS NOT NULL THEN {missing} || {entries} END)[1]"
        ),
        pairs(
            ("term", BigqueryType::String),
            ("count", BigqueryType::Int64),
        )?,
    ))
}

/// Cross two named strings or expand two integer features in input order through degree two.
fn features(name: &str, input: &Emitted) -> Option<Emitted> {
    let BigqueryType::Struct(shape) = input.data_type else {
        return None;
    };
    let [(Some(a), left), (Some(b), right)] = shape.fields.as_slice() else {
        return None;
    };
    if a.eq_ignore_ascii_case(b) || left != right {
        return None;
    }
    let cross = format!("{a}_{b}");
    let (fields, values, kind) = match (name, left) {
        ("ML.FEATURE_CROSS", BigqueryType::String) => (
            vec![cross],
            "struct_pack(f1 := coalesce(struct_extract(s, 'f1'), '') || '_' || struct_extract(s, 'f2'))",
            BigqueryType::String,
        ),
        ("ML.POLYNOMIAL_EXPAND", BigqueryType::Int64) => (
            vec![
                a.clone(),
                format!("{a}_{a}"),
                cross,
                b.clone(),
                format!("{b}_{b}"),
            ],
            "struct_pack(f1 := struct_extract(s, 'f1'), f2 := struct_extract(s, 'f1') * struct_extract(s, 'f1'), f3 := struct_extract(s, 'f1') * struct_extract(s, 'f2'), f4 := struct_extract(s, 'f2'), f5 := struct_extract(s, 'f2') * struct_extract(s, 'f2'))",
            BigqueryType::Float64,
        ),
        _ => return None,
    };
    let mut names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    if !fields
        .iter()
        .all(|name| names.insert(name.to_ascii_lowercase()))
    {
        return None;
    }
    let source = match kind {
        BigqueryType::Float64 => format!("CAST({} AS STRUCT(f1 DOUBLE, f2 DOUBLE))", input.sql),
        _ => input.sql.clone(),
    };
    Some(typed(
        format!("list_transform([{source}], lambda s: {values})[1]"),
        StructShape::of(
            fields
                .into_iter()
                .map(|field| (Some(field), kind))
                .collect(),
        ),
    ))
}

/// BigQuery takes discrete quantiles on small inputs but sketches large ones.
pub(crate) fn transform(
    name: &str,
    column: &Emitted,
    options: &[Emitted],
    rows: Option<usize>,
) -> Option<Emitted> {
    let x = &column.sql;
    if let ("IMPUTER", BigqueryType::String, [strategy]) = (name, column.data_type, options)
        && matches!(&strategy.constant, Some(Constant::Text(mode)) if mode == "most_frequent")
    {
        return Some(typed(
            format!("coalesce({x}, mode({x} ORDER BY {x} DESC) OVER ())"),
            BigqueryType::String,
        ));
    }
    if column.data_type != BigqueryType::Int64 {
        return encode(name, column, options);
    }
    let x = format!("CAST({} AS DOUBLE)", column.sql);
    let small = rows.is_some_and(|n| n <= SMALL_QUANTILE_ROWS);
    let quantile = |q: &str| format!("quantile_disc({x}, {q}) OVER ()");
    let (numerator, denominator) = match (name, options) {
        ("QUANTILE_BUCKETIZE", [bins]) if small && int_constant(bins) == Some(2) => {
            let median = quantile("0.5");
            let split = format!(
                "CASE WHEN {median} = min({x}) OVER () THEN max({x}) OVER () ELSE {median} END"
            );
            return Some(typed(
                format!(
                    "CASE WHEN {x} IS NULL THEN NULL WHEN {x} < {split} THEN 'bin_1' ELSE 'bin_2' END"
                ),
                BigqueryType::String,
            ));
        }
        ("ROBUST_SCALER", []) if small => (
            format!("({x} - {})", quantile("0.5")),
            format!("({} - {})", quantile("0.75"), quantile("0.25")),
        ),
        ("MAX_ABS_SCALER", []) => (x.clone(), format!("max(abs({x})) OVER ()")),
        ("MIN_MAX_SCALER", []) => {
            let minimum = format!("min({x}) OVER ()");
            (
                format!("({x} - {minimum})"),
                format!("(max({x}) OVER () - {minimum})"),
            )
        }
        _ => return None,
    };
    Some(typed(
        format!(
            "(CASE WHEN {x} IS NULL THEN NULL WHEN {denominator} = 0 THEN 0.0 ELSE {numerator} / {denominator} END)"
        ),
        BigqueryType::Float64,
    ))
}

/// Model-free transformations with literal options.
pub(crate) fn preprocess(name: &str, values: &[Emitted]) -> Option<Emitted> {
    match (name, values) {
        ("BAG_OF_WORDS", [words]) if words.data_type == BigqueryType::ArrayString => {
            bag_of_words(&words.sql)
        }
        ("ML.FEATURE_CROSS", [input]) => features(name, input),
        ("ML.POLYNOMIAL_EXPAND", [input, degree]) if int_constant(degree) == Some(2) => {
            features(name, input)
        }
        ("ML.LP_NORM" | "ML.NORMALIZER", [vector, degree])
            if vector.data_type == BigqueryType::ArrayInt64
                && degree.constant == Some(Constant::Int(1)) =>
        {
            let x = &vector.sql;
            let norm = format!(
                "list_reduce(list_transform({x}, lambda v: abs(CAST(v AS DOUBLE))), lambda s, v: s + v, CAST(0 AS DOUBLE))"
            );
            let (sql, kind) = if matches!(name, "ML.LP_NORM") {
                (norm, BigqueryType::Float64)
            } else {
                let divisor = fresh(&x.to_ascii_lowercase(), "divisor");
                (
                    format!(
                        "list_transform([{norm}], lambda {divisor}: list_transform({x}, lambda v: v / coalesce(nullif({divisor}, 0), 1)))[1]"
                    ),
                    BigqueryType::ArrayFloat64,
                )
            };
            Some(guarded(
                vec![(
                    Some(vec![format!("list_count({x}) < len({x})")]),
                    DISTANCE_NULL_ERROR,
                )],
                sql,
                kind,
                false,
            ))
        }
        ("ML.BUCKETIZE", [point, splits]) if point.data_type == BigqueryType::Int64 => {
            let Some(Constant::Array(items)) = &splits.constant else {
                return None;
            };
            let mut previous = None;
            for item in items {
                let Constant::Int(split) = item else {
                    return None;
                };
                let boundary = *split as f64;
                if previous.is_some_and(|prior| prior >= boundary) {
                    return None;
                }
                previous = Some(boundary);
            }
            if items.is_empty() {
                return None;
            }
            let x = &point.sql;
            let bins = &splits.sql;
            let split = fresh(&x.to_ascii_lowercase(), "boundary");
            Some(typed(
                format!(
                    "(CASE WHEN {x} IS NULL THEN NULL ELSE 'bin_' || CAST(1 + len(list_filter({bins}, lambda {split}: CAST({split} AS DOUBLE) <= CAST({x} AS DOUBLE))) AS VARCHAR) END)"
                ),
                BigqueryType::String,
            ))
        }
        ("ML.NGRAMS", [tokens, widths, options @ ..])
            if tokens.data_type == BigqueryType::ArrayString =>
        {
            let Some(Constant::Array(items)) = &widths.constant else {
                return None;
            };
            let [Constant::Int(n), Constant::Int(end)] = items.as_slice() else {
                return None;
            };
            if n != end || *n < 1 {
                return None;
            }
            let separator = match options {
                [] => "' '",
                [value] if matches!(value.constant, Some(Constant::Text(_))) => &value.sql,
                _ => return None,
            };
            let words = &tokens.sql;
            let pos = fresh(&words.to_ascii_lowercase(), "pos");
            let grams = format!(
                "list_transform(range(1, len({words}) - {n} + 2), lambda {pos}: array_to_string(list_slice({words}, {pos}, {pos} + ({n} - 1)), {separator}))"
            );
            Some(guarded(
                vec![(
                    Some(vec![format!("list_count({words}) < len({words})")]),
                    DISTANCE_NULL_ERROR,
                )],
                grams,
                BigqueryType::ArrayString,
                false,
            ))
        }
        _ => None,
    }
}
