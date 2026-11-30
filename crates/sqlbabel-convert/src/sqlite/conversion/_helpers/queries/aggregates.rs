//! SQLite's aggregate and window calls to DuckDB: each aggregate by the step and final functions that compute it (`count`, `sum`, `total`, `avg`, `min`, `max`, `group_concat`, `string_agg`, `median` and the percentiles), and the ranking and value functions and the aggregates over a window, with `PARTITION BY`, `ORDER BY` and a `ROWS` or `RANGE` frame.

use serde_json::Value;
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::expressions::dispatch::{
    expression, nullable, one_class, text_value, truth,
};
use crate::sqlite::conversion::_helpers::expressions::json::{
    json_aggregate, json_element, json_member,
};
use crate::sqlite::conversion::_helpers::queries::query::rows_told_apart;
use crate::sqlite::conversion::_helpers::support::numbers::{
    affinity_number, leading_number_sql, number_text, real_sql,
};
use crate::sqlite::conversion::_helpers::support::scope::{Scope, Site};
use crate::sqlite::conversion::_helpers::support::tree::{
    Payload, field, list, node_kind, outside_function, refused, refused_clause, refused_function,
    understood,
};
use crate::sqlite::conversion::_helpers::support::values::{literal_value, single, text_sql};
use crate::sqlite::conversion::constants::{
    AGGREGATE_FUNCTIONS, AGGREGATE_RULE, COLUMN_KIND, DOUBLE_EXACT_INTEGER, DOUBLE_ONE,
    DOUBLE_ZERO, EXTREME_MIN_ARGS, IN_QUERY_FIELD, JSON_AGGREGATES, OFFSET_ARGUMENTS,
    PERCENT_SCALE, SORT_PAIR, SORT_TRIPLE, TIE_SAFE_WINDOWS, WINDOW_KIND, WINDOW_RULE,
};
use crate::sqlite::conversion::models::{Collation, Emitted, Literal, StorageClass};

/// An aggregate call: its lower-case name, its argument nodes and its `DISTINCT`, `FILTER` and `ORDER BY`.
pub(crate) struct AggregateCall<'a> {
    pub(crate) name: String,
    pub(crate) args: &'a [Value],
    pub(crate) distinct: bool,
    pub(crate) filter: Option<&'a Value>,
    pub(crate) order_by: &'a [Value],
    /// The `OVER` clause of a window aggregate, as DuckDB SQL starting with a space; empty for a plain aggregate.
    pub(crate) over: String,
}

/// How a call's DuckDB aggregates are written: `DISTINCT` inside the parentheses and the `FILTER` condition after them.
struct Written {
    distinct: &'static str,
    condition: Option<String>,
    over: String,
}

impl Written {
    /// The `FILTER` clause, empty without one.
    fn filter(&self) -> String {
        self.condition
            .as_ref()
            .map_or_else(String::new, |condition| {
                format!(" FILTER (WHERE {condition})")
            })
    }

    /// `name(args)` with the call's `DISTINCT`, `FILTER` and `OVER`.
    fn call(&self, name: &str, args: &str) -> String {
        format!(
            "{name}({}{args}){}{}",
            self.distinct,
            self.filter(),
            self.over
        )
    }
}

/// How SQLite's `sum`, `total` and `avg` accumulate: in 64-bit integers until a value is no integer, then in doubles.
enum Path {
    /// Every value an integer, the DuckDB SQL reading each.
    Integer(String),
    /// Some value a real, the DuckDB SQL reading each as a double, and the doubles when known, in scan order.
    Real(String, Option<Vec<Option<f64>>>),
}

/// Whether `name` called with `args` arguments is an aggregate: `min` and `max` of one argument are, of more are scalar.
pub(crate) fn is_aggregate(name: &str, args: usize) -> bool {
    match name {
        "min" | "max" => args < EXTREME_MIN_ARGS,
        name => AGGREGATE_FUNCTIONS.contains(&name) || JSON_AGGREGATES.contains(&name),
    }
}

/// An `aggregate_function` node: a call with `DISTINCT`, `FILTER` or `ORDER BY`.
pub(crate) fn aggregate_node(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let call = understood(
        payload,
        "aggregate_function",
        &["name", "args", "set_quantifier", "filter", "order_by"],
    )?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !is_aggregate(&name, list(call, "args").len()) {
        return Err(refused_function(
            &name,
            "no rule converts DISTINCT, FILTER or ORDER BY in a call of no aggregate".to_owned(),
        ));
    }
    aggregate(
        AggregateCall {
            distinct: field(call, "set_quantifier").as_str() == Some("distinct"),
            filter: Some(field(call, "filter")).filter(|filter| !filter.is_null()),
            order_by: list(call, "order_by"),
            args: list(call, "args"),
            over: String::new(),
            name,
        },
        site,
    )
}

