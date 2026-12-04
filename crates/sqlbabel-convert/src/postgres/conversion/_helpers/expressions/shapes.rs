//! Geometric functions and operators as geo_ops.c computes them. Each is written once over `Num`, a coordinate known at convert time or held as DuckDB SQL: where every argument is a constant the whole call folds to its value, and otherwise only the parts that depend on a column become SQL, each float8 operation raising where PostgreSQL's float8_pl, float8_mi, float8_mul and float8_div raise.

use std::sync::atomic::{AtomicUsize, Ordering};

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::geometry::{number_sql, shape_constant};
use crate::postgres::conversion::_helpers::expressions::literals::{
    cast_value, double_constant, quoted_text, typed,
};
use crate::postgres::conversion::_helpers::expressions::operators::{
    check_conditions, coerced, guarded,
};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::postgres::conversion::_helpers::support::typing::CastTarget;
use crate::postgres::conversion::constants::{
    CAST_RULE, CLOSED_PATH_FLAG, DIVISION_ERROR, DOUBLE_ZERO, FLOAT_OVERFLOW_ERROR,
    FLOAT_UNDERFLOW_ERROR, GEO_EPSILON, GEOMETRY_OVERLOADS, GEOMETRY_RULE, OPEN_PATH_FLAG,
    OVERLOAD_ONLY, POINT_COORDINATES,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType, Shape};

/// A float8: known at convert time, DuckDB SQL of a DOUBLE, or the error PostgreSQL raises computing it, as the SQL `error()` takes.
#[derive(Clone, Debug)]
enum Num {
    Known(f64),
    Sql(String),
    Raise(String),
}

/// A boolean, in the same three forms.
#[derive(Clone, Debug)]
enum Truth {
    Known(bool),
    Sql(String),
    Raise(String),
}

/// A point's x and y.
type Pt = (Num, Num);

/// A path's or polygon's points: each known, or a DuckDB list of points.
#[derive(Clone, Debug)]
enum Points {
    Known(Vec<Pt>),
    Sql(String),
}

/// A geometric value, by its parts.
#[derive(Clone, Debug)]
enum Geo {
    Point(Pt),
    Lseg([Pt; 2]),
    Line([Num; 3]),
    /// The upper right corner, then the lower left.
    Box([Pt; 2]),
    Path(Truth, Points),
    Polygon(Points),
    Circle(Pt, Num),
}

/// A call's result.
enum Out {
    Num(Num),
    Count(Num),
    Truth(Truth),
    /// A shape, NULL where the condition holds.
    Geo(Geo, Truth),
    /// A shape already written as DuckDB SQL.
    Raw(String, Shape),
}

/// An argument: a shape, or a float8.
enum Arg {
    Geo(Geo),
    Num(Num),
}

/// Counter of the placeholders lambda parameters are written with until their names are chosen.
static SLOTS: AtomicUsize = AtomicUsize::new(0);

/// A placeholder for a lambda parameter's name.
fn slot() -> String {
    format!("\u{1}{}\u{2}", SLOTS.fetch_add(1, Ordering::Relaxed))
}

/// `text` with `slot` replaced by the first `prefix<n>` it does not hold, so no lambda shadows a parameter its body reads.
fn named(prefix: &str, slot: &str, text: String) -> String {
    let mut number = 1;
    while text.contains(&format!("{prefix}{number}")) {
        number += 1;
    }
    text.replace(slot, &format!("{prefix}{number}"))
}

/// Whether SQL may be written more than once: a constant, a column, or a field or element of one.
fn simple(sql: &str) -> bool {
    !sql.contains(['(', ' '])
}

impl Num {
    fn sql(&self) -> String {
        match self {
            Num::Known(value) => number_sql(*value, false),
            Num::Sql(sql) => sql.clone(),
            Num::Raise(error) => format!("CAST(error({error}) AS DOUBLE)"),
        }
    }
}

impl Truth {
    fn sql(&self) -> String {
        match self {
            Truth::Known(true) => "TRUE".to_owned(),
            Truth::Known(false) => "FALSE".to_owned(),
            Truth::Sql(sql) => sql.clone(),
            Truth::Raise(error) => format!("CAST(error({error}) AS BOOLEAN)"),
        }
    }
}

/// `body` over `values`, each SQL value that is not simple bound once by a lambda so the body may repeat it.
fn bind(values: &[&Num], body: impl FnOnce(&[Num]) -> String) -> String {
    let mut names: Vec<Num> = values.iter().map(|value| (*value).clone()).collect();
    let complex: Vec<usize> = (0..values.len())
        .filter(|index| matches!(values[*index], Num::Sql(sql) if !simple(sql)))
        .collect();
    if complex.is_empty() {
        return body(&names);
    }
    let parameter = slot();
    for (place, index) in complex.iter().enumerate() {
        names[*index] = Num::Sql(format!("{parameter}[{}]", place + 1));
    }
    let items: Vec<String> = complex.iter().map(|index| values[*index].sql()).collect();
    let inner = body(&names);
    named(
        "pg_f",
        &parameter,
        format!(
            "list_transform([[{}]], lambda {parameter}: {inner})[1]",
            items.join(", ")
        ),
    )
}

/// `value`, raising where `check` raises: PostgreSQL computes `check` beside it only for its errors, as poly_center computes a radius it drops. DuckDB evaluates every element of a list, so `check` runs.
fn after(value: &Num, check: &Num) -> Num {
    match (value, check) {
        (Num::Raise(_), _) | (_, Num::Known(_)) => value.clone(),
        (_, Num::Raise(error)) => Num::Raise(error.clone()),
        (_, Num::Sql(sql)) => Num::Sql(format!("[{}, {sql}][1]", value.sql())),
    }
}

/// The first error among `values`.
fn raised(values: &[&Num]) -> Option<String> {
    values.iter().find_map(|value| match value {
        Num::Raise(error) => Some(error.clone()),
        _ => None,
    })
}

/// `a <op> b` as float8_pl, float8_mi, float8_mul or float8_div computes it, raising where they raise.
fn arith(op: char, a: &Num, b: &Num) -> Num {
    if let Some(error) = raised(&[a, b]) {
        return Num::Raise(error);
    }
    if let (Num::Known(x), Num::Known(y)) = (a, b) {
        return folded(op, *x, *y);
    }
    Num::Sql(bind(&[a, b], |names| {
        let (a, b) = (&names[0], &names[1]);
        let result = format!("({} {op} {})", a.sql(), b.sql());
        let finite = |value: &Num| match value {
            Num::Known(constant) => constant.is_finite().then(String::new),
            _ => Some(format!("isfinite({})", value.sql())),
        };
        let nonzero = |value: &Num| match value {
            Num::Known(constant) => (*constant != DOUBLE_ZERO).then(String::new),
            _ => Some(format!("{} <> 0", value.sql())),
        };
        let infinite = Some(format!("isinf({result})"));
        let vanished = Some(format!("{result} = 0"));
        let mut checks: Vec<(Option<Vec<String>>, String)> = Vec::new();
        match op {
            '/' => {
                let zero = match b {
                    Num::Known(constant) => (*constant == DOUBLE_ZERO).then(String::new),
                    _ => Some(format!("{} = 0", b.sql())),
                };
                let number = match a {
                    Num::Known(constant) => (!constant.is_nan()).then(String::new),
                    _ => Some(format!("NOT isnan({})", a.sql())),
                };
                checks.push((
                    check_conditions(vec![zero, number]),
                    DIVISION_ERROR.to_owned(),
                ));
                checks.push((
                    check_conditions(vec![infinite, finite(a)]),
                    FLOAT_OVERFLOW_ERROR.to_owned(),
                ));
                checks.push((
                    check_conditions(vec![vanished, nonzero(a), finite(b)]),
                    FLOAT_UNDERFLOW_ERROR.to_owned(),
                ));
            }
            _ => {
                checks.push((
                    check_conditions(vec![infinite, finite(a), finite(b)]),
                    FLOAT_OVERFLOW_ERROR.to_owned(),
                ));
                if op == '*' {
                    checks.push((
                        check_conditions(vec![vanished, nonzero(a), nonzero(b)]),
                        FLOAT_UNDERFLOW_ERROR.to_owned(),
                    ));
                }
            }
        }
        let checks: Vec<(Option<Vec<String>>, &str)> = checks
            .iter()
            .map(|(conditions, error)| (conditions.clone(), error.as_str()))
            .collect();
        guarded(checks, result, PostgresType::Double).sql
    }))
}

/// `x <op> y` of two constants, or the error PostgreSQL raises.
fn folded(op: char, x: f64, y: f64) -> Num {
    let result = match op {
        '+' => x + y,
        '-' => x - y,
        '*' => x * y,
        _ => x / y,
    };
    let error = match op {
        '/' if y == DOUBLE_ZERO && !x.is_nan() => Some(DIVISION_ERROR),
        '/' if result.is_infinite() && !x.is_infinite() => Some(FLOAT_OVERFLOW_ERROR),
        '/' if result == DOUBLE_ZERO && x != DOUBLE_ZERO && !y.is_infinite() => {
            Some(FLOAT_UNDERFLOW_ERROR)
        }
        '/' => None,
        _ if result.is_infinite() && !x.is_infinite() && !y.is_infinite() => {
            Some(FLOAT_OVERFLOW_ERROR)
        }
        '*' if result == DOUBLE_ZERO && x != DOUBLE_ZERO && y != DOUBLE_ZERO => {
            Some(FLOAT_UNDERFLOW_ERROR)
        }
        _ => None,
    };
    match error {
        Some(error) => Num::Raise(quoted_text(error)),
        None => Num::Known(result),
    }
}

fn pl(a: &Num, b: &Num) -> Num {
    arith('+', a, b)
}

fn mi(a: &Num, b: &Num) -> Num {
    arith('-', a, b)
}

fn mul(a: &Num, b: &Num) -> Num {
    arith('*', a, b)
}

fn div(a: &Num, b: &Num) -> Num {
    arith('/', a, b)
}

