//! DuckDB's window functions, written as BigQuery's: ranking, navigation and value functions and aggregates over `OVER (...)`, a named window written out in place.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::aggregates::{is_aggregate, windowed};
use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::step_calls::step_call;
use crate::duckdb::conversion::_helpers::expressions::strings::known_integer;
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::queries::query::{grouping_key, ordering};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, outside_function, refused, refused_function,
    understood,
};
use crate::duckdb::conversion::constants::{CURRENT_ROW_BOUND, WINDOW_RULE};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};
use sqlbabel_blocks::steps::constants::STEP_CALL;

/// The aggregates BigQuery computes over a window as DuckDB does.
const WINDOWED_AGGREGATES: &[&str] = &[
    "count", "countif", "count_if", "min", "max", "sum", "bit_and", "bit_or", "bit_xor",
    "bool_and", "bool_or", "avg", "mean",
];

/// A navigation or value function's call: its name, its converted arguments and its IGNORE or RESPECT NULLS.
struct Call<'a> {
    name: &'a str,
    args: &'a [Emitted],
    ignore_nulls: Option<bool>,
}

/// A window's parts as BigQuery SQL, with the ORDER BY keys it orders by.
struct Window {
    partition: Vec<String>,
    order: String,
    keys: Vec<Emitted>,
    frame: Option<Frame>,
}

/// A window frame as BigQuery SQL, whether it counts rows, which ties among the ORDER BY keys can change, and whether its order leaves where NULLs sort to BigQuery: a RANGE offset over a key that may be NULL, which BigQuery orders only with NULLs first ascending and last descending.
struct Frame {
    sql: String,
    rows: bool,
    nulls_anywhere: bool,
}

impl Window {
    /// `OVER (...)`, with `frame` in place of the window's own when given.
    fn over(&self, frame: Option<&str>) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.partition.is_empty() {
            parts.push(format!("PARTITION BY {}", self.partition.join(", ")));
        }
        if !self.order.is_empty() {
            parts.push(format!("ORDER BY {}", self.order));
        }
        if let Some(frame) = frame.or(self.frame.as_ref().map(|frame| frame.sql.as_str())) {
            parts.push(frame.to_owned());
        }
        format!("OVER ({})", parts.join(" "))
    }
}

/// A window function: `f(...) OVER (...)`.
pub(crate) fn window(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "window_function", &["this", "over"])?;
    if !site.aggregates {
        return Err(refused(
            "window_function",
            "a window function computes only in a select list, QUALIFY or ORDER BY".to_owned(),
        ));
    }
    let _rule = site.log.rule(WINDOW_RULE);
    let inner = Site {
        aggregates: false,
        outputs: false,
        ..site
    };
    let window = over(field(node, "over"), inner)?;
    let this = field(node, "this");
    let (kind, call) = match node_kind(this) {
        Some((kind @ ("function" | "aggregate_function"), call)) => (kind, call),
        _ => {
            return Err(refused(
                "window_function",
                "no rule converts a window over something other than a call".to_owned(),
            ));
        }
    };
    let name = call
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if is_aggregate(&name) {
        return windowed_aggregate(&name, (kind, call), &window, site);
    }
    if name == STEP_CALL && site.options.steps {
        if !window.order.is_empty() || window.frame.is_some() {
            return Err(outside_function(
                &name,
                "an aggregate step takes a window of partitions only".to_owned(),
            ));
        }
        let call = understood(call, kind, &["name", "args", "set_quantifier"])?;
        return step_call(
            list(call, "args"),
            Some(&format!(" {}", window.over(None))),
            inner,
        );
    }
    let call = understood(
        call,
        kind,
        &["name", "args", "set_quantifier", "ignore_nulls"],
    )?;
    let ignore_nulls = field(call, "ignore_nulls").as_bool();
    let args: Vec<Emitted> = list(call, "args")
        .iter()
        .map(|arg| expression(arg, inner))
        .collect::<Result<_, _>>()?;
    if ignore_nulls.is_some()
        && !matches!(
            name.as_str(),
            "lag" | "lead" | "first_value" | "last_value" | "nth_value"
        )
    {
        return Err(refused_function(
            &name,
            "IGNORE NULLS and RESPECT NULLS apply only to navigation and value functions"
                .to_owned(),
        ));
    }
    let call = Call {
        name: &name,
        args: &args,
        ignore_nulls,
    };
    match name.as_str() {
        "rank" | "dense_rank" | "percent_rank" | "cume_dist" => ranked(&name, &args, &window),
        "row_number" | "ntile" => numbered(&name, &args, &window, site),
        "lag" | "lead" => shifted(&call, &window, site),
        "first_value" | "last_value" | "nth_value" => valued(&call, &window, site),
        "fill" => fill(&args, &window, site),
        _ => Err(refused_function(
            &name,
            format!("no rule converts {name} over a window"),
        )),
    }
}

