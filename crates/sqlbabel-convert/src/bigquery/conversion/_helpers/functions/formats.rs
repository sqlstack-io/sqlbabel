//! `FORMAT_DATE`, `FORMAT_DATETIME`, `FORMAT_TIME`, `FORMAT_TIMESTAMP` and `STRING` of a TIMESTAMP: a known format string, element by element, as DuckDB expressions that write the same text.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::casts::cast_value;
use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, is_null};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::functions::dates::{Zone, rejected, zone};
use crate::bigquery::conversion::_helpers::support::guards::{quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::bigquery::conversion::_helpers::support::zones::{either_zone, offset_sql, zoned_wall};
use crate::bigquery::conversion::constants::TEMPORAL_RULE;
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// A formatting function: its name, the type it formats, the elements BigQuery writes as plain text for that type, and the format it always uses, if any, after which it writes a nonzero fraction in milliseconds or microseconds and the offset without `:00` minutes.
struct Function {
    name: &'static str,
    kind: BigqueryType,
    escaped: &'static str,
    format: Option<&'static str>,
}
const FORMAT_FUNCTIONS: [Function; 5] = [
    Function {
        name: "FORMAT_DATE",
        kind: BigqueryType::Date,
        escaped: "cHIklMPpRrSsTXZz",
        format: None,
    },
    Function {
        name: "FORMAT_DATETIME",
        kind: BigqueryType::Datetime,
        escaped: "Zz",
        format: None,
    },
    Function {
        name: "FORMAT_TIME",
        kind: BigqueryType::Time,
        escaped: "AaBbhCcDdeFGgjmQsUuVWwxYyZz",
        format: None,
    },
    Function {
        name: "FORMAT_TIMESTAMP",
        kind: BigqueryType::Timestamp,
        escaped: "",
        format: None,
    },
    Function {
        name: "STRING",
        kind: BigqueryType::Timestamp,
        escaped: "",
        format: Some("%E4Y-%m-%d %H:%M:%S"),
    },
];
/// The minutes of an offset STRING drops when they are zero.
const ZERO_MINUTES: &str = ":00";
/// The elements DuckDB's strftime writes as BigQuery does, measured over years 0 to 10000.
const STRFTIME_ELEMENTS: &str = "AaBbdHhIjMmpSTUuVWwXy";
/// The elements BigQuery writes as a sequence of others.
const COMPOUND_ELEMENTS: [(char, &str); 8] = [
    ('c', "%a %b %e %H:%M:%S %Y"),
    ('D', "%m/%d/%y"),
    ('x', "%m/%d/%y"),
    ('F', "%Y-%m-%d"),
    ('R', "%H:%M"),
    ('r', "%I:%M:%S %p"),
    ('n', "\n"),
    ('t', "\t"),
];
const PERCENT: char = '%';
const EXTENDED: char = 'E';
const ALTERNATIVE: char = 'O';
const ANY_DIGITS: char = '*';
const SECONDS: char = 'S';
const YEAR: char = 'Y';
const ZONE_NAME: char = 'Z';
const ZONE_OFFSET: char = 'z';
const PADDED_YEAR_DIGITS: &str = "4";
/// Fraction digits DuckDB's `%f` writes, the most BigQuery writes, and the count above which it writes the element as text.
const MICRO_DIGITS: usize = 6;
const MOST_DIGITS: usize = 18;
const LITERAL_DIGITS_ABOVE: usize = 1024;
const MINUTES_PER_HOUR: i64 = 60;
const MICROS_PER_MINUTE: &str = "60000000";
/// The name the lambda binding a zone's offset in minutes gives it.
const OFFSET_NAME: &str = "zone_offset";

/// One run of a format's output: text, an element strftime writes, or a DuckDB expression.
enum Piece {
    Text(String),
    Strftime(String),
    Sql(String),
}

/// A zone's offset in minutes east of UTC: known, or DuckDB SQL.
enum Offset {
    Known(i64),
    Sql(String),
}

/// The value formatted: its wall clock as a DuckDB DATE or TIMESTAMP, the same instant's UTC wall clock, and its zone's offset.
struct Clock {
    wall: String,
    utc: String,
    offset: Offset,
}

/// An element a CAST from text reads: its name, the part it holds, the strict shape it is converted in, the shape BigQuery reads it in when a separator follows it, and DuckDB's strptime element, which reads both.
struct ParsedElement {
    element: &'static str,
    part: CastPart,
    digits: &'static str,
    delimited: &'static str,
    strptime: &'static str,
}
/// The elements a CAST from text reads.
const PARSED_ELEMENTS: [ParsedElement; 6] = [
    ParsedElement {
        element: "YYYY",
        part: CastPart::Date,
        digits: "(?:000[1-9]|00[1-9][0-9]|0[1-9][0-9]{2}|[1-9][0-9]{3})",
        delimited: "(?:0{0,3}[1-9]|0{0,2}[1-9][0-9]|0?[1-9][0-9]{2}|[1-9][0-9]{3})",
        strptime: "%Y",
    },
    ParsedElement {
        element: "MM",
        part: CastPart::Date,
        digits: "(?:0[1-9]|1[0-2])",
        delimited: "(?:0?[1-9]|1[0-2])",
        strptime: "%m",
    },
    ParsedElement {
        element: "DD",
        part: CastPart::Date,
        digits: "(?:0[1-9]|[12][0-9]|3[01])",
        delimited: "(?:0[1-9]|[12][0-9]|3[01])",
        strptime: "%d",
    },
    ParsedElement {
        element: "HH24",
        part: CastPart::Time,
        digits: "(?:[01][0-9]|2[0-3])",
        delimited: "(?:[01][0-9]|2[0-3])",
        strptime: "%H",
    },
    ParsedElement {
        element: "MI",
        part: CastPart::Time,
        digits: "[0-5][0-9]",
        delimited: "[0-5][0-9]",
        strptime: "%M",
    },
    ParsedElement {
        element: "SS",
        part: CastPart::Time,
        digits: "[0-5][0-9]",
        delimited: "[0-5][0-9]",
        strptime: "%S",
    },
];
/// Raised where text to read with a CAST format holds no digit, where BigQuery fails to parse it.
const PARSED_TEXT_ERROR: &str = "argument rejected: Failed to parse input timestamp string";
/// Raised where text in the strict shape is no date DuckDB's strptime reads, such as a 30th of February.
const PARSED_TEXT_UNSUPPORTED: &str =
    "statement unsupported: text a CAST FORMAT reads in its strict shape that names no date";
/// Raised where such text holds a digit but is outside the strict shape: the `cast_format_lenient` divergence, as BigQuery's lenient parser may read it.
const PARSED_TEXT_LENIENT: &str = "cast_format_lenient: text a CAST FORMAT reads outside its strict shape, which BigQuery's lenient parser may read";

/// Whether a CAST format element reads a date's or a time's part.
#[derive(PartialEq)]
enum CastPart {
    Date,
    Time,
}

/// How a CAST format element is written: one strftime element, one in capitals, or the year in four digits.
enum CastPiece {
    Strftime(&'static str),
    Upper(&'static str),
    Year,
}

/// The CAST format elements this rule writes, longest first where one starts another, as BigQuery writes each: `DAY` and `MONTH` in capitals without padding, as recorded.
const CAST_ELEMENTS: [(&str, CastPart, CastPiece); 9] = [
    ("YYYY", CastPart::Date, CastPiece::Year),
    ("MONTH", CastPart::Date, CastPiece::Upper("%B")),
    ("MM", CastPart::Date, CastPiece::Strftime("%m")),
    ("DAY", CastPart::Date, CastPiece::Upper("%A")),
    ("DD", CastPart::Date, CastPiece::Strftime("%d")),
    ("HH24", CastPart::Time, CastPiece::Strftime("%H")),
    ("MI", CastPart::Time, CastPiece::Strftime("%M")),
    ("SS", CastPart::Time, CastPiece::Strftime("%S")),
    ("FF6", CastPart::Time, CastPiece::Strftime("%f")),
];
/// The characters a CAST format writes as they stand.
const CAST_SEPARATORS: &str = "-.,/;: ";

/// `name(arguments)` for the FORMAT_ functions over dates and times; `None` for any other function.
pub(crate) fn format_call(
    name: &str,
    arguments: &[Value],
    safe: bool,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let function = FORMAT_FUNCTIONS
        .iter()
        .find(|function| function.name == name)?;
    let values = match arguments
        .iter()
        .map(|argument| expression(argument, site))
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(values) => values,
        Err(refusal) => return Some(Err(refusal)),
    };
    let format = function.format.map(|format| Emitted {
        sql: quoted_text(format),
        data_type: BigqueryType::String,
        constant: Some(Constant::Text(format.to_owned())),
    });
    let timestamp = |value: &Emitted| {
        matches!(
            value.data_type,
            BigqueryType::Timestamp | BigqueryType::Null
        )
    };
    let values = match (format, &values[..]) {
        (None, _) => values,
        (Some(_), [value]) if timestamp(value) && !safe => {
            let _rule = site.log.rule(TEMPORAL_RULE);
            return Some(cast_value(
                value,
                BigqueryType::String,
                false,
                (site.log, &format!("fn:{name}")),
            ));
        }
        (Some(format), [value, ..]) if timestamp(value) => {
            std::iter::once(format).chain(values).collect()
        }
        _ => return None,
    };
    let _rule = site.log.rule(TEMPORAL_RULE);
    if safe {
        return Some(Err(refused_function(
            name,
            format!("no rule converts SAFE.{name}"),
        )));
    }
    Some(formatted(function, &values, site.log))
}

fn formatted(
    function: &Function,
    values: &[Emitted],
    log: &ProvenanceLog,
) -> Result<Emitted, Refusal> {
    let &Function {
        name,
        kind,
        escaped,
        format: fixed,
    } = function;
    let trims = fixed.is_some();
    let zoned = kind == BigqueryType::Timestamp;
    let (format, value, zone_value) = match values {
        [format, value] => (format, value, None),
        [format, value, zone_value] if zoned => (format, value, Some(zone_value)),
        _ => {
            return Err(outside_function(
                name,
                format!("{name} takes {} arguments here", 2 + usize::from(zoned)),
            ));
        }
    };
    let typed_as = |value: &Emitted, expected: BigqueryType| {
        matches!(value.data_type, BigqueryType::Null) || value.data_type == expected
    };
    if !typed_as(format, BigqueryType::String)
        || !typed_as(value, kind)
        || !zone_value.is_none_or(|zone_value| typed_as(zone_value, BigqueryType::String))
    {
        return Err(outside_function(
            name,
            format!("{name} takes a format, a {} and a zone name", kind.name()),
        ));
    }
    if is_null(format) || is_null(value) || zone_value.is_some_and(is_null) {
        return Ok(null_of(BigqueryType::String));
    }
    let Some(Constant::Text(text)) = &format.constant else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} with a format read from the data"),
        ));
    };
    let unsupported = |element: String| {
        refused_function(
            name,
            format!("no rule converts the format element {element} in {name}"),
        )
    };
    let construct = format!("fn:{name}");
    match (kind, zone_value.map(|value| zone(value, (log, &construct)))) {
        (BigqueryType::Timestamp, Some(Zone::Rejected(message))) => Ok(typed(
            rejected(&message, &value.sql, "VARCHAR"),
            BigqueryType::String,
        )),
        (BigqueryType::Timestamp, Some(Zone::Named(name))) => bound(
            &value.sql,
            named_offset(&name, &value.sql),
            text,
            (escaped, trims),
        )
        .map_err(unsupported),
        (BigqueryType::Timestamp, Some(Zone::Read(read))) => {
            let by_offset = offset_sql(&read);
            let by_name = named_offset(&read, &value.sql);
            bound(
                &value.sql,
                either_zone(&read, &value.sql, by_offset, by_name),
                text,
                (escaped, trims),
            )
            .map_err(unsupported)
        }
        (_, zone_value) => {
            let minutes = match zone_value {
                Some(Zone::Offset(minutes)) => minutes,
                _ => 0,
            };
            let clock = plain_clock(kind, &value.sql, minutes);
            let sql = assembled(
                fixed_pieces(
                    pieces(text, escaped, kind, &clock).map_err(unsupported)?,
                    trims,
                    &clock,
                ),
                &clock.wall,
            );
            Ok(typed(sql, BigqueryType::String))
        }
    }
}