/// An operation C computes without a check: `a <op> b`, or `fabs(a)` for `|`, or `-a` for `~`.
fn plain(op: char, a: &Num, b: &Num) -> Num {
    if let Some(error) = raised(&[a, b]) {
        return Num::Raise(error);
    }
    match (op, a, b) {
        ('|', Num::Known(x), _) => Num::Known(x.abs()),
        ('|', _, _) => Num::Sql(format!("abs({})", a.sql())),
        ('~', Num::Known(x), _) => Num::Known(-x),
        ('~', _, _) => Num::Sql(format!("(- {})", a.sql())),
        ('+', Num::Known(x), Num::Known(y)) => Num::Known(x + y),
        ('-', Num::Known(x), Num::Known(y)) => Num::Known(x - y),
        _ => Num::Sql(format!("({} {op} {})", a.sql(), b.sql())),
    }
}

fn known(value: f64) -> Num {
    Num::Known(value)
}

/// DuckDB's comparison of two DOUBLEs, which orders NaN above every number and equal to itself, as PostgreSQL's float8_lt, float8_gt and float8_eq do.
fn order(op: &str, a: &Num, b: &Num) -> Truth {
    if let Some(error) = raised(&[a, b]) {
        return Truth::Raise(error);
    }
    if let (Num::Known(x), Num::Known(y)) = (a, b) {
        let ordering = match (x.is_nan(), y.is_nan()) {
            (true, true) => std::cmp::Ordering::Equal,
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            (false, false) => x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal),
        };
        return Truth::Known(match op {
            "<" => ordering.is_lt(),
            "<=" => ordering.is_le(),
            ">" => ordering.is_gt(),
            ">=" => ordering.is_ge(),
            _ => ordering.is_eq(),
        });
    }
    Truth::Sql(format!("({} {op} {})", a.sql(), b.sql()))
}

fn nan_of(a: &Num) -> Truth {
    match a {
        Num::Known(x) => Truth::Known(x.is_nan()),
        Num::Sql(sql) => Truth::Sql(format!("isnan({sql})")),
        Num::Raise(error) => Truth::Raise(error.clone()),
    }
}

fn infinite_of(a: &Num) -> Truth {
    match a {
        Num::Known(x) => Truth::Known(x.is_infinite()),
        Num::Sql(sql) => Truth::Sql(format!("isinf({sql})")),
        Num::Raise(error) => Truth::Raise(error.clone()),
    }
}

fn not(a: Truth) -> Truth {
    match a {
        Truth::Known(value) => Truth::Known(!value),
        Truth::Sql(sql) => Truth::Sql(format!("(NOT {sql})")),
        raise => raise,
    }
}

/// `a AND b`, or with `any`, `a OR b`.
fn join(any: bool, a: Truth, b: Truth) -> Truth {
    match (a, b) {
        (Truth::Raise(error), _) | (_, Truth::Raise(error)) => Truth::Raise(error),
        (Truth::Known(x), other) | (other, Truth::Known(x)) if x == any => {
            let _ = other;
            Truth::Known(any)
        }
        (Truth::Known(_), other) | (other, Truth::Known(_)) => other,
        (Truth::Sql(x), Truth::Sql(y)) => {
            Truth::Sql(format!("({x} {} {y})", if any { "OR" } else { "AND" }))
        }
    }
}

fn and(a: Truth, b: Truth) -> Truth {
    join(false, a, b)
}

fn or(a: Truth, b: Truth) -> Truth {
    join(true, a, b)
}

/// C's `a && b`: `b` only where `a` holds.
fn then(a: Truth, b: Truth) -> Truth {
    match a {
        Truth::Known(true) => b,
        Truth::Known(false) => Truth::Known(false),
        Truth::Raise(error) => Truth::Raise(error),
        Truth::Sql(condition) => match b {
            Truth::Known(value) => and(Truth::Sql(condition), Truth::Known(value)),
            b => Truth::Sql(format!(
                "CASE WHEN {condition} THEN {} ELSE FALSE END",
                b.sql()
            )),
        },
    }
}

/// `then_value` where `condition` holds, else `else_value`.
fn select(condition: &Truth, then_value: Num, else_value: Num) -> Num {
    match condition {
        Truth::Known(true) => then_value,
        Truth::Known(false) => else_value,
        Truth::Raise(error) => Num::Raise(error.clone()),
        Truth::Sql(sql) => Num::Sql(format!(
            "CASE WHEN {sql} THEN {} ELSE {} END",
            then_value.sql(),
            else_value.sql()
        )),
    }
}

/// `then_value` where `condition` holds, else `else_value`, for booleans.
fn select_truth(condition: &Truth, then_value: Truth, else_value: Truth) -> Truth {
    match condition {
        Truth::Known(true) => then_value,
        Truth::Known(false) => else_value,
        Truth::Raise(error) => Truth::Raise(error.clone()),
        Truth::Sql(sql) => Truth::Sql(format!(
            "CASE WHEN {sql} THEN {} ELSE {} END",
            then_value.sql(),
            else_value.sql()
        )),
    }
}

/// A comparison of two values with C's semantics, each value bound once.
fn compare(a: &Num, b: &Num, body: impl FnOnce(&Num, &Num) -> Truth) -> Truth {
    if let Some(error) = raised(&[a, b]) {
        return Truth::Raise(error);
    }
    if let (Num::Known(_), Num::Known(_)) = (a, b) {
        return body(a, b);
    }
    let mut result = None;
    let sql = bind(&[a, b], |names| {
        let truth = body(&names[0], &names[1]);
        let sql = truth.sql();
        result = Some(truth);
        sql
    });
    match result {
        Some(Truth::Known(value)) => Truth::Known(value),
        _ => Truth::Sql(sql),
    }
}

/// C's `a < b`, false where either is NaN.
fn c_lt(a: &Num, b: &Num) -> Truth {
    compare(a, b, |a, b| and(order("<", a, b), not(nan_of(b))))
}

fn c_le(a: &Num, b: &Num) -> Truth {
    compare(a, b, |a, b| and(order("<=", a, b), not(nan_of(b))))
}

fn c_gt(a: &Num, b: &Num) -> Truth {
    compare(a, b, |a, b| and(order(">", a, b), not(nan_of(a))))
}

fn c_ge(a: &Num, b: &Num) -> Truth {
    compare(a, b, |a, b| and(order(">=", a, b), not(nan_of(a))))
}

fn epsilon() -> Num {
    known(GEO_EPSILON)
}

/// `FPeq`: `a == b || fabs(a - b) <= EPSILON`.
fn fp_eq(a: &Num, b: &Num) -> Truth {
    compare(a, b, |a, b| {
        or(
            and(order("=", a, b), not(nan_of(a))),
            order("<=", &plain('|', &plain('-', a, b), a), &epsilon()),
        )
    })
}

/// `FPlt`: `a + EPSILON < b`.
fn fp_lt(a: &Num, b: &Num) -> Truth {
    c_lt(&plain('+', a, &epsilon()), b)
}

/// `FPle`: `a <= b + EPSILON`.
fn fp_le(a: &Num, b: &Num) -> Truth {
    c_le(a, &plain('+', b, &epsilon()))
}

/// `FPgt`: `a > b + EPSILON`.
fn fp_gt(a: &Num, b: &Num) -> Truth {
    c_gt(a, &plain('+', b, &epsilon()))
}

/// `FPge`: `a + EPSILON >= b`.
fn fp_ge(a: &Num, b: &Num) -> Truth {
    c_ge(&plain('+', a, &epsilon()), b)
}

/// `FPzero`: `fabs(a) <= EPSILON`.
fn fp_zero(a: &Num) -> Truth {
    order("<=", &plain('|', a, a), &epsilon())
}

/// float8_min: `b` unless `a` sorts first.
fn smaller(a: &Num, b: &Num) -> Num {
    select(&order("<", a, b), a.clone(), b.clone())
}

/// float8_max: `b` unless `a` sorts after.
fn larger(a: &Num, b: &Num) -> Num {
    select(&order(">", a, b), a.clone(), b.clone())
}

/// pg_hypot: `x * sqrt(1 + (y / x)^2)` of the larger and smaller magnitude, raising where it overflows.
fn hypot(x: &Num, y: &Num) -> Num {
    if let Some(error) = raised(&[x, y]) {
        return Num::Raise(error);
    }
    if let (Num::Known(a), Num::Known(b)) = (x, y) {
        if a.is_infinite() || b.is_infinite() {
            return known(f64::INFINITY);
        }
        if a.is_nan() || b.is_nan() {
            return known(f64::NAN);
        }
        let (large, small) = match a.abs() < b.abs() {
            true => (b.abs(), a.abs()),
            false => (a.abs(), b.abs()),
        };
        if small == DOUBLE_ZERO {
            return known(large);
        }
        let ratio = small / large;
        let result = large * (1.0 + ratio * ratio).sqrt();
        return match result.is_infinite() {
            true => Num::Raise(quoted_text(FLOAT_OVERFLOW_ERROR)),
            false => known(result),
        };
    }
    Num::Sql(bind(&[x, y], |names| {
        let (a, b) = (names[0].sql(), names[1].sql());
        let large = Num::Sql(format!("greatest(abs({a}), abs({b}))"));
        let small = Num::Sql(format!("least(abs({a}), abs({b}))"));
        let scaled = bind(&[&large, &small], |names| {
            let (large, small) = (names[0].sql(), names[1].sql());
            let result = format!("{large} * sqrt(1 + ({small} / {large}) * ({small} / {large}))");
            format!(
                "CASE WHEN {small} = 0 THEN {large} WHEN isinf({result}) THEN error({}) ELSE {result} END",
                quoted_text(FLOAT_OVERFLOW_ERROR)
            )
        });
        format!(
            "CASE WHEN isinf({a}) OR isinf({b}) THEN CAST('Infinity' AS DOUBLE) \
             WHEN isnan({a}) OR isnan({b}) THEN CAST('NaN' AS DOUBLE) ELSE {scaled} END"
        )
    }))
}