/// Power-of-two spans and 30 value bits by 21 distance bits keep both products and their sum exact.
fn fill(args: &[Emitted], window: &Window, site: Site<'_>) -> Result<Emitted, Refusal> {
    let ([x], [key]) = (args, window.keys.as_slice()) else {
        return Err(refused_function(
            "fill",
            "fill needs one value and one order key".to_owned(),
        ));
    };
    if !ordered_without_ties(window, site) {
        return Err(tied("fill"));
    }
    if window.frame.is_some()
        || !matches!(key.data_type, DuckdbType::INTEGER | DuckdbType::BIGINT)
        || !matches!(x.data_type, DuckdbType::BIGINT | DuckdbType::Double)
    {
        return Err(outside_function(
            "fill",
            "fill needs a BIGINT or DOUBLE value and an integer order key without a frame"
                .to_owned(),
        ));
    }
    let partition = if window.partition.is_empty() {
        String::new()
    } else {
        format!("PARTITION BY {} ", window.partition.join(", "))
    };
    let k = &key.sql;
    let v = x.operand();
    let point = format!("IF({v} IS NULL, NULL, STRUCT({k} AS i, {v} AS y))");
    let neighbour = |n, direction| {
        format!(
            "NTH_VALUE({point}, {n} IGNORE NULLS) OVER ({partition}ORDER BY {k} {direction} ROWS BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING)"
        )
    };
    let result = match x.data_type {
        DuckdbType::BIGINT => {
            "IF(d BETWEEN 0 AND 1, CAST(TRUNC(a.y * (1 - d) + b.y * d) AS INT64), LEAST(a.y, b.y) + CAST(ROUND(CAST(ABS(a.y - b.y) * IF(a.y <= b.y, d, 1 - d) AS BIGNUMERIC), 0, 'ROUND_HALF_EVEN') AS INT64))"
        }
        _ => "a.y * (1 - d) + b.y * d",
    };
    site.log.divergence("neighbour_raise", "fill");
    let sql = format!("WITH(points AS STRUCT({k} AS i, {v} AS y, {} AS prev, {} AS following_point, {} AS second_prev, {} AS second_next),
        a AS IFNULL(points.prev, points.second_next), b AS IFNULL(points.following_point, points.second_prev),
        COALESCE(points.y, CASE WHEN a IS NULL OR b IS NULL THEN COALESCE(a.y, b.y)
        WHEN LEAST(points.i, a.i, b.i) >= -1000000 AND GREATEST(points.i, a.i, b.i) <= 1000000
        AND a.y BETWEEN -500000 AND 500000 AND b.y BETWEEN -500000 AND 500000 THEN
        WITH(span AS ABS(b.i - a.i), d AS SAFE_DIVIDE(points.i - a.i, b.i - a.i),
        IF((span & (span - 1)) = 0 AND TRUNC(a.y * 1024) = a.y * 1024 AND TRUNC(b.y * 1024) = b.y * 1024,
        {result}, ERROR('Interpolation outside exact range')))
        ELSE ERROR('Interpolation outside exact range') END))", neighbour(1,"DESC"),neighbour(1,"ASC"),neighbour(2,"DESC"),neighbour(2,"ASC"));
    Ok(computed(sql, x.data_type, true))
}

