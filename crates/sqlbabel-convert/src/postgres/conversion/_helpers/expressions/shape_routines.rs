//! The geo_ops.c routines that compute several values together, such as an intersection's point and whether there is one, and the closest points and intersections built on them: each group of values is bound once, through a lambda, where it is read.

use crate::postgres::conversion::_helpers::expressions::shapes::{
    Num, Out, Pt, Truth, bind, box_holds, box_overlap, c_lt, div, fp_eq, fp_zero, known, larger,
    line_construct, mi, mul, named, not, or, order, pl, plain, point_dt, point_eq, point_invsl,
    point_sl, rendered, select, select_truth, simple, slot, smaller, then,
};
use crate::postgres::conversion::constants::{DOUBLE_ZERO, FLAG_TRUE};
use crate::postgres::conversion::models::PostgresType;

/// Values a routine computes together: each folded or repeatable, or DuckDB SQL of a DOUBLE list holding them, bound once where it is read. Where the list sits inside a CASE branch it is computed only on that branch, as PostgreSQL computes the routine only there.
pub(crate) enum Group {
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
pub(super) fn finish(group: Group, body: impl FnOnce(&[Num]) -> Out) -> Out {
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
        Truth::Known(value) => known(if value { FLAG_TRUE } else { DOUBLE_ZERO }),
        Truth::Sql(sql) => Num::Sql(format!("CAST({sql} AS DOUBLE)")),
        Truth::Raise(error) => Num::Raise(error),
    }
}

/// The boolean a group holds as `flag` wrote it.
pub(super) fn flagged(value: &Num) -> Truth {
    match value {
        Num::Known(number) => Truth::Known(*number == FLAG_TRUE),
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
pub(super) fn unsigned(value: &Num) -> Num {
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
pub(super) fn lseg_interpt_lseg(l1: &[Pt; 2], l2: &[Pt; 2], with_point: bool) -> Group {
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
pub(super) fn lseg_closept_point(segment: &[Pt; 2], point: &Pt) -> Group {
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
pub(super) fn box_closept_point(corners: &[Pt; 2], point: &Pt) -> Group {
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
pub(super) fn box_interpt_lseg(corners: &[Pt; 2], segment: &[Pt; 2]) -> Truth {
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