/// point_dt: the distance between two points.
fn point_dt(p: &Pt, q: &Pt) -> Num {
    hypot(&mi(&p.0, &q.0), &mi(&p.1, &q.1))
}

/// point_eq_point: within EPSILON on both axes, or with a NaN coordinate, equal as float8_eq compares.
fn point_eq(p: &Pt, q: &Pt) -> Truth {
    let any_nan = or(
        or(nan_of(&p.0), nan_of(&p.1)),
        or(nan_of(&q.0), nan_of(&q.1)),
    );
    select_truth(
        &any_nan,
        and(order("=", &p.0, &q.0), order("=", &p.1, &q.1)),
        and(fp_eq(&p.0, &q.0), fp_eq(&p.1, &q.1)),
    )
}

/// point_sl: the slope through two points, infinite for a vertical pair.
fn point_sl(p: &Pt, q: &Pt) -> Num {
    select(
        &fp_eq(&p.0, &q.0),
        known(f64::INFINITY),
        select(
            &fp_eq(&p.1, &q.1),
            known(0.0),
            div(&mi(&p.1, &q.1), &mi(&p.0, &q.0)),
        ),
    )
}

/// point_invsl: the slope perpendicular to two points.
fn point_invsl(p: &Pt, q: &Pt) -> Num {
    select(
        &fp_eq(&p.0, &q.0),
        known(0.0),
        select(
            &fp_eq(&p.1, &q.1),
            known(f64::INFINITY),
            div(&mi(&p.0, &q.0), &mi(&q.1, &p.1)),
        ),
    )
}

fn point_op(op: char, p: &Pt, q: &Pt) -> Pt {
    (arith(op, &p.0, &q.0), arith(op, &p.1, &q.1))
}

/// point_mul_point: complex multiplication.
fn point_mul(p: &Pt, q: &Pt) -> Pt {
    (
        mi(&mul(&p.0, &q.0), &mul(&p.1, &q.1)),
        pl(&mul(&p.0, &q.1), &mul(&p.1, &q.0)),
    )
}

/// point_div_point: complex division.
fn point_div(p: &Pt, q: &Pt) -> Pt {
    let divisor = pl(&mul(&q.0, &q.0), &mul(&q.1, &q.1));
    (
        div(&pl(&mul(&p.0, &q.0), &mul(&p.1, &q.1)), &divisor),
        div(&mi(&mul(&p.1, &q.0), &mul(&p.0, &q.1)), &divisor),
    )
}

/// Translation, scaling or rotation of a point by `q`, as `+`, `-`, `*` and `/` take it.
fn moved(op: char, p: &Pt, q: &Pt) -> Pt {
    match op {
        '*' => point_mul(p, q),
        '/' => point_div(p, q),
        _ => point_op(op, p, q),
    }
}

/// box_construct: the box with two corners, sorted by float8_gt.
fn box_construct(p: &Pt, q: &Pt) -> Geo {
    let wider = order(">", &p.0, &q.0);
    let taller = order(">", &p.1, &q.1);
    Geo::Box([
        (
            select(&wider, p.0.clone(), q.0.clone()),
            select(&taller, p.1.clone(), q.1.clone()),
        ),
        (
            select(&wider, q.0.clone(), p.0.clone()),
            select(&taller, q.1.clone(), p.1.clone()),
        ),
    ])
}

/// box_cn: a box's center.
fn box_center([high, low]: &[Pt; 2]) -> Pt {
    (
        div(&pl(&high.0, &low.0), &known(2.0)),
        div(&pl(&high.1, &low.1), &known(2.0)),
    )
}

/// box_ov: whether two boxes overlap.
fn box_overlap([h1, l1]: &[Pt; 2], [h2, l2]: &[Pt; 2]) -> Truth {
    and(
        and(fp_le(&l1.0, &h2.0), fp_le(&l2.0, &h1.0)),
        and(fp_le(&l1.1, &h2.1), fp_le(&l2.1, &h1.1)),
    )
}

/// box_contain_box: whether the first box holds the second.
fn box_contains([h1, l1]: &[Pt; 2], [h2, l2]: &[Pt; 2]) -> Truth {
    and(
        and(fp_ge(&h1.0, &h2.0), fp_le(&l1.0, &l2.0)),
        and(fp_ge(&h1.1, &h2.1), fp_le(&l1.1, &l2.1)),
    )
}

/// box_contain_point: whether a box holds a point, compared without EPSILON.
fn box_holds([high, low]: &[Pt; 2], p: &Pt) -> Truth {
    and(
        and(c_ge(&high.0, &p.0), c_le(&low.0, &p.0)),
        and(c_ge(&high.1, &p.1), c_le(&low.1, &p.1)),
    )
}

/// The point at `index` of a list SQL holds.
fn element(list: &str, index: &str) -> Pt {
    (
        Num::Sql(format!("{list}[{index}]['x']")),
        Num::Sql(format!("{list}[{index}]['y']")),
    )
}

/// The number of points.
fn count(points: &Points) -> Num {
    match points {
        Points::Known(points) => known(points.len() as f64),
        Points::Sql(list) => Num::Sql(format!("len({list})")),
    }
}

/// Each point mapped by `f`.
fn map_points(points: &Points, f: impl Fn(&Pt) -> Pt) -> Points {
    match points {
        Points::Known(points) => Points::Known(points.iter().map(f).collect()),
        Points::Sql(list) => {
            let parameter = slot();
            let point = (
                Num::Sql(format!("{parameter}['x']")),
                Num::Sql(format!("{parameter}['y']")),
            );
            let (x, y) = f(&point);
            Points::Sql(named(
                "pg_p",
                &parameter,
                format!(
                    "list_transform({list}, lambda {parameter}: {{'x': {}, 'y': {}}})",
                    x.sql(),
                    y.sql()
                ),
            ))
        }
    }
}

/// `step` folded over the points from `start`, given each point, its neighbour (the next point, or with `previous` the one before, both wrapping) and whether it is the first.
fn fold(
    points: &Points,
    start: Num,
    previous: bool,
    step: impl Fn(&Num, &Pt, &Pt, &Truth) -> Num,
) -> Num {
    match points {
        Points::Known(list) => {
            let mut total = start;
            for (index, point) in list.iter().enumerate() {
                let neighbour = match previous {
                    true => (index + list.len() - 1) % list.len(),
                    false => (index + 1) % list.len(),
                };
                total = step(&total, point, &list[neighbour], &Truth::Known(index == 0));
            }
            total
        }
        Points::Sql(list) if !simple(list) => {
            let parameter = slot();
            let inner = fold(&Points::Sql(parameter.clone()), start, previous, step);
            match inner {
                Num::Sql(sql) => Num::Sql(named(
                    "pg_l",
                    &parameter,
                    format!("list_transform([{list}], lambda {parameter}: {sql})[1]"),
                )),
                other => other,
            }
        }
        Points::Sql(list) => {
            let (total, index) = (slot(), slot());
            let neighbour = match previous {
                true => format!("if({index} = 1, len({list}), {index} - 1)"),
                false => format!("{index} % len({list}) + 1"),
            };
            let body = step(
                &Num::Sql(total.clone()),
                &element(list, &index),
                &element(list, &neighbour),
                &Truth::Sql(format!("{index} = 1")),
            );
            let text = format!(
                "list_reduce(range(1, len({list}) + 1), lambda {total}, {index}: {}, CAST({} AS DOUBLE))",
                body.sql(),
                start.sql()
            );
            Num::Sql(named("pg_i", &index, named("pg_a", &total, text)))
        }
    }
}

/// make_bound_box: the box bounding a polygon's points, each bound kept unless a point sorts beyond it by float8_lt or float8_gt.
fn bound_box(points: &Points) -> [Pt; 2] {
    let first = match points {
        Points::Known(list) => list[0].clone(),
        Points::Sql(list) => element(list, "1"),
    };
    let bound = |start: &Num, axis: fn(&Pt) -> &Num, beyond: &'static str| {
        fold(points, start.clone(), false, |total, point, _, _| {
            select(
                &order(beyond, axis(point), total),
                axis(point).clone(),
                total.clone(),
            )
        })
    };
    fn x(point: &Pt) -> &Num {
        &point.0
    }
    fn y(point: &Pt) -> &Num {
        &point.1
    }
    [
        (bound(&first.0, x, ">"), bound(&first.1, y, ">")),
        (bound(&first.0, x, "<"), bound(&first.1, y, "<")),
    ]
}

/// poly_to_circle: the mean of the points, and their mean distance from it.
fn poly_circle(points: &Points) -> (Pt, Num) {
    let total = count(points);
    let sum = |axis: fn(&Pt) -> &Num| {
        fold(points, known(0.0), false, |acc, point, _, _| {
            pl(acc, axis(point))
        })
    };
    let center = (
        div(&sum(|point| &point.0), &total),
        div(&sum(|point| &point.1), &total),
    );
    let distances = fold(points, known(0.0), false, |acc, point, _, _| {
        pl(acc, &point_dt(point, &center))
    });
    (center, div(&distances, &total))
}

/// path_length: the sum of the segments' lengths, the closing one only for a closed path.
fn path_length(closed: &Truth, points: &Points) -> Num {
    fold(points, known(0.0), true, |acc, point, before, first| {
        select(
            &and(first.clone(), not(closed.clone())),
            acc.clone(),
            pl(acc, &point_dt(before, point)),
        )
    })
}

/// path_area: half the shoelace sum of a closed path, NULL for an open one.
fn path_area(closed: &Truth, points: &Points) -> Out {
    let twice = fold(points, known(0.0), false, |acc, point, next, _| {
        mi(&pl(acc, &mul(&point.0, &next.1)), &mul(&point.1, &next.0))
    });
    let area = div(&plain('|', &twice, &twice), &known(2.0));
    match closed {
        Truth::Known(true) => Out::Num(area),
        Truth::Known(false) => Out::Num(Num::Sql("CAST(NULL AS DOUBLE)".to_owned())),
        Truth::Raise(error) => Out::Num(Num::Raise(error.clone())),
        Truth::Sql(sql) => Out::Num(Num::Sql(format!("CASE WHEN {sql} THEN {} END", area.sql()))),
    }
}

