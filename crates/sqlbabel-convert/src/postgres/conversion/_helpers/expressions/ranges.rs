//! Ranges and multiranges of `integer`, `bigint`, `numeric` and `date`, and the range types a script created over `float8` or `integer`, as rangetypes.c and multirangetypes.c read, write and compute them. A range is a struct of its lower and upper bound, each `{inf, value, step}`: `inf` -1 for minus infinity, 0 for a value and 1 for plus infinity, `value` NULL when infinite, and `step` 0 for an inclusive bound, 1 for an exclusive lower and -1 for an exclusive upper bound, so DuckDB orders bounds as `range_cmp_bounds` does. An empty range's bounds are `inf` 2 and -2, past every other bound, which makes most operators plain comparisons that stay NULL where an operand is. A `numrange` also keeps each bound's scale, which its text shows. A multirange is the list of its ranges, sorted, none empty and no two touching. A constant is read and canonicalised at convert time.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::datetimes::datetime_literal;
use crate::postgres::conversion::_helpers::expressions::geometry::{
    float_sql, float_text, number_sql,
};
use crate::postgres::conversion::_helpers::expressions::literals::{Decimal, quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::network::{
    BINARY, off_family, overloads_known, plain,
};
use crate::postgres::conversion::_helpers::expressions::operators::coerced;
use crate::postgres::conversion::_helpers::expressions::texts::{
    integer_text, numeric_text, plain_float, special_float,
};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::postgres::conversion::constants::{
    BIGINT_OVERFLOW_ERROR, CLOCK_FIELD_DIGITS, DATE_RANGE_ERROR, DATE_TEXT_LENGTH, DOUBLE_ZERO,
    HOURS_PER_DAY, INTEGER_OVERFLOW_ERROR, MINUTES_PER_HOUR, RANGE_RULE, SECONDS_PER_MINUTE,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType, Subtype};

/// The errors PostgreSQL raises building ranges, as its messages read them.
const LOWER_ABOVE_ERROR: &str = "range lower bound must be less than or equal to range upper bound";
const UNION_ERROR: &str = "result of range union would not be contiguous";
const DIFFERENCE_ERROR: &str = "result of range difference would not be contiguous";
const NULL_MEMBER_ERROR: &str = "multirange values cannot contain null members";
const DATE_BEFORE_ERROR: &str =
    "no rule writes a range bound of a date before year 1 as PostgreSQL does";
/// The error a range of a script's float8 range type raises for a bound of -0, which compares equal to 0 but which DuckDB's `least` and `greatest` do not pick as range_intersect and range_union do.
const NEGATIVE_ZERO_ERROR: &str = "no rule keeps a -0 bound of a float8 range";
/// The error a range constant raises where no rule shows how PostgreSQL reads its bound.
const UNREAD_BOUND_ERROR: &str = "no rule reads this text as PostgreSQL reads a range bound";
/// What reading a range bound returns where a `timestamptz` has no offset, so the session's zone reads it at run time.
const ZONELESS: &str = "zoneless";
/// Microseconds in a second and in a day, and the day of 0001-01-01 from 1970.
const MICROS_PER_SECOND: i128 = 1_000_000;
const MICROS_PER_DAY: i128 = 86_400 * MICROS_PER_SECOND;
const FIRST_DAY: i128 = -719_162;
/// The most digits of a second's fraction, and the most hours an offset names.
const FRACTION_DIGITS: u32 = 6;
const OFFSET_HOURS: i128 = 16;
/// The digits after the point of the decimal holding a `numrange` bound.
const NUMERIC_SCALE: u32 = 18;
/// The most digits before the point that decimal holds.
const NUMERIC_WHOLE: usize = 20;
/// The day count of 1970-01-01 from 0000-03-01, where the civil calendar sum starts.
const EPOCH_DAYS: i128 = 719_468;
/// The places of the dashes in `YYYY-MM-DD`.
const YEAR_DASH: usize = 4;
const MONTH_DASH: usize = 7;
/// February, the last month the civil calendar sums, which start in March, count with the year before.
const FEBRUARY: i128 = 2;
/// The months from March before the civil year turns.
const MONTHS_TO_JANUARY: i128 = 10;
/// The operators and functions PostgreSQL has on ranges and multiranges of one subtype.
const KNOWN: &[&str] = &[
    "&&",
    "@>",
    "<@",
    "<<",
    ">>",
    "&<",
    "&>",
    "-|-",
    "+",
    "-",
    "*",
    "lower",
    "upper",
    "isempty",
    "lower_inc",
    "upper_inc",
    "lower_inf",
    "upper_inf",
    "range_merge",
    "multirange",
];

/// The functions every PostgreSQL overload of which takes only range or multirange arguments.
const RANGE_FUNCTIONS: &[&str] = &[
    "isempty",
    "lower_inc",
    "upper_inc",
    "lower_inf",
    "upper_inf",
    "range_merge",
    "multirange",
];

/// One bound as DuckDB holds it; `value` is the integer, the numeric scaled by 10^18, the date's day from 1970, `i128::MAX` and `MIN` for its infinities, or a float8's bits ordered as float8 compares them (`float_key`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bound {
    inf: i8,
    value: i128,
    step: i8,
    scale: u32,
}

impl Bound {
    /// The bound's place in `range_cmp_bounds` order.
    fn key(self) -> (i8, i128, i8) {
        match self.inf {
            0 => (0, self.value, self.step),
            inf => (inf, 0, self.step),
        }
    }
}

/// A range constant: empty, or its lower and upper bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Range {
    Empty,
    Span(Bound, Bound),
}

/// A range operand's parts as DuckDB SQL.
struct Parts {
    lo: String,
    hi: String,
    lo_scale: String,
    hi_scale: String,
}

impl Parts {
    /// The parts of the range `sql` names.
    fn of(sql: &str) -> Parts {
        Parts {
            lo: format!("{sql}['lo']"),
            hi: format!("{sql}['hi']"),
            lo_scale: format!("{sql}['lo_scale']"),
            hi_scale: format!("{sql}['hi_scale']"),
        }
    }
}

/// A bound picked for a result, with its scale.
type Pick = (String, String);