/// One aggregate call over the rows the block reads.
pub(crate) fn aggregate(call: AggregateCall<'_>, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(AGGREGATE_RULE);
    let name = call.name.as_str();
    if !call.order_by.is_empty()
        && !matches!(name, "group_concat" | "string_agg")
        && !JSON_AGGREGATES.contains(&name)
    {
        return Err(refused_function(
            name,
            "no rule converts ORDER BY in an aggregate whose result does not depend on order"
                .to_owned(),
        ));
    }
    if !call.over.is_empty() && !matches!(name, "count" | "sum" | "total" | "avg" | "min" | "max") {
        return Err(refused_function(
            name,
            "no rule converts this aggregate over a window".to_owned(),
        ));
    }
    let filtered = Scope {
        filtered: site.scope.filtered || call.filter.is_some() || !call.over.is_empty(),
        ..site.scope.clone()
    };
    let inner = Site {
        log: site.log,
        scope: &filtered,
    };
    let written = Written {
        distinct: if call.distinct { "DISTINCT " } else { "" },
        condition: match call.filter {
            None => None,
            Some(condition) => Some(truth(&expression(condition, site)?, "filter")?),
        },
        over: call.over.clone(),
    };
    if let ("count", [star]) = (name, call.args)
        && matches!(node_kind(star), Some(("star", _)))
    {
        return Ok(Emitted::of(
            written.call("count", "*"),
            StorageClass::Integer,
        ));
    }
    let args: Vec<Emitted> = call
        .args
        .iter()
        .map(|arg| expression(arg, inner))
        .collect::<Result<_, _>>()?;
    match (name, args.as_slice()) {
        ("count", [value]) => count(value, &written, call.distinct),
        ("sum" | "total" | "avg", [value]) => summed(name, value, &written, &filtered),
        ("min" | "max", [value]) => extreme(name, value, &written, &filtered),
        ("group_concat", [value]) => concatenated((name, value, None), &call, &written, inner),
        ("group_concat" | "string_agg", [value, separator]) => {
            concatenated((name, value, Some(separator)), &call, &written, inner)
        }
        ("median", [value]) => percentile((name, value, 0.5), &written, &filtered, false),
        ("percentile", [value, fraction]) => {
            let fraction = fraction_of(name, fraction, PERCENT_SCALE)?;
            percentile((name, value, fraction), &written, &filtered, false)
        }
        ("percentile_cont", [value, fraction]) => {
            let fraction = fraction_of(name, fraction, DOUBLE_ONE)?;
            percentile((name, value, fraction), &written, &filtered, false)
        }
        ("percentile_disc", [value, fraction]) => {
            let fraction = fraction_of(name, fraction, DOUBLE_ONE)?;
            percentile((name, value, fraction), &written, &filtered, true)
        }
        ("json_group_array", [_]) | ("json_group_object", [_, _]) => {
            json_grouped(name, &args, (&call, &written), inner)
        }
        _ => Err(refused_function(
            name,
            format!("no rule converts {name} of {} arguments", args.len()),
        )),
    }
}

/// `count(x)`: the rows where `x` is not NULL; `DISTINCT` only where both engines find the same values equal.
fn count(value: &Emitted, written: &Written, distinct: bool) -> Result<Emitted, Refusal> {
    if distinct && !compares_exactly(value) {
        return Err(outside_function(
            "count",
            "no rule counts distinct reals or collated text, whose equal values the engines may tell apart differently"
                .to_owned(),
        ));
    }
    Ok(Emitted::of(
        written.call("count", &value.sql),
        StorageClass::Integer,
    ))
}

/// Whether both engines find the same values of `value` equal: no real, whose zeros SQLite finds equal, and text compared bytewise.
pub(crate) fn compares_exactly(value: &Emitted) -> bool {
    value.class != StorageClass::Real
        && value
            .collation
            .is_none_or(|collation| collation == Collation::Binary)
}

/// The rows the block reads, when known: one without a relation, else the fixture's.
pub(crate) fn row_total(scope: &Scope) -> Option<usize> {
    scope.rows
}

/// How `sum`, `total` and `avg` read `value`, as `sumStep` does by `sqlite3_value_numeric_type`; `filtered` when the rows added may be fewer than the known values.
fn path(name: &str, value: &Emitted, filtered: bool) -> Result<Path, Refusal> {
    if value.boolean {
        return Ok(Path::Integer(format!("CAST({} AS BIGINT)", value.sql)));
    }
    match value.class {
        StorageClass::Integer | StorageClass::Null => Ok(Path::Integer(value.sql.clone())),
        StorageClass::Real => Ok(Path::Real(
            value.sql.clone(),
            value
                .values
                .as_ref()
                .map(|values| values.iter().map(known_real).collect()),
        )),
        StorageClass::Text => text_path(name, value, filtered),
        StorageClass::Blob => Err(outside_function(
            name,
            "no rule reads a blob as a number".to_owned(),
        )),
    }
}

/// A known real's double; `None` for NULL.
fn known_real(value: &Option<Literal>) -> Option<f64> {
    match value {
        Some(Literal::Real(real)) => Some(*real),
        _ => None,
    }
}

/// A known text as `sumStep` adds it: an integer for text of integer numeric type, else the double of its leading number; `None` for NULL.
fn summed_text(value: &Option<Literal>) -> Option<Literal> {
    match value {
        Some(Literal::Text(text)) => Some(match affinity_number(text) {
            Some(Literal::Integer(integer)) => Literal::Integer(integer),
            _ => Literal::Real(number_text(text).value),
        }),
        _ => None,
    }
}

/// Text as `sumStep` reads it: text of integer numeric type adds as an integer, any other as the double of its leading number. Refused where `sum` of `filtered` rows may add integers alone and return an integer, and for an integer beyond 2^53, which SQLite adds as an integer before it rounds.
fn text_path(name: &str, value: &Emitted, filtered: bool) -> Result<Path, Refusal> {
    let read: Option<Vec<Option<Literal>>> = value
        .values
        .as_ref()
        .map(|values| values.iter().map(summed_text).collect());
    let Some(read) = read else {
        return Err(outside_function(
            name,
            "no rule shows how each text value adds without its known values".to_owned(),
        ));
    };
    let integers = read
        .iter()
        .flatten()
        .all(|value| matches!(value, Literal::Integer(_)));
    let any_integer = read
        .iter()
        .flatten()
        .any(|value| matches!(value, Literal::Integer(_)));
    let beyond_double = read.iter().flatten().any(|value| {
        matches!(value, Literal::Integer(integer) if integer.unsigned_abs() > DOUBLE_EXACT_INTEGER)
    });
    if !integers && (beyond_double || (filtered && any_integer && matches!(name, "sum"))) {
        return Err(outside_function(
            name,
            "no rule shows how SQLite adds text of integer type beside other text here".to_owned(),
        ));
    }
    let nullable = nullable(value);
    Ok(match integers {
        true => Path::Integer(leading_number_sql(&value.sql, false, nullable)),
        false => Path::Real(
            leading_number_sql(&value.sql, true, nullable),
            Some(
                read.iter()
                    .map(|value| match value {
                        Some(Literal::Integer(integer)) => Some(*integer as f64),
                        Some(Literal::Real(real)) => Some(*real),
                        _ => None,
                    })
                    .collect(),
            ),
        ),
    })
}

