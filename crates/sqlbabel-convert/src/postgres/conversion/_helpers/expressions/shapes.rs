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
use crate::postgres::conversion::_helpers::support::tree::refused_function;
use crate::postgres::conversion::_helpers::support::typing::CastTarget;
use crate::postgres::conversion::constants::{
    CAST_RULE, DIVISION_ERROR, FLOAT_OVERFLOW_ERROR, FLOAT_UNDERFLOW_ERROR, GEO_EPSILON,
    GEOMETRY_RULE,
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
            Num::Known(constant) => (*constant != 0.0).then(String::new),
            _ => Some(format!("{} <> 0", value.sql())),
        };
        let infinite = Some(format!("isinf({result})"));
        let vanished = Some(format!("{result} = 0"));
        let mut checks: Vec<(Option<Vec<String>>, String)> = Vec::new();
        match op {
            '/' => {
                let zero = match b {
                    Num::Known(constant) => (*constant == 0.0).then(String::new),
                    _ => Some(format!("{} = 0", b.sql())),
                };
                let number = match a {
                    Num::Known(constant) => (!constant.is_nan()).then(String::new),
                    _ => Some(format!("NOT isnan({})", a.sql())),
                };
                checks.push((check_conditions(vec![zero, number]), DIVISION_ERROR.to_owned()));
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
        let checks = checks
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
        '/' if y == 0.0 && !x.is_nan() => Some(DIVISION_ERROR),
        '/' if result.is_infinite() && !x.is_infinite() => Some(FLOAT_OVERFLOW_ERROR),
        '/' if result == 0.0 && x != 0.0 && !y.is_infinite() => Some(FLOAT_UNDERFLOW_ERROR),
        '/' => None,
        _ if result.is_infinite() && !x.is_infinite() && !y.is_infinite() => {
            Some(FLOAT_OVERFLOW_ERROR)
        }
        '*' if result == 0.0 && x != 0.0 && y != 0.0 => Some(FLOAT_UNDERFLOW_ERROR),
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

fn is_nan(a: &Num) -> Truth {
    match a {
        Num::Known(x) => Truth::Known(x.is_nan()),
        Num::Sql(sql) => Truth::Sql(format!("isnan({sql})")),
        Num::Raise(error) => Truth::Raise(error.clone()),
    }
}

fn is_inf(a: &Num) -> Truth {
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
            b => Truth::Sql(format!("CASE WHEN {condition} THEN {} ELSE FALSE END", b.sql())),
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
    compare(a, b, |a, b| and(order("<", a, b), not(is_nan(b))))
}

fn c_le(a: &Num, b: &Num) -> Truth {
    compare(a, b, |a, b| and(order("<=", a, b), not(is_nan(b))))
}

fn c_gt(a: &Num, b: &Num) -> Truth {
    compare(a, b, |a, b| and(order(">", a, b), not(is_nan(a))))
}

fn c_ge(a: &Num, b: &Num) -> Truth {
    compare(a, b, |a, b| and(order(">=", a, b), not(is_nan(a))))
}

fn epsilon() -> Num {
    known(GEO_EPSILON)
}

/// `FPeq`: `a == b || fabs(a - b) <= EPSILON`.
fn fp_eq(a: &Num, b: &Num) -> Truth {
    compare(a, b, |a, b| {
        or(
            and(order("=", a, b), not(is_nan(a))),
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
        if small == 0.0 {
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
        or(is_nan(&p.0), is_nan(&p.1)),
        or(is_nan(&q.0), is_nan(&q.1)),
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
            select(&order(beyond, axis(point), total), axis(point).clone(), total.clone())
        })
    };
    let x = |point: &Pt| -> &Num { &point.0 };
    let y = |point: &Pt| -> &Num { &point.1 };
    [
        (bound(&first.0, x, ">"), bound(&first.1, y, ">")),
        (bound(&first.0, x, "<"), bound(&first.1, y, "<")),
    ]
}

/// poly_to_circle: the mean of the points, and their mean distance from it.
fn poly_circle(points: &Points) -> (Pt, Num) {
    let total = count(points);
    let sum = |axis: fn(&Pt) -> &Num| {
        fold(points, known(0.0), false, |acc, point, _, _| pl(acc, axis(point)))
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