/// The window `OVER` names or spells: its partition, order and frame, a named window read from the query's `WINDOW` clause.
fn over(payload: &Value, site: Site<'_>) -> Result<Window, Refusal> {
    let spec = understood(
        payload,
        "over",
        &["window_name", "partition_by", "order_by", "frame", "alias"],
    )?;
    let spec = match field(spec, "window_name") {
        Value::Null => spec,
        name => {
            let name = identifier(name)?;
            if !(list(spec, "partition_by").is_empty()
                && list(spec, "order_by").is_empty()
                && field(spec, "frame").is_null())
            {
                return Err(refused(
                    "over",
                    format!("no rule extends the window `{name}` with more clauses"),
                ));
            }
            let named = site
                .scope
                .windows
                .iter()
                .find(|(other, _)| other.eq_ignore_ascii_case(&name))
                .map(|(_, spec)| spec)
                .ok_or_else(|| refused("over", format!("the query defines no window `{name}`")))?;
            understood(named, "over", &["partition_by", "order_by", "frame"])?
        }
    };
    let partition: Vec<String> = list(spec, "partition_by")
        .iter()
        .map(|key| partitioned(key, site))
        .collect::<Result<_, _>>()?;
    let (mut order, keys) = ordering(list(spec, "order_by"), site)?;
    let frame = match field(spec, "frame") {
        Value::Null => None,
        frame => Some(framed(frame, &keys, site)?),
    };
    if frame.as_ref().is_some_and(|frame| frame.nulls_anywhere) {
        order = order
            .trim_end_matches(" NULLS LAST")
            .trim_end_matches(" NULLS FIRST")
            .to_owned();
    }
    Ok(Window {
        partition,
        order,
        keys,
        frame,
    })
}

/// A `PARTITION BY` key, which BigQuery partitions as DuckDB does unless it is a DOUBLE.
fn partitioned(key: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let key = grouping_key(expression(key, site)?)?;
    Ok(key.sql)
}

/// A frame: `ROWS` or `RANGE` between two bounds; BigQuery has no `GROUPS` frame and no `EXCLUDE`.
fn framed(payload: &Value, keys: &[Emitted], site: Site<'_>) -> Result<Frame, Refusal> {
    let frame = understood(
        payload,
        "frame",
        &[
            "kind",
            "start",
            "end",
            "exclude",
            "kind_text",
            "start_side_text",
            "end_side_text",
        ],
    )?;
    let rows = match field(frame, "kind").as_str() {
        Some("Rows") => true,
        Some("Range") => false,
        _ => {
            return Err(refused(
                "frame",
                "BigQuery's window frames count only ROWS or a RANGE of values".to_owned(),
            ));
        }
    };
    let (start_bound, end_bound) = (field(frame, "start"), field(frame, "end"));
    let end_current = end_bound.is_null() || end_bound.as_str() == Some(CURRENT_ROW_BOUND);
    let (start, end) = match field(frame, "exclude").as_str() {
        None | Some("NoOthers") => (bound(start_bound)?, end_sql(end_bound)?),
        Some("CurrentRow")
            if rows
                && start_bound.as_str() == Some(CURRENT_ROW_BOUND)
                && beyond(end_bound, ("UnboundedFollowing", "Following"))? =>
        {
            ("1 FOLLOWING".to_owned(), bound(end_bound)?)
        }
        Some("CurrentRow")
            if rows && end_current && beyond(start_bound, ("UnboundedPreceding", "Preceding"))? =>
        {
            (bound(start_bound)?, "1 PRECEDING".to_owned())
        }
        Some(_) => {
            return Err(refused(
                "frame",
                "BigQuery's window frames have no EXCLUDE; a ROWS frame that starts or ends at the current row and reaches past it excludes the current row by starting or ending one row away, and no rule converts another".to_owned(),
            ));
        }
    };
    let offset = |bound: &Value| bound.get("Preceding").or(bound.get("Following")).is_some();
    let nulls_anywhere =
        match !rows && (offset(field(frame, "start")) || offset(field(frame, "end"))) {
            true => ranged(keys, (field(frame, "start"), field(frame, "end")), site)?,
            false => false,
        };
    let kind = match rows {
        true => "ROWS",
        false => "RANGE",
    };
    Ok(Frame {
        sql: format!("{kind} BETWEEN {start} AND {end}"),
        rows,
        nulls_anywhere,
    })
}

