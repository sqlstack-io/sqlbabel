//! `pg_lsn`, `xid8`, `pg_snapshot` and `txid_snapshot` as pg_lsn.c, xid.c and xid8funcs.c read, write and compute them. A WAL location and a transaction ID are a UBIGINT; a snapshot is `STRUCT(xmin UBIGINT, xmax UBIGINT, xip UBIGINT[])`, its in-progress IDs ascending without duplicates as `parse_snapshot` keeps them. `txid_snapshot` is the same value, whose functions give and take its IDs as a `bigint` of the same 64 bits. A constant is read at convert time, and text cast to `pg_lsn` also at run time.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::network::plain;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::postgres::conversion::_helpers::support::typing::CastTarget;
use crate::postgres::conversion::constants::{MAX_DECIMAL_PRECISION, SNAPSHOT_RULE};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The bytes C's `isspace` takes in the C locale.
const C_SPACE: &[u8] = b" \t\n\x0B\x0C\r";
/// 2^64, which a `txid_` function takes from an ID of 2^63 or more to give its bits as a `bigint`.
const TWO_TO_64: &str = "18446744073709551616";
/// The largest pg_lsn, past which `numeric_pg_lsn` raises.
const LSN_MAX: &str = "18446744073709551615";
/// The most hexadecimal digits each half of a pg_lsn's text takes.
const LSN_HALF_DIGITS: usize = 8;
/// The bits of a pg_lsn's lower half.
const LSN_HALF_BITS: u32 = 32;
/// The largest scale of a numeric added to a pg_lsn whose sum DECIMAL(38) holds beside the location's 20 digits.
const LSN_MAX_SCALE: u8 = 18;
/// The error `numeric_pg_lsn` raises for a location past either end.
const LSN_RANGE_ERROR: &str = "pg_lsn out of range";

/// A snapshot's xmin, xmax and in-progress IDs.
type SnapshotParts = (u64, u64, Vec<u64>);

/// The functions this module converts, by the snapshot or location type their first argument reads.
const SNAPSHOT_FUNCTIONS: &[(&str, PostgresType)] = &[
    ("pg_snapshot_xmin", PostgresType::Snapshot { txid: false }),
    ("pg_snapshot_xmax", PostgresType::Snapshot { txid: false }),
    ("pg_visible_in_snapshot", PostgresType::Xid8),
    ("txid_snapshot_xmin", PostgresType::Snapshot { txid: true }),
    ("txid_snapshot_xmax", PostgresType::Snapshot { txid: true }),
    ("txid_visible_in_snapshot", PostgresType::BigInt),
    ("pg_wal_lsn_diff", PostgresType::Lsn),
];
/// The set-returning calls this module converts, each with the type of its argument.
pub(crate) const SNAPSHOT_SETS: &[(&str, PostgresType)] = &[
    ("pg_snapshot_xip", PostgresType::Snapshot { txid: false }),
    ("txid_snapshot_xip", PostgresType::Snapshot { txid: true }),
];

/// What C's `strtoull` reads from the start of `text` in `base`, 0 for C's prefixes or 10: the value, wrapped after a `-` as C wraps it, whether it overflowed to the largest value, and the bytes it read, 0 when it read no digit. `None` for a `0b` prefix, which only some C libraries read.
fn strtou64(text: &[u8], base: u32) -> Option<(u64, bool, usize)> {
    let mut at = text.iter().take_while(|b| C_SPACE.contains(b)).count();
    let negative = text.get(at) == Some(&b'-');
    if matches!(text.get(at), Some(b'-' | b'+')) {
        at += 1;
    }
    let mut radix = base;
    if base == 0 {
        let hex_digit = text.get(at + 2).is_some_and(u8::is_ascii_hexdigit);
        radix = match (text.get(at), text.get(at + 1)) {
            (Some(b'0'), Some(b'x' | b'X')) if hex_digit => {
                at += 2;
                16
            }
            (Some(b'0'), Some(b'b' | b'B')) => return None,
            (Some(b'0'), _) => 8,
            _ => 10,
        };
    }
    let digits = text
        .get(at..)
        .unwrap_or_default()
        .iter()
        .take_while(|b| char::from(**b).is_digit(radix))
        .count();
    if digits == 0 {
        return Some((0, false, 0));
    }
    let mut value: u64 = 0;
    let mut overflow = false;
    for byte in text.get(at..at + digits).unwrap_or_default() {
        let digit = u64::from(char::from(*byte).to_digit(radix).unwrap_or_default());
        match value
            .checked_mul(u64::from(radix))
            .and_then(|v| v.checked_add(digit))
        {
            Some(next) => value = next,
            None => overflow = true,
        }
    }
    Some(match (overflow, negative) {
        (true, _) => (u64::MAX, true, at + digits),
        (false, true) => (value.wrapping_neg(), false, at + digits),
        (false, false) => (value, false, at + digits),
    })
}