/// line_construct: the line through `p` with slope `m`, `x = C` for an infinite slope and `y = C` for a zero one.
fn line_construct(p: &Pt, m: &Num) -> [Num; 3] {
    let infinite = infinite_of(m);
    let flat = order("=", m, &known(0.0));
    let rest = mi(&p.1, &mul(m, &p.0));
    [
        select(&infinite, known(-1.0), select(&flat, known(0.0), m.clone())),
        select(&infinite, known(0.0), known(-1.0)),
        select(
            &infinite,
            p.0.clone(),
            select(&flat, p.1.clone(), unsigned(&rest)),
        ),
    ]
}

/// line_construct_pp: the line through two distinct points, raising for equal ones.
fn line_through(p: &Pt, q: &Pt) -> Out {
    let same = point_eq(p, q);
    let error = rejected("invalid line specification: must be two distinct points");
    if let Truth::Known(true) = same {
        return Out::Geo(
            Geo::Line(std::array::from_fn(|_| Num::Raise(error.clone()))),
            Truth::Known(false),
        );
    }
    let construct = |m: &Num| Geo::Line(line_construct(p, m));
    let slope = point_sl(p, q);
    let line = match &slope {
        Num::Sql(sql) if !simple(sql) => {
            let body = bind(&[&slope], |names| geo_sql(&construct(&names[0])));
            return Out::Raw(
                format!(
                    "CASE WHEN {} THEN CAST(error({error}) AS {name}) ELSE CAST({body} AS {name}) END",
                    same.sql(),
                    name = Shape::Line.duckdb_name()
                ),
                Shape::Line,
            );
        }
        slope => construct(slope),
    };
    match same {
        Truth::Known(_) => Out::Geo(line, Truth::Known(false)),
        same => match line {
            Geo::Line(parts) => Out::Geo(
                Geo::Line(parts.map(|part| select(&same, Num::Raise(error.clone()), part))),
                Truth::Known(false),
            ),
            other => Out::Geo(other, Truth::Known(false)),
        },
    }
}

/// line_perp: whether two lines are perpendicular.
fn line_perp([a1, b1, _]: &[Num; 3], [a2, b2, _]: &[Num; 3]) -> Truth {
    select_truth(
        &fp_zero(a1),
        fp_zero(b2),
        select_truth(
            &fp_zero(a2),
            fp_zero(b1),
            select_truth(
                &fp_zero(b1),
                fp_zero(a2),
                select_truth(
                    &fp_zero(b2),
                    fp_zero(a1),
                    fp_eq(&div(&mul(a1, a2), &mul(b1, b2)), &known(-1.0)),
                ),
            ),
        ),
    )
}

/// line_parallel: no intersection by line_interpt_line, which still computes, and may raise computing, the intersection of lines that are not parallel.
fn line_parallel(l1: &[Num; 3], l2: &[Num; 3]) -> Truth {
    let through = |[a1, b1, c1]: &[Num; 3], [a2, b2, c2]: &[Num; 3]| {
        let parallel = fp_eq(a2, &mul(a1, &div(b2, b1)));
        let x = div(
            &mi(&mul(b1, c2), &mul(b2, c1)),
            &mi(&mul(a1, b2), &mul(a2, b1)),
        );
        let y = div(&plain('~', &pl(&mul(a1, &x), c1), c1), b1);
        let computed = match y {
            Num::Known(_) => Truth::Known(false),
            Num::Raise(error) => Truth::Raise(error),
            Num::Sql(sql) => Truth::Sql(format!("({sql} IS NULL)")),
        };
        select_truth(&parallel, Truth::Known(true), computed)
    };
    select_truth(
        &not(fp_zero(&l1[1])),
        through(l1, l2),
        select_truth(&not(fp_zero(&l2[1])), through(l2, l1), Truth::Known(true)),
    )
}

/// Values a routine computes together: each folded or repeatable, or DuckDB SQL of a DOUBLE list holding them, bound once where it is read. Where the list sits inside a CASE branch it is computed only on that branch, as PostgreSQL computes the routine only there.
enum Group {
    Known(Vec<Num>),
    Sql(String, usize),
}

/// `values` as a group, a list only where one of them is SQL that may not be repeated.
fn group(values: Vec<Num>) -> Group {
    match values
        .iter()
        .any(|value| matches!(value, Num::Sql(sql) if !simple(sql)))
    {
        true => {
            let items: Vec<String> = values.iter().map(Num::sql).collect();
            Group::Sql(format!("[{}]", items.join(", ")), values.len())
        }
        false => Group::Known(values),
    }
}

fn group_sql(group: &Group) -> String {
    match group {
        Group::Known(values) => {
            let items: Vec<String> = values.iter().map(Num::sql).collect();
            format!("[{}]", items.join(", "))
        }
        Group::Sql(sql, _) => sql.clone(),
    }
}

/// The group's values as `body` reads them: folded, or each an element of the list a lambda binds once, with that list and the lambda's parameter.
fn opened<T>(group: Group, body: impl FnOnce(&[Num]) -> T) -> (T, Option<(String, String)>) {
    match group {
        Group::Known(values) => (body(&values), None),
        Group::Sql(list, size) => {
            let parameter = slot();
            let names: Vec<Num> = (1..=size)
                .map(|index| Num::Sql(format!("{parameter}[{index}]")))
                .collect();
            (body(&names), Some((list, parameter)))
        }
    }
}

/// `body` with `list` bound to `parameter`.
fn lambda((list, parameter): (String, String), body: &str) -> String {
    named(
        "pg_v",
        &parameter,
        format!("list_transform([{list}], lambda {parameter}: {body})[1]"),
    )
}

/// `body` over the group's values, giving a group.
fn open(group: Group, body: impl FnOnce(&[Num]) -> Group) -> Group {
    match opened(group, body) {
        (inner, None) => inner,
        (inner, Some(binding)) => {
            let size = group_size(&inner);
            Group::Sql(lambda(binding, &group_sql(&inner)), size)
        }
    }
}

/// `body` over the group's values, giving the call's result.
fn finish(group: Group, body: impl FnOnce(&[Num]) -> Out) -> Out {
    match opened(group, body) {
        (out, None) => out,
        (out, Some(binding)) => {
            let result = rendered(out);
            let sql = lambda(binding, &result.sql);
            match result.data_type {
                PostgresType::Geometric(shape) => Out::Raw(sql, shape),
                PostgresType::Boolean => Out::Truth(Truth::Sql(sql)),
                _ => Out::Num(Num::Sql(sql)),
            }
        }
    }
}

fn group_size(group: &Group) -> usize {
    match group {
        Group::Known(values) => values.len(),
        Group::Sql(_, size) => *size,
    }
}

/// The group's first value.
fn first_of(group: Group) -> Num {
    match group {
        Group::Known(mut values) => values.swap_remove(0),
        Group::Sql(list, _) => Num::Sql(format!("{list}[1]")),
    }
}

/// `a` where `condition` holds, else `b`.
fn choose(condition: &Truth, a: Group, b: Group) -> Group {
    match condition {
        Truth::Known(true) => a,
        Truth::Known(false) => b,
        Truth::Raise(error) => Group::Known(vec![Num::Raise(error.clone()); group_size(&a)]),
        Truth::Sql(sql) => {
            let size = group_size(&a);
            Group::Sql(
                format!(
                    "CASE WHEN {sql} THEN {} ELSE {} END",
                    group_sql(&a),
                    group_sql(&b)
                ),
                size,
            )
        }
    }
}

/// A boolean held in a group: 1 or 0.
fn flag(truth: Truth) -> Num {
    match truth {
        Truth::Known(value) => known(if value { 1.0 } else { 0.0 }),
        Truth::Sql(sql) => Num::Sql(format!("CAST({sql} AS DOUBLE)")),
        Truth::Raise(error) => Num::Raise(error),
    }
}

/// The boolean a group holds as `flag` wrote it.
fn flagged(value: &Num) -> Truth {
    match value {
        Num::Known(number) => Truth::Known(*number == 1.0),
        Num::Sql(sql) => Truth::Sql(format!("({sql} = 1)")),
        Num::Raise(error) => Truth::Raise(error.clone()),
    }
}

/// `a` where `condition` holds, else `b`, coordinate by coordinate.
fn pick(condition: &Truth, a: &Pt, b: &Pt) -> Pt {
    (
        select(condition, a.0.clone(), b.0.clone()),
        select(condition, a.1.clone(), b.1.clone()),
    )
}

/// `b` where `a` fails, as C's `a || b` reaches it.
fn or_else(a: Truth, b: Truth) -> Truth {
    select_truth(&a, Truth::Known(true), b)
}

/// The intersection point's coordinate with -0 made 0, as line_interpt_line leaves it. A signed zero changes no comparison, distance or later intersection, so only the point a call returns is normalised.
fn unsigned(value: &Num) -> Num {
    let zero = |value: &Num| select(&order("=", value, &known(0.0)), known(0.0), value.clone());
    match value {
        Num::Sql(sql) if !simple(sql) => Num::Sql(bind(&[value], |names| zero(&names[0]).sql())),
        value => zero(value),
    }
}

/// line_invsl: the slope perpendicular to a line.
fn line_invsl([a, b, _]: &[Num; 3]) -> Num {
    select(
        &fp_zero(a),
        known(f64::INFINITY),
        select(&fp_zero(b), known(0.0), div(b, a)),
    )
}

/// The line through `p` with slope `m`, `m` bound once.
fn line_group(p: &Pt, m: Num) -> Group {
    open(group(vec![m]), |m| group(line_construct(p, &m[0]).to_vec()))
}

fn line_of(values: &[Num]) -> [Num; 3] {
    [values[0].clone(), values[1].clone(), values[2].clone()]
}

