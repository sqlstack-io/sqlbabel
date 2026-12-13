//! DuckDB lists as BigQuery arrays: literals, casts, elements, slices, and the shapes the list rules share.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::converted;
use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::literals::{fits, integer_value};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::strings::{integer, is_null, known_integer};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::{quoted, string_literal};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, outside, outside_function, refused, refused_function, understood,
};
use crate::duckdb::conversion::constants::{
    ARRAY_SIZE_ERROR, LIST_RULE, MAX_DECIMAL_PRECISION, NULL_ELEMENT_DIVERGENCE,
    NULL_LIST_DIVERGENCE, NULL_LIST_ERROR,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Element, Emitted, ListNull};

/// The alias a list's element takes in BigQuery's `UNNEST`, numbered where it would hide a name.
const ELEMENT: &str = "e";
/// The alias of an element's position, which keeps the list's order.
const POSITION: &str = "o";

/// The aliases of one `UNNEST` of a list: its element and the element's position.
pub(crate) struct Rows {
    pub(crate) element: String,
    pub(crate) position: String,
}

impl Rows {
    /// Aliases that hide no name the expression at `site` reads.
    pub(crate) fn at(site: Site<'_>) -> Self {
        Self {
            element: site.scope.fresh(ELEMENT),
            position: site.scope.fresh(POSITION),
        }
    }

    /// `FROM UNNEST(list) AS e WITH OFFSET AS o`.
    pub(crate) fn from(&self, list: &Emitted) -> String {
        format!(
            "FROM UNNEST({}) AS {} WITH OFFSET AS {}",
            list.sql, self.element, self.position
        )
    }

    /// The array of `select` over each element of `list`, after `clauses` such as ` WHERE ...`, in the list's order; never NULL.
    pub(crate) fn array(
        &self,
        list: &Emitted,
        select: &str,
        clauses: &str,
        data_type: DuckdbType,
    ) -> Emitted {
        never(computed(
            format!(
                "ARRAY(SELECT {select} {}{clauses} ORDER BY {})",
                self.from(list),
                self.position
            ),
            data_type,
            true,
        ))
    }
}

/// The list type of `element`, refused where a BigQuery array cannot hold it as a DuckDB list does: a STRUCT, list or array element.
pub(crate) fn list_type(name: &str, element: DuckdbType) -> Result<DuckdbType, Refusal> {
    Element::of(element).map(DuckdbType::List).ok_or_else(|| {
        outside_function(
            name,
            format!("no rule converts a list of {} elements", element.name()),
        )
    })
}

/// An `array` node, DuckDB's list literal `[a, b, ...]`: its elements of one type, NULL among them.
pub(crate) fn list_literal(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "array", &["expressions"])?;
    let elements: Vec<Emitted> = field(node, "expressions")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|element| expression(element, site))
        .collect::<Result<_, _>>()?;
    listed("array", &elements, site)
}

/// The list of `elements`, as a literal or `list_value` writes it.
pub(crate) fn listed(name: &str, elements: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(LIST_RULE);
    let element_type = element_type(name, elements)?;
    let data_type = list_type(name, element_type)?;
    let elements: Vec<Emitted> = elements
        .iter()
        .map(|element| match element.data_type {
            DuckdbType::Null => Ok(element.clone()),
            other if other == element_type => Ok(element.clone()),
            _ => converted(element.clone(), element_type, false, site),
        })
        .collect::<Result<_, _>>()?;
    let constants: Option<Vec<Constant>> = elements
        .iter()
        .map(|element| element.constant.clone())
        .collect();
    Ok(match constants {
        Some(items) => constant(Constant::List(items), data_type),
        None => never(computed(
            format!(
                "[{}]",
                elements
                    .iter()
                    .map(|element| typed_null(element, element_type))
                    .collect::<Vec<String>>()
                    .join(", ")
            ),
            data_type,
            true,
        )),
    })
}