/// An operator or function on ranges or multiranges, or a range constructor; `None` where neither applies, so the caller's rules apply.
pub(crate) fn ranges(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if let Some(sub) = constructed(name) {
        let _rule = site.log.rule(RANGE_RULE);
        return Some(constructor(name, sub, args));
    }
    if let Some(sub) = Subtype::ALL
        .iter()
        .find(|sub| sub.multirange_name() == name)
    {
        let _rule = site.log.rule(RANGE_RULE);
        return Some(multirange_constructor(name, *sub, args));
    }
    let Some(first) = args.iter().find_map(|value| subtype(value.data_type)) else {
        return off_family(name, args, (RANGE_FUNCTIONS, RANGE_RULE), site);
    };
    let _rule = site.log.rule(RANGE_RULE);
    let types = || {
        args.iter()
            .map(|value| value.data_type.name())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if args
        .iter()
        .any(|value| value.data_type == PostgresType::Null)
    {
        return Some(Err(refused_function(
            name,
            format!("no rule converts {name} of a bare NULL"),
        )));
    }
    let kind = args
        .iter()
        .map(|value| value.data_type)
        .find(|data_type| subtype(*data_type).is_some())?;
    let args: Vec<Emitted> = args
        .iter()
        .map(|value| match &value.literal {
            Some(Literal::Text(text)) if args.len() == BINARY => range_literal(text, kind),
            _ => value.clone(),
        })
        .collect();
    let same = args
        .iter()
        .all(|value| subtype(value.data_type) == Some(first));
    let converted = match (name, args.as_slice()) {
        ("@>", [x, e]) if element_of(e, first) => Some(Ok(holds(x, e, first))),
        ("<@", [e, x]) if element_of(e, first) => Some(Ok(holds(x, e, first))),
        ("range_merge", [x, y]) if same && is_range(x) && is_range(y) => Some(merged(x, y, first)),
        (_, [x, y]) if same && is_range(x) && is_range(y) => range_operator(name, x, y, first),
        (_, [x, y]) if same && is_multi(x) && is_multi(y) => multi_operator(name, x, y, first),
        (_, [x]) if is_range(x) => range_function(name, x, first),
        (_, [x]) if is_multi(x) => multi_function(name, x, first),
        _ => None,
    };
    Some(converted.unwrap_or_else(|| {
        let known =
            KNOWN.contains(&name) && args.iter().all(|value| subtype(value.data_type).is_some());
        Err(match overloads_known(name, RANGE_FUNCTIONS) && !known {
            true => outside_function(name, format!("PostgreSQL has no {name} of {}", types())),
            false => refused_function(name, format!("no rule converts {name} of {}", types())),
        })
    }))
}

/// Whether `value` is of `sub`'s bound type, which `anyelement` beside a range or multirange must be exactly.
fn element_of(value: &Emitted, sub: Subtype) -> bool {
    match sub {
        Subtype::Num => matches!(value.data_type, PostgresType::Numeric { .. }),
        _ => sub.element() == Some(value.data_type),
    }
}

/// Whether the range or multirange `x` holds the value `e`, NULL where either is.
fn holds(x: &Emitted, e: &Emitted, sub: Subtype) -> Emitted {
    let value = match sub {
        Subtype::Num | Subtype::Int8 => format!("CAST({} AS {})", e.sql, sub.value_duckdb()),
        _ => e.sql.clone(),
    };
    let point = format!("{{'inf': 0, 'value': {value}, 'step': 0}}");
    let sql = match x.data_type {
        PostgresType::Multirange(_) => bind(x, "rg_m", |m| {
            format!(
                "len(list_filter({m}, lambda rg_r: rg_r['lo'] <= {point} AND {point} <= rg_r['hi'])) > 0"
            )
        }),
        _ => bind(x, "rg_a", |r| {
            format!("{r}['lo'] <= {point} AND {point} <= {r}['hi']")
        }),
    };
    let checked = match e.literal {
        Some(_) => sql,
        None => format!("CASE WHEN {} IS NOT NULL THEN {sql} END", e.sql),
    };
    typed(format!("({checked})"), PostgresType::Boolean)
}

/// The subtype of a range or multirange type.
fn subtype(data_type: PostgresType) -> Option<Subtype> {
    match data_type {
        PostgresType::Range(sub) | PostgresType::Multirange(sub) => Some(sub),
        _ => None,
    }
}

/// Whether `value` is a range.
fn is_range(value: &Emitted) -> bool {
    matches!(value.data_type, PostgresType::Range(_))
}

/// Whether `value` is a multirange.
fn is_multi(value: &Emitted) -> bool {
    matches!(value.data_type, PostgresType::Multirange(_))
}

/// The subtype a range constructor's name builds.
fn constructed(name: &str) -> Option<Subtype> {
    Subtype::ALL
        .iter()
        .copied()
        .find(|sub| sub.range_name() == name)
}

/// `body` over the range or multirange `value`, bound once by a lambda named `name` where its SQL is more than a column.
fn bind(value: &Emitted, name: &str, body: impl FnOnce(&str) -> String) -> String {
    if plain(&value.sql) {
        return body(&value.sql);
    }
    format!(
        "list_transform([{}], lambda {name}: {})[1]",
        value.sql,
        body(name)
    )
}

/// `body` behind a check that each of `values`, as SQL, is not NULL; a constant needs none.
fn not_null(values: &[(&Emitted, &str)], body: String) -> String {
    let checks: Vec<String> = values
        .iter()
        .filter(|(value, _)| value.literal.is_none())
        .map(|(_, sql)| format!("{sql} IS NOT NULL"))
        .collect();
    match checks.is_empty() {
        true => body,
        false => format!("CASE WHEN {} THEN {body} END", checks.join(" AND ")),
    }
}

/// The empty range of `sub`.
fn empty_sql(sub: Subtype) -> String {
    let null = format!("CAST(NULL AS {})", sub.value_duckdb());
    let lo = format!("{{'inf': 2, 'value': {null}, 'step': 1}}");
    let hi = format!("{{'inf': -2, 'value': {null}, 'step': -1}}");
    built(sub, (&lo, "0"), (&hi, "0"))
}

/// A range of `sub` from its bounds, each with its scale.
fn built(sub: Subtype, lo: (&str, &str), hi: (&str, &str)) -> String {
    match sub {
        Subtype::Num => format!(
            "{{'lo': {}, 'hi': {}, 'lo_scale': {}, 'hi_scale': {}}}",
            lo.0, hi.0, lo.1, hi.1
        ),
        _ => format!("{{'lo': {}, 'hi': {}}}", lo.0, hi.0),
    }
}

/// The lower bound of `a` where `condition` holds, else of `b`, with its scale.
fn pick(condition: &str, a: (&str, &str), b: (&str, &str)) -> Pick {
    (
        format!("if({condition}, {}, {})", a.0, b.0),
        format!("if({condition}, {}, {})", a.1, b.1),
    )
}

/// Two bounds, each with its scale, and the condition under which the first is the one picked.
struct Choice<'a> {
    condition: String,
    first: (&'a str, &'a str),
    second: (&'a str, &'a str),
}

/// The lesser (`least`) or greater bound of a choice; `numrange` picks by its condition, as `range_union_internal` and `range_intersect_internal` pick, so the scale goes with its bound.
fn extreme(sub: Subtype, function: &str, choice: Choice<'_>) -> Pick {
    match sub {
        Subtype::Num => pick(&choice.condition, choice.first, choice.second),
        _ => (
            format!("{function}({}, {})", choice.first.0, choice.second.0),
            String::new(),
        ),
    }
}

/// Whether the upper bound `u` meets the lower bound `l`, as `bounds_adjacent` finds: one value, one bound inclusive.
fn meets(u: &str, l: &str) -> String {
    format!(
        "{u}['inf'] = {l}['inf'] AND {u}['value'] = {l}['value'] AND {l}['step'] = {u}['step'] + 1"
    )
}

/// The bound just past `bound`: an upper bound turned into the lower bound of what follows it.
fn after(bound: &str) -> String {
    format!("{{'inf': {bound}['inf'], 'value': {bound}['value'], 'step': {bound}['step'] + 1}}")
}

/// The bound just before `bound`: a lower bound turned into the upper bound of what precedes it.
fn before(bound: &str) -> String {
    format!("{{'inf': {bound}['inf'], 'value': {bound}['value'], 'step': {bound}['step'] - 1}}")
}

/// Whether ranges `a` and `b` overlap.
fn overlap(a: &Parts, b: &Parts) -> String {
    format!("{} <= {} AND {} <= {}", a.lo, b.hi, b.lo, a.hi)
}

/// Whether range `a` contains range `b`; an empty `b` is in every range.
fn contains(a: &Parts, b: &Parts) -> String {
    format!("{} <= {} AND {} <= {}", a.lo, b.lo, b.hi, a.hi)
}

/// Whether range `a` is strictly left of range `b`, neither empty.
fn left_of(a: &Parts, b: &Parts) -> String {
    format!("{} < {} AND {} < {}", a.hi, b.lo, a.lo, b.hi)
}

/// The intersection of ranges `a` and `b`.
fn intersection(sub: Subtype, a: &Parts, b: &Parts) -> String {
    let lo = extreme(
        sub,
        "greatest",
        Choice {
            condition: format!("{} >= {}", a.lo, b.lo),
            first: (&a.lo, &a.lo_scale),
            second: (&b.lo, &b.lo_scale),
        },
    );
    let hi = extreme(
        sub,
        "least",
        Choice {
            condition: format!("{} <= {}", a.hi, b.hi),
            first: (&a.hi, &a.hi_scale),
            second: (&b.hi, &b.hi_scale),
        },
    );
    format!(
        "CASE {} WHEN TRUE THEN {} WHEN FALSE THEN {} END",
        overlap(a, b),
        built(sub, (&lo.0, &lo.1), (&hi.0, &hi.1)),
        empty_sql(sub)
    )
}

/// The smallest range holding ranges `a` and `b`, an empty one leaving the other.
fn span(sub: Subtype, a: &Parts, b: &Parts) -> String {
    let lo = extreme(
        sub,
        "least",
        Choice {
            condition: format!("{} < {}", a.lo, b.lo),
            first: (&a.lo, &a.lo_scale),
            second: (&b.lo, &b.lo_scale),
        },
    );
    let hi = extreme(
        sub,
        "greatest",
        Choice {
            condition: format!("{} > {}", a.hi, b.hi),
            first: (&a.hi, &a.hi_scale),
            second: (&b.hi, &b.hi_scale),
        },
    );
    built(sub, (&lo.0, &lo.1), (&hi.0, &hi.1))
}

/// What is left of range `r` after taking out range `s`, as `range_minus_internal` computes it; `whole` is `r` itself.
fn difference(sub: Subtype, r: &Parts, s: &Parts, whole: &str) -> String {
    let left = built(sub, (&r.lo, &r.lo_scale), (&before(&s.lo), &s.lo_scale));
    let right = built(sub, (&after(&s.hi), &s.hi_scale), (&r.hi, &r.hi_scale));
    format!(
        "CASE WHEN {rlo} > {shi} OR {rhi} < {slo} THEN {whole} \
         WHEN {rlo} < {slo} AND {rhi} > {shi} THEN error({}) \
         WHEN {rlo} >= {slo} AND {rhi} <= {shi} THEN {} \
         WHEN {rlo} < {slo} THEN {left} WHEN {rlo} >= {slo} THEN {right} END",
        rejected(DIFFERENCE_ERROR),
        empty_sql(sub),
        rlo = r.lo,
        rhi = r.hi,
        slo = s.lo,
        shi = s.hi,
    )
}