/// line_interpt_line: whether two lines meet, then the point, NaN where they do not. PostgreSQL solves for the first line whose B is not zero, so the pair is ordered first and solved once, only where PostgreSQL solves it.
fn line_interpt_line(l1: &[Num; 3], l2: &[Num; 3]) -> Group {
    let none = || Group::Known(vec![known(0.0), known(f64::NAN), known(f64::NAN)]);
    let pair = |one: &[Num; 3], two: &[Num; 3]| group(one.iter().chain(two).cloned().collect());
    let first = not(fp_zero(&l1[1]));
    let solved = open(choose(&first, pair(l1, l2), pair(l2, l1)), |v| {
        let ([a1, b1, c1], [a2, b2, c2]) = (&v[0..3], &v[3..6]) else {
            return none();
        };
        let x = div(
            &mi(&mul(b1, c2), &mul(b2, c1)),
            &mi(&mul(a1, b2), &mul(a2, b1)),
        );
        choose(
            &fp_eq(a2, &mul(a1, &div(b2, b1))),
            none(),
            open(group(vec![x]), |x| {
                let y = div(&plain('~', &pl(&mul(a1, &x[0]), c1), c1), b1);
                group(vec![known(1.0), x[0].clone(), y])
            }),
        )
    });
    choose(&or(first, not(fp_zero(&l2[1]))), solved, none())
}

/// lseg_contain_point: whether a point lies on a segment, its distances to the ends added as C adds them.
fn lseg_contain_point([p, q]: &[Pt; 2], at: &Pt) -> Truth {
    fp_eq(
        &plain('+', &point_dt(at, p), &point_dt(at, q)),
        &point_dt(p, q),
    )
}

/// lseg_interpt_line: whether a segment meets a line, then the point, an end of the segment where it equals one by point_eq_point.
fn lseg_interpt_line(segment: &[Pt; 2], line: &[Num; 3], with_point: bool) -> Group {
    let [p, q] = segment;
    open(line_group(p, point_sl(p, q)), |own| {
        open(line_interpt_line(&line_of(own), line), |found| {
            let at = (found[1].clone(), found[2].clone());
            let inner = (unsigned(&at.0), unsigned(&at.1));
            let (x, y) = pick(&point_eq(p, &at), p, &pick(&point_eq(q, &at), q, &inner));
            let on = flag(then(flagged(&found[0]), lseg_contain_point(segment, &at)));
            group(if with_point { vec![on, x, y] } else { vec![on] })
        })
    })
}

/// lseg_interpt_lseg: whether two segments meet, then the point.
fn lseg_interpt_lseg(l1: &[Pt; 2], l2: &[Pt; 2], with_point: bool) -> Group {
    let [p, q] = l2;
    open(line_group(p, point_sl(p, q)), |line| {
        open(lseg_interpt_line(l1, &line_of(line), true), |found| {
            let at = (found[1].clone(), found[2].clone());
            let on = flag(then(flagged(&found[0]), lseg_contain_point(l2, &at)));
            group(if with_point {
                vec![on, at.0, at.1]
            } else {
                vec![on]
            })
        })
    })
}

/// line_closept_point: the distance from a point to a line, then the foot of the perpendicular; NaN and the point itself where none is found.
fn line_closept_point(line: &[Num; 3], point: &Pt, with_point: bool) -> Group {
    open(line_group(point, line_invsl(line)), |own| {
        open(line_interpt_line(&line_of(own), line), |found| {
            let meets = flagged(&found[0]);
            let at = (found[1].clone(), found[2].clone());
            let (x, y) = pick(&meets, &at, point);
            let distance = select(&meets, point_dt(&at, point), known(f64::NAN));
            group(if with_point {
                vec![distance, x, y]
            } else {
                vec![distance]
            })
        })
    })
}

/// lseg_closept_line: the distance from a segment to a line, then the segment's closest point: where they meet, else the end nearer by C's `<`, the second on a tie.
fn lseg_closept_line(segment: &[Pt; 2], line: &[Num; 3]) -> Group {
    let [p, q] = segment;
    open(lseg_interpt_line(segment, line, true), |found| {
        let ends = group(vec![
            first_of(line_closept_point(line, p, false)),
            first_of(line_closept_point(line, q, false)),
        ]);
        choose(
            &flagged(&found[0]),
            group(vec![known(0.0), found[1].clone(), found[2].clone()]),
            open(ends, |distances| {
                let nearer = c_lt(&distances[0], &distances[1]);
                let (x, y) = pick(&nearer, p, q);
                group(vec![
                    select(&nearer, distances[0].clone(), distances[1].clone()),
                    x,
                    y,
                ])
            }),
        )
    })
}

/// lseg_closept_point: the distance from a point to a segment, then the segment's closest point.
fn lseg_closept_point(segment: &[Pt; 2], point: &Pt) -> Group {
    let [p, q] = segment;
    open(line_group(point, point_invsl(p, q)), |line| {
        open(lseg_closept_line(segment, &line_of(line)), |closest| {
            let at = (closest[1].clone(), closest[2].clone());
            group(vec![point_dt(&at, point), at.0, at.1])
        })
    })
}

/// The box's four edges in the order box_closept_point and box_interpt_lseg walk them.
fn box_edges([high, low]: &[Pt; 2]) -> [[Pt; 2]; 4] {
    let upper_left = (low.0.clone(), high.1.clone());
    let lower_right = (high.0.clone(), low.1.clone());
    [
        [low.clone(), upper_left.clone()],
        [high.clone(), upper_left],
        [low.clone(), lower_right.clone()],
        [high.clone(), lower_right],
    ]
}

/// box_closept_point: the distance from a point to a box, then the box's closest point: the point itself where the box holds it, else the closest point of the first edge no later edge is nearer than by float8_lt.
fn box_closept_point(corners: &[Pt; 2], point: &Pt) -> Group {
    let [first, rest @ ..] = box_edges(corners);
    let edges = rest
        .iter()
        .fold(lseg_closept_point(&first, point), |best, edge| {
            open(best, |best| {
                open(lseg_closept_point(edge, point), |next| {
                    let nearer = order("<", &next[0], &best[0]);
                    let (x, y) = pick(
                        &nearer,
                        &(next[1].clone(), next[2].clone()),
                        &(best[1].clone(), best[2].clone()),
                    );
                    group(vec![
                        select(&nearer, next[0].clone(), best[0].clone()),
                        x,
                        y,
                    ])
                })
            })
        });
    choose(
        &box_holds(corners, point),
        group(vec![known(0.0), point.0.clone(), point.1.clone()]),
        edges,
    )
}

/// box_interpt_lseg: whether a segment meets a box, tried as PostgreSQL tries it: by bounding boxes, by the segment's ends, then by each edge.
fn box_interpt_lseg(corners: &[Pt; 2], segment: &[Pt; 2]) -> Truth {
    let [p, q] = segment;
    let bounds = [
        (larger(&p.0, &q.0), larger(&p.1, &q.1)),
        (smaller(&p.0, &q.0), smaller(&p.1, &q.1)),
    ];
    let edges = box_edges(corners)
        .iter()
        .rev()
        .fold(Truth::Known(false), |rest, edge| {
            or_else(
                flagged(&first_of(lseg_interpt_lseg(edge, segment, false))),
                rest,
            )
        });
    then(
        box_overlap(&bounds, corners),
        or_else(box_holds(corners, p), or_else(box_holds(corners, q), edges)),
    )
}

/// The points as a DuckDB list.
fn points_sql(points: &Points) -> String {
    match points {
        Points::Known(list) => {
            let items: Vec<String> = list.iter().map(point_sql).collect();
            format!("[{}]", items.join(", "))
        }
        Points::Sql(sql) => sql.clone(),
    }
}

fn point_sql(point: &Pt) -> String {
    format!("{{'x': {}, 'y': {}}}", point.0.sql(), point.1.sql())
}

/// `body` over each list's SQL, a list that is not simple bound once by a lambda.
fn with_lists(lists: &[&Points], body: impl FnOnce(&[String]) -> String) -> String {
    let mut names: Vec<String> = Vec::new();
    let mut bound: Vec<(String, String)> = Vec::new();
    for points in lists {
        let sql = points_sql(points);
        match simple(&sql) {
            true => names.push(sql),
            false => {
                let parameter = slot();
                names.push(parameter.clone());
                bound.push((parameter, sql));
            }
        }
    }
    let mut text = body(&names);
    for (parameter, sql) in bound.into_iter().rev() {
        text = named(
            "pg_l",
            &parameter,
            format!("list_transform([{sql}], lambda {parameter}: {text})[1]"),
        );
    }
    text
}

/// poly_same: polygons of as many points, the same points in order or reversed, starting anywhere.
fn poly_same(a: &Points, b: &Points) -> Truth {
    if let (Points::Known(a), Points::Known(b)) = (a, b) {
        if a.len() != b.len() {
            return Truth::Known(false);
        }
        let n = a.len();
        let mut result = Truth::Known(false);
        for i in (0..n).rev() {
            let walk = |step: fn(usize, usize, usize) -> usize| {
                (1..n).fold(Truth::Known(true), |all, k| {
                    then(all, point_eq(&b[step(i, k, n)], &a[k]))
                })
            };
            let found = then(
                point_eq(&b[i], &a[0]),
                or(walk(|i, k, n| (i + k) % n), walk(|i, k, n| (i + n - k) % n)),
            );
            result = select_truth(&found, Truth::Known(true), result);
        }
        return result;
    }
    Truth::Sql(with_lists(&[a, b], |names| {
        let (a, b) = (&names[0], &names[1]);
        let (start, step) = (slot(), slot());
        let walk = |index: String| {
            let step_slot = slot();
            let differs = not(point_eq(
                &element(b, &index.replace(&step, &step_slot)),
                &element(a, &format!("{step_slot} + 1")),
            ));
            named(
                "pg_k",
                &step_slot,
                format!(
                    "len(list_filter(range(1, len({a})), lambda {step_slot}: {})) = 0",
                    differs.sql()
                ),
            )
        };
        let forward = walk(format!("({start} - 1 + {step}) % len({a}) + 1"));
        let backward = walk(format!("({start} - 1 - {step} + len({a})) % len({a}) + 1"));
        let first = point_eq(&element(b, &start), &element(a, "1"));
        let text = format!(
            "(len({a}) = len({b}) AND len(list_filter(range(1, len({a}) + 1), lambda {start}: {} AND ({forward} OR {backward}))) > 0)",
            first.sql()
        );
        named("pg_s", &start, text)
    }))
}