/// The SQL of `element` within a list of `element_type`: a bare NULL typed as the list's elements.
fn typed_null(element: &Emitted, element_type: DuckdbType) -> String {
    match is_null(element) {
        true => constant(Constant::Null, element_type).sql,
        false => element.sql.clone(),
    }
}

/// The one type of a list's elements, a bare NULL taking the others' type and signed integers the widest; an empty list's is NULL.
fn element_type(name: &str, elements: &[Emitted]) -> Result<DuckdbType, Refusal> {
    let mut found = DuckdbType::Null;
    for element in elements {
        found = match (found, element.data_type) {
            (_, DuckdbType::List(_)) => {
                return Err(outside(
                    name,
                    "BigQuery holds no array of arrays, which a list of lists needs".to_owned(),
                ));
            }
            (found, DuckdbType::Null) => found,
            (DuckdbType::Null, data_type) => data_type,
            (DuckdbType::Signed { bits }, DuckdbType::Signed { bits: other }) => {
                DuckdbType::Signed {
                    bits: bits.max(other),
                }
            }
            (found, data_type) if found == data_type => found,
            (found, data_type)
                if matches!(found, DuckdbType::Decimal { .. })
                    || matches!(data_type, DuckdbType::Decimal { .. }) =>
            {
                widened(name, found, data_type)?
            }
            (found, data_type) => {
                return Err(outside(
                    name,
                    format!(
                        "no rule finds the type DuckDB gives a list of {} and {}",
                        found.name(),
                        data_type.name()
                    ),
                ));
            }
        };
    }
    Ok(found)
}

/// `value`, a list or array, cast to the array type `target`: each element cast as `to_list` casts it, raising where a list's length is not the array's size, as DuckDB raises.
pub(crate) fn to_array(
    value: Emitted,
    target: DuckdbType,
    try_cast: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let DuckdbType::Array { element, size } = target else {
        return Err(outside(
            "cast",
            format!("{} is no array type", target.name()),
        ));
    };
    let source = value.data_type;
    let listed = to_list(value, DuckdbType::List(element), try_cast, site)?;
    let retyped = |listed: Emitted| Emitted {
        data_type: target,
        ..listed
    };
    if let Some(Constant::List(items)) = &listed.constant {
        return match items.len() == size as usize {
            true => Ok(retyped(listed)),
            false => Err(refused(
                "cast",
                format!(
                    "DuckDB raises casting a list of {} elements to {}",
                    items.len(),
                    target.name()
                ),
            )),
        };
    }
    match (source, try_cast) {
        (DuckdbType::Array { size: from, .. }, _) if from == size => Ok(retyped(listed)),
        (DuckdbType::List(_), false) => {
            let raise = format!("ERROR({})", string_literal(ARRAY_SIZE_ERROR));
            let sql = format!(
                "IF(ARRAY_LENGTH({}) <> {size}, {raise}, {})",
                listed.sql, listed.sql
            );
            Ok(following(computed(sql, target, true), &[&listed], site))
        }
        _ => Err(outside(
            "cast",
            format!(
                "no rule converts this cast of a {} to {}",
                source.name(),
                target.name()
            ),
        )),
    }
}

/// `value`, a list, cast to the list type `target`: each element cast as a value of its type is, a NULL list kept NULL.
pub(crate) fn to_list(
    value: Emitted,
    target: DuckdbType,
    try_cast: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let from = match value.data_type {
        DuckdbType::Array { element, .. } => Some(element.get()),
        other => element_of(other),
    };
    let (Some(from), Some(to)) = (from, element_of(target)) else {
        return Err(outside(
            "cast",
            format!(
                "no rule casts a {} to a {}",
                value.data_type.name(),
                target.name()
            ),
        ));
    };
    if let Some(Constant::List(items)) = &value.constant {
        let cast: Vec<Emitted> = items
            .iter()
            .map(|item| converted(constant(item.clone(), from), to, try_cast, site))
            .collect::<Result<_, _>>()?;
        let folded: Option<Vec<Constant>> = cast.iter().map(|item| item.constant.clone()).collect();
        return Ok(match folded {
            Some(items) => constant(Constant::List(items), target),
            None => never(computed(
                format!(
                    "[{}]",
                    cast.iter()
                        .map(|item| item.sql.as_str())
                        .collect::<Vec<&str>>()
                        .join(", ")
                ),
                target,
                true,
            )),
        });
    }
    if from == to {
        return Ok(Emitted {
            data_type: target,
            ..value
        });
    }
    let rows = Rows::at(site);
    let element = converted(
        computed(rows.element.clone(), from, true),
        to,
        try_cast,
        site,
    )?;
    Ok(unless_null(
        &[&value],
        rows.array(&value, &element.sql, "", target),
        site,
    ))
}