/// A frame's end: the current row where it has none, else its bound.
fn end_sql(payload: &Value) -> Result<String, Refusal> {
    match payload {
        Value::Null => Ok("CURRENT ROW".to_owned()),
        end => bound(end),
    }
}

/// Whether frame bound `payload` lies at least one row past the current row on one side: `unbounded` on that side, or a count of one or more rows `side` it.
fn beyond(payload: &Value, (unbounded, side): (&str, &str)) -> Result<bool, Refusal> {
    match payload {
        Value::String(text) => Ok(text.as_str() == unbounded),
        Value::Object(map) if map.len() == 1 => match map.get(side) {
            Some(offset) => Ok(count(offset)? >= 1),
            None => Ok(false),
        },
        _ => Ok(false),
    }
}

/// A frame bound: unbounded, the current row, or a known count of rows or values before or after it.
fn bound(payload: &Value) -> Result<String, Refusal> {
    match payload {
        Value::String(text) => match text.as_str() {
            "CurrentRow" => Ok("CURRENT ROW".to_owned()),
            "UnboundedPreceding" => Ok("UNBOUNDED PRECEDING".to_owned()),
            "UnboundedFollowing" => Ok("UNBOUNDED FOLLOWING".to_owned()),
            _ => Err(refused(
                "frame",
                format!("no rule converts the frame bound {text}"),
            )),
        },
        Value::Object(map) => match map
            .iter()
            .next()
            .map(|(side, offset)| (side.as_str(), offset))
        {
            Some((side @ ("Preceding" | "Following"), offset)) if map.len() == 1 => {
                let words = match side {
                    "Preceding" => "PRECEDING",
                    _ => "FOLLOWING",
                };
                Ok(format!("{} {words}", count(offset)?))
            }
            _ => Err(refused(
                "frame",
                "no rule converts this frame bound".to_owned(),
            )),
        },
        _ => Err(refused(
            "frame",
            "no rule converts this frame bound".to_owned(),
        )),
    }
}

/// A frame offset written as a whole number, the only one BigQuery takes as DuckDB does.
fn count(offset: &Value) -> Result<u64, Refusal> {
    let literal = match node_kind(offset) {
        Some(("literal", literal)) => understood(literal, "literal", &["value", "literal_type"])?,
        _ => {
            return Err(refused(
                "frame",
                "no rule converts a frame offset other than a whole number".to_owned(),
            ));
        }
    };
    let value = field(literal, "value").as_str().unwrap_or_default();
    match (
        field(literal, "literal_type").as_str(),
        value.parse::<u64>(),
    ) {
        (Some("number"), Ok(count)) => Ok(count),
        _ => Err(refused(
            "frame",
            format!("no rule converts the frame offset {value}, which is not a whole number"),
        )),
    }
}

/// A `RANGE` frame with an offset orders by one integer key, as both engines measure the range on it. A row's range never reaches a NULL key and a NULL row's frame is its NULL peers, so where NULLs sort changes no frame unless a bound is UNBOUNDED; a key that may be NULL is refused there, and otherwise its order is left to BigQuery, which returns whether it is.
fn ranged(
    keys: &[Emitted],
    (start, end): (&Value, &Value),
    site: Site<'_>,
) -> Result<bool, Refusal> {
    let [key] = keys else {
        return Err(refused(
            "frame",
            "a RANGE frame with an offset orders by exactly one key".to_owned(),
        ));
    };
    let never_null = site
        .scope
        .never_null
        .iter()
        .any(|name| site.scope.column_sql(name) == key.sql);
    if key.data_type.integer_range().is_none() {
        return Err(outside(
            "frame",
            "no rule converts a RANGE offset over a key other than an integer".to_owned(),
        ));
    }
    let unbounded = |bound: &Value| {
        bound
            .as_str()
            .is_some_and(|bound| bound.starts_with("Unbounded"))
    };
    if !never_null && (unbounded(start) || unbounded(end)) {
        return Err(outside(
            "frame",
            "no rule converts a RANGE offset with an UNBOUNDED side over a key that may be NULL: BigQuery sorts NULLs first in such a frame, where DuckDB sorts them last".to_owned(),
        ));
    }
    Ok(!never_null)
}