/// A shape as DuckDB SQL of its struct or list, uncast.
fn geo_sql(geo: &Geo) -> String {
    match geo {
        Geo::Point(point) => point_sql(point),
        Geo::Lseg([p, q]) => format!("[{}, {}]", point_sql(p), point_sql(q)),
        Geo::Line([a, b, c]) => format!("{{'a': {}, 'b': {}, 'c': {}}}", a.sql(), b.sql(), c.sql()),
        Geo::Box([high, low]) => {
            format!("{{'high': {}, 'low': {}}}", point_sql(high), point_sql(low))
        }
        Geo::Path(closed, points) => format!(
            "{{'closed': {}, 'points': {}}}",
            closed.sql(),
            points_sql(points)
        ),
        Geo::Polygon(points) => points_sql(points),
        Geo::Circle(center, radius) => format!(
            "{{'center': {}, 'radius': {}}}",
            point_sql(center),
            radius.sql()
        ),
    }
}

fn geo_shape(geo: &Geo) -> Shape {
    match geo {
        Geo::Point(_) => Shape::Point,
        Geo::Lseg(_) => Shape::Lseg,
        Geo::Line(_) => Shape::Line,
        Geo::Box(_) => Shape::Box,
        Geo::Path(..) => Shape::Path,
        Geo::Polygon(_) => Shape::Polygon,
        Geo::Circle(..) => Shape::Circle,
    }
}

/// A shape's coordinates in shape_constant's order where every one is known, or the first error among them.
fn geo_known(geo: &Geo) -> Result<Option<Vec<f64>>, String> {
    let mut numbers: Vec<&Num> = Vec::new();
    let mut flag = None;
    fn push_points<'a>(points: &'a Points, numbers: &mut Vec<&'a Num>) -> bool {
        match points {
            Points::Known(list) => {
                for (x, y) in list {
                    numbers.extend([x, y]);
                }
                true
            }
            Points::Sql(_) => false,
        }
    }
    let listed = match geo {
        Geo::Point((x, y)) => {
            numbers.extend([x, y]);
            true
        }
        Geo::Lseg([p, q]) | Geo::Box([p, q]) => {
            numbers.extend([&p.0, &p.1, &q.0, &q.1]);
            true
        }
        Geo::Line(parts) => {
            numbers.extend(parts.iter());
            true
        }
        Geo::Path(closed, points) => {
            flag = Some(closed);
            push_points(points, &mut numbers)
        }
        Geo::Polygon(points) => push_points(points, &mut numbers),
        Geo::Circle((x, y), radius) => {
            numbers.extend([x, y, radius]);
            true
        }
    };
    if let Some(error) = raised(&numbers) {
        return Err(error);
    }
    let mut coordinates: Vec<f64> = Vec::new();
    match flag {
        Some(Truth::Raise(error)) => return Err(error.clone()),
        Some(Truth::Known(closed)) => coordinates.push(match closed {
            true => CLOSED_PATH_FLAG,
            false => OPEN_PATH_FLAG,
        }),
        Some(Truth::Sql(_)) => return Ok(None),
        None => {}
    }
    for number in numbers {
        match number {
            Num::Known(value) => coordinates.push(*value),
            _ => return Ok(None),
        }
    }
    Ok(listed.then_some(coordinates))
}

/// A constant shape from its literal's coordinates.
fn literal_geo(shape: Shape, coordinates: &[f64]) -> Geo {
    let number = |at: usize| known(coordinates[at]);
    let point = |at: usize| (number(at), number(at + 1));
    let points =
        |from: usize| Points::Known((from..coordinates.len()).step_by(2).map(point).collect());
    match shape {
        Shape::Point => Geo::Point(point(0)),
        Shape::Lseg => Geo::Lseg([point(0), point(2)]),
        Shape::Line => Geo::Line([number(0), number(1), number(2)]),
        Shape::Box => Geo::Box([point(0), point(2)]),
        Shape::Path => Geo::Path(Truth::Known(coordinates[0] == CLOSED_PATH_FLAG), points(1)),
        Shape::Polygon => Geo::Polygon(points(0)),
        Shape::Circle => Geo::Circle(point(0), number(2)),
    }
}

/// A shape read from `base`, SQL of its DuckDB value.
fn column_geo(shape: Shape, base: &str) -> Geo {
    let field = |path: &str| Num::Sql(format!("{base}{path}"));
    let point = |at: &str| (field(&format!("{at}['x']")), field(&format!("{at}['y']")));
    match shape {
        Shape::Point => Geo::Point(point("")),
        Shape::Lseg => Geo::Lseg([point("[1]"), point("[2]")]),
        Shape::Line => Geo::Line([field("['a']"), field("['b']"), field("['c']")]),
        Shape::Box => Geo::Box([point("['high']"), point("['low']")]),
        Shape::Path => Geo::Path(
            Truth::Sql(format!("{base}['closed']")),
            Points::Sql(format!("{base}['points']")),
        ),
        Shape::Polygon => Geo::Polygon(Points::Sql(base.to_owned())),
        Shape::Circle => Geo::Circle(point("['center']"), field("['radius']")),
    }
}

/// `geo` moved by the point `q` with `op`, for the shapes PostgreSQL moves: a box keeps its corners under `+` and `-` and sorts them again under `*` and `/`, a circle scales its radius by `q`'s length.
fn moved_geo(op: char, geo: &Geo, q: &Pt) -> Option<Geo> {
    Some(match geo {
        Geo::Point(p) => Geo::Point(moved(op, p, q)),
        Geo::Box([high, low]) => match op {
            '+' | '-' => Geo::Box([moved(op, high, q), moved(op, low, q)]),
            _ => box_construct(&moved(op, high, q), &moved(op, low, q)),
        },
        Geo::Path(closed, points) => {
            Geo::Path(closed.clone(), map_points(points, |p| moved(op, p, q)))
        }
        Geo::Circle(center, radius) => Geo::Circle(
            moved(op, center, q),
            match op {
                '*' => mul(radius, &hypot(&q.0, &q.1)),
                '/' => div(radius, &hypot(&q.0, &q.1)),
                _ => radius.clone(),
            },
        ),
        _ => return None,
    })
}

/// A relation between two shapes, as the operator `name` tests it.
fn related(name: &str, a: &Geo, b: &Geo) -> Option<Truth> {
    Some(match (a, b) {
        (Geo::Box(one), Geo::Box(two)) => {
            let ([h1, l1], [h2, l2]) = (one, two);
            match name {
                "<<" => fp_lt(&h1.0, &l2.0),
                ">>" => fp_gt(&l1.0, &h2.0),
                "&<" => fp_le(&h1.0, &h2.0),
                "&>" => fp_ge(&l1.0, &l2.0),
                "<<|" => fp_lt(&h1.1, &l2.1),
                "|>>" => fp_gt(&l1.1, &h2.1),
                "&<|" => fp_le(&h1.1, &h2.1),
                "|&>" => fp_ge(&l1.1, &l2.1),
                "<^" => fp_le(&h1.1, &l2.1),
                ">^" => fp_ge(&l1.1, &h2.1),
                "&&" | "?#" => box_overlap(one, two),
                "@>" => box_contains(one, two),
                "<@" => box_contains(two, one),
                "~=" => and(point_eq(h1, h2), point_eq(l1, l2)),
                _ => return None,
            }
        }
        (Geo::Circle(c1, r1), Geo::Circle(c2, r2)) => match name {
            "<<" => fp_lt(&pl(&c1.0, r1), &mi(&c2.0, r2)),
            "&<" => fp_le(&pl(&c1.0, r1), &pl(&c2.0, r2)),
            ">>" => fp_gt(&mi(&c1.0, r1), &pl(&c2.0, r2)),
            "&>" => fp_ge(&mi(&c1.0, r1), &mi(&c2.0, r2)),
            "<<|" => fp_lt(&pl(&c1.1, r1), &mi(&c2.1, r2)),
            "&<|" => fp_le(&pl(&c1.1, r1), &pl(&c2.1, r2)),
            "|>>" => fp_gt(&mi(&c1.1, r1), &pl(&c2.1, r2)),
            "|&>" => fp_ge(&mi(&c1.1, r1), &mi(&c2.1, r2)),
            "&&" => fp_le(&point_dt(c1, c2), &pl(r1, r2)),
            "@>" => fp_le(&point_dt(c1, c2), &mi(r1, r2)),
            "<@" => fp_le(&point_dt(c1, c2), &mi(r2, r1)),
            "~=" => then(
                or(and(nan_of(r1), nan_of(r2)), fp_eq(r1, r2)),
                point_eq(c1, c2),
            ),
            _ => return None,
        },
        (Geo::Point(p), Geo::Point(q)) => match name {
            "<<" => fp_lt(&p.0, &q.0),
            ">>" => fp_gt(&p.0, &q.0),
            "<<|" => fp_lt(&p.1, &q.1),
            "|>>" => fp_gt(&p.1, &q.1),
            "~=" => point_eq(p, q),
            "?-" => fp_eq(&p.1, &q.1),
            "?|" => fp_eq(&p.0, &q.0),
            _ => return None,
        },
        (Geo::Polygon(one), Geo::Polygon(two)) => {
            let ([h1, l1], [h2, l2]) = (bound_box(one), bound_box(two));
            match name {
                "~=" => poly_same(one, two),
                "<<" => c_lt(&h1.0, &l2.0),
                "&<" => c_le(&h1.0, &h2.0),
                ">>" => c_gt(&l1.0, &h2.0),
                "&>" => c_ge(&l1.0, &l2.0),
                "<<|" => c_lt(&h1.1, &l2.1),
                "&<|" => c_le(&h1.1, &h2.1),
                "|>>" => c_gt(&l1.1, &h2.1),
                "|&>" => c_ge(&l1.1, &l2.1),
                _ => return None,
            }
        }
        (Geo::Box(corners), Geo::Point(p)) => match name {
            "@>" => box_holds(corners, p),
            _ => return None,
        },
        (Geo::Point(p), Geo::Box(corners)) => match name {
            "<@" => box_holds(corners, p),
            _ => return None,
        },
        (Geo::Circle(center, radius), Geo::Point(p)) => match name {
            "@>" => c_le(&point_dt(center, p), radius),
            _ => return None,
        },
        (Geo::Point(p), Geo::Circle(center, radius)) => match name {
            "<@" => c_le(&point_dt(center, p), radius),
            _ => return None,
        },
        (Geo::Lseg([p1, q1]), Geo::Lseg([p2, q2])) => match name {
            "?-|" => fp_eq(&point_sl(p1, q1), &point_invsl(p2, q2)),
            "?||" => fp_eq(&point_sl(p1, q1), &point_sl(p2, q2)),
            _ => return None,
        },
        (Geo::Line(one), Geo::Line(two)) => match name {
            "?-|" => line_perp(one, two),
            "?||" => line_parallel(one, two),
            _ => return None,
        },
        (Geo::Lseg(segment), Geo::Box(corners)) => match name {
            "?#" => box_interpt_lseg(corners, segment),
            _ => return None,
        },
        _ => return None,
    })
}