/// The DECIMAL DuckDB gives a list of a DECIMAL and another DECIMAL or integer: the most digits before the point and after it.
fn widened(name: &str, a: DuckdbType, b: DuckdbType) -> Result<DuckdbType, Refusal> {
    let unmixed = || {
        outside(
            name,
            format!(
                "no rule finds the type DuckDB gives a list of {} and {}",
                a.name(),
                b.name()
            ),
        )
    };
    let ((p1, s1), (p2, s2)) = (
        a.as_decimal().ok_or_else(unmixed)?,
        b.as_decimal().ok_or_else(unmixed)?,
    );
    let scale = s1.max(s2);
    let precision = (p1 - s1).max(p2 - s2) + scale;
    match precision <= MAX_DECIMAL_PRECISION {
        true => Ok(DuckdbType::Decimal { precision, scale }),
        false => Err(unmixed()),
    }
}

/// The element type of a list type.
pub(crate) fn element_of(data_type: DuckdbType) -> Option<DuckdbType> {
    match data_type {
        DuckdbType::List(element) => Some(element.get()),
        _ => None,
    }
}

/// `value`, which is never NULL.
pub(crate) fn never(value: Emitted) -> Emitted {
    Emitted {
        list_null: ListNull::Never,
        ..value
    }
}

/// `value`, never NULL where every one of `operands` is never NULL.
pub(crate) fn following(value: Emitted, operands: &[&Emitted], site: Site<'_>) -> Emitted {
    match operands.iter().all(|operand| never_null(operand, site)) {
        true => never(value),
        false => value,
    }
}

/// Whether `x` is never NULL: a known value other than NULL, a list conversion builds, or a column the input fixture fills with values only.
pub(crate) fn never_null(x: &Emitted, site: Site<'_>) -> bool {
    match (&x.constant, &x.list_null) {
        (Some(Constant::Null), _) => false,
        (Some(_), _) | (None, ListNull::Never) => true,
        _ => {
            !site
                .scope
                .bound
                .iter()
                .any(|(name, _)| quoted(name) == x.sql)
                && site
                    .scope
                    .never_null
                    .iter()
                    .any(|column| quoted(column) == x.sql)
        }
    }
}

/// `value`, NULL wherever one of `operands` that may be NULL is: `IF(a IS NULL OR b IS NULL, NULL, value)`.
pub(crate) fn unless_null(operands: &[&Emitted], value: Emitted, site: Site<'_>) -> Emitted {
    let tests: Vec<String> = operands
        .iter()
        .filter(|operand| !never_null(operand, site))
        .map(|operand| format!("{} IS NULL", operand.operand()))
        .collect();
    if tests.is_empty() {
        return value;
    }
    let condition = tests.join(" OR ");
    let list_null = match never_null(&value, site) {
        true => ListNull::When(condition.clone(), value.sql.clone()),
        false => ListNull::Unknown,
    };
    Emitted {
        sql: format!("IF({condition}, NULL, {})", value.sql),
        constant: None,
        atomic: true,
        integer_literal: false,
        json_read: None,
        list_null,
        ..value
    }
}