/// `sum`, `total` and `avg`, each by how `sumStep` accumulates and `sumFinalize`, `totalFinalize` and `avgFinalize` finish.
fn summed(
    name: &str,
    value: &Emitted,
    written: &Written,
    scope: &Scope,
) -> Result<Emitted, Refusal> {
    match path(name, value, scope.filtered)? {
        Path::Integer(sql) => {
            let overflow = integer_overflow(name, value, (scope, !written.distinct.is_empty()))?;
            if overflow == Some(true) || (overflow == Some(false) && !matches!(name, "sum")) {
                return Err(outside_function(
                    name,
                    "a partial sum leaves 64 bits, which SQLite reports otherwise than DuckDB"
                        .to_owned(),
                ));
            }
            let sum = written.call("sum", &sql);
            let double = match exact_as_double(value, scope) {
                true => format!("CAST({sum} AS DOUBLE)"),
                false => format!("CAST(CAST({sum} AS BIGINT) AS DOUBLE)"),
            };
            Ok(match name {
                "sum" => Emitted::of(format!("CAST({sum} AS BIGINT)"), StorageClass::Integer),
                "total" => Emitted::of(format!("coalesce({double}, 0.0)"), StorageClass::Real),
                _ => Emitted::of(
                    format!("{double} / {}", written.call("count", &sql)),
                    StorageClass::Real,
                ),
            })
        }
        Path::Real(sql, doubles) => {
            if !written.distinct.is_empty() || !doubles.as_deref().is_some_and(exact_in_any_order) {
                return Err(outside_function(
                    name,
                    "no rule shows every sum of the doubles is exact in any order, where SQLite's Kahan-Babuska-Neumaier sum and DuckDB's may round apart"
                        .to_owned(),
                ));
            }
            let sum = written.call("sum", &sql);
            Ok(Emitted::of(
                match name {
                    "sum" => sum,
                    "total" => format!("coalesce({sum}, 0.0)"),
                    _ => written.call("avg", &sql),
                },
                StorageClass::Real,
            ))
        }
    }
}

/// Whether the values' bound keeps the integer sum within 2^53, where DuckDB's cast of its 128-bit sum to a double is exact; beyond it the sum is cast to 64 bits first, as SQLite converts it.
fn exact_as_double(value: &Emitted, scope: &Scope) -> bool {
    value
        .bound
        .zip(row_total(scope))
        .is_some_and(|(bound, rows)| {
            u128::from(bound) * rows as u128 <= u128::from(DOUBLE_EXACT_INTEGER)
        })
}