/// The result of `name` over `args`, `None` where no rule computes it.
fn computed(name: &str, args: &[Arg]) -> Option<Out> {
    use Arg::{Geo as G, Num as N};
    let none = Truth::Known(false);
    let shape = |geo: Geo| Out::Geo(geo, Truth::Known(false));
    Some(match (name, args) {
        ("area", [G(Geo::Box([high, low]))]) => {
            Out::Num(mul(&mi(&high.0, &low.0), &mi(&high.1, &low.1)))
        }
        ("area", [G(Geo::Circle(_, radius))]) => {
            Out::Num(mul(&mul(radius, radius), &known(std::f64::consts::PI)))
        }
        ("area", [G(Geo::Path(closed, points))]) => path_area(closed, points),
        ("width", [G(Geo::Box([high, low]))]) => Out::Num(mi(&high.0, &low.0)),
        ("height", [G(Geo::Box([high, low]))]) => Out::Num(mi(&high.1, &low.1)),
        ("center" | "@@" | "point", [G(Geo::Box(corners))]) => {
            shape(Geo::Point(box_center(corners)))
        }
        ("center" | "@@" | "point", [G(Geo::Circle(center, _))]) => {
            shape(Geo::Point(center.clone()))
        }
        ("@@" | "point", [G(Geo::Lseg([p, q]))]) => shape(Geo::Point((
            div(&pl(&p.0, &q.0), &known(2.0)),
            div(&pl(&p.1, &q.1), &known(2.0)),
        ))),
        ("@@" | "point", [G(Geo::Polygon(points))]) => {
            let ((x, y), radius) = poly_circle(points);
            shape(Geo::Point((after(&x, &radius), y)))
        }
        ("point", [N(x), N(y)]) => shape(Geo::Point((x.clone(), y.clone()))),
        ("diagonal" | "lseg", [G(Geo::Box([high, low]))]) => {
            shape(Geo::Lseg([high.clone(), low.clone()]))
        }
        ("lseg", [G(Geo::Point(p)), G(Geo::Point(q))]) => {
            shape(Geo::Lseg([p.clone(), q.clone()]))
        }
        ("diameter", [G(Geo::Circle(_, radius))]) => Out::Num(mul(radius, &known(2.0))),
        ("radius", [G(Geo::Circle(_, radius))]) => Out::Num(radius.clone()),
        ("isclosed", [G(Geo::Path(closed, _))]) => Out::Truth(closed.clone()),
        ("isopen", [G(Geo::Path(closed, _))]) => Out::Truth(not(closed.clone())),
        ("pclose", [G(Geo::Path(_, points))]) => {
            shape(Geo::Path(Truth::Known(true), points.clone()))
        }
        ("popen", [G(Geo::Path(_, points))]) => {
            shape(Geo::Path(Truth::Known(false), points.clone()))
        }
        ("length" | "@-@", [G(Geo::Lseg([p, q]))]) => Out::Num(point_dt(p, q)),
        ("length" | "@-@", [G(Geo::Path(closed, points))]) => {
            Out::Num(path_length(closed, points))
        }
        ("npoints" | "#", [G(Geo::Path(_, points) | Geo::Polygon(points))]) => {
            Out::Count(count(points))
        }
        ("path", [G(Geo::Polygon(points))]) => {
            shape(Geo::Path(Truth::Known(true), points.clone()))
        }
        ("polygon", [G(Geo::Box([high, low]))]) => shape(Geo::Polygon(Points::Known(vec![
            (low.0.clone(), low.1.clone()),
            (low.0.clone(), high.1.clone()),
            (high.0.clone(), high.1.clone()),
            (high.0.clone(), low.1.clone()),
        ]))),
        ("polygon", [G(Geo::Path(closed, points))]) => {
            let error = rejected("open path cannot be converted to polygon");
            match closed {
                Truth::Known(true) => shape(Geo::Polygon(points.clone())),
                Truth::Known(false) => Out::Raw(
                    format!("CAST(error({error}) AS {})", Shape::Polygon.duckdb_name()),
                    Shape::Polygon,
                ),
                Truth::Raise(error) => Out::Raw(
                    format!("CAST(error({error}) AS {})", Shape::Polygon.duckdb_name()),
                    Shape::Polygon,
                ),
                Truth::Sql(sql) => Out::Raw(
                    format!(
                        "CASE WHEN {sql} THEN CAST({} AS {name}) ELSE CAST(error({error}) AS {name}) END",
                        points_sql(points),
                        name = Shape::Polygon.duckdb_name()
                    ),
                    Shape::Polygon,
                ),
            }
        }
        ("box", [G(Geo::Point(p))]) => shape(Geo::Box([p.clone(), p.clone()])),
        ("box", [G(Geo::Point(p)), G(Geo::Point(q))]) => shape(box_construct(p, q)),
        ("box", [G(Geo::Polygon(points))]) => shape(Geo::Box(bound_box(points))),
        ("box", [G(Geo::Circle(center, radius))]) => {
            let delta = div(radius, &known(std::f64::consts::SQRT_2));
            shape(Geo::Box([
                (pl(&center.0, &delta), pl(&center.1, &delta)),
                (mi(&center.0, &delta), mi(&center.1, &delta)),
            ]))
        }
        ("bound_box", [G(Geo::Box([h1, l1])), G(Geo::Box([h2, l2]))]) => shape(Geo::Box([
            (larger(&h1.0, &h2.0), larger(&h1.1, &h2.1)),
            (smaller(&l1.0, &l2.0), smaller(&l1.1, &l2.1)),
        ])),
        ("circle", [G(Geo::Box(corners))]) => {
            let center = box_center(corners);
            let radius = point_dt(&center, &corners[0]);
            shape(Geo::Circle(center, radius))
        }
        ("circle", [G(Geo::Point(center)), N(radius)]) => {
            shape(Geo::Circle(center.clone(), radius.clone()))
        }
        ("circle", [G(Geo::Polygon(points))]) => {
            let (center, radius) = poly_circle(points);
            shape(Geo::Circle(center, radius))
        }
        ("line", [G(Geo::Point(p)), G(Geo::Point(q))]) => line_through(p, q),
        ("slope", [G(Geo::Point(p)), G(Geo::Point(q))]) => Out::Num(point_sl(p, q)),
        ("+" | "-" | "*" | "/", [G(geo), G(Geo::Point(q))]) => {
            let op = name.chars().next().unwrap_or('+');
            shape(moved_geo(op, geo, q)?)
        }
        ("+", [G(Geo::Path(c1, one)), G(Geo::Path(c2, two))]) => {
            let points = match (one, two) {
                (Points::Known(a), Points::Known(b)) => {
                    Points::Known(a.iter().chain(b.iter()).cloned().collect())
                }
                _ => Points::Sql(format!("list_concat({}, {})", points_sql(one), points_sql(two))),
            };
            Out::Geo(
                Geo::Path(c1.clone(), points),
                or(c1.clone(), c2.clone()),
            )
        }
        ("#", [G(Geo::Box(one)), G(Geo::Box(two))]) => {
            let ([h1, l1], [h2, l2]) = (one, two);
            Out::Geo(
                Geo::Box([
                    (smaller(&h1.0, &h2.0), smaller(&h1.1, &h2.1)),
                    (larger(&l1.0, &l2.0), larger(&l1.1, &l2.1)),
                ]),
                not(box_overlap(one, two)),
            )
        }
        ("#", [G(Geo::Lseg(one)), G(Geo::Lseg(two))]) => {
            finish(lseg_interpt_lseg(one, two, true), |found| {
                let at = (found[1].clone(), found[2].clone());
                Out::Geo(Geo::Point(at), not(flagged(&found[0])))
            })
        }
        ("##", [G(Geo::Point(point)), G(shape @ (Geo::Lseg(_) | Geo::Box(_)))]) => {
            let closest = match shape {
                Geo::Lseg(segment) => lseg_closept_point(segment, point),
                Geo::Box(corners) => box_closept_point(corners, point),
                _ => return None,
            };
            finish(closest, |closest| {
                let at = (closest[1].clone(), closest[2].clone());
                Out::Geo(Geo::Point(at), nan_of(&closest[0]))
            })
        }
        ("?-", [G(Geo::Line([a, _, _]))]) => Out::Truth(fp_zero(a)),
        ("?|", [G(Geo::Line([_, b, _]))]) => Out::Truth(fp_zero(b)),
        ("?-", [G(Geo::Lseg([p, q]))]) => Out::Truth(fp_eq(&p.1, &q.1)),
        ("?|", [G(Geo::Lseg([p, q]))]) => Out::Truth(fp_eq(&p.0, &q.0)),
        ("<->", [G(Geo::Point(p)), G(Geo::Point(q))]) => Out::Num(point_dt(p, q)),
        ("<->", [G(Geo::Box(one)), G(Geo::Box(two))]) => {
            Out::Num(point_dt(&box_center(one), &box_center(two)))
        }
        ("<->", [G(Geo::Circle(c1, r1)), G(Geo::Circle(c2, r2))]) => {
            let gap = mi(&point_dt(c1, c2), &pl(r1, r2));
            Out::Num(match &gap {
                Num::Sql(sql) if !simple(sql) => Num::Sql(bind(&[&gap], |names| {
                    select(&c_lt(&names[0], &known(0.0)), known(0.0), names[0].clone()).sql()
                })),
                gap => select(&c_lt(gap, &known(0.0)), known(0.0), gap.clone()),
            })
        }
        (_, [G(a), G(b)]) => Out::Truth(related(name, a, b)?),
        _ => return None,
    })
    .map(|out| match out {
        Out::Geo(geo, null) => Out::Geo(geo, or(null, none.clone())),
        out => out,
    })
}