/// Whether the window orders its rows with no ties: one of its keys is a column whose values are distinct.
fn ordered_without_ties(window: &Window, site: Site<'_>) -> bool {
    window.keys.iter().any(|key| distinct_column(key, site))
}

/// Whether `key` reads a column whose values are distinct.
fn distinct_column(key: &Emitted, site: Site<'_>) -> bool {
    site.scope
        .distinct
        .iter()
        .any(|column| site.scope.column_sql(column) == key.sql)
}

/// A refusal of `name` where ties among the window's rows would change its result.
fn tied(name: &str) -> Refusal {
    refused_function(
        name,
        "the window's ORDER BY leaves ties whose order DuckDB takes from how rows arrive; order by a column of distinct values".to_owned(),
    )
}

/// `rank`, `dense_rank`, `percent_rank` and `cume_dist`, which give tied rows one value; BigQuery needs an ORDER BY and takes no frame.
fn ranked(name: &str, args: &[Emitted], window: &Window) -> Result<Emitted, Refusal> {
    if !args.is_empty() {
        return Err(arity(name, args.len()));
    }
    if window.keys.is_empty() || window.frame.is_some() {
        return Err(refused_function(
            name,
            "no rule converts a ranking without ORDER BY or with a frame".to_owned(),
        ));
    }
    let data_type = match name {
        "percent_rank" | "cume_dist" => DuckdbType::Double,
        _ => DuckdbType::BIGINT,
    };
    let sql = format!("{}() {}", name.to_ascii_uppercase(), window.over(None));
    Ok(computed(sql, data_type, true))
}

/// `row_number()` and `ntile(n)`, which number rows in their order, so ties must not be possible.
fn numbered(
    name: &str,
    args: &[Emitted],
    window: &Window,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if window.frame.is_some() {
        return Err(refused_function(
            name,
            "BigQuery takes no frame here".to_owned(),
        ));
    }
    if !ordered_without_ties(window, site) {
        return Err(tied(name));
    }
    let sql = match (name, args) {
        ("row_number", []) => "ROW_NUMBER()".to_owned(),
        ("ntile", [buckets]) => match known_integer(buckets) {
            Some(buckets) if buckets > 0 && buckets <= i128::from(i64::MAX) => {
                format!("NTILE({buckets})")
            }
            _ => {
                return Err(refused_function(
                    name,
                    "no rule converts ntile of a count other than a known positive integer"
                        .to_owned(),
                ));
            }
        },
        _ => return Err(arity(name, args.len())),
    };
    Ok(computed(
        format!("{sql} {}", window.over(None)),
        DuckdbType::BIGINT,
        true,
    ))
}

/// `lag(x[, offset[, default]])` and `lead`: the value `offset` rows away in the window's order, else `default`. With IGNORE NULLS, which BigQuery's LAG and LEAD lack, an offset of one reads the last non-NULL value before the row, or the first after it.
fn shifted(call: &Call<'_>, window: &Window, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (name, args) = (call.name, call.args);
    let ignore_nulls = call.ignore_nulls == Some(true);
    if window.frame.is_some() {
        return Err(refused_function(
            name,
            "BigQuery takes no frame here".to_owned(),
        ));
    }
    if !ordered_without_ties(window, site) {
        return Err(tied(name));
    }
    let (x, offset, default) = match args {
        [x] => (x, 1, None),
        [x, offset] => (x, step(name, offset)?, None),
        [x, offset, default] => (x, step(name, offset)?, Some(fallback(name, x, default)?)),
        _ => return Err(arity(name, args.len())),
    };
    let sql = match (ignore_nulls, offset) {
        (false, _) => {
            let mut arguments = vec![x.sql.clone()];
            if offset != 1 || default.is_some() {
                arguments.push(offset.to_string());
            }
            arguments.extend(default.clone());
            format!(
                "{}({}) {}",
                name.to_ascii_uppercase(),
                arguments.join(", "),
                window.over(None)
            )
        }
        (true, 1) => {
            let (value, frame) = match name {
                "lag" => (
                    "LAST_VALUE",
                    "ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING",
                ),
                _ => (
                    "FIRST_VALUE",
                    "ROWS BETWEEN 1 FOLLOWING AND UNBOUNDED FOLLOWING",
                ),
            };
            let read = format!(
                "{value}({} IGNORE NULLS) {}",
                x.sql,
                window.over(Some(frame))
            );
            match &default {
                None => read,
                Some(default) => format!("IFNULL({read}, {default})"),
            }
        }
        (true, _) => {
            return Err(refused_function(
                name,
                "no rule converts IGNORE NULLS with an offset other than one".to_owned(),
            ));
        }
    };
    Ok(computed(
        sql,
        x.data_type,
        !ignore_nulls || default.is_none(),
    ))
}