/// Whether a partial integer sum leaves 64 bits: `None` when none can, given the rows and the values' bound or their scan order; `Some(final_fits)` when one does, `final_fits` whether the whole sum is back within 64 bits. The scan order decides only when every known value is added, neither filtered nor `distinct`.
fn integer_overflow(
    name: &str,
    value: &Emitted,
    (scope, distinct): (&Scope, bool),
) -> Result<Option<bool>, Refusal> {
    let bounded = value
        .bound
        .zip(row_total(scope))
        .is_some_and(|(bound, rows)| u128::from(bound) * rows as u128 <= i64::MAX as u128);
    if bounded {
        return Ok(None);
    }
    let integers: Option<Vec<i64>> = value.values.as_ref().and_then(|values| {
        values
            .iter()
            .flatten()
            .map(|value| match value {
                Literal::Integer(integer) => Some(*integer),
                Literal::Text(text) => match affinity_number(text) {
                    Some(Literal::Integer(integer)) => Some(integer),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    });
    let Some(integers) = integers.filter(|_| !scope.filtered && !distinct) else {
        return Err(outside_function(
            name,
            "no rule shows the partial sums stay within 64 bits".to_owned(),
        ));
    };
    let mut sum: i64 = 0;
    let mut overflowed = false;
    for integer in &integers {
        match sum.checked_add(*integer) {
            Some(next) if !overflowed => sum = next,
            _ => overflowed = true,
        }
    }
    let whole: i128 = integers.iter().map(|integer| i128::from(*integer)).sum();
    Ok(overflowed.then(|| (i128::from(i64::MIN)..=i128::from(i64::MAX)).contains(&whole)))
}

/// Whether every sum of any of `doubles`, in any order, is exact: each is a whole multiple of the smallest power of two among their lowest set bits, and their magnitudes add up to at most 2^53 of that unit, so no partial sum of any subset needs more than 53 bits. This holds whichever rows a filter keeps.
fn exact_in_any_order(doubles: &[Option<f64>]) -> bool {
    let mut parts: Vec<(u64, i32)> = Vec::new();
    for double in doubles.iter().flatten() {
        if !double.is_finite() {
            return false;
        }
        if *double != DOUBLE_ZERO {
            parts.push(dyadic(*double));
        }
    }
    let Some(unit) = parts.iter().map(|(_, exponent)| *exponent).min() else {
        return true;
    };
    let limit = 1u128 << f64::MANTISSA_DIGITS;
    let mut total: u128 = 0;
    for (odd, exponent) in parts {
        let shift = exponent - unit;
        if shift >= f64::MANTISSA_DIGITS as i32 {
            return false;
        }
        total += u128::from(odd) << shift;
        if total > limit {
            return false;
        }
    }
    true
}

/// A nonzero finite double's magnitude as an odd integer times a power of two.
fn dyadic(double: f64) -> (u64, i32) {
    let bits = double.to_bits();
    let biased = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & ((1 << 52) - 1);
    let (mantissa, exponent) = match biased {
        0 => (fraction, -1074),
        _ => (fraction | (1 << 52), biased - 1075),
    };
    let zeros = mantissa.trailing_zeros();
    (mantissa >> zeros, exponent + zeros as i32)
}

/// `min(x)` and `max(x)`: SQLite keeps the first of equal values, so of reals both zeros may not tie unless the first is +0.0.
fn extreme(
    name: &str,
    value: &Emitted,
    written: &Written,
    scope: &Scope,
) -> Result<Emitted, Refusal> {
    if value
        .collation
        .is_some_and(|collation| collation != Collation::Binary)
    {
        return Err(outside_function(
            name,
            "no rule converts an extreme of collated text".to_owned(),
        ));
    }
    let sql = match value.boolean {
        true => format!("CAST({} AS BIGINT)", value.sql),
        false => value.sql.clone(),
    };
    let call = written.call(name, &sql);
    if value.class != StorageClass::Real {
        return Ok(Emitted {
            narrow: value.narrow && !value.boolean,
            ..Emitted::of(call, value.class)
        });
    }
    match zero_signs(value) {
        Some((false, _) | (_, false)) => Ok(Emitted::of(call, StorageClass::Real)),
        Some((true, true)) if !scope.filtered && first_zero_positive(value) => {
            Ok(Emitted::of(format!("{call} + 0.0"), StorageClass::Real))
        }
        _ => Err(outside_function(
            name,
            "no rule shows which of the equal zeros SQLite keeps".to_owned(),
        )),
    }
}

/// Whether the known reals hold +0.0 and -0.0; `None` when the values are unknown.
fn zero_signs(value: &Emitted) -> Option<(bool, bool)> {
    let known = value.known()?;
    let zeros = known
        .iter()
        .filter_map(|value| match value {
            Literal::Real(real) if *real == DOUBLE_ZERO => Some(real.is_sign_negative()),
            _ => None,
        })
        .fold((false, false), |(positive, negative), sign| {
            (positive || !sign, negative || sign)
        });
    Some(zeros)
}

/// Whether the first zero among the known reals, in scan order, is +0.0.
fn first_zero_positive(value: &Emitted) -> bool {
    value.known().is_some_and(|known| {
        known
            .iter()
            .find_map(|value| match value {
                Literal::Real(real) if *real == DOUBLE_ZERO => Some(real.is_sign_positive()),
                _ => None,
            })
            .unwrap_or(true)
    })
}

/// `group_concat(x[, sep])` and `string_agg(x, sep)`: each value's text joined in scan order, or in the call's `ORDER BY` where its keys tell the rows apart; the separator a constant.
fn concatenated(
    (name, value, separator): (&str, &Emitted, Option<&Emitted>),
    call: &AggregateCall<'_>,
    written: &Written,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let separator_given = separator.is_some();
    let separator = match separator.map(single) {
        None => ",".to_owned(),
        Some(Some(Literal::Text(text))) => text.clone(),
        Some(_) => {
            return Err(outside_function(
                name,
                "no rule converts a separator other than constant text".to_owned(),
            ));
        }
    };
    if call.distinct && separator_given {
        return Err(outside_function(
            name,
            "DISTINCT with a separator, which SQLite rejects as an aggregate of more than one argument".to_owned(),
        ));
    }
    let text = text_value(value, name)?;
    let order = match call.distinct {
        true => distinct_order(name, value, call.order_by, site)?,
        false if call.order_by.is_empty() && !scanned_in_order(site.scope) => {
            return Err(outside_function(
                name,
                "no rule fixes the order SQLite joins the values in without an ORDER BY, except over one relation of literal rows".to_owned(),
            ));
        }
        false => ordered_by(name, call.order_by, site)?,
    };
    Ok(Emitted::of(
        format!(
            "string_agg({}{}, {}{order}){}",
            written.distinct,
            text.sql,
            text_sql(&separator),
            written.filter()
        ),
        StorageClass::Text,
    ))
}

/// `json_group_array(x)` and `json_group_object(label, x)`: each row's JSON text joined in scan order, or in the call's `ORDER BY` where its keys tell the rows apart, `[]` or `{}` for no rows; a row of NULL label left out, as SQLite's `jsonObjectStep` leaves it.
fn json_grouped(
    name: &str,
    args: &[Emitted],
    (call, written): (&AggregateCall<'_>, &Written),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if call.distinct {
        return Err(outside_function(
            name,
            "no rule fixes the order SQLite joins distinct values in".to_owned(),
        ));
    }
    let order = match call.order_by.is_empty() && !scanned_in_order(site.scope) {
        true => {
            return Err(outside_function(
                name,
                "no rule fixes the order SQLite joins the values in without an ORDER BY, except over one relation of literal rows".to_owned(),
            ));
        }
        false => ordered_by(name, call.order_by, site)?,
    };
    let (item, plain, empty) = match args {
        [value] => {
            let (item, plain) = json_element(name, value)?;
            (item, plain, "[]")
        }
        [label, value] => {
            let (item, plain) = json_member(name, label, value, site.log)?;
            let distinct = label.known().is_some_and(|labels| {
                labels
                    .iter()
                    .enumerate()
                    .all(|(index, label)| !labels[..index].contains(label))
            });
            (item, plain && distinct, "{}")
        }
        _ => {
            return Err(refused_function(
                name,
                format!("no rule converts {name} of {} arguments", args.len()),
            ));
        }
    };
    let (open, close) = empty.split_at(1);
    Ok(json_aggregate(
        format!(
            "coalesce('{open}' || string_agg({item}, ','{order}){} || '{close}', '{empty}')",
            written.filter()
        ),
        plain,
    ))
}

/// Whether DuckDB reads the block's rows in the order SQLite does: one row, or one relation of literal rows, which a filter keeps in order.
fn scanned_in_order(scope: &Scope) -> bool {
    scope.rows == Some(1) || (scope.literal && scope.reads.len() == 1)
}

/// The `ORDER BY` of a `DISTINCT` concatenation: only the text argument itself, which tells the distinct values apart, as SQLite joins them in first-seen order without one.
fn distinct_order(
    name: &str,
    value: &Emitted,
    order_by: &[Value],
    site: Site<'_>,
) -> Result<String, Refusal> {
    let [ordered] = order_by else {
        return Err(outside_function(
            name,
            "no rule fixes the order SQLite joins distinct values in, except an ORDER BY of the argument".to_owned(),
        ));
    };
    let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
    let key = expression(field(ordered, "this"), site)?;
    if value.class != StorageClass::Text
        || value.collation.is_some()
        || key.collation.is_some()
        || key.sql != value.sql
    {
        return Err(outside_function(
            name,
            "no rule orders distinct values by anything but the uncollated text argument"
                .to_owned(),
        ));
    }
    let direction = match field(ordered, "desc").as_bool() == Some(true) {
        true => " DESC",
        false => "",
    };
    Ok(format!(" ORDER BY {}{direction}", key.sql))
}

/// An aggregate's `ORDER BY` as DuckDB SQL, NULLs first ascending and last descending as SQLite sorts, its keys' known values telling every row apart.
fn ordered_by(name: &str, order_by: &[Value], site: Site<'_>) -> Result<String, Refusal> {
    if order_by.is_empty() {
        return Ok(String::new());
    }
    let mut items: Vec<String> = Vec::new();
    let mut keys: Vec<Option<Vec<Option<Literal>>>> = Vec::new();
    for ordered in order_by {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let key = expression(field(ordered, "this"), site)?;
        if key.collation.is_some() || key.boolean {
            return Err(outside_function(
                name,
                "no rule orders by a collated or boolean key".to_owned(),
            ));
        }
        let descending = field(ordered, "desc").as_bool() == Some(true);
        let nulls_first = field(ordered, "nulls_first")
            .as_bool()
            .unwrap_or(!descending);
        let direction = if descending { " DESC" } else { "" };
        let nulls = if nulls_first { "FIRST" } else { "LAST" };
        items.push(format!("{}{direction} NULLS {nulls}", key.sql));
        keys.push(key.values);
    }
    match row_total(site.scope).is_some_and(|rows| rows_told_apart(&keys, rows)) {
        true => Ok(format!(" ORDER BY {}", items.join(", "))),
        false => Err(outside_function(
            name,
            "no rule shows the ORDER BY keys tell every row apart, where the engines may join equal keys' values in different orders"
                .to_owned(),
        )),
    }
}

/// A percentile's fraction, a constant number divided by `scale` as `percentStep` reads it; refused outside 0 to 1, where SQLite raises.
fn fraction_of(name: &str, fraction: &Emitted, scale: f64) -> Result<f64, Refusal> {
    let number = match single(fraction) {
        Some(Literal::Integer(integer)) => *integer as f64,
        Some(Literal::Real(real)) => *real,
        _ => {
            return Err(outside_function(
                name,
                "no rule converts a fraction other than a constant number".to_owned(),
            ));
        }
    };
    let fraction = number / scale;
    match (DOUBLE_ZERO..=DOUBLE_ONE).contains(&fraction) {
        true => Ok(fraction),
        false => Err(outside_function(
            name,
            "the fraction lies outside the range SQLite accepts".to_owned(),
        )),
    }
}

/// `median`, `percentile`, `percentile_cont` and `percentile_disc`, as `percentCompute` finds them in the sorted doubles: the element at `floor(p * (n - 1))` when `discrete`, else between it and the next.
fn percentile(
    (name, value, fraction): (&str, &Emitted, f64),
    written: &Written,
    scope: &Scope,
    discrete: bool,
) -> Result<Emitted, Refusal> {
    if !written.distinct.is_empty() {
        return Err(outside_function(
            name,
            "no rule converts DISTINCT in a percentile".to_owned(),
        ));
    }
    if matches!(value.class, StorageClass::Text | StorageClass::Blob) && !value.boolean {
        let rows = written.call("count", &value.sql);
        return Ok(Emitted::of(
            format!(
                "CAST(CASE WHEN {rows} > 0 THEN error('{ARGUMENT_REJECTED}: input to {name}() is not numeric') END AS DOUBLE)"
            ),
            StorageClass::Real,
        ));
    }
    let signs = match value.class {
        StorageClass::Real => zero_signs(value).filter(|_| !infinite(value)),
        _ => Some((false, false)),
    };
    let Some((positive, negative)) = signs else {
        return Err(outside_function(
            name,
            "no rule shows the reals are known and finite, where SQLite raises for an infinity"
                .to_owned(),
        ));
    };
    let double = match (value.class, value.boolean) {
        (StorageClass::Real, false) => value.sql.clone(),
        _ => format!("CAST({} AS DOUBLE)", value.sql),
    };
    let fraction_sql = real_sql(fraction);
    if discrete {
        let normalized = positive
            && negative
            && !scope.filtered
            && sorted_element(value, fraction) == Some(false);
        if positive && negative && !normalized {
            return Err(outside_function(
                name,
                "no rule shows SQLite's sort puts +0.0 at the index among equal zeros".to_owned(),
            ));
        }
        let kept = match &written.condition {
            None => format!(" FILTER (WHERE {double} IS NOT NULL)"),
            Some(condition) => format!(" FILTER (WHERE ({condition}) AND {double} IS NOT NULL)"),
        };
        let sorted = format!("list_sort(list({double}){kept})");
        let rows = written.call("count", &double);
        let element = format!("{sorted}[CAST(floor(({rows} - 1) * {fraction_sql}) AS BIGINT) + 1]");
        return Ok(Emitted::of(
            match normalized {
                true => format!("{element} + 0.0"),
                false => element,
            },
            StorageClass::Real,
        ));
    }
    let call = match name {
        "median" => written.call("median", &double),
        _ => format!(
            "quantile_cont({double}, {fraction_sql}){}",
            written.filter()
        ),
    };
    Ok(Emitted::of(
        match negative {
            true => format!("{call} + 0.0"),
            false => call,
        },
        StorageClass::Real,
    ))
}

/// Whether a known real is infinite.
fn infinite(value: &Emitted) -> bool {
    value.known().is_some_and(|known| {
        known
            .iter()
            .any(|value| matches!(value, Literal::Real(real) if real.is_infinite()))
    })
}

/// Whether the select block aggregates its rows into one, its aggregates only where SQLite reads them: the select list, none inside another, no input column outside them, and no window, `ORDER BY` or `LIMIT` beside them.
pub(crate) fn aggregates_rows(select: &Payload) -> Result<bool, Refusal> {
    let condition = field(select, "where_clause");
    if holds_aggregate(condition) || holds_window(condition) {
        return Err(refused_clause(
            "where",
            "an aggregate or window in WHERE, which SQLite rejects".to_owned(),
        ));
    }
    let items = field(select, "expressions");
    if !holds_aggregate(items) {
        return match holds_aggregate(field(select, "order_by")) {
            true => Err(refused_clause(
                "order_by",
                "an aggregate in ORDER BY of a select that does not aggregate, which SQLite rejects"
                    .to_owned(),
            )),
            false => Ok(false),
        };
    }
    let beside = ["order_by", "limit", "offset"]
        .into_iter()
        .find(|clause| select.get(*clause).is_some_and(|value| !value.is_null()));
    if let Some(clause) = beside {
        return Err(refused_clause(
            clause,
            format!("no rule converts {clause} beside an aggregate"),
        ));
    }
    match outside_aggregates(items) {
        Some(reason) => Err(refused("select", reason.to_owned())),
        None => Ok(true),
    }
}

/// Whether `node` is a call of an aggregate, and its argument nodes.
fn aggregate_args(node: &Value) -> Option<&[Value]> {
    let (kind, payload) = node_kind(node)?;
    let call = payload.as_object()?;
    let args = list(call, "args");
    let name = field(call, "name").as_str()?.to_ascii_lowercase();
    match kind {
        "aggregate_function" | "function" if is_aggregate(&name, args.len()) => Some(args),
        _ => None,
    }
}

/// Whether `value` holds an aggregate call outside any window.
pub(crate) fn holds_aggregate(value: &Value) -> bool {
    if aggregate_args(value).is_some() {
        return true;
    }
    match (node_kind(value), value) {
        (Some((WINDOW_KIND | "subquery" | "exists", _)), _) => false,
        (_, Value::Object(fields)) => outer_fields(fields).any(holds_aggregate),
        (_, Value::Array(items)) => items.iter().any(holds_aggregate),
        _ => false,
    }
}

/// Why `value`, in an aggregating select list, reads its rows otherwise than through one aggregate: an input column outside the aggregates, an aggregate in another, or a window.
fn outside_aggregates(value: &Value) -> Option<&'static str> {
    if let Some(args) = aggregate_args(value) {
        return args
            .iter()
            .any(holds_aggregate)
            .then_some("an aggregate inside another, which SQLite rejects");
    }
    match (node_kind(value), value) {
        (Some((WINDOW_KIND, _)), _) => Some("no rule converts a window beside an aggregate"),
        (Some((COLUMN_KIND, _)), _) => Some(
            "no rule converts an input column beside an aggregate, of which SQLite returns an arbitrary row's value",
        ),
        (Some(("subquery" | "exists", _)), _) => None,
        (_, Value::Object(fields)) => outer_fields(fields).find_map(outside_aggregates),
        (_, Value::Array(items)) => items.iter().find_map(outside_aggregates),
        _ => None,
    }
}

/// Whether `value` holds a window call.
pub(crate) fn holds_window(value: &Value) -> bool {
    match value {
        Value::Object(_)
            if node_kind(value).is_some_and(|(kind, _)| matches!(kind, "subquery" | "exists")) =>
        {
            false
        }
        Value::Object(fields) => {
            node_kind(value).is_some_and(|(kind, _)| kind == WINDOW_KIND)
                || outer_fields(fields).any(holds_window)
        }
        Value::Array(items) => items.iter().any(holds_window),
        _ => false,
    }
}

/// Whether the element `percentile_disc` takes is -0.0, after `percentStep` stores the known values in scan order and `percentSort` runs only when a value fell below the last one; `None` when the values are unknown.
fn sorted_element(value: &Emitted, fraction: f64) -> Option<bool> {
    let mut doubles: Vec<f64> = value
        .known()?
        .iter()
        .filter_map(|value| match value {
            Literal::Real(real) => Some(*real),
            Literal::Integer(integer) => Some(*integer as f64),
            _ => None,
        })
        .collect();
    if doubles.is_empty() {
        return None;
    }
    if doubles.windows(2).any(|pair| pair[1] < pair[0]) {
        percent_sort(&mut doubles);
    }
    let index = (fraction * (doubles.len() - 1) as f64) as usize;
    doubles
        .get(index)
        .map(|element| *element == DOUBLE_ZERO && element.is_sign_negative())
}

/// SQLite's `percentSort`: a quicksort whose order of equal values, such as the two zeros, this follows step for step.
fn percent_sort(doubles: &mut [f64]) {
    let mut rest = doubles;
    while rest.len() >= SORT_PAIR {
        let n = rest.len();
        if rest[0] > rest[n - 1] {
            rest.swap(0, n - 1);
        }
        if n == SORT_PAIR {
            return;
        }
        let mut greater = n - 1;
        let middle = n / 2;
        if rest[0] > rest[middle] {
            rest.swap(0, middle);
        } else if rest[middle] > rest[greater] {
            rest.swap(middle, greater);
        }
        if n == SORT_TRIPLE {
            return;
        }
        let pivot = rest[middle];
        let (mut less, mut index) = (1, 1);
        while index < greater {
            match rest[index] {
                value if value < pivot => {
                    rest.swap(index, less);
                    less += 1;
                    index += 1;
                }
                value if value > pivot => {
                    greater -= 1;
                    while greater > index && rest[greater] > pivot {
                        greater -= 1;
                    }
                    rest.swap(index, greater);
                }
                _ => index += 1,
            }
        }
        let (low, high) = rest.split_at_mut(greater);
        match less > n / 2 {
            true => {
                if high.len() >= SORT_PAIR {
                    percent_sort(high);
                }
                rest = &mut low[..less];
            }
            false => {
                if less >= SORT_PAIR {
                    percent_sort(&mut low[..less]);
                }
                rest = high;
            }
        }
    }
}

/// A node's fields but an `IN` subquery's query, whose aggregates and windows are its own.
fn outer_fields(fields: &Payload) -> impl Iterator<Item = &Value> {
    fields
        .iter()
        .filter(|(name, _)| name.as_str() != IN_QUERY_FIELD)
        .map(|(_, value)| value)
}

/// A window's `OVER` clause as DuckDB SQL, and whether its partition and order keys' known values tell every row apart.
struct Over {
    sql: String,
    told_apart: bool,
    /// Whether the frame is the default or `RANGE` from the partition's start to the current row, which includes every peer.
    peers: bool,
}

/// A `window_function` node: `name(args) OVER (...)`.
pub(crate) fn window(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let call = understood(payload, "window_function", &["this", "over"])?;
    let _rule = site.log.rule(WINDOW_RULE);
    let Some((kind @ ("function" | "aggregate_function"), function)) =
        node_kind(field(call, "this"))
    else {
        return Err(refused(
            "window_function",
            "no rule converts this window call".to_owned(),
        ));
    };
    let function = understood(
        function,
        kind,
        &["name", "args", "set_quantifier", "no_parens"],
    )?;
    let name = field(function, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let args = list(function, "args");
    let over = over(field(call, "over"), site)?;
    let tie_safe = TIE_SAFE_WINDOWS.contains(&name.as_str())
        || (is_aggregate(&name, args.len()) && over.peers);
    if !tie_safe && !over.told_apart {
        return Err(outside_function(
            &name,
            "no rule shows the window's keys tell every row apart, where the engines may order equal keys' rows differently"
                .to_owned(),
        ));
    }
    if is_aggregate(&name, args.len()) {
        return aggregate(
            AggregateCall {
                args,
                distinct: false,
                filter: None,
                order_by: &[],
                over: over.sql,
                name,
            },
            site,
        );
    }
    let args: Vec<Emitted> = args
        .iter()
        .map(|arg| expression(arg, site))
        .collect::<Result<_, _>>()?;
    let (written, class, narrow) = function_call(&name, &args)?;
    Ok(Emitted {
        narrow,
        ..Emitted::of(format!("{written}{}", over.sql), class)
    })
}

/// A ranking or value function's DuckDB call, its storage class, and whether its integers may be narrower than BIGINT.
fn function_call(name: &str, args: &[Emitted]) -> Result<(String, StorageClass, bool), Refusal> {
    match (name, args) {
        ("row_number" | "rank" | "dense_rank", []) => {
            Ok((format!("{name}()"), StorageClass::Integer, false))
        }
        ("percent_rank" | "cume_dist", []) => Ok((format!("{name}()"), StorageClass::Real, false)),
        ("ntile", [count]) => Ok((
            format!("ntile({})", positive(name, count)?),
            StorageClass::Integer,
            false,
        )),
        ("first_value" | "last_value", [value]) => {
            Ok((format!("{name}({})", value.sql), value.class, value.narrow))
        }
        ("nth_value", [value, index]) => Ok((
            format!("nth_value({}, {})", value.sql, positive(name, index)?),
            value.class,
            value.narrow,
        )),
        ("lag" | "lead", [value, rest @ ..]) if rest.len() <= OFFSET_ARGUMENTS => {
            let mut written = vec![value.sql.clone()];
            if let Some(offset) = rest.first() {
                written.push(offset_of(name, offset)?.to_string());
            }
            let class = match rest.get(1) {
                Some(default) => {
                    written.push(default.sql.clone());
                    one_class(&[value, default], name)?
                }
                None => value.class,
            };
            Ok((
                format!("{name}({})", written.join(", ")),
                class,
                value.narrow || rest.get(1).is_some_and(|default| default.narrow),
            ))
        }
        _ => Err(refused_function(
            name,
            format!(
                "no rule converts the window function {name} of {} arguments",
                args.len()
            ),
        )),
    }
}

/// A constant integer argument SQLite requires to be positive, such as `ntile`'s count.
fn positive(name: &str, value: &Emitted) -> Result<i64, Refusal> {
    match single(value) {
        Some(Literal::Integer(integer)) if *integer > 0 => Ok(*integer),
        _ => Err(outside_function(
            name,
            "no rule converts an argument other than a positive integer constant, which SQLite requires"
                .to_owned(),
        )),
    }
}

/// `lag` and `lead`'s offset: a non-negative integer constant.
fn offset_of(name: &str, value: &Emitted) -> Result<i64, Refusal> {
    match single(value) {
        Some(Literal::Integer(integer)) if *integer >= 0 => Ok(*integer),
        _ => Err(outside_function(
            name,
            "no rule converts an offset other than a non-negative integer constant".to_owned(),
        )),
    }
}

/// The `OVER` clause: partition keys compared alike in both engines, order keys with NULLs first ascending as SQLite sorts, and the frame.
fn over(node: &Value, site: Site<'_>) -> Result<Over, Refusal> {
    let over = understood(node, "over", &["partition_by", "order_by", "frame"])?;
    let mut parts: Vec<String> = Vec::new();
    let mut keys: Vec<Option<Vec<Option<Literal>>>> = Vec::new();
    let mut partition: Vec<String> = Vec::new();
    for key in list(over, "partition_by") {
        let key = expression(key, site)?;
        if !compares_exactly(&key) {
            return Err(refused(
                "over",
                "no rule partitions by a real or collated key, whose equal values the engines may group differently"
                    .to_owned(),
            ));
        }
        partition.push(key.sql.clone());
        keys.push(key.values);
    }
    if !partition.is_empty() {
        parts.push(format!("PARTITION BY {}", partition.join(", ")));
    }
    let mut ordered: Vec<String> = Vec::new();
    for item in list(over, "order_by") {
        let item = understood(item, "ordered", &["this", "desc", "nulls_first"])?;
        let key = expression(field(item, "this"), site)?;
        if key.collation.is_some() {
            return Err(refused(
                "over",
                "no rule orders a window by a collated key".to_owned(),
            ));
        }
        let descending = field(item, "desc").as_bool() == Some(true);
        let nulls_first = field(item, "nulls_first").as_bool().unwrap_or(!descending);
        let direction = if descending { " DESC" } else { "" };
        let nulls = if nulls_first { "FIRST" } else { "LAST" };
        ordered.push(format!("{}{direction} NULLS {nulls}", key.sql));
        keys.push(key.values);
    }
    if !ordered.is_empty() {
        parts.push(format!("ORDER BY {}", ordered.join(", ")));
    }
    let (frame, peers) = frame(field(over, "frame"))?;
    parts.extend(frame);
    let known: Vec<Option<Vec<Option<Literal>>>> =
        keys.into_iter().filter(Option::is_some).collect();
    let told_apart = !known.is_empty()
        && row_total(site.scope).is_some_and(|rows| rows_told_apart(&known, rows));
    Ok(Over {
        sql: format!(" OVER ({})", parts.join(" ")),
        told_apart,
        peers,
    })
}

/// A frame as DuckDB SQL, `None` for the default, and whether it takes every peer of the current row: `ROWS` with constant offsets, or `RANGE` between the partition's ends and the current row.
fn frame(node: &Value) -> Result<(Option<String>, bool), Refusal> {
    let Some(frame) = node.as_object() else {
        return Ok((None, true));
    };
    let kind = field(frame, "kind").as_str().unwrap_or_default();
    let bound = |name: &str| -> Result<String, Refusal> {
        match field(frame, name) {
            Value::String(bound) => match bound.as_str() {
                "UnboundedPreceding" => Ok("UNBOUNDED PRECEDING".to_owned()),
                "UnboundedFollowing" => Ok("UNBOUNDED FOLLOWING".to_owned()),
                "CurrentRow" => Ok("CURRENT ROW".to_owned()),
                other => Err(refused(
                    "frame",
                    format!("no rule converts the frame bound {other}"),
                )),
            },
            Value::Object(offset) if matches!(kind, "Rows") => {
                let (direction, value) = offset.iter().next().ok_or_else(|| {
                    refused("frame", "the frame bound names no offset".to_owned())
                })?;
                let rows = match node_kind(value) {
                    Some(("literal", literal)) => match literal_value(literal, false)? {
                        Some(Literal::Integer(rows)) if rows >= 0 => Some(rows),
                        _ => None,
                    },
                    _ => None,
                };
                match (rows, direction.as_str()) {
                    (Some(rows), "Preceding") => Ok(format!("{rows} PRECEDING")),
                    (Some(rows), "Following") => Ok(format!("{rows} FOLLOWING")),
                    _ => Err(refused(
                        "frame",
                        "no rule converts a frame offset other than a non-negative integer constant"
                            .to_owned(),
                    )),
                }
            }
            _ => Err(refused(
                "frame",
                "no rule converts this frame bound".to_owned(),
            )),
        }
    };
    if !field(frame, "exclude").is_null() || !matches!(kind, "Rows" | "Range") {
        return Err(refused(
            "frame",
            "no rule converts a GROUPS frame or EXCLUDE".to_owned(),
        ));
    }
    let start = bound("start")?;
    let end = match field(frame, "end") {
        Value::Null => "CURRENT ROW".to_owned(),
        _ => bound("end")?,
    };
    let keyword = kind.to_ascii_uppercase();
    let peers = matches!(
        (
            kind,
            field(frame, "start").as_str(),
            field(frame, "end").as_str()
        ),
        (
            "Range",
            Some("UnboundedPreceding"),
            Some("CurrentRow") | None
        )
    );
    Ok((Some(format!("{keyword} BETWEEN {start} AND {end}")), peers))
}