/// A geometric function or operator `name` of `args`, `None` where neither an argument is geometric nor the call builds a point from numbers or reads text as a shape. A call PostgreSQL rejects for its argument types is refused as outside them.
pub(crate) fn geometric(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let geometric = |value: &Emitted| matches!(value.data_type, PostgresType::Geometric(_));
    let (named, only, fits) = overloads_taking(name, args);
    let outside_types = || {
        let types: Vec<String> = args.iter().map(|value| value.data_type.name()).collect();
        outside_function(
            name,
            format!("PostgreSQL has no {name} of {}", types.join(", ")),
        )
    };
    if !args.iter().any(geometric) {
        if let ([value], Some(shape)) = (
            args,
            Shape::ALL.iter().find(|shape| shape.sql_name() == name),
        ) && (matches!(value.data_type, PostgresType::Text | PostgresType::Varchar)
            || matches!(value.literal, Some(Literal::Text(_))))
        {
            let _rule = site.log.rule(CAST_RULE);
            return Some(
                cast_value(value, CastTarget::Exact(PostgresType::Geometric(*shape))).ok_or_else(
                    || refused_function(name, format!("no rule reads this text as a {name}")),
                ),
            );
        }
        if only && !fits {
            return Some(Err(outside_types()));
        }
        if name != Shape::Point.sql_name() || args.len() != POINT_COORDINATES {
            return None;
        }
    }
    if named && !fits {
        return Some(Err(outside_types()));
    }
    let _rule = site.log.rule(GEOMETRY_RULE);
    Some(evaluate(name, &resolved(name, args)))
}

/// Whether `name` has a geometric overload, whether only geometric overloads take as many arguments as `args`, and whether one of them takes `args`, as `GEOMETRY_OVERLOADS` lists them. A type name called on text or an untyped string reads it as that type; a call whose name has geometric overloads, none of which takes its arguments, is one PostgreSQL rejects.
fn overloads_taking(name: &str, args: &[Emitted]) -> (bool, bool, bool) {
    let (mut named, mut only, mut fits) = (false, false, false);
    for line in GEOMETRY_OVERLOADS.lines() {
        let mut fields = line.split('\t');
        let (Some(overload), Some(scope), Some(parameters)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if overload != name {
            continue;
        }
        named = true;
        let parameters: Vec<&str> = parameters.split(',').collect();
        if parameters.len() != args.len() {
            continue;
        }
        only |= scope == OVERLOAD_ONLY;
        fits |= parameters
            .iter()
            .zip(args)
            .all(|(parameter, value)| takes(parameter, value));
    }
    (named, only, fits)
}

/// Whether PostgreSQL passes `value` to a parameter of type `parameter`: the same shape, a number to a double or a small integer to an integer through an implicit cast, or NULL or an untyped string to any.
fn takes(parameter: &str, value: &Emitted) -> bool {
    match value.data_type {
        PostgresType::Null => true,
        _ if matches!(value.literal, Some(Literal::Text(_))) => true,
        PostgresType::Geometric(shape) => shape.sql_name() == parameter,
        data_type if PostgresType::Double.regtype() == Some(parameter) => {
            data_type.is_exact() || data_type.is_float()
        }
        PostgresType::SmallInt | PostgresType::Integer => {
            PostgresType::Integer.regtype() == Some(parameter)
        }
        _ => false,
    }
}

/// The shape of the first argument besides the one at `index`, if any is a shape.
fn other_shape(shapes: &[Option<Shape>], index: usize) -> Option<Shape> {
    for (at, shape) in shapes.iter().enumerate() {
        if at != index && shape.is_some() {
            return *shape;
        }
    }
    None
}

/// `args` with an untyped string literal beside a shape read as the type PostgreSQL resolves it to: the other operand's type where an overload takes two of it, as PostgreSQL first tries, else a point for `+`, `-`, `*` and `/`.
fn resolved(name: &str, args: &[Emitted]) -> Vec<Emitted> {
    let shapes: Vec<Option<Shape>> = args
        .iter()
        .map(|value| match value.data_type {
            PostgresType::Geometric(shape) => Some(shape),
            _ => None,
        })
        .collect();
    args.iter()
        .enumerate()
        .map(|(index, value)| {
            match (&value.literal, value.data_type, other_shape(&shapes, index)) {
                (Some(Literal::Text(_)), PostgresType::Text | PostgresType::Null, Some(other)) => {
                    let to = match name {
                        "+" | "-" | "*" | "/" if !paired_overload(name, other) => Shape::Point,
                        _ => other,
                    };
                    cast_value(value, CastTarget::Exact(PostgresType::Geometric(to)))
                        .unwrap_or_else(|| value.clone())
                }
                _ => value.clone(),
            }
        })
        .collect()
}

/// Whether `GEOMETRY_OVERLOADS` lists `name` of two `shape`s.
fn paired_overload(name: &str, shape: Shape) -> bool {
    let (start, end) = (format!("{name}\t"), format!("\t{0},{0}", shape.sql_name()));
    GEOMETRY_OVERLOADS
        .lines()
        .any(|line| line.starts_with(&start) && line.ends_with(&end))
}

/// `name` over `args`: constants folded, other arguments read once, the result NULL where an argument is.
fn evaluate(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let mut bound: Vec<(String, String)> = Vec::new();
    let mut present: Vec<String> = Vec::new();
    let mut place = |sql: String| -> String {
        let base = match simple(&sql) {
            true => sql,
            false => {
                let parameter = slot();
                bound.push((parameter.clone(), sql));
                parameter
            }
        };
        present.push(format!("{base} IS NOT NULL"));
        base
    };
    let unconverted = || {
        let types: Vec<String> = args.iter().map(|value| value.data_type.name()).collect();
        refused_function(
            name,
            format!("no rule converts {name} of {}", types.join(", ")),
        )
    };
    let mut values: Vec<Arg> = Vec::new();
    for value in args {
        values.push(match (value.data_type, &value.literal) {
            (PostgresType::Geometric(shape), Some(Literal::Shape(bits))) => {
                let coordinates: Vec<f64> = bits.iter().map(|bits| f64::from_bits(*bits)).collect();
                Arg::Geo(literal_geo(shape, &coordinates))
            }
            (PostgresType::Geometric(shape), _) => {
                Arg::Geo(column_geo(shape, &place(value.sql.clone())))
            }
            (_, Some(Literal::Float(bits))) => Arg::Num(known(f64::from_bits(*bits))),
            (data_type, Some(Literal::Number(text))) if data_type.is_exact() => {
                Arg::Num(known(text.parse().map_err(|_| unconverted())?))
            }
            (data_type, _) if data_type.is_exact() || data_type.is_float() => {
                Arg::Num(Num::Sql(place(coerced(value, PostgresType::Double, name)?)))
            }
            _ => return Err(unconverted()),
        });
    }
    let out = computed(name, &values).ok_or_else(unconverted)?;
    let mut result = rendered(out);
    if !present.is_empty() {
        result.literal = None;
        result.sql = format!(
            "CASE WHEN {} THEN {} END",
            present.join(" AND "),
            result.sql
        );
        for (parameter, sql) in bound.into_iter().rev() {
            result.sql = named(
                "pg_g",
                &parameter,
                format!(
                    "list_transform([{sql}], lambda {parameter}: {})[1]",
                    result.sql
                ),
            );
        }
    }
    Ok(result)
}

/// A result as DuckDB SQL of its PostgreSQL type, a constant folded.
fn rendered(out: Out) -> Emitted {
    let double = |sql: String| match sql.starts_with("CASE") {
        true => format!("CAST({sql} AS DOUBLE)"),
        false => sql,
    };
    match out {
        Out::Num(Num::Known(value)) => double_constant(value),
        Out::Num(number) => typed(double(number.sql()), PostgresType::Double),
        Out::Count(Num::Known(value)) => typed(format!("{}", value as i64), PostgresType::Integer),
        Out::Count(number) => typed(
            format!("CAST({} AS INTEGER)", number.sql()),
            PostgresType::Integer,
        ),
        Out::Truth(truth) => typed(truth.sql(), PostgresType::Boolean),
        Out::Raw(sql, shape) => typed(sql, PostgresType::Geometric(shape)),
        Out::Geo(geo, null) => {
            let shape = geo_shape(&geo);
            let name = shape.duckdb_name();
            let value = match (geo_known(&geo), &null) {
                (_, Truth::Known(true)) => {
                    return typed(
                        format!("CAST(NULL AS {name})"),
                        PostgresType::Geometric(shape),
                    );
                }
                (Err(error), _) => format!("CAST(error({error}) AS {name})"),
                (Ok(Some(coordinates)), Truth::Known(false)) => {
                    return shape_constant(shape, &coordinates);
                }
                (Ok(_), _) => format!("CAST({} AS {name})", geo_sql(&geo)),
            };
            let sql = match null {
                Truth::Known(_) => value,
                Truth::Raise(error) => format!("CAST(error({error}) AS {name})"),
                Truth::Sql(condition) => {
                    format!("CASE WHEN {condition} THEN NULL ELSE {value} END")
                }
            };
            typed(sql, PostgresType::Geometric(shape))
        }
    }
}