/// A result column's value: a list raises where it is NULL, which BigQuery would return as an empty array, and BigQuery itself raises on a NULL element.
pub(crate) fn returned(value: Emitted, site: Site<'_>) -> Emitted {
    let log = site.log;
    if !matches!(
        value.data_type,
        DuckdbType::List(_) | DuckdbType::Array { .. }
    ) {
        return value;
    }
    if !matches!(&value.constant, Some(Constant::List(items)) if !items.contains(&Constant::Null)) {
        log.divergence(NULL_ELEMENT_DIVERGENCE, "list");
    }
    let raise = format!("ERROR({})", string_literal(NULL_LIST_ERROR));
    let sql = match (&value.constant, &value.list_null) {
        (Some(Constant::Null), _) => raise,
        (Some(_), _) | (None, ListNull::Never) => return value,
        (None, _) if never_null(&value, site) => return value,
        (None, ListNull::When(condition, otherwise))
            if value.sql == format!("IF({condition}, NULL, {otherwise})") =>
        {
            format!("IF({condition}, {raise}, {otherwise})")
        }
        _ => format!("IFNULL({}, {raise})", value.sql),
    };
    log.divergence(NULL_LIST_DIVERGENCE, "list");
    computed(sql, value.data_type, true)
}

/// `list[index]`: the element at a 1-based index, counted from the end when negative, NULL at 0 and outside the list.
pub(crate) fn element_at(
    name: &str,
    list: &Emitted,
    index: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    let _rule = site.log.rule(LIST_RULE);
    let index = integer(name, index, 64)?;
    if is_null(&index) && index.data_type == DuckdbType::Null {
        return Ok(constant(Constant::Null, DuckdbType::Null));
    }
    if is_null(list) || is_null(&index) {
        return Ok(constant(Constant::Null, element));
    }
    let known = known_integer(&index);
    if let (Some(Constant::List(items)), Some(index)) = (&list.constant, known) {
        let length = items.len() as i128;
        let position = match index {
            index if index > 0 => index - 1,
            index => length + index,
        };
        let item = match (index, usize::try_from(position)) {
            (0, _) | (_, Err(_)) => None,
            (_, Ok(position)) => items.get(position),
        };
        return Ok(constant(item.cloned().unwrap_or(Constant::Null), element));
    }
    let x = list.operand();
    let sql = match known {
        Some(0) => return Ok(constant(Constant::Null, element)),
        Some(index) if index > 0 => format!("{x}[SAFE_ORDINAL({index})]"),
        Some(index) => format!("{x}[SAFE_OFFSET(ARRAY_LENGTH({}) - {})]", list.sql, -index),
        None => format!(
            "{x}[SAFE_ORDINAL(IF({i} < 0, ARRAY_LENGTH({}) + {i} + 1, {i}))]",
            list.sql,
            i = index.operand()
        ),
    };
    Ok(computed(sql, element, true))
}

/// `list_first`, `list_last` and `list_any_value`: the first or last element, or the first one not NULL.
pub(crate) fn end_element(name: &str, list: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let element = list_element(name, list)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(constant(Constant::Null, element));
    }
    let x = list.operand();
    let sql = match name {
        "list_first" | "array_first" => format!("{x}[SAFE_OFFSET(0)]"),
        "list_last" | "array_last" => format!("{x}[SAFE_OFFSET(ARRAY_LENGTH({}) - 1)]", list.sql),
        _ => {
            let rows = Rows::at(site);
            format!(
                "(SELECT {e} {} WHERE {e} IS NOT NULL ORDER BY {} LIMIT 1)",
                rows.from(list),
                rows.position,
                e = rows.element
            )
        }
    };
    Ok(computed(sql, element, true))
}

/// A slice's bounds as DuckDB writes them: 1-based and inclusive, counted from the end when negative, each absent or given.
pub(crate) struct Bounds {
    pub(crate) start: Option<Emitted>,
    pub(crate) end: Option<Emitted>,
    pub(crate) step: Option<Emitted>,
}