/// A binary operator on two ranges of `sub`.
fn range_operator(
    name: &str,
    x: &Emitted,
    y: &Emitted,
    sub: Subtype,
) -> Option<Result<Emitted, Refusal>> {
    let boolean = |body: fn(&Parts, &Parts) -> String, swap: bool| {
        let sql = bind(x, "rg_a", |a| {
            bind(y, "rg_b", |b| match swap {
                false => body(&Parts::of(a), &Parts::of(b)),
                true => body(&Parts::of(b), &Parts::of(a)),
            })
        });
        Some(Ok(typed(format!("({sql})"), PostgresType::Boolean)))
    };
    let range = |sql: String| Some(Ok(typed(sql, PostgresType::Range(sub))));
    match name {
        "&&" => boolean(overlap, false),
        "@>" => boolean(contains, false),
        "<@" => boolean(contains, true),
        "<<" => boolean(left_of, false),
        ">>" => boolean(left_of, true),
        "&<" => boolean(
            |a, b| format!("{} <= {} AND {} <= {}", a.hi, b.hi, a.lo, b.hi),
            false,
        ),
        "&>" => boolean(
            |a, b| format!("{} >= {} AND {} >= {}", a.lo, b.lo, a.hi, b.lo),
            false,
        ),
        "-|-" => boolean(
            |a, b| format!("{} OR {}", meets(&a.hi, &b.lo), meets(&b.hi, &a.lo)),
            false,
        ),
        "+" => range(bind(x, "rg_a", |a| {
            bind(y, "rg_b", |b| {
                let (a, b) = (Parts::of(a), Parts::of(b));
                format!(
                    "CASE {} < {} AND {} < {} OR {} < {} AND {} < {} WHEN TRUE THEN error({}) WHEN FALSE THEN {} END",
                    after(&a.hi),
                    b.lo,
                    a.lo,
                    b.hi,
                    after(&b.hi),
                    a.lo,
                    b.lo,
                    a.hi,
                    rejected(UNION_ERROR),
                    span(sub, &a, &b)
                )
            })
        })),
        "*" => range(bind(x, "rg_a", |a| {
            bind(y, "rg_b", |b| {
                intersection(sub, &Parts::of(a), &Parts::of(b))
            })
        })),
        "-" => range(bind(x, "rg_a", |a| {
            bind(y, "rg_b", |b| {
                difference(sub, &Parts::of(a), &Parts::of(b), a)
            })
        })),
        _ => None,
    }
}

/// `range_merge` of two ranges: the smallest range holding both.
fn merged(x: &Emitted, y: &Emitted, sub: Subtype) -> Result<Emitted, Refusal> {
    let sql = bind(x, "rg_a", |a| {
        bind(y, "rg_b", |b| {
            not_null(&[(x, a), (y, b)], span(sub, &Parts::of(a), &Parts::of(b)))
        })
    });
    Ok(typed(sql, PostgresType::Range(sub)))
}

/// A function of one range of `sub`.
fn range_function(name: &str, x: &Emitted, sub: Subtype) -> Option<Result<Emitted, Refusal>> {
    let value_type = sub.element();
    let sql = |body: &dyn Fn(&str) -> String| bind(x, "rg_a", body);
    let boolean = |body: &dyn Fn(&str) -> String| {
        Some(Ok(typed(format!("({})", sql(body)), PostgresType::Boolean)))
    };
    match name {
        "lower" | "upper" => {
            let side = match name {
                "lower" => "lo",
                _ => "hi",
            };
            Some(
                value_type
                    .map(|to| typed(sql(&|r| format!("{r}['{side}']['value']")), to))
                    .ok_or_else(|| scale_refusal(name)),
            )
        }
        "isempty" => boolean(&|r| format!("{r}['lo']['inf'] = 2")),
        "lower_inc" => boolean(&|r| format!("{r}['lo']['step'] = 0")),
        "upper_inc" => boolean(&|r| format!("{r}['hi']['step'] = 0")),
        "lower_inf" => boolean(&|r| format!("{r}['lo']['inf'] = -1")),
        "upper_inf" => boolean(&|r| format!("{r}['hi']['inf'] = 1")),
        "multirange" => Some(Ok(typed(
            sql(&|r| {
                format!(
                    "CASE WHEN {r}['lo']['inf'] = 2 THEN CAST([] AS {}) WHEN {r} IS NOT NULL THEN [{r}] END",
                    PostgresType::Multirange(sub).duckdb_name()
                )
            }),
            PostgresType::Multirange(sub),
        ))),
        _ => None,
    }
}

/// The refusal of a `numrange` bound as a value, whose scale is its own.
fn scale_refusal(name: &str) -> Refusal {
    refused_function(
        name,
        format!(
            "no rule returns a numrange bound from {name} with the scale PostgreSQL keeps for it"
        ),
    )
}

/// A function of one multirange of `sub`: the range functions read its first or last range, false where it has none.
fn multi_function(name: &str, x: &Emitted, sub: Subtype) -> Option<Result<Emitted, Refusal>> {
    let value_type = sub.element();
    let sql = |body: &dyn Fn(&str) -> String| bind(x, "rg_m", body);
    let boolean = |body: &dyn Fn(&str) -> String| {
        Some(Ok(typed(format!("({})", sql(body)), PostgresType::Boolean)))
    };
    match name {
        "lower" => Some(
            value_type
                .map(|to| typed(sql(&|m| format!("{m}[1]['lo']['value']")), to))
                .ok_or_else(|| scale_refusal(name)),
        ),
        "upper" => Some(
            value_type
                .map(|to| typed(sql(&|m| format!("{m}[-1]['hi']['value']")), to))
                .ok_or_else(|| scale_refusal(name)),
        ),
        "isempty" => boolean(&|m| format!("len({m}) = 0")),
        "lower_inc" => boolean(&|m| format!("len({m}) > 0 AND {m}[1]['lo']['step'] = 0")),
        "upper_inc" => boolean(&|m| format!("len({m}) > 0 AND {m}[-1]['hi']['step'] = 0")),
        "lower_inf" => boolean(&|m| format!("len({m}) > 0 AND {m}[1]['lo']['inf'] = -1")),
        "upper_inf" => boolean(&|m| format!("len({m}) > 0 AND {m}[-1]['hi']['inf'] = 1")),
        _ => None,
    }
}

/// A binary operator on two multiranges of `sub`.
fn multi_operator(
    name: &str,
    x: &Emitted,
    y: &Emitted,
    sub: Subtype,
) -> Option<Result<Emitted, Refusal>> {
    let (r, s) = (Parts::of("rg_r"), Parts::of("rg_s"));
    let both = |a: &str, b: &str, body: String| format!("len({a}) * len({b}) > 0 AND {body}");
    let boolean = |body: &dyn Fn(&str, &str) -> String| {
        let sql = bind(x, "rg_a", |a| bind(y, "rg_b", |b| body(a, b)));
        Some(Ok(typed(format!("({sql})"), PostgresType::Boolean)))
    };
    let multi = |body: &dyn Fn(&str, &str) -> String| {
        let sql = bind(x, "rg_a", |a| bind(y, "rg_b", |b| body(a, b)));
        Some(Ok(typed(sql, PostgresType::Multirange(sub))))
    };
    let contained = |outer: &str, inner: &str, outer_value: &Emitted| {
        not_null(
            &[(outer_value, outer)],
            format!(
                "len(list_filter({inner}, lambda rg_s: len(list_filter({outer}, lambda rg_r: {})) = 0)) = 0",
                contains(&r, &s)
            ),
        )
    };
    match name {
        "&&" => boolean(&|a, b| {
            not_null(
                &[(y, b)],
                format!(
                    "len(list_filter({a}, lambda rg_r: len(list_filter({b}, lambda rg_s: {})) > 0)) > 0",
                    overlap(&r, &s)
                ),
            )
        }),
        "@>" => boolean(&|a, b| contained(a, b, x)),
        "<@" => boolean(&|a, b| contained(b, a, y)),
        "<<" => boolean(&|a, b| both(a, b, format!("{a}[-1]['hi'] < {b}[1]['lo']"))),
        ">>" => boolean(&|a, b| both(a, b, format!("{b}[-1]['hi'] < {a}[1]['lo']"))),
        "&<" => boolean(&|a, b| both(a, b, format!("{a}[-1]['hi'] <= {b}[-1]['hi']"))),
        "&>" => boolean(&|a, b| both(a, b, format!("{a}[1]['lo'] >= {b}[1]['lo']"))),
        "-|-" => boolean(&|a, b| {
            both(
                a,
                b,
                format!(
                    "({} OR {})",
                    meets(&format!("{a}[-1]['hi']"), &format!("{b}[1]['lo']")),
                    meets(&format!("{b}[-1]['hi']"), &format!("{a}[1]['lo']"))
                ),
            )
        }),
        "+" => multi(&|a, b| canonical(sub, &format!("{a} || {b}"))),
        "-" => multi(&|a, b| {
            let pieces = format!(
                "CASE WHEN {rlo} > {shi} OR {rhi} < {slo} THEN [rg_r] ELSE list_filter([CASE WHEN {rlo} < {slo} THEN {} END, \
                 CASE WHEN {rhi} > {shi} THEN {} END], lambda rg_p: rg_p IS NOT NULL) END",
                built(sub, (&r.lo, &r.lo_scale), (&before(&s.lo), &s.lo_scale)),
                built(sub, (&after(&s.hi), &s.hi_scale), (&r.hi, &r.hi_scale)),
                rlo = r.lo,
                rhi = r.hi,
                slo = s.lo,
                shi = s.hi,
            );
            format!(
                "list_reduce({b}, lambda rg_acc, rg_s: flatten(list_transform(rg_acc, lambda rg_r: {pieces})), {a})"
            )
        }),
        "*" => multi(&|a, b| not_null(&[(y, b)], multi_intersection(sub, a, b))),
        _ => None,
    }
}