/// A UBIGINT constant of `value`.
fn unsigned(value: u64) -> String {
    format!("CAST({value} AS UBIGINT)")
}

/// `type`'s value raising `error`, PostgreSQL's message for the text it rejects.
fn raised(error: &str, to: PostgresType) -> Emitted {
    typed(
        format!("CAST(error({}) AS {})", rejected(error), to.duckdb_name()),
        to,
    )
}

/// A pg_lsn, xid8 or snapshot constant read from `value` as its input function reads it.
pub(crate) fn snapshot_literal(value: &str, to: PostgresType) -> Option<Emitted> {
    let syntax = |name: &str| format!("invalid input syntax for type {name}: \"{value}\"");
    Some(match to {
        PostgresType::Lsn => match read_lsn(value) {
            Some(lsn) => typed(unsigned(lsn), to),
            None => raised(&syntax("pg_lsn"), to),
        },
        PostgresType::Xid8 => {
            let (id, overflow, read) = strtou64(value.as_bytes(), 0)?;
            let rest = value.as_bytes().get(read..).unwrap_or_default();
            match (read, overflow) {
                (0, _) => raised(&syntax("xid8"), to),
                (_, true) => typed(
                    format!(
                        "CAST(error({}) AS UBIGINT)",
                        quoted_text(&format!("value \"{value}\" is out of range for type xid8"))
                    ),
                    to,
                ),
                _ if rest.iter().all(|b| C_SPACE.contains(b)) => typed(unsigned(id), to),
                _ => raised(&syntax("xid8"), to),
            }
        }
        PostgresType::Snapshot { .. } => match read_snapshot(value.as_bytes())? {
            Some((xmin, xmax, xip)) => typed(snapshot_sql(xmin, xmax, &xip), to),
            None => raised(&syntax("pg_snapshot"), to),
        },
        _ => return None,
    })
}

/// An oid read from `value` as `oidin` reads it: C's `strtoul` in base 0, so `0x` hexadecimal and `0` octal, spaces around it, and a value of 32 bits, or of `-2^31` to `-1` taken as its 32 bits; `None` where no rule reads it.
fn oid_literal(value: &str) -> Option<Emitted> {
    let (id, overflow, read) = strtou64(value.as_bytes(), 0)?;
    let rest = value.as_bytes().get(read..).unwrap_or_default();
    let error = |message: String| {
        typed(
            format!("CAST(error({}) AS UINTEGER)", rejected(&message)),
            PostgresType::Oid,
        )
    };
    let low = id & u64::from(u32::MAX);
    let signed = u64::from(u32::MAX) >> 1;
    Some(match (read, overflow) {
        (0, _) => error(format!("invalid input syntax for type oid: \"{value}\"")),
        _ if !rest.iter().all(|b| C_SPACE.contains(b)) => {
            error(format!("invalid input syntax for type oid: \"{value}\""))
        }
        (_, false) if id == low || (id >> 31 == u64::MAX >> 31 && low > signed) => {
            typed(format!("CAST({low} AS UINTEGER)"), PostgresType::Oid)
        }
        _ => error(format!("value \"{value}\" is out of range for type oid")),
    })
}