/// `list[start:end:step]` and `list_slice`: BigQuery's ARRAY_SLICE of 0-based offsets, every step-th element kept.
pub(crate) fn sliced_list(
    name: &str,
    list: Emitted,
    bounds: Bounds,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    list_element(name, &list)?;
    let _rule = site.log.rule(LIST_RULE);
    let known = |bound: Option<&Emitted>| -> Result<Option<Option<i128>>, Refusal> {
        let Some(bound) = bound else {
            return Ok(Some(None));
        };
        let bound = integer(name, bound, 64)?;
        match (is_null(&bound), known_integer(&bound)) {
            (true, _) => Ok(None),
            (false, Some(value)) => Ok(Some(Some(value))),
            (false, None) => Err(refused_function(
                name,
                "no rule converts a list slice bound known only when it runs".to_owned(),
            )),
        }
    };
    let (Some(start), Some(end), Some(step)) = (
        known(bounds.start.as_ref())?,
        known(bounds.end.as_ref())?,
        known(bounds.step.as_ref())?,
    ) else {
        return Ok(constant(Constant::Null, list.data_type));
    };
    if is_null(&list) {
        return Ok(constant(Constant::Null, list.data_type));
    }
    let step = match step.unwrap_or(1) {
        0 => {
            return Err(refused_function(
                name,
                "DuckDB raises on a slice step of 0".to_owned(),
            ));
        }
        step if step < 0 => {
            return Err(refused_function(
                name,
                "no rule converts a negative slice step, which DuckDB reads backwards".to_owned(),
            ));
        }
        step => step,
    };
    let start = match start {
        Some(start) if start > 0 => start - 1,
        Some(start) => start,
        None => 0,
    };
    let end = match end {
        Some(0) => return Ok(emptied(&list, site)),
        Some(end) if end < -1 => {
            return Err(refused_function(
                name,
                "BigQuery's ARRAY_SLICE keeps the first element where an end below -1 passes the list's start, where DuckDB's slice is empty"
                    .to_owned(),
            ));
        }
        Some(end) if end > 0 => end - 1,
        Some(end) => end,
        None => -1,
    };
    let slice = match (start, end) {
        (0, -1) => list.clone(),
        (start, end) => following(array_slice(&list, start, end), &[&list], site),
    };
    if step == 1 {
        return Ok(slice);
    }
    let rows = Rows::at(site);
    let kept = rows.array(
        &slice,
        &rows.element,
        &format!(" WHERE MOD({}, {step}) = 0", rows.position),
        list.data_type,
    );
    Ok(unless_null(&[&list], kept, site))
}

/// `ARRAY_SLICE(list, start, end)` of 0-based offsets, NULL of a NULL list.
pub(crate) fn array_slice(list: &Emitted, start: i128, end: i128) -> Emitted {
    computed(
        format!("ARRAY_SLICE({}, {start}, {end})", list.sql),
        list.data_type,
        true,
    )
}

/// The empty list of `list`'s type, NULL where `list` is.
pub(crate) fn emptied(list: &Emitted, site: Site<'_>) -> Emitted {
    unless_null(
        &[list],
        constant(Constant::List(Vec::new()), list.data_type),
        site,
    )
}

/// The element type of `list`, refused for any other type.
pub(crate) fn list_element(name: &str, list: &Emitted) -> Result<DuckdbType, Refusal> {
    element_of(list.data_type).ok_or_else(|| {
        outside_function(
            name,
            format!("no rule converts {name} of a {}", list.data_type.name()),
        )
    })
}

/// The scale DuckDB computes integer bin boundaries at, so that truncation does not move them.
const BIN_SCALE: i128 = 1000;
/// The most bins `equi_width_bins` takes.
const MAX_BINS: i128 = 1_000_000;