/// `CAST(value AS STRING FORMAT format)` of a DATE, DATETIME, TIME or TIMESTAMP, a TIMESTAMP read in UTC: each element of `format` as a piece; an element this rule does not write, or one the type does not hold, is refused by name.
pub(crate) fn cast_formatted(value: &Emitted, format: &str) -> Result<Emitted, String> {
    let kind = value.data_type;
    let dated = matches!(
        kind,
        BigqueryType::Date | BigqueryType::Datetime | BigqueryType::Timestamp
    );
    let timed = matches!(
        kind,
        BigqueryType::Time | BigqueryType::Datetime | BigqueryType::Timestamp
    );
    if !dated && !timed {
        return Err(format!("FORMAT of {}", kind.name()));
    }
    let clock = plain_clock(kind, &value.sql, 0);
    let wall = &clock.wall;
    let mut pieces: Vec<Piece> = Vec::new();
    let mut rest = format;
    while let Some(first) = rest.chars().next() {
        if first == '"' {
            let Some(end) = rest[1..].find('"') else {
                return Err("an unclosed quoted text".to_owned());
            };
            let text = &rest[1..=end];
            if text.contains('\\') {
                return Err("a quoted text with a backslash".to_owned());
            }
            pieces.push(Piece::Text(text.to_owned()));
            rest = &rest[end + 2..];
            continue;
        }
        if CAST_SEPARATORS.contains(first) {
            pieces.push(Piece::Text(first.to_string()));
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let Some((element, holds, piece)) = CAST_ELEMENTS
            .iter()
            .find(|(element, _, _)| rest.starts_with(element))
        else {
            return Err(format!("the format element at {rest}"));
        };
        if (*holds == CastPart::Date && !dated) || (*holds == CastPart::Time && !timed) {
            return Err(format!("{element} of {}", kind.name()));
        }
        pieces.push(match piece {
            CastPiece::Strftime(element) => Piece::Strftime((*element).to_owned()),
            CastPiece::Upper(element) => {
                Piece::Sql(format!("upper(strftime({wall}, '{element}'))"))
            }
            CastPiece::Year => Piece::Sql(format!(
                "lpad(CAST(year({wall}) AS VARCHAR), {PADDED_YEAR_DIGITS}, '0')"
            )),
        });
        rest = &rest[element.len()..];
    }
    Ok(typed(assembled(pieces, wall), BigqueryType::String))
}

/// `CAST(text AS DATE FORMAT format)` or `AS DATETIME`: DuckDB's strptime where the text is in the shape BigQuery was recorded reading, two-digit parts in range and a four-digit year from 0001, except that a separator after the year lets it take 1 to 4 digits and one after the month lets it take one, and spaces may lead a format that starts with an element; BigQuery's error where the text holds no digit; and a fail-closed error for any other text, which BigQuery's lenient parser may read otherwise.
pub(crate) fn cast_parsed(
    value: &Emitted,
    target: BigqueryType,
    format: &str,
) -> Result<Emitted, String> {
    let timed = target == BigqueryType::Datetime;
    if !timed && target != BigqueryType::Date {
        return Err(format!("FORMAT into {}", target.name()));
    }
    let mut shape = String::new();
    let mut layout = String::new();
    let mut seen: Vec<&str> = Vec::new();
    let mut rest = format;
    while let Some(first) = rest.chars().next() {
        if first == '"' {
            let Some(end) = rest[1..].find('"') else {
                return Err("an unclosed quoted text".to_owned());
            };
            let text = &rest[1..=end];
            if text.contains('\\') {
                return Err("a quoted text with a backslash".to_owned());
            }
            shape.push_str(&regex_literal(text));
            layout.push_str(&text.replace(PERCENT, "%%"));
            rest = &rest[end + 2..];
            continue;
        }
        if CAST_SEPARATORS.contains(first) {
            shape.push_str(&regex_literal(&first.to_string()));
            layout.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let Some(ParsedElement {
            element,
            part,
            digits,
            delimited,
            strptime,
        }) = PARSED_ELEMENTS
            .iter()
            .find(|parsed| rest.starts_with(parsed.element))
        else {
            return Err(format!("the format element at {rest}"));
        };
        if (*part == CastPart::Time && !timed) || seen.contains(element) {
            return Err(format!("{element} reading {}", target.name()));
        }
        if shape.is_empty() {
            shape.push_str(" *");
        }
        seen.push(element);
        let after = rest[element.len()..].chars().next();
        shape.push_str(
            match after.is_some_and(|next| CAST_SEPARATORS.contains(next)) {
                true => delimited,
                false => digits,
            },
        );
        layout.push_str(strptime);
        rest = &rest[element.len()..];
    }
    if !["YYYY", "MM", "DD"].iter().all(|part| seen.contains(part)) {
        return Err("a format without YYYY, MM and DD".to_owned());
    }
    let x = &value.sql;
    let read = format!(
        "CAST(coalesce(try_strptime({x}, {}), error({})) AS {})",
        quoted_text(&layout),
        quoted_text(PARSED_TEXT_UNSUPPORTED),
        target.duckdb_name()
    );
    let sql = format!(
        "(CASE WHEN regexp_full_match({x}, {}) THEN {read} WHEN NOT regexp_matches({x}, '[0-9]') THEN error({}) ELSE error({}) END)",
        quoted_text(&shape),
        quoted_text(PARSED_TEXT_ERROR),
        quoted_text(PARSED_TEXT_LENIENT)
    );
    Ok(typed(
        format!(
            "(CASE WHEN {x} IS NULL THEN CAST(NULL AS {}) ELSE {sql} END)",
            target.duckdb_name()
        ),
        target,
    ))
}

/// `text` as a regular expression matching itself.
fn regex_literal(text: &str) -> String {
    text.chars()
        .map(
            |character| match character.is_ascii_alphanumeric() || character == ' ' {
                true => character.to_string(),
                false => format!("\\{character}"),
            },
        )
        .collect()
}

/// The clock of a value with no zone, or of a TIMESTAMP at a fixed offset of `minutes`.
fn plain_clock(kind: BigqueryType, sql: &str, minutes: i64) -> Clock {
    let utc = format!("timezone('UTC', {sql})");
    let wall = match (kind, minutes) {
        (BigqueryType::Time, _) => format!("(DATE '1970-01-01' + {sql})"),
        (BigqueryType::Timestamp, 0) => utc.clone(),
        (BigqueryType::Timestamp, _) => format!("({utc} + to_minutes({minutes}))"),
        _ => sql.to_owned(),
    };
    let utc = match kind {
        BigqueryType::Timestamp => utc,
        _ => wall.clone(),
    };
    Clock {
        wall,
        utc,
        offset: Offset::Known(minutes),
    }
}

/// A TIMESTAMP's offset in minutes in the named zone `name`, cut toward zero as BigQuery cuts one with seconds before it formats.
fn named_offset(name: &str, timestamp: &str) -> String {
    format!(
        "(epoch_us({}) - epoch_us({timestamp})) // {MICROS_PER_MINUTE}",
        zoned_wall(name, timestamp)
    )
}

/// A TIMESTAMP formatted at the offset `offset` reads, bound once by a lambda; `escaped` holds the elements written as text and whether an offset's zero minutes are dropped.
fn bound(
    timestamp: &str,
    offset: String,
    text: &str,
    (escaped, trims): (&str, bool),
) -> Result<Emitted, String> {
    let utc = format!("timezone('UTC', {timestamp})");
    let clock = Clock {
        wall: format!("({utc} + to_minutes({OFFSET_NAME}))"),
        utc,
        offset: Offset::Sql(OFFSET_NAME.to_owned()),
    };
    let body = assembled(
        fixed_pieces(
            pieces(text, escaped, BigqueryType::Timestamp, &clock)?,
            trims,
            &clock,
        ),
        &clock.wall,
    );
    Ok(typed(
        format!("list_transform([{offset}], lambda {OFFSET_NAME}: {body})[1]"),
        BigqueryType::String,
    ))
}

/// The pieces, and with `fixed` a nonzero fraction in milliseconds where it is whole ones and microseconds otherwise and the offset without zero minutes after them, as STRING writes a TIMESTAMP.
fn fixed_pieces(mut pieces: Vec<Piece>, fixed: bool, clock: &Clock) -> Vec<Piece> {
    if !fixed {
        return pieces;
    }
    let wall = &clock.wall;
    pieces.push(Piece::Sql(format!(
        "CASE WHEN microsecond({wall}) % 1000000 = 0 THEN '' WHEN microsecond({wall}) % 1000 = 0 THEN strftime({wall}, '.%g') ELSE strftime({wall}, '.%f') END"
    )));
    pieces.push(match offset_piece(ZONE_OFFSET, true, &clock.offset) {
        Piece::Text(text) => {
            Piece::Text(text.strip_suffix(ZERO_MINUTES).unwrap_or(&text).to_owned())
        }
        Piece::Sql(sql) => Piece::Sql(format!("regexp_replace({sql}, '{ZERO_MINUTES}$', '')")),
        piece => piece,
    });
    pieces
}

/// The pieces as one DuckDB string expression: text and strftime elements in runs, each run one strftime call over `wall`, so a NULL value writes NULL.
fn assembled(pieces: Vec<Piece>, wall: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut run = String::new();
    let flush = |run: &mut String, parts: &mut Vec<String>| {
        if !run.is_empty() {
            parts.push(format!("strftime({wall}, {})", quoted_text(run)));
            run.clear();
        }
    };
    for piece in pieces {
        match piece {
            Piece::Text(text) => run.push_str(&text.replace(PERCENT, "%%")),
            Piece::Strftime(element) => run.push_str(&element),
            Piece::Sql(sql) => {
                flush(&mut run, &mut parts);
                parts.push(sql);
            }
        }
    }
    flush(&mut run, &mut parts);
    match parts.len() {
        0 => format!("strftime({wall}, '')"),
        1 => parts.remove(0),
        _ => format!("({})", parts.join(" || ")),
    }
}

/// A format string's pieces as BigQuery reads it for `kind`: `%%` is a percent sign, elements in `escaped` are text, and an element with no rule is refused by name.
fn pieces(
    text: &str,
    escaped: &str,
    kind: BigqueryType,
    clock: &Clock,
) -> Result<Vec<Piece>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Piece> = Vec::new();
    let mut at = 0;
    while let Some(&next) = chars.get(at) {
        if next != PERCENT {
            out.push(Piece::Text(next.to_string()));
            at += 1;
            continue;
        }
        let run = chars[at..].iter().take_while(|&&c| c == PERCENT).count();
        out.push(Piece::Text(PERCENT.to_string().repeat(run / 2)));
        at += run;
        if run % 2 == 0 {
            continue;
        }
        let (used, element) = element(&chars[at..], escaped, kind, clock)?;
        out.extend(element);
        at += used;
    }
    Ok(out)
}

/// The element after an odd run of percent signs: how many characters it spans and its pieces.
fn element(
    rest: &[char],
    escaped: &str,
    kind: BigqueryType,
    clock: &Clock,
) -> Result<(usize, Vec<Piece>), String> {
    let named = |used: usize| format!("%{}", rest[..used].iter().collect::<String>());
    let text = |used: usize| Ok((used, vec![Piece::Text(named(used))]));
    let escapes = |letter: char| escaped.contains(letter);
    let Some(&first) = rest.first() else {
        return Ok((0, vec![Piece::Text(PERCENT.to_string())]));
    };
    if first == EXTENDED {
        let second = rest.get(1).copied().unwrap_or_default();
        let digits = rest[1..].iter().take_while(|c| c.is_ascii_digit()).count();
        let after = rest.get(1 + digits).copied().unwrap_or_default();
        return match (second, digits, after) {
            (ZONE_OFFSET, ..) if escapes(ZONE_OFFSET) => text(2),
            (ZONE_OFFSET, ..) => Ok((2, vec![offset_piece(ZONE_OFFSET, true, &clock.offset)])),
            (ANY_DIGITS, ..) if rest.get(2) == Some(&SECONDS) => match escapes(SECONDS) {
                true => text(3),
                false => Ok((3, vec![Piece::Sql(trimmed_fraction(&clock.wall))])),
            },
            (_, 1.., YEAR) if rest[1..=digits].iter().collect::<String>() == PADDED_YEAR_DIGITS => {
                match escapes(YEAR) {
                    true => text(3),
                    false => Ok((
                        3,
                        vec![Piece::Sql(format!("printf('%04d', year({}))", clock.wall))],
                    )),
                }
            }
            (_, 1, SECONDS) if escapes(SECONDS) => text(3),
            (_, 1.., SECONDS) if !escapes(SECONDS) => {
                let count: String = rest[1..=digits].iter().collect();
                let places = count
                    .chars()
                    .try_fold(0_usize, |total, digit| {
                        total
                            .checked_mul(10)?
                            .checked_add(digit.to_digit(10)? as usize)
                    })
                    .filter(|places| {
                        *places <= LITERAL_DIGITS_ABOVE
                            && (count.len() == 1 || !count.starts_with('0'))
                    })
                    .ok_or_else(|| named(digits + 2))?;
                Ok((digits + 2, fraction(places.min(MOST_DIGITS), &clock.wall)))
            }
            (letter, 0, _) if letter != char::default() && escapes(letter) => text(2),
            _ => Err(named((digits + 2).min(rest.len()))),
        };
    }
    if first == ALTERNATIVE {
        return match rest.get(1) {
            Some(&letter) if escapes(letter) => text(2),
            _ => Err(named(rest.len().min(2))),
        };
    }
    if first.is_ascii_digit() {
        let width = rest.iter().take_while(|c| c.is_ascii_digit()).count();
        return Err(named((width + 1).min(rest.len())));
    }
    if escapes(first) {
        return text(1);
    }
    letter_pieces(first, kind, clock).map(|pieces| (1, pieces))
}

/// A one-letter element not written as text; one with no rule is refused by name.
fn letter_pieces(letter: char, kind: BigqueryType, clock: &Clock) -> Result<Vec<Piece>, String> {
    if STRFTIME_ELEMENTS.contains(letter) {
        return Ok(vec![Piece::Strftime(format!("%{letter}"))]);
    }
    if let Some((_, expansion)) = COMPOUND_ELEMENTS.iter().find(|(name, _)| *name == letter) {
        return pieces(expansion, "", kind, clock);
    }
    let wall = &clock.wall;
    let number = |sql: String| Piece::Sql(format!("CAST({sql} AS VARCHAR)"));
    let piece = match letter {
        'Y' => number(format!("year({wall})")),
        'C' => number(format!("year({wall}) // 100")),
        'G' => number(format!("isoyear({wall})")),
        'g' => Piece::Sql(format!(
            "lpad(CAST(isoyear({wall}) % 100 AS VARCHAR), 2, '0')"
        )),
        'e' => Piece::Sql(format!("lpad(CAST(day({wall}) AS VARCHAR), 2, ' ')")),
        'k' => Piece::Sql(format!("lpad(CAST(hour({wall}) AS VARCHAR), 2, ' ')")),
        'l' => Piece::Sql(format!(
            "lpad(CAST((hour({wall}) + 11) % 12 + 1 AS VARCHAR), 2, ' ')"
        )),
        'P' => Piece::Sql(format!("lower(strftime({wall}, '%p'))")),
        'Q' => number(format!("quarter({wall})")),
        's' => number(format!(
            "epoch_us(date_trunc('second', {})) // 1000000",
            clock.utc
        )),
        ZONE_NAME | ZONE_OFFSET => offset_piece(letter, false, &clock.offset),
        _ => return Err(format!("%{letter}")),
    };
    Ok(vec![piece])
}

/// `%E<places>S`: two-digit seconds and the fraction cut to `places` digits, zeros past the microsecond.
fn fraction(places: usize, wall: &str) -> Vec<Piece> {
    match places {
        0 => vec![Piece::Strftime("%S".to_owned())],
        1..MICRO_DIGITS => vec![
            Piece::Strftime("%S.".to_owned()),
            Piece::Sql(format!("left(strftime({wall}, '%f'), {places})")),
        ],
        _ => vec![Piece::Strftime(format!(
            "%S.%f{}",
            "0".repeat(places - MICRO_DIGITS)
        ))],
    }
}

/// `%E*S`: two-digit seconds and the fraction without trailing zeros, none when it is zero.
fn trimmed_fraction(wall: &str) -> String {
    format!(
        "strftime({wall}, '%S') || CASE WHEN microsecond({wall}) % 1000000 = 0 THEN '' ELSE '.' || rtrim(strftime({wall}, '%f'), '0') END"
    )
}

/// `%Z` (`UTC`, then a sign and hours, or hours and minutes), `%z` (`+hhmm`) or `%Ez` (`+hh:mm`) of an offset.
fn offset_piece(letter: char, extended: bool, offset: &Offset) -> Piece {
    match offset {
        Offset::Known(minutes) => {
            let sign = if *minutes < 0 { '-' } else { '+' };
            let (hours, rest) = (
                minutes.abs() / MINUTES_PER_HOUR,
                minutes.abs() % MINUTES_PER_HOUR,
            );
            Piece::Text(match (letter, extended) {
                (ZONE_NAME, _) if *minutes == 0 => "UTC".to_owned(),
                (ZONE_NAME, _) if rest == 0 => format!("UTC{sign}{hours}"),
                (ZONE_NAME, _) => format!("UTC{sign}{hours:02}{rest:02}"),
                (_, true) => format!("{sign}{hours:02}:{rest:02}"),
                _ => format!("{sign}{hours:02}{rest:02}"),
            })
        }
        Offset::Sql(minutes) => {
            let sign = format!("CASE WHEN {minutes} < 0 THEN '-' ELSE '+' END");
            let part = |sql: String| format!("lpad(CAST({sql} AS VARCHAR), 2, '0')");
            let hours = part(format!("abs({minutes}) // 60"));
            let rest = part(format!("abs({minutes}) % 60"));
            Piece::Sql(match (letter, extended) {
                (ZONE_NAME, _) => format!(
                    "'UTC' || CASE WHEN {minutes} = 0 THEN '' WHEN {minutes} % 60 = 0 THEN {sign} || CAST(abs({minutes}) // 60 AS VARCHAR) ELSE {sign} || {hours} || {rest} END"
                ),
                (_, true) => format!("{sign} || {hours} || ':' || {rest}"),
                _ => format!("{sign} || {hours} || {rest}"),
            })
        }
    }
}