/// The intersection of multiranges `a` and `b`, both not NULL: each pair's overlap, in order.
fn multi_intersection(sub: Subtype, a: &str, b: &str) -> String {
    let (r, s) = (Parts::of("rg_r"), Parts::of("rg_s"));
    let lo = extreme(
        sub,
        "greatest",
        Choice {
            condition: format!("{} >= {}", r.lo, s.lo),
            first: (&r.lo, &r.lo_scale),
            second: (&s.lo, &s.lo_scale),
        },
    );
    let hi = extreme(
        sub,
        "least",
        Choice {
            condition: format!("{} <= {}", r.hi, s.hi),
            first: (&r.hi, &r.hi_scale),
            second: (&s.hi, &s.hi_scale),
        },
    );
    format!(
        "list_filter(flatten(list_transform({a}, lambda rg_r: list_transform({b}, lambda rg_s: CASE WHEN {} THEN {} END))), lambda rg_p: rg_p IS NOT NULL)",
        overlap(&r, &s),
        built(sub, (&lo.0, &lo.1), (&hi.0, &hi.1))
    )
}

/// The list of ranges `list` as a multirange, as `multirange_canonicalize` makes one: sorted, empties dropped, touching ranges merged.
fn canonical(sub: Subtype, list: &str) -> String {
    let last = Parts::of("rg_acc[-1]");
    let r = Parts::of("rg_r");
    let lo = extreme(
        sub,
        "least",
        Choice {
            condition: format!("{} < {}", last.lo, r.lo),
            first: (&last.lo, &last.lo_scale),
            second: (&r.lo, &r.lo_scale),
        },
    );
    let hi = extreme(
        sub,
        "greatest",
        Choice {
            condition: format!("{} > {}", last.hi, r.hi),
            first: (&last.hi, &last.hi_scale),
            second: (&r.hi, &r.hi_scale),
        },
    );
    format!(
        "list_reduce(list_sort(list_filter({list}, lambda rg_r: rg_r['lo']['inf'] <> 2)), lambda rg_acc, rg_r: \
         CASE WHEN {} <= {} OR {} THEN rg_acc[:-2] || [{}] ELSE rg_acc || [rg_r] END, CAST([] AS {}))",
        r.lo,
        last.hi,
        meets(&last.hi, &r.lo),
        built(sub, (&lo.0, &lo.1), (&hi.0, &hi.1)),
        PostgresType::Multirange(sub).duckdb_name()
    )
}

/// `range_agg` or `range_intersect_agg` over `list`, the SQL of the list of the group's values that are not NULL, NULL where there are none.
pub(crate) fn range_aggregate(name: &str, data_type: PostgresType, list: &str) -> Option<Emitted> {
    let result = match data_type {
        PostgresType::Range(sub) | PostgresType::Multirange(sub) => match name {
            "range_agg" => PostgresType::Multirange(sub),
            _ => data_type,
        },
        _ => return None,
    };
    let sql = match (name, data_type) {
        ("range_agg", PostgresType::Range(sub)) => canonical(sub, list),
        ("range_agg", PostgresType::Multirange(sub)) => canonical(sub, &format!("flatten({list})")),
        ("range_intersect_agg", PostgresType::Range(sub)) => format!(
            "list_reduce({list}, lambda rg_a, rg_b: {})",
            intersection(sub, &Parts::of("rg_a"), &Parts::of("rg_b"))
        ),
        ("range_intersect_agg", PostgresType::Multirange(sub)) => format!(
            "list_reduce({list}, lambda rg_a, rg_b: {})",
            multi_intersection(sub, "rg_a", "rg_b")
        ),
        _ => return None,
    };
    Some(typed(sql, result))
}

/// The constructor of a range type the script created, `name(lower, upper[, flags])`.
pub(crate) fn created_range(
    name: &str,
    sub: Subtype,
    args: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(RANGE_RULE);
    constructor(name, sub, args)
}