/// `equi_width_bins(min, max, bin_count, nice)` over known integers, folded to the list DuckDB computes: its integer path, scaled by 1000, with nice rounding to multiples of 2 or 5 times a power of ten. A DOUBLE or timestamp range, and values known only when the query runs, are refused.
pub(crate) fn equi_width_bins(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let refusal = |reason: &str| refused_function(name, reason.to_owned());
    let [low, high, count, nice] = args else {
        return Err(refusal(
            "equi_width_bins takes min, max, a bin count and whether to round",
        ));
    };
    let (
        Some(Constant::Int(low_value)),
        Some(Constant::Int(high_value)),
        Some(Constant::Int(bins)),
        Some(Constant::Bool(nice)),
    ) = (
        &low.constant,
        &high.constant,
        &count.constant,
        &nice.constant,
    )
    else {
        return Err(refusal(
            "no rule computes equi_width_bins but over integers, a bin count and a rounding all known when converted",
        ));
    };
    if !matches!(low.data_type, DuckdbType::Signed { .. })
        || !matches!(high.data_type, DuckdbType::Signed { .. })
    {
        return Err(refusal(
            "no rule computes equi_width_bins over a range other than integers",
        ));
    }
    if high_value < low_value || *bins <= 0 || *bins > MAX_BINS {
        return Err(refusal(
            "DuckDB rejects a max below the min, and a bin count outside 1 to 1000000",
        ));
    }
    let boundaries = match high_value == low_value {
        true => vec![*high_value],
        false => integer_bins((*low_value, *high_value), *bins, *nice),
    };
    let elements = boundaries
        .into_iter()
        .map(|boundary| match fits(boundary, high.data_type) {
            true => integer_value(boundary, high.data_type),
            false => Err(refusal(&format!(
                "the boundary {boundary} lies outside {}, which DuckDB rejects",
                high.data_type.name()
            ))),
        })
        .collect::<Result<Vec<Emitted>, Refusal>>()?;
    listed(name, &elements, site)
}

/// The boundaries DuckDB's `EquiWidthBinsInteger` computes for `low < high`, in ascending order, the last raised to `high`.
fn integer_bins((low, high): (i128, i128), bins: i128, nice: bool) -> Vec<i128> {
    let (min, mut max) = (low * BIN_SCALE, high * BIN_SCALE);
    let mut step = ((max - min) / bins).max(1);
    let mut bins = bins;
    if nice {
        let nice_step = nice_number(step);
        let nice_max = rounded_to(max, nice_step, false);
        if nice_max != min && nice_step != 0 {
            max = nice_max;
            step = nice_step;
        }
        bins *= 2;
    }
    let mut boundaries: Vec<i128> = Vec::new();
    let mut boundary = max;
    while boundary > min {
        let real = boundary / BIN_SCALE;
        boundary -= step;
        if let Some(&last) = boundaries.last() {
            if real < low || i128::try_from(boundaries.len()).unwrap_or(i128::MAX) >= bins {
                break;
            }
            if real == last {
                continue;
            }
        }
        boundaries.push(real);
    }
    if let Some(first) = boundaries.first_mut()
        && *first < high
    {
        *first = high;
    }
    boundaries.reverse();
    boundaries
}

/// DuckDB's `MakeNumberNice(step, step, ROUND)`: `step` rounded to the nearer multiple of 2 or 5 times the power of ten below it.
fn nice_number(step: i128) -> i128 {
    let mut power = 1;
    while power < step {
        power *= 10;
    }
    let power = power / 10;
    let (mut two, mut five) = (power * 2, power);
    if power * 3 <= step {
        two *= 5;
    }
    if power * 2 <= step {
        five *= 5;
    }
    let (by_two, by_five) = (rounded_to(step, two, true), rounded_to(step, five, true));
    match (step - by_two).abs() < (step - by_five).abs() {
        true => by_two,
        false => by_five,
    }
}

/// DuckDB's `RoundToNumber`: `input` rounded to a multiple of `number`, to the nearest when `nearest`, else up, with integer division truncating.
fn rounded_to(input: i128, number: i128, nearest: bool) -> i128 {
    match (number, nearest) {
        (0, _) => input,
        (_, true) => (input + number / 2) / number * number,
        (_, false) => (input + (number - 1)) / number * number,
    }
}