/// A cast to or from `oid`, `None` where neither side is one: a string or integer constant read at convert time; an `integer` wrapped to its 32 bits and a `bigint` checked against them, as PostgreSQL's casts do; an oid as `bigint`, as `integer` by its 32 bits, or as text. `Some(None)` for any other cast of an oid.
pub(crate) fn oid_cast(source: &Emitted, target: CastTarget) -> Option<Option<Emitted>> {
    use PostgresType as T;
    let to_oid = target == CastTarget::Exact(T::Oid);
    if !to_oid && source.data_type != T::Oid {
        return None;
    }
    let x = &source.sql;
    Some(match (&source.literal, source.data_type, target) {
        (_, T::Oid, CastTarget::Exact(T::Oid)) => Some(source.clone()),
        (Some(Literal::Text(text)), T::Text, _) => oid_literal(text),
        (Some(Literal::Number(digits)), T::Integer, _) => match digits.parse::<i32>() {
            Ok(n) => Some(typed(
                format!("CAST({} AS UINTEGER)", n.cast_unsigned()),
                T::Oid,
            )),
            Err(_) => None,
        },
        (_, T::Null, _) => Some(typed("CAST(NULL AS UINTEGER)".to_owned(), T::Oid)),
        (_, T::Integer, _) => Some(typed(
            format!("CAST(CAST({x} AS BIGINT) & {} AS UINTEGER)", u32::MAX),
            T::Oid,
        )),
        (_, T::BigInt, _) => Some(typed(format!("CAST({x} AS UINTEGER)"), T::Oid)),
        (_, T::Oid, CastTarget::Exact(T::BigInt)) => {
            Some(typed(format!("CAST({x} AS BIGINT)"), T::BigInt))
        }
        (_, T::Oid, CastTarget::Exact(T::Integer)) => Some(typed(
            format!(
                "CAST(CAST({x} AS BIGINT) - ({x} >> 31) * {} AS INTEGER)",
                u64::from(u32::MAX) + 1
            ),
            T::Integer,
        )),
        (_, T::Oid, CastTarget::Exact(T::Text)) => {
            Some(typed(format!("CAST({x} AS VARCHAR)"), T::Text))
        }
        _ => None,
    })
}

/// A pg_lsn read as `pg_lsn_in` reads it: one to eight hexadecimal digits, `/`, one to eight more, and nothing else.
fn read_lsn(value: &str) -> Option<u64> {
    let (high, low) = value.split_once('/')?;
    let half = |digits: &str| {
        (1..=LSN_HALF_DIGITS).contains(&digits.len())
            && digits.bytes().all(|b| b.is_ascii_hexdigit())
    };
    if !half(high) || !half(low) {
        return None;
    }
    let (Ok(high), Ok(low)) = (u64::from_str_radix(high, 16), u64::from_str_radix(low, 16)) else {
        return None;
    };
    Some((high << LSN_HALF_BITS) | low)
}

/// A snapshot read as `parse_snapshot` reads it: `Some(None)` where it rejects the text, `None` where no rule shows how it reads it.
fn read_snapshot(text: &[u8]) -> Option<Option<SnapshotParts>> {
    let id = |at: usize| -> Option<(u64, usize)> {
        let (value, _, read) = strtou64(text.get(at..).unwrap_or_default(), 10)?;
        Some((value, at + read))
    };
    let (xmin, end) = id(0)?;
    if text.get(end) != Some(&b':') {
        return Some(None);
    }
    let (xmax, end) = id(end + 1)?;
    if text.get(end) != Some(&b':') || xmin == 0 || xmax == 0 || xmax < xmin {
        return Some(None);
    }
    let mut at = end + 1;
    let mut xip: Vec<u64> = Vec::new();
    let mut last = 0;
    while at < text.len() {
        let (value, end) = id(at)?;
        if value < xmin || value >= xmax || value < last {
            return Some(None);
        }
        if value != last {
            xip.push(value);
        }
        last = value;
        at = match text.get(end) {
            Some(b',') => end + 1,
            None => end,
            Some(_) => return Some(None),
        };
    }
    Some(Some((xmin, xmax, xip)))
}

/// A snapshot constant.
fn snapshot_sql(xmin: u64, xmax: u64, xip: &[u64]) -> String {
    let ids: Vec<String> = xip.iter().map(u64::to_string).collect();
    format!(
        "CAST({{'xmin': {xmin}, 'xmax': {xmax}, 'xip': [{}]}} AS {})",
        ids.join(", "),
        PostgresType::Snapshot { txid: false }.duckdb_name()
    )
}

/// Text cast to pg_lsn at run time, as `pg_lsn_in` reads it.
pub(crate) fn read_lsn_text(x: &str) -> Emitted {
    let invalid = format!(
        "'{}: invalid input syntax for type pg_lsn: \"' || {x} || '\"'",
        sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED
    );
    typed(
        format!(
            "CASE WHEN NOT regexp_full_match({x}, '[0-9A-Fa-f]{{1,8}}/[0-9A-Fa-f]{{1,8}}') THEN CAST(error({invalid}) AS UBIGINT) \
             ELSE (CAST('0x' || split_part({x}, '/', 1) AS UBIGINT) << 32) | CAST('0x' || split_part({x}, '/', 2) AS UBIGINT) END"
        ),
        PostgresType::Lsn,
    )
}