/// A range constructor, `int4range(lower, upper[, flags])` and its kin, as `range_constructor2` and `3` build one: a discrete range moves an exclusive lower and an inclusive upper bound up by one, as its canonical function does.
fn constructor(name: &str, sub: Subtype, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let (bounds, flags) = match args {
        [lo, hi] => ([lo, hi], "[)".to_owned()),
        [lo, hi, flags] => match &flags.literal {
            Some(Literal::Text(text)) => ([lo, hi], text.clone()),
            _ => {
                return Err(refused_function(
                    name,
                    format!("no rule converts {name} with bound flags that are not a constant"),
                ));
            }
        },
        _ => {
            return Err(outside_function(
                name,
                format!("PostgreSQL has no {name} of {} arguments", args.len()),
            ));
        }
    };
    let (lo_inc, hi_inc) = match flags.as_str() {
        "[]" => (true, true),
        "[)" => (true, false),
        "(]" => (false, true),
        "()" => (false, false),
        _ => {
            return Err(outside_function(
                name,
                "PostgreSQL rejects these range bound flags".to_owned(),
            ));
        }
    };
    let target = PostgresType::Range(sub);
    let fits = |value: &Emitted| match sub {
        Subtype::Int4 => matches!(
            value.data_type,
            PostgresType::Integer | PostgresType::SmallInt | PostgresType::Null
        ),
        Subtype::Int8 => matches!(
            value.data_type,
            PostgresType::BigInt
                | PostgresType::Integer
                | PostgresType::SmallInt
                | PostgresType::Null
        ),
        Subtype::Num => value.data_type.is_exact() || value.data_type == PostgresType::Null,
        Subtype::Date | Subtype::Ts | Subtype::Tstz => {
            sub.element() == Some(value.data_type)
                || value.data_type == PostgresType::Null
                || matches!(value.literal, Some(Literal::Text(_)))
        }
        Subtype::Float { .. } => {
            value.data_type.is_exact()
                || value.data_type.is_float()
                || value.data_type == PostgresType::Null
                || matches!(value.literal, Some(Literal::Text(_)))
        }
        Subtype::Integer { .. } => matches!(
            value.data_type,
            PostgresType::Integer | PostgresType::SmallInt | PostgresType::Null
        ),
    };
    if !bounds.iter().all(|value| fits(value)) {
        let types: Vec<String> = args.iter().map(|value| value.data_type.name()).collect();
        return Err(outside_function(
            name,
            format!("PostgreSQL has no {name} of {}", types.join(", ")),
        ));
    }
    let constant = |value: &Emitted| -> Option<Option<(i128, u32)>> {
        match (&value.literal, value.data_type) {
            (_, PostgresType::Null) => Some(None),
            (Some(Literal::Number(digits)), _) => number_bound(digits, sub).map(Some),
            (Some(Literal::Float(bits)), _) if matches!(sub, Subtype::Float { .. }) => {
                let value = f64::from_bits(*bits);
                let negative_zero = value == DOUBLE_ZERO && value.is_sign_negative();
                (!negative_zero).then_some(Some((float_key(value), 0)))
            }
            (Some(Literal::Text(text)), _) => match bound_value(text, sub) {
                Ok(bound) => Some(Some(bound)),
                Err(_) => None,
            },
            _ => None,
        }
    };
    if let (Some(lo), Some(hi)) = (constant(bounds[0]), constant(bounds[1])) {
        let range = made(sub, (lo, lo_inc), (hi, hi_inc));
        return Ok(constant_range(range, sub));
    }
    if sub == Subtype::Num
        && bounds.iter().any(|value| {
            value.data_type.value_scale().is_none() && value.data_type != PostgresType::Null
        })
    {
        return Err(refused_function(
            name,
            format!("no rule keeps the scale each numeric value gives a bound of {name}"),
        ));
    }
    let value = |value: &Emitted| -> Result<String, Refusal> {
        match (&value.literal, sub.element()) {
            (Some(Literal::Text(text)), Some(element)) => match sub {
                Subtype::Ts | Subtype::Tstz => stamp_sql(text.trim(), sub),
                _ => datetime_literal(text.trim(), element).map(|read| read.sql),
            }
            .ok_or_else(|| {
                refused_function(
                    name,
                    format!("no rule reads this text as a bound of {name} as PostgreSQL does"),
                )
            }),
            (_, _) if matches!(sub, Subtype::Int8 | Subtype::Num) => {
                Ok(format!("CAST({} AS {})", value.sql, sub.value_duckdb()))
            }
            (_, Some(element)) if sub.created() && value.data_type != PostgresType::Null => {
                coerced(value, element, name)
            }
            _ => Ok(value.sql.clone()),
        }
    };
    let (a, b) = (value(bounds[0])?, value(bounds[1])?);
    let scale = |value: &Emitted| value.data_type.value_scale().unwrap_or(0).to_string();
    let next = |x: &str| match sub {
        Subtype::Date => format!("if(isinf({x}), {x}, {x} + 1)"),
        _ => format!("{x} + 1"),
    };
    let stepped = |x: &str, inclusive_step: i8, exclusive_step: i8| match sub {
        Subtype::Date if inclusive_step != exclusive_step => {
            format!("if(isinf({x}), {exclusive_step}, {inclusive_step})")
        }
        _ => inclusive_step.to_string(),
    };
    let bound = |x: &str, lower: bool, inclusive: bool| {
        let (inf, exclusive) = if lower { (-1, 1) } else { (1, -1) };
        let (value, step) = match (sub.discrete(), lower, inclusive) {
            (true, true, false) => (next(x), stepped(x, 0, exclusive)),
            (true, false, true) => (next(x), stepped(x, -1, 0)),
            (_, _, true) => (x.to_owned(), "0".to_owned()),
            (_, _, false) => (x.to_owned(), exclusive.to_string()),
        };
        format!(
            "{{'inf': if({x} IS NULL, {inf}, 0), 'value': {value}, 'step': if({x} IS NULL, {exclusive}, {step})}}"
        )
    };
    let mut checks = vec![(
        format!("{a} > {b}"),
        format!("error({})", rejected(LOWER_ABOVE_ERROR)),
    )];
    let signed_zeros: Vec<String> = [(bounds[0], &a), (bounds[1], &b)]
        .iter()
        .filter(|(value, _)| value.data_type.is_float() && value.literal.is_none())
        .map(|(_, x)| format!("signbit({x}) AND {x} = 0"))
        .collect();
    if !signed_zeros.is_empty() {
        checks.insert(
            0,
            (
                signed_zeros.join(" OR "),
                format!("error({})", quoted_text(NEGATIVE_ZERO_ERROR)),
            ),
        );
    }
    if !(lo_inc && hi_inc) {
        checks.push((format!("{a} = {b}"), empty_sql(sub)));
    }
    if sub.discrete() && !lo_inc && !hi_inc {
        checks.push((format!("{a} + 1 = {b}"), empty_sql(sub)));
    }
    let whens: Vec<String> = checks
        .iter()
        .map(|(check, result)| format!("WHEN {check} THEN {result}"))
        .collect();
    let range = built(
        sub,
        (&bound(&a, true, lo_inc), &scale(bounds[0])),
        (&bound(&b, false, hi_inc), &scale(bounds[1])),
    );
    Ok(typed(
        format!("CASE {} ELSE {range} END", whens.join(" ")),
        target,
    ))
}

/// A multirange constructor, `int4multirange(range, ...)` and its kin: with one argument NULL from NULL, with more an error for a NULL one.
fn multirange_constructor(name: &str, sub: Subtype, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let target = PostgresType::Multirange(sub);
    if args
        .iter()
        .any(|value| value.data_type != PostgresType::Range(sub))
    {
        let types: Vec<String> = args.iter().map(|value| value.data_type.name()).collect();
        return Err(outside_function(
            name,
            format!("PostgreSQL has no {name} of {}", types.join(", ")),
        ));
    }
    match args {
        [] => Ok(typed(
            format!("CAST([] AS {})", target.duckdb_name()),
            target,
        )),
        [x] => range_function("multirange", x, sub).unwrap_or_else(|| Err(scale_refusal(name))),
        _ => {
            let list = args
                .iter()
                .map(|value| value.sql.clone())
                .collect::<Vec<_>>()
                .join(", ");
            let nulls: Vec<String> = args
                .iter()
                .filter(|value| value.literal.is_none())
                .map(|value| format!("{} IS NULL", value.sql))
                .collect();
            let body = canonical(sub, &format!("[{list}]"));
            let sql = match nulls.is_empty() {
                true => body,
                false => format!(
                    "CASE WHEN {} THEN error({}) ELSE {body} END",
                    nulls.join(" OR "),
                    rejected(NULL_MEMBER_ERROR)
                ),
            };
            Ok(typed(sql, target))
        }
    }
}

/// A number literal as a bound of `sub`, `None` where it is no such bound.
fn number_bound(digits: &str, sub: Subtype) -> Option<(i128, u32)> {
    match sub {
        Subtype::Int4 | Subtype::Int8 | Subtype::Integer { .. } => {
            let Ok(value) = digits.parse::<i128>() else {
                return None;
            };
            Some((value, 0))
        }
        Subtype::Num => {
            let decimal = Decimal::plain(digits)?;
            scaled(&decimal)
        }
        Subtype::Float { .. } => float_bound(digits).map(|value| (float_key(value), 0)),
        Subtype::Date | Subtype::Ts | Subtype::Tstz => None,
    }
}

/// A decimal as a `numrange` bound's value, scaled by 10^18, with its scale; `None` past what DuckDB's decimal holds.
fn scaled(decimal: &Decimal) -> Option<(i128, u32)> {
    let Ok(scale) = u32::try_from(decimal.scale) else {
        return None;
    };
    if scale > NUMERIC_SCALE || decimal.digits.len().saturating_sub(decimal.scale) > NUMERIC_WHOLE {
        return None;
    }
    let Ok(unscaled) = decimal.digits.parse::<i128>() else {
        return None;
    };
    let value = unscaled.checked_mul(10_i128.pow(NUMERIC_SCALE - scale))?;
    Some((if decimal.negative { -value } else { value }, scale))
}