/// A known offset of zero or more rows.
fn step(name: &str, offset: &Emitted) -> Result<i128, Refusal> {
    match known_integer(offset) {
        Some(offset) if (0..=i128::from(i64::MAX)).contains(&offset) => Ok(offset),
        _ => Err(refused_function(
            name,
            "no rule converts an offset other than a known count of rows".to_owned(),
        )),
    }
}

/// A default of `x`'s own type or NULL, which BigQuery takes as DuckDB does.
fn fallback(name: &str, x: &Emitted, default: &Emitted) -> Result<String, Refusal> {
    let fits = default.constant.is_some()
        && (default.data_type == x.data_type
            || matches!(default.constant, Some(Constant::Null))
            || (x.data_type.integer_range().is_some()
                && known_integer(default).is_some_and(|value| {
                    x.data_type
                        .integer_range()
                        .is_some_and(|(low, high)| (low..=high).contains(&value))
                })));
    match fits {
        true => Ok(default.sql.clone()),
        false => Err(outside_function(
            name,
            "no rule converts a default other than a known value of the column's type".to_owned(),
        )),
    }
}

/// `first_value(x)`, `last_value(x)` and `nth_value(x, n)`, with IGNORE or RESPECT NULLS, over the window's frame.
fn valued(call: &Call<'_>, window: &Window, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (name, args, ignore_nulls) = (call.name, call.args, call.ignore_nulls);
    if !ordered_without_ties(window, site) {
        return Err(tied(name));
    }
    let (x, rest) = match (name, args) {
        ("nth_value", [x, n]) => match known_integer(n) {
            Some(n) if n > 0 && n <= i128::from(i64::MAX) => (x, format!(", {n}")),
            _ => {
                return Err(refused_function(
                    name,
                    "no rule converts nth_value of a position other than a known positive integer"
                        .to_owned(),
                ));
            }
        },
        ("first_value" | "last_value", [x]) => (x, String::new()),
        _ => return Err(arity(name, args.len())),
    };
    let nulls = match ignore_nulls {
        Some(true) => " IGNORE NULLS",
        _ => "",
    };
    let sql = format!(
        "{}({}{rest}{nulls}) {}",
        name.to_ascii_uppercase(),
        x.sql,
        window.over(None)
    );
    Ok(computed(sql, x.data_type, true))
}

/// An aggregate over a window: the group aggregate's rule, then `OVER`; a frame counting rows needs an ORDER BY without ties, since without one DuckDB counts rows in the order they arrive.
fn windowed_aggregate(
    name: &str,
    (kind, call): (&str, &Value),
    window: &Window,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let modified = !matches!(
        call.get("set_quantifier").and_then(Value::as_str),
        None | Some("none")
    ) || call
        .get("order_by")
        .and_then(Value::as_array)
        .is_some_and(|keys| !keys.is_empty());
    if !WINDOWED_AGGREGATES.contains(&name) || modified {
        return Err(refused_function(
            name,
            format!("no rule converts {name} with DISTINCT or ORDER BY over a window"),
        ));
    }
    if window.frame.as_ref().is_some_and(|frame| frame.rows) && !ordered_without_ties(window, site)
    {
        return Err(tied(name));
    }
    windowed(
        kind,
        call,
        Site {
            aggregates: true,
            ..site
        },
        &window.over(None),
    )
}