/// `value`'s text as PostgreSQL writes its type, `None` for other types.
pub(crate) fn snapshot_text(value: &Emitted) -> Option<String> {
    let x = &value.sql;
    Some(match value.data_type {
        PostgresType::Lsn => format!("printf('%X/%X', {x} >> 32, {x} & 4294967295)"),
        PostgresType::Xid8 => format!("CAST({x} AS VARCHAR)"),
        PostgresType::Snapshot { .. } => bound(value, "snapshot", |s| {
            format!("{s}['xmin'] || ':' || {s}['xmax'] || ':' || array_to_string({s}['xip'], ',')")
        }),
        _ => return None,
    })
}

/// `body` over `value`, bound once by a lambda where its SQL is more than a column or a constant.
fn bound(value: &Emitted, name: &str, body: impl FnOnce(&str) -> String) -> String {
    if plain(&value.sql) || value.sql.starts_with("CAST({") {
        return body(&value.sql);
    }
    format!(
        "list_transform([{}], lambda {name}: {})[1]",
        value.sql,
        body(name)
    )
}

/// An ID's 64 bits as a `bigint`, as a `txid_` function gives them.
fn as_bigint(id: &str) -> String {
    format!("CAST(CAST({id} AS HUGEINT) - ({id} >> 63) * {TWO_TO_64} AS BIGINT)")
}

/// A `bigint`'s 64 bits as an ID, as a `txid_` function takes them, folded for a constant.
fn from_bigint(value: &Emitted) -> String {
    match &value.literal {
        Some(Literal::Number(digits)) if let Ok(number) = digits.parse::<i64>() => {
            unsigned(number.cast_unsigned())
        }
        _ => format!(
            "CAST(CAST({x} AS HUGEINT) + ({x} < 0)::INTEGER * {TWO_TO_64} AS UBIGINT)",
            x = value.sql
        ),
    }
}

/// `value` as `to`, reading an untyped string constant as PostgreSQL resolves it; `None` for another type.
fn argument(value: &Emitted, to: PostgresType) -> Option<Emitted> {
    match (&value.literal, value.data_type) {
        (_, from) if from == to => Some(value.clone()),
        (Some(Literal::Text(text)), PostgresType::Text) => snapshot_literal(text, to),
        (_, PostgresType::Null) => Some(typed(format!("CAST(NULL AS {})", to.duckdb_name()), to)),
        (_, PostgresType::SmallInt | PostgresType::Integer) if to == PostgresType::BigInt => {
            Some(typed(value.sql.clone(), to))
        }
        _ => None,
    }
}

/// An operator or function on a location, ID or snapshot, `None` where neither the name nor an argument is one, so the caller's rules apply.
pub(crate) fn snapshots(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let ours = |value: &Emitted| {
        matches!(
            value.data_type,
            PostgresType::Lsn | PostgresType::Xid8 | PostgresType::Snapshot { .. }
        )
    };
    let function = SNAPSHOT_FUNCTIONS.iter().find(|(known, _)| *known == name);
    if function.is_none() && !args.iter().any(ours) {
        return None;
    }
    let _rule = site.log.rule(SNAPSHOT_RULE);
    let outside = || {
        let types: Vec<String> = args.iter().map(|value| value.data_type.name()).collect();
        Err(outside_function(
            name,
            format!("PostgreSQL has no {name} of {}", types.join(", ")),
        ))
    };
    if let Some((_, first)) = function {
        let txid = matches!(
            name,
            "txid_snapshot_xmin" | "txid_snapshot_xmax" | "txid_visible_in_snapshot"
        );
        let snapshot = PostgresType::Snapshot { txid };
        let expected: Vec<PostgresType> = match name {
            "pg_visible_in_snapshot" | "txid_visible_in_snapshot" => vec![*first, snapshot],
            "pg_wal_lsn_diff" => vec![PostgresType::Lsn, PostgresType::Lsn],
            _ => vec![*first],
        };
        if args.len() != expected.len() {
            return Some(outside());
        }
        let Some(values) = args
            .iter()
            .zip(&expected)
            .map(|(value, to)| argument(value, *to))
            .collect::<Option<Vec<Emitted>>>()
        else {
            return Some(outside());
        };
        return Some(Ok(match (name, values.as_slice()) {
            ("pg_wal_lsn_diff", [a, b]) => difference(a, b),
            ("pg_visible_in_snapshot" | "txid_visible_in_snapshot", [id, s]) => {
                let id = match name {
                    "txid_visible_in_snapshot" => from_bigint(id),
                    _ => id.sql.clone(),
                };
                let visible = bound(s, "snapshot", |s| {
                    format!(
                        "({id} < {s}['xmin'] OR {id} < {s}['xmax'] AND NOT list_contains({s}['xip'], {id}))"
                    )
                });
                typed(visible, PostgresType::Boolean)
            }
            (_, [s]) => {
                let field = match name.ends_with("xmin") {
                    true => "xmin",
                    false => "xmax",
                };
                let id = format!("{}['{field}']", s.sql);
                match txid {
                    true => typed(as_bigint(&id), PostgresType::BigInt),
                    false => typed(id, PostgresType::Xid8),
                }
            }
            _ => return Some(outside()),
        }));
    }
    let lsn = |value: &Emitted| value.data_type == PostgresType::Lsn;
    let other = args
        .iter()
        .find(|value| ours(value))
        .map(|value| value.data_type);
    let args: Vec<Emitted> = args
        .iter()
        .map(|value| match (&value.literal, other) {
            (Some(Literal::Text(text)), Some(other)) if value.data_type == PostgresType::Text => {
                snapshot_literal(text, other).unwrap_or_else(|| value.clone())
            }
            _ => value.clone(),
        })
        .collect();
    match (name, args.as_slice()) {
        ("-", [a, b]) if lsn(a) && lsn(b) => Some(Ok(difference(a, b))),
        ("+", [a, n]) | ("+", [n, a]) if lsn(a) && !lsn(n) => Some(offset(a, n, "+", name)),
        ("-", [a, n]) if lsn(a) && !lsn(n) => Some(offset(a, n, "-", name)),
        _ => Some(outside()),
    }
}