/// A date's text `YYYY-MM-DD` or an infinity as a bound's day, `None` for any other text.
fn date_bound(text: &str) -> Option<(i128, u32)> {
    match text.to_ascii_lowercase().as_str() {
        "infinity" | "+infinity" => return Some((i128::MAX, 0)),
        "-infinity" => return Some((i128::MIN, 0)),
        _ => {}
    }
    let bytes = text.as_bytes();
    if bytes.len() != DATE_TEXT_LENGTH || bytes[YEAR_DASH] != b'-' || bytes[MONTH_DASH] != b'-' {
        return None;
    }
    let field = |range: std::ops::Range<usize>| -> Option<i128> {
        let part = &text[range];
        if !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let Ok(value) = part.parse::<i128>() else {
            return None;
        };
        Some(value)
    };
    let (year, month, day) = (
        field(0..YEAR_DASH)?,
        field(YEAR_DASH + 1..MONTH_DASH)?,
        field(MONTH_DASH + 1..DATE_TEXT_LENGTH)?,
    );
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if year < 1 || day < 1 || day > days_in {
        return None;
    }
    let shifted = if month <= FEBRUARY { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let of_era = shifted - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    Some((era * 146_097 + of_era_days - EPOCH_DAYS, 0))
}

/// A bound's day as `YYYY-MM-DD`, or its infinity.
fn date_text(days: i128) -> String {
    match days {
        i128::MAX => return "infinity".to_owned(),
        i128::MIN => return "-infinity".to_owned(),
        _ => {}
    }
    let z = days + EPOCH_DAYS;
    let era = z.div_euclid(146_097);
    let of_era = z - era * 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < MONTHS_TO_JANUARY {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i128::from(month <= FEBRUARY);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The range `make_range` builds from its bounds, or the SQL of the error PostgreSQL raises: a lower bound past the upper raises, equal bounds not both inclusive are empty, and a discrete range moves an exclusive lower and an inclusive upper bound up by one.
fn made(
    sub: Subtype,
    (lo, lo_inc): (Option<(i128, u32)>, bool),
    (hi, hi_inc): (Option<(i128, u32)>, bool),
) -> Result<Range, String> {
    if let (Some((l, _)), Some((h, _))) = (lo, hi) {
        if l > h {
            return Err(rejected(LOWER_ABOVE_ERROR));
        }
        if l == h && !(lo_inc && hi_inc) {
            return Ok(Range::Empty);
        }
    }
    let mut lower = match lo {
        None => Bound {
            inf: -1,
            value: 0,
            step: 1,
            scale: 0,
        },
        Some((value, scale)) => Bound {
            inf: 0,
            value,
            step: if lo_inc { 0 } else { 1 },
            scale,
        },
    };
    let mut upper = match hi {
        None => Bound {
            inf: 1,
            value: 0,
            step: -1,
            scale: 0,
        },
        Some((value, scale)) => Bound {
            inf: 0,
            value,
            step: if hi_inc { 0 } else { -1 },
            scale,
        },
    };
    if sub.discrete() {
        let finite =
            |bound: &Bound| bound.inf == 0 && bound.value != i128::MAX && bound.value != i128::MIN;
        if finite(&lower) && lower.step == 1 {
            lower = Bound {
                value: next(sub, lower.value)?,
                step: 0,
                ..lower
            };
        }
        if finite(&upper) && upper.step == 0 {
            upper = Bound {
                value: next(sub, upper.value)?,
                step: -1,
                ..upper
            };
        }
        if lower.key() > upper.key() {
            return Ok(Range::Empty);
        }
    }
    Ok(Range::Span(lower, upper))
}

/// The value after `value` in a discrete subtype, or the SQL of PostgreSQL's overflow error.
fn next(sub: Subtype, value: i128) -> Result<i128, String> {
    let (limit, error) = match sub {
        Subtype::Int4 => (i128::from(i32::MAX), INTEGER_OVERFLOW_ERROR),
        Subtype::Int8 => (i128::from(i64::MAX), BIGINT_OVERFLOW_ERROR),
        _ => (i128::MAX - 1, DATE_RANGE_ERROR),
    };
    match value < limit {
        true => Ok(value + 1),
        false => Err(quoted_text(error)),
    }
}

/// A bound's DuckDB SQL. An INT4 bound at -2147483648 is cast to INTEGER, as DuckDB types the bare literal as BIGINT.
fn bound_sql(bound: Bound, sub: Subtype) -> String {
    let value = match (bound.inf, sub) {
        (0, Subtype::Int4 | Subtype::Integer { .. }) if bound.value == i128::from(i32::MIN) => {
            format!("CAST({} AS INTEGER)", bound.value)
        }
        (0, Subtype::Int4 | Subtype::Integer { .. }) => bound.value.to_string(),
        (0, Subtype::Float { .. }) => {
            let value = float_of(bound.value);
            match number_sql(value, false) {
                special if special.starts_with("CAST") => special,
                plain => format!("CAST({plain} AS DOUBLE)"),
            }
        }
        (0, Subtype::Int8) => format!("CAST({} AS BIGINT)", bound.value),
        (0, Subtype::Num) => format!(
            "CAST({} AS {})",
            numeric_text_of(bound.value, bound.scale),
            sub.value_duckdb()
        ),
        (0, Subtype::Date) => format!("DATE '{}'", date_text(bound.value)),
        (0, Subtype::Ts) => format!("TIMESTAMP '{}'", stamp_text(bound.value)),
        (0, Subtype::Tstz) if bound.value == i128::MAX || bound.value == i128::MIN => {
            format!("TIMESTAMPTZ '{}'", stamp_text(bound.value))
        }
        (0, Subtype::Tstz) => format!("TIMESTAMPTZ '{}+00'", stamp_text(bound.value)),
        _ => format!("CAST(NULL AS {})", sub.value_duckdb()),
    };
    format!(
        "{{'inf': {}, 'value': {value}, 'step': {}}}",
        bound.inf, bound.step
    )
}

/// A numeric bound's text with its scale.
fn numeric_text_of(value: i128, scale: u32) -> String {
    let whole = value.unsigned_abs() / 10_u128.pow(NUMERIC_SCALE);
    let fraction = value.unsigned_abs() % 10_u128.pow(NUMERIC_SCALE);
    let sign = if value < 0 { "-" } else { "" };
    match scale {
        0 => format!("{sign}{whole}"),
        _ => {
            let digits = format!("{fraction:018}");
            format!("{sign}{whole}.{}", &digits[..scale as usize])
        }
    }
}

/// A bound's text as `range_out` writes it, empty where infinite.
fn bound_text(bound: Bound, sub: Subtype) -> Option<String> {
    Some(match (bound.inf, sub) {
        (0, Subtype::Float { .. }) => float_text(float_of(bound.value))?,
        (0, Subtype::Num) => numeric_text_of(bound.value, bound.scale),
        (0, Subtype::Date) => date_text(bound.value),
        (0, Subtype::Ts) if bound.value == i128::MAX || bound.value == i128::MIN => {
            stamp_text(bound.value)
        }
        (0, Subtype::Ts | Subtype::Tstz) => format!("\"{}\"", stamp_text(bound.value)),
        (0, _) => bound.value.to_string(),
        _ => String::new(),
    })
}

/// A range's text as `range_out` writes it.
fn range_text_of(range: Range, sub: Subtype) -> Option<String> {
    if sub == Subtype::Tstz {
        return None;
    }
    Some(match range {
        Range::Empty => "empty".to_owned(),
        Range::Span(lo, hi) => format!(
            "{}{},{}{}",
            if lo.step == 0 { '[' } else { '(' },
            bound_text(lo, sub)?,
            bound_text(hi, sub)?,
            if hi.step == 0 { ']' } else { ')' }
        ),
    })
}

/// A range constant's DuckDB SQL.
fn range_sql(range: Range, sub: Subtype) -> String {
    match range {
        Range::Empty => empty_sql(sub),
        Range::Span(lo, hi) => built(
            sub,
            (&bound_sql(lo, sub), &lo.scale.to_string()),
            (&bound_sql(hi, sub), &hi.scale.to_string()),
        ),
    }
}

/// A range constant, or the error PostgreSQL raises building it.
fn constant_range(range: Result<Range, String>, sub: Subtype) -> Emitted {
    let target = PostgresType::Range(sub);
    match range {
        Ok(range) => Emitted {
            sql: range_sql(range, sub),
            data_type: target,
            literal: Some(Literal::Range(range_text_of(range, sub))),
        },
        Err(error) => typed(
            format!("CAST(error({error}) AS {})", target.duckdb_name()),
            target,
        ),
    }
}

/// The string literal `value` read as the range or multirange type `to`: a folded constant, or the error PostgreSQL raises reading it.
pub(crate) fn range_literal(value: &str, to: PostgresType) -> Emitted {
    match to {
        PostgresType::Range(sub) => match read_range(value, sub) {
            Err(error) if error == ZONELESS => zoneless_range(value, sub),
            range => constant_range(range, sub),
        },
        PostgresType::Multirange(sub) => match read_multirange(value, sub) {
            Ok(ranges) => {
                let sql = match ranges.is_empty() {
                    true => format!("CAST([] AS {})", to.duckdb_name()),
                    false => format!(
                        "[{}]",
                        ranges
                            .iter()
                            .map(|range| range_sql(*range, sub))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                };
                let text = ranges
                    .iter()
                    .map(|range| range_text_of(*range, sub))
                    .collect::<Option<Vec<_>>>()
                    .map(|texts| format!("{{{}}}", texts.join(",")));
                Emitted {
                    sql,
                    data_type: to,
                    literal: Some(Literal::Range(text)),
                }
            }
            Err(error) if error == ZONELESS => {
                let pieces: Vec<String> = multirange_pieces(value)
                    .unwrap_or_default()
                    .iter()
                    .map(|piece| zoneless_range(piece, sub).sql)
                    .collect();
                typed(canonical(sub, &format!("[{}]", pieces.join(", "))), to)
            }
            Err(error) => typed(format!("CAST(error({error}) AS {})", to.duckdb_name()), to),
        },
        _ => typed(String::new(), to),
    }
}

/// The error of malformed range or multirange text, as PostgreSQL's message reads it.
fn malformed(kind: &str, text: &str) -> String {
    rejected(&format!("malformed {kind} literal: \"{text}\""))
}

/// Range text read as `range_parse` and `range_in` read it.
fn read_range(text: &str, sub: Subtype) -> Result<Range, String> {
    let Some(Parsed {
        lower,
        lo_inc,
        upper,
        hi_inc,
    }) = range_parts(text)?
    else {
        return Ok(Range::Empty);
    };
    let value = |bound: Option<String>| -> Result<Option<(i128, u32)>, String> {
        match bound {
            None => Ok(None),
            Some(bound) => bound_value(&bound, sub).map(Some),
        }
    };
    made(sub, (value(lower)?, lo_inc), (value(upper)?, hi_inc))
}

/// Range text's parts: each bound's text, `None` where infinite, and whether it is inclusive.
struct Parsed {
    lower: Option<String>,
    lo_inc: bool,
    upper: Option<String>,
    hi_inc: bool,
}

/// The parts of range text as `range_parse` reads them, `None` for an empty range.
fn range_parts(text: &str) -> Result<Option<Parsed>, String> {
    let bytes = text.as_bytes();
    let space = |byte: u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0B' | b'\x0C');
    let at = bytes.iter().take_while(|byte| space(**byte)).count();
    if bytes.len() >= at + 5 && bytes[at..at + 5].eq_ignore_ascii_case(b"empty") {
        return match bytes[at + 5..].iter().all(|byte| space(*byte)) {
            true => Ok(None),
            false => Err(malformed("range", text)),
        };
    }
    let lo_inc = match bytes.get(at) {
        Some(b'[') => true,
        Some(b'(') => false,
        _ => return Err(malformed("range", text)),
    };
    let (lower, after_lower) =
        parsed_bound(bytes, at + 1).ok_or_else(|| malformed("range", text))?;
    if bytes.get(after_lower) != Some(&b',') {
        return Err(malformed("range", text));
    }
    let (upper, after_upper) =
        parsed_bound(bytes, after_lower + 1).ok_or_else(|| malformed("range", text))?;
    let hi_inc = match bytes.get(after_upper) {
        Some(b']') => true,
        Some(b')') => false,
        _ => return Err(malformed("range", text)),
    };
    if !bytes[after_upper + 1..].iter().all(|byte| space(*byte)) {
        return Err(malformed("range", text));
    }
    Ok(Some(Parsed {
        lower,
        lo_inc,
        upper,
        hi_inc,
    }))
}

/// A `tstzrange` literal whose bound has no offset, built at run time as `tstzrange` builds one from its bounds, which the session's zone reads.
fn zoneless_range(text: &str, sub: Subtype) -> Emitted {
    let target = PostgresType::Range(sub);
    let raise = || {
        typed(
            format!(
                "CAST(error({}) AS {})",
                quoted_text(UNREAD_BOUND_ERROR),
                target.duckdb_name()
            ),
            target,
        )
    };
    let Ok(Some(Parsed {
        lower,
        lo_inc,
        upper,
        hi_inc,
    })) = range_parts(text)
    else {
        return raise();
    };
    let element = sub.element().unwrap_or(PostgresType::Timestamptz);
    let bound = |bound: Option<String>| match bound {
        None => Some(typed(
            format!("CAST(NULL AS {})", sub.value_duckdb()),
            element,
        )),
        Some(bound) => stamp_sql(bound.trim(), sub).map(|sql| typed(sql, element)),
    };
    let flags = format!(
        "{}{}",
        if lo_inc { '[' } else { '(' },
        if hi_inc { ']' } else { ')' }
    );
    let flags = Emitted {
        sql: quoted_text(&flags),
        data_type: PostgresType::Text,
        literal: Some(Literal::Text(flags)),
    };
    match (bound(lower), bound(upper)) {
        (Some(lo), Some(hi)) => {
            constructor(sub.range_name(), sub, &[lo, hi, flags]).unwrap_or_else(|_| raise())
        }
        _ => raise(),
    }
}

/// One bound's text from `at`, as `range_parse_bound` reads it: `None` for an infinite bound; and where reading stops.
fn parsed_bound(bytes: &[u8], mut at: usize) -> Option<(Option<String>, usize)> {
    if matches!(bytes.get(at), Some(b',' | b')' | b']')) {
        return Some((None, at));
    }
    let mut text: Vec<u8> = Vec::new();
    let mut quoted = false;
    loop {
        let byte = *bytes.get(at)?;
        if !quoted && matches!(byte, b',' | b')' | b']') {
            break;
        }
        at += 1;
        match byte {
            b'\\' => {
                text.push(*bytes.get(at)?);
                at += 1;
            }
            b'"' if !quoted => quoted = true,
            b'"' if bytes.get(at) == Some(&b'"') => {
                text.push(b'"');
                at += 1;
            }
            b'"' => quoted = false,
            _ => text.push(byte),
        }
    }
    let Ok(text) = String::from_utf8(text) else {
        return None;
    };
    Some((Some(text), at))
}

/// A bound's text as the subtype's input function reads it, or the SQL of the error it raises.
fn bound_value(text: &str, sub: Subtype) -> Result<(i128, u32), String> {
    let trimmed =
        text.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C'));
    let unread = || quoted_text(UNREAD_BOUND_ERROR);
    match sub {
        Subtype::Int4 | Subtype::Int8 | Subtype::Integer { .. } => {
            let value = integer_text(trimmed).ok_or_else(unread)?;
            let (low, high, error) = match sub {
                Subtype::Int4 | Subtype::Integer { .. } => (
                    i128::from(i32::MIN),
                    i128::from(i32::MAX),
                    INTEGER_OVERFLOW_ERROR,
                ),
                _ => (
                    i128::from(i64::MIN),
                    i128::from(i64::MAX),
                    BIGINT_OVERFLOW_ERROR,
                ),
            };
            match (low..=high).contains(&value) {
                true => Ok((value, 0)),
                false => Err(quoted_text(error)),
            }
        }
        Subtype::Num => scaled(&numeric_text(trimmed).ok_or_else(unread)?).ok_or_else(unread),
        Subtype::Date => date_bound(trimmed).ok_or_else(unread),
        Subtype::Ts | Subtype::Tstz => match stamp_bound(trimmed, sub == Subtype::Tstz) {
            Some(Some(micros)) => Ok((micros, 0)),
            Some(None) => Err(ZONELESS.to_owned()),
            None => Err(unread()),
        },
        Subtype::Float { .. } => float_bound(trimmed)
            .map(|value| (float_key(value), 0))
            .ok_or_else(unread),
    }
}

/// A float8 bound's text as float8in reads it; `None` for text it reads otherwise or rejects: past a plain or special float, out of its range, and `-0`, which compares equal to 0 but which DuckDB's `least` and `greatest` do not pick as range_intersect does.
fn float_bound(text: &str) -> Option<f64> {
    if let Some(value) = special_float(text) {
        return Some(value);
    }
    let value: f64 = match plain_float(text)?.parse() {
        Ok(value) => value,
        Err(_) => return None,
    };
    let mantissa = text.split(['e', 'E']).next().unwrap_or(text);
    let vanished = value == DOUBLE_ZERO && mantissa.bytes().any(|byte| matches!(byte, b'1'..=b'9'));
    match value.is_infinite() || vanished || (value == DOUBLE_ZERO && value.is_sign_negative()) {
        true => None,
        false => Some(value),
    }
}

/// A float8 as a bound's value: its bits, the sign's flipped for a positive value and all of them for a negative one, so the values order as float8 orders them, NaN above Infinity.
fn float_key(value: f64) -> i128 {
    let bits = value.to_bits();
    i128::from(match bits >> 63 {
        0 => bits | 1 << 63,
        _ => !bits,
    })
}

/// The float8 a bound's value holds, as `float_key` wrote it.
fn float_of(value: i128) -> f64 {
    let key = u64::try_from(value).unwrap_or_default();
    f64::from_bits(match key >> 63 {
        1 => key & !(1 << 63),
        _ => !key,
    })
}

/// A timestamp's text, `YYYY-MM-DD` then optionally ` HH:MM[:SS[.ffffff]]`, as microseconds from 1970, or an infinity; for `timestamptz` an offset `+HH[:MM]` must follow, else `Some(None)`: the session's zone reads it, at run time. `24:00:00` is the next day's midnight, as PostgreSQL reads it. `None` for any other text, and for a moment before the year 1, which DuckDB and PostgreSQL write differently.
fn stamp_bound(text: &str, zoned: bool) -> Option<Option<i128>> {
    match text.to_ascii_lowercase().as_str() {
        "infinity" | "+infinity" => return Some(Some(i128::MAX)),
        "-infinity" => return Some(Some(i128::MIN)),
        _ => {}
    }
    let (date, clock) = text.split_once(' ').unwrap_or((text, ""));
    let (days, _) =
        date_bound(date).filter(|(days, _)| *days != i128::MAX && *days != i128::MIN)?;
    let (clock, offset) = match clock.rfind(['+', '-']) {
        Some(at) if zoned => (&clock[..at], Some(&clock[at..])),
        _ => (clock, None),
    };
    let (hour, minute, second) = (
        i128::from(HOURS_PER_DAY),
        i128::from(MINUTES_PER_HOUR),
        i128::from(SECONDS_PER_MINUTE),
    );
    let two = |field: &str, below: i128| -> Option<i128> {
        if field.len() != CLOCK_FIELD_DIGITS || !field.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let Ok(value) = field.parse::<i128>() else {
            return None;
        };
        (value < below).then_some(value)
    };
    let mut parts = clock.split(':');
    let micros = match clock {
        "" => 0,
        _ => {
            let hours = two(parts.next()?, hour + 1)?;
            let minutes = two(parts.next()?, minute)?;
            let (seconds, fraction) = match parts.next() {
                None => (0, 0),
                Some(field) => {
                    let (whole, digits) = field.split_once('.').unwrap_or((field, "0"));
                    (two(whole, second)?, fraction_micros(digits)?)
                }
            };
            if parts.next().is_some() || hours == hour && (minutes, seconds, fraction) != (0, 0, 0)
            {
                return None;
            }
            ((hours * minute + minutes) * second + seconds) * MICROS_PER_SECOND + fraction
        }
    };
    let shift = match offset {
        None if zoned => return Some(None),
        None => 0,
        Some(offset) => {
            let (hours, minutes) = offset[1..].split_once(':').unwrap_or((&offset[1..], "00"));
            let shift = (two(hours, OFFSET_HOURS)? * minute + two(minutes, minute)?)
                * second
                * MICROS_PER_SECOND;
            if offset.starts_with('-') {
                -shift
            } else {
                shift
            }
        }
    };
    let micros = days * MICROS_PER_DAY + micros - shift;
    (micros >= FIRST_DAY * MICROS_PER_DAY).then_some(Some(micros))
}

/// A fraction of a second's digits, one to six, as microseconds.
fn fraction_micros(digits: &str) -> Option<i128> {
    let Ok(count) = u32::try_from(digits.len()) else {
        return None;
    };
    if !(1..=FRACTION_DIGITS).contains(&count) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let Ok(value) = digits.parse::<i128>() else {
        return None;
    };
    Some(value * 10_i128.pow(FRACTION_DIGITS - count))
}

/// A timestamp bound's text as DuckDB SQL both engines read alike: a moment with an offset in UTC, and a `timestamptz` without one in the session's zone.
fn stamp_sql(text: &str, sub: Subtype) -> Option<String> {
    let name = sub.value_duckdb();
    let infinite = |micros: i128| micros == i128::MAX || micros == i128::MIN;
    match stamp_bound(text, sub == Subtype::Tstz)? {
        Some(micros) if sub == Subtype::Tstz && !infinite(micros) => {
            Some(format!("{name} '{}+00'", stamp_text(micros)))
        }
        Some(micros) => Some(format!("{name} '{}'", stamp_text(micros))),
        None => stamp_bound(text, false)
            .flatten()
            .map(|micros| format!("{name} '{}'", stamp_text(micros))),
    }
}

/// A timestamp bound's text, `YYYY-MM-DD HH:MM:SS` and a fraction without trailing zeros, in UTC.
fn stamp_text(micros: i128) -> String {
    match micros {
        i128::MAX => return "infinity".to_owned(),
        i128::MIN => return "-infinity".to_owned(),
        _ => {}
    }
    let (days, of_day) = (
        micros.div_euclid(MICROS_PER_DAY),
        micros.rem_euclid(MICROS_PER_DAY),
    );
    let (seconds, fraction) = (of_day / MICROS_PER_SECOND, of_day % MICROS_PER_SECOND);
    let clock = format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    );
    let fraction = match fraction {
        0 => String::new(),
        _ => format!(".{fraction:06}").trim_end_matches('0').to_owned(),
    };
    format!("{} {clock}{fraction}", date_text(days))
}

/// Multirange text read as `multirange_in` reads it: its ranges, canonical.
fn read_multirange(text: &str, sub: Subtype) -> Result<Vec<Range>, String> {
    let mut spans: Vec<(Bound, Bound)> = Vec::new();
    for piece in multirange_pieces(text)? {
        if let Range::Span(lo, hi) = read_range(&piece, sub)? {
            spans.push((lo, hi));
        }
    }
    Ok(canonical_ranges(spans))
}

/// The text of each range multirange text lists, as `multirange_in` splits it, `empty` included.
fn multirange_pieces(text: &str) -> Result<Vec<String>, String> {
    let bytes = text.as_bytes();
    let space = |byte: u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0B' | b'\x0C');
    let bad = || malformed("multirange", text);
    let mut at = bytes.iter().take_while(|byte| space(**byte)).count();
    if bytes.get(at) != Some(&b'{') {
        return Err(bad());
    }
    at += 1;
    let mut pieces: Vec<String> = Vec::new();
    loop {
        while bytes.get(at).is_some_and(|byte| space(*byte)) {
            at += 1;
        }
        match bytes.get(at) {
            Some(b'}') if pieces.is_empty() => {
                at += 1;
                break;
            }
            Some(b'[' | b'(') => {
                let start = at;
                let mut quoted = false;
                loop {
                    at += 1;
                    match bytes.get(at).ok_or_else(bad)? {
                        b'\\' => at += 1,
                        b'"' if quoted && bytes.get(at + 1) == Some(&b'"') => at += 1,
                        b'"' => quoted = !quoted,
                        b']' | b')' if !quoted => break,
                        _ => {}
                    }
                }
                at += 1;
                pieces.push(text[start..at].to_owned());
            }
            Some(_)
                if bytes.len() >= at + 5 && bytes[at..at + 5].eq_ignore_ascii_case(b"empty") =>
            {
                at += 5;
                pieces.push("empty".to_owned());
            }
            _ => return Err(bad()),
        }
        while bytes.get(at).is_some_and(|byte| space(*byte)) {
            at += 1;
        }
        match bytes.get(at) {
            Some(b',') => at += 1,
            Some(b'}') => {
                at += 1;
                break;
            }
            _ => return Err(bad()),
        }
    }
    match bytes[at..].iter().all(|byte| space(*byte)) {
        true => Ok(pieces),
        false => Err(bad()),
    }
}

/// Ranges as `multirange_canonicalize` leaves them: sorted, merged where they overlap or touch.
fn canonical_ranges(mut spans: Vec<(Bound, Bound)>) -> Vec<Range> {
    spans.sort_by_key(|(lo, hi)| (lo.key(), hi.key()));
    let mut merged: Vec<(Bound, Bound)> = Vec::new();
    for &(lo, hi) in &spans {
        match merged.last_mut() {
            Some((last_lo, last_hi))
                if lo.key() <= last_hi.key()
                    || (last_hi.inf == 0
                        && lo.inf == 0
                        && last_hi.value == lo.value
                        && lo.step == last_hi.step + 1) =>
            {
                if last_lo.key() >= lo.key() {
                    *last_lo = lo;
                }
                if last_hi.key() <= hi.key() {
                    *last_hi = hi;
                }
            }
            _ => merged.push((lo, hi)),
        }
    }
    merged
        .into_iter()
        .map(|(lo, hi)| Range::Span(lo, hi))
        .collect()
}

/// `value` of a range or multirange type as the text PostgreSQL writes for it: folded for a constant.
pub(crate) fn range_text(value: &Emitted) -> String {
    if let Some(Literal::Range(Some(text))) = &value.literal {
        return quoted_text(text);
    }
    match value.data_type {
        PostgresType::Range(sub) => bind(value, "rg_a", |r| written(r, sub)),
        PostgresType::Multirange(sub) => bind(value, "rg_m", |m| {
            format!(
                "'{{' || array_to_string(list_transform({m}, lambda rg_r: {}), ',') || '}}'",
                written("rg_r", sub)
            )
        }),
        _ => value.sql.clone(),
    }
}

/// The range `r` as `range_out` writes it, NULL where it is.
fn written(r: &str, sub: Subtype) -> String {
    let value = |side: &str, scale: &str| {
        let v = format!("{r}['{side}']['value']");
        match sub {
            Subtype::Num => format!("rtrim(CAST({v} AS VARCHAR)[:{r}['{scale}'] - 19], '.')"),
            Subtype::Int4 | Subtype::Int8 | Subtype::Integer { .. } => {
                format!("CAST({v} AS VARCHAR)")
            }
            Subtype::Float { .. } => float_sql(&v),
            _ => {
                let text = match sub {
                    Subtype::Date => format!("CAST({v} AS VARCHAR)"),
                    _ => format!(
                        "if(isinf({v}), CAST({v} AS VARCHAR), '\"' || CAST({v} AS VARCHAR) || '\"')"
                    ),
                };
                format!(
                    "if(year({v}) < 1, error({}), {text})",
                    quoted_text(DATE_BEFORE_ERROR)
                )
            }
        }
    };
    format!(
        "CASE WHEN {r}['lo']['inf'] = 2 THEN 'empty' ELSE CASE {r}['lo']['step'] WHEN 0 THEN '[' WHEN 1 THEN '(' END \
         || coalesce({}, '') || ',' || coalesce({}, '') || CASE {r}['hi']['step'] WHEN 0 THEN ']' WHEN -1 THEN ')' END END",
        value("lo", "lo_scale"),
        value("hi", "hi_scale")
    )
}