/// `a - b` of two locations, a numeric of scale 0.
fn difference(a: &Emitted, b: &Emitted) -> Emitted {
    typed(
        format!(
            "CAST(CAST({} AS HUGEINT) - {} AS DECIMAL({MAX_DECIMAL_PRECISION}, 0))",
            a.sql, b.sql
        ),
        PostgresType::Numeric {
            precision: MAX_DECIMAL_PRECISION,
            scale: 0,
            declared: false,
            uniform: true,
        },
    )
}

/// A location moved by `n` bytes, rounded half away from zero and raising past either end as `numeric_pg_lsn` does.
fn offset(lsn: &Emitted, n: &Emitted, op: &str, name: &str) -> Result<Emitted, Refusal> {
    let sum = match n.data_type {
        PostgresType::SmallInt | PostgresType::Integer | PostgresType::BigInt => {
            format!("CAST({} AS HUGEINT) {op} {}", lsn.sql, n.sql)
        }
        PostgresType::Numeric { scale, .. } if scale <= LSN_MAX_SCALE => format!(
            "round(CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, {scale})) {op} {})",
            lsn.sql, n.sql
        ),
        _ => {
            return Err(refused_function(
                name,
                format!(
                    "no rule moves a pg_lsn by a {}, whose sum DuckDB's DECIMAL may not hold",
                    n.data_type.name()
                ),
            ));
        }
    };
    Ok(typed(
        format!(
            "list_transform([{sum}], lambda lsn: CASE WHEN lsn < 0 OR lsn > {LSN_MAX} \
             THEN CAST(error({}) AS UBIGINT) ELSE CAST(lsn AS UBIGINT) END)[1]",
            rejected(LSN_RANGE_ERROR)
        ),
        PostgresType::Lsn,
    ))
}

/// The rows of `pg_snapshot_xip` or `txid_snapshot_xip`: the table function and each row's element, `None` for another name.
pub(crate) fn snapshot_set(
    name: &str,
    args: &[Emitted],
    element: &str,
) -> Option<Result<(String, Emitted), Refusal>> {
    let (_, snapshot) = SNAPSHOT_SETS.iter().find(|(known, _)| *known == name)?;
    let Some(s) = (match args {
        [value] => argument(value, *snapshot),
        _ => None,
    }) else {
        return Some(Err(outside_function(
            name,
            format!("PostgreSQL has no {name} of these arguments"),
        )));
    };
    let row = match snapshot {
        PostgresType::Snapshot { txid: true } => typed(as_bigint(element), PostgresType::BigInt),
        _ => typed(element.to_owned(), PostgresType::Xid8),
    };
    Some(Ok((format!("unnest({}['xip'])", s.sql), row)))
}
