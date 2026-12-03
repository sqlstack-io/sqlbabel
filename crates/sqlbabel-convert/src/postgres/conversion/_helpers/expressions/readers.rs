//! `to_date` and `to_timestamp` of text by a literal template, read as PostgreSQL's `DCH_from_char` reads it outside FX mode: the fields `YYYY`, `MM`, `DD`, `HH24`, `MI` and `SS`, each read to its width when a digit follows it and else as far as its digits go; blanks skipped before each field and after it; each separator or blank of the template matching one separator or blank of the text, or nothing; any other template character taking one character of the text unless blanks after the field before it stand for it; and the text past the last field ignored. A literal text folds at convert time; any other is matched by one anchored regular expression whose groups hold each field's text. Any other pattern is refused by name.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::support::tree::refused_function;
use crate::postgres::conversion::constants::{
    BLANK_CLASS, DATE_RANGE, DATE_RANGE_ERROR, DATETIME_PATTERNS, DUCKDB_LAST_EPOCH_SECONDS,
    FILL_MODE_PREFIXES, FIRST_YEAR, LAST_DATE_YEAR, LAST_TIMESTAMP_YEAR, ORDINAL_SUFFIXES,
    READER_PATTERNS, SEPARATOR_CLASS, TEMPLATE_FIELD_ERROR, TIMESTAMP_RANGE_ERROR,
    UNREAD_STAMP_ERROR, UNSUPPORTED_AFFIXES,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The fields a reader template sets, by their order in `READER_PATTERNS`.
const YEAR: usize = 0;
const MONTH: usize = 1;
const DAY: usize = 2;
const HOUR: usize = 3;
const MINUTE: usize = 4;
const SECOND: usize = 5;

/// One node of a reader template, as PostgreSQL's format parser makes it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Node {
    /// A field: its index in `READER_PATTERNS`, whether it reads its pattern's width, as it does when a digit follows it without `FM` or an ordinal suffix, and whether an ordinal suffix follows it, whose two characters PostgreSQL skips.
    Field {
        field: usize,
        fixed: bool,
        ordinal: bool,
    },
    /// A separator or blank, which matches one separator or blank of the text, or nothing.
    Separator,
    /// Any other character, quoted or not, which takes one character of the text unless blanks after a field stand for it; `digit` when it is one digit.
    Char { digit: bool },
}

/// How PostgreSQL's reading fails: a field it rejects, or a value beyond its type, which DuckDB may not hold either.
#[derive(Debug, PartialEq)]
enum Failure {
    Field,
    Range,
    Unread,
}

/// `to_date` or `to_timestamp` of `value`, a text, by the literal `template`: a literal text folded, any other read by one regular expression.
pub(crate) fn reader(name: &str, value: &Emitted, template: &str) -> Result<Emitted, Refusal> {
    let stamp = name == "to_timestamp";
    let result = match stamp {
        true => PostgresType::Timestamptz,
        false => PostgresType::Date,
    };
    let nodes = nodes(name, template)?;
    if value.data_type == PostgresType::Null {
        return Ok(typed(
            format!("CAST(NULL AS {})", result.duckdb_name()),
            result,
        ));
    }
    if let Some(Literal::Text(text)) = &value.literal {
        let folded = read(&nodes, text)
            .ok_or(Failure::Field)
            .and_then(|fields| moment(fields, stamp));
        return Ok(typed(
            match folded {
                Ok(seconds) => moment_literal(seconds, stamp),
                Err(failure) => raised(failure, &result),
            },
            result,
        ));
    }
    Ok(typed(
        column_reader(&nodes, &value.sql, stamp, &result),
        result,
    ))
}

/// The refusal of a pattern outside the subset the readers read, naming it.
fn unsupported(name: &str, pattern: &str) -> Refusal {
    refused_function(
        name,
        format!("no rule converts the {name} template pattern `{pattern}`"),
    )
}

/// The template's nodes as PostgreSQL's format parser makes them: at each place a fill-mode prefix, then the first pattern of its keyword table the text starts with, then an ordinal suffix; each double-quoted character a character node; any other character a separator, a blank or a character node. A backslash, the `TM` prefix, the `SP` suffix, a prefix before no pattern and any pattern outside the subset are refused by name.
fn nodes(name: &str, template: &str) -> Result<Vec<Node>, Refusal> {
    if template.contains('\\') {
        return Err(unsupported(name, "\\"));
    }
    let mut read: Vec<(Node, bool)> = Vec::new();
    let mut rest = template;
    while let Some(first) = rest.chars().next() {
        if let Some(affix) = UNSUPPORTED_AFFIXES
            .iter()
            .find(|affix| rest.starts_with(**affix))
        {
            return Err(unsupported(name, affix));
        }
        let fill = FILL_MODE_PREFIXES
            .iter()
            .any(|prefix| rest.starts_with(prefix));
        let after = if fill { &rest[2..] } else { rest };
        if let Some(pattern) = DATETIME_PATTERNS
            .iter()
            .copied()
            .find(|pattern| after.starts_with(pattern))
        {
            let Some(field) = READER_PATTERNS
                .iter()
                .position(|(known, _)| *known == pattern.to_ascii_uppercase())
            else {
                return Err(unsupported(name, pattern));
            };
            let mut tail = &after[pattern.len()..];
            let ordinal = match ORDINAL_SUFFIXES
                .iter()
                .find(|(suffix, _)| tail.starts_with(suffix))
            {
                Some((suffix, _)) => {
                    tail = &tail[suffix.len()..];
                    true
                }
                None => false,
            };
            if tail.starts_with("SP") {
                return Err(unsupported(name, "SP"));
            }
            read.push((
                Node::Field {
                    field,
                    fixed: false,
                    ordinal,
                },
                fill || ordinal,
            ));
            rest = tail;
            continue;
        }
        if fill {
            return Err(unsupported(name, &rest[..2]));
        }
        if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').unwrap_or(quoted.len());
            read.extend(quoted[..end].chars().map(|character| {
                (
                    Node::Char {
                        digit: character.is_ascii_digit(),
                    },
                    false,
                )
            }));
            rest = quoted.get(end + 1..).unwrap_or_default();
            continue;
        }
        let node = match first.is_ascii_punctuation() || blank(first) {
            true => Node::Separator,
            false => Node::Char {
                digit: first.is_ascii_digit(),
            },
        };
        read.push((node, false));
        rest = &rest[first.len_utf8()..];
    }
    let next_digit: Vec<bool> = read
        .iter()
        .skip(1)
        .map(|(node, _)| matches!(node, Node::Field { .. } | Node::Char { digit: true }))
        .chain([false])
        .collect();
    Ok(read
        .into_iter()
        .zip(next_digit)
        .map(|((node, greedy), digit)| match node {
            Node::Field { field, ordinal, .. } => Node::Field {
                field,
                fixed: digit && !greedy,
                ordinal,
            },
            other => other,
        })
        .collect())
}

/// Whether PostgreSQL's `isspace` reads `character` as a blank in the C locale.
fn blank(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\x0b' | '\x0c' | '\r' | ' ')
}

/// The fields PostgreSQL reads from `text` by `nodes`, 0 for a field it reads none of, or `None` where it rejects a field as it reads it.
fn read(nodes: &[Node], text: &str) -> Option<[i64; 6]> {
    let characters: Vec<char> = text.chars().collect();
    let end = characters.len();
    let (mut at, mut extra, mut fields) = (0, 0_i64, [0_i64; 6]);
    for (index, node) in nodes.iter().enumerate() {
        if at == end {
            break;
        }
        if index == 0 || matches!(node, Node::Field { .. }) {
            while at < end && blank(characters[at]) {
                at += 1;
                extra += 1;
            }
        }
        match *node {
            Node::Separator => {
                extra -= 1;
                if at < end && (blank(characters[at]) || characters[at].is_ascii_punctuation()) {
                    at += 1;
                    extra += 1;
                }
            }
            Node::Char { .. } if extra > 0 => extra -= 1,
            Node::Char { .. } => at = (at + 1).min(end),
            Node::Field {
                field,
                fixed,
                ordinal,
            } => {
                let rest = &characters[at..];
                let used = match fixed {
                    true => READER_PATTERNS[field].1,
                    false => {
                        let sign = usize::from(matches!(rest.first(), Some('+' | '-')));
                        sign + rest[sign..]
                            .iter()
                            .take_while(|character| character.is_ascii_digit())
                            .count()
                    }
                };
                let value = i64::from(
                    rest.get(..used)?
                        .iter()
                        .collect::<String>()
                        .parse::<i32>()
                        .ok()?,
                );
                if fields[field] != 0 && fields[field] != value {
                    return None;
                }
                fields[field] = value;
                at += used;
                if ordinal {
                    at = (at + 2).min(end);
                }
                extra = 0;
                while at < end && blank(characters[at]) {
                    at += 1;
                    extra += 1;
                }
            }
        }
    }
    Some(fields)
}

/// The seconds since 1970 of the date or timestamp PostgreSQL makes of the fields read, a missing month or day the first and a missing year 1 BC, or how it fails: a field out of its range, a day past its month's last when the year, month and day are all read, or a moment PostgreSQL cannot hold, or DuckDB cannot.
fn moment(fields: [i64; 6], stamp: bool) -> Result<i64, Failure> {
    let [year, month, day, hour, minute, second] = fields;
    let internal = if year < 0 { year + 1 } else { year };
    let past_month = year != 0
        && month != 0
        && day
            > match month {
                2 => {
                    28 + i64::from(
                        internal % 4 == 0 && (internal % 100 != 0 || internal % 400 == 0),
                    )
                }
                4 | 6 | 9 | 11 => 30,
                _ => 31,
            };
    if !(0..=12).contains(&month)
        || !(0..=31).contains(&day)
        || past_month
        || !(0..24).contains(&hour)
        || !(0..60).contains(&minute)
        || !(0..60).contains(&second)
    {
        return Err(Failure::Field);
    }
    let (month, day) = (month.max(1), day.max(1));
    let (first_year, first_month, first_day) = FIRST_YEAR;
    let last = if stamp {
        LAST_TIMESTAMP_YEAR
    } else {
        LAST_DATE_YEAR
    };
    if internal < first_year
        || internal > last
        || (internal == first_year && (month, day) < (first_month, first_day))
    {
        return Err(Failure::Range);
    }
    let seconds =
        (days_from_civil(internal, month) + day - 1) * 86_400 + hour * 3_600 + minute * 60 + second;
    match stamp && seconds > DUCKDB_LAST_EPOCH_SECONDS {
        true => Err(Failure::Unread),
        false => Ok(seconds),
    }
}

/// The days from 1970-01-01 to the first of `month` in `year`, years counted as DuckDB counts them, 0 for 1 BC.
fn days_from_civil(year: i64, month: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// The year, month and day of the day `days` after 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days - era * 146_097;
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The DuckDB literal of the date or UTC timestamp `seconds` after 1970, a year before 1 written as DuckDB writes BC.
fn moment_literal(seconds: i64, stamp: bool) -> String {
    let (year, month, day) = civil_from_days(seconds.div_euclid(86_400));
    let (era, shown) = match year > 0 {
        true => ("", year),
        false => (" (BC)", 1 - year),
    };
    let date = format!("{shown:04}-{month:02}-{day:02}{era}");
    match stamp {
        false => format!("DATE '{date}'"),
        true => {
            let clock = seconds.rem_euclid(86_400);
            format!(
                "TIMESTAMPTZ '{date} {:02}:{:02}:{:02}+00'",
                clock / 3_600,
                clock / 60 % 60,
                clock % 60
            )
        }
    }
}

/// The raise of `failure` as a value of `result`.
fn raised(failure: Failure, result: &PostgresType) -> String {
    let message = match (failure, result) {
        (Failure::Field, _) => TEMPLATE_FIELD_ERROR,
        (Failure::Range, PostgresType::Date) => DATE_RANGE_ERROR,
        (Failure::Range, _) => TIMESTAMP_RANGE_ERROR,
        (Failure::Unread, _) => UNREAD_STAMP_ERROR,
    };
    format!(
        "CAST(error({}) AS {})",
        quoted_text(message),
        result.duckdb_name()
    )
}

/// A field's capture groups in the reading pattern: its name, the field it sets, and whether a second group holds text it rejects.
type FieldGroup = (String, usize, bool);

/// The regular expression reading the nodes up to the last field, anchored at the text's start, and each field's groups; `None` when the template has no field.
fn pattern(nodes: &[Node]) -> Option<(String, Vec<FieldGroup>)> {
    let last = nodes
        .iter()
        .rposition(|node| matches!(node, Node::Field { .. }))?;
    let mut regex = "(?s)^".to_owned();
    let mut groups: Vec<FieldGroup> = Vec::new();
    let mut gap: Vec<Node> = Vec::new();
    let mut after_field = false;
    for node in &nodes[..=last] {
        let Node::Field {
            field,
            fixed,
            ordinal,
        } = *node
        else {
            gap.push(*node);
            continue;
        };
        if after_field || !gap.is_empty() {
            regex.push_str(&skipped_gap(&gap));
        }
        gap.clear();
        after_field = true;
        let (pattern, width) = READER_PATTERNS[field];
        regex.push_str(&match fixed {
            false => format!("({BLANK_CLASS}*[+-]?[0-9]+|{BLANK_CLASS}*.)?"),
            true => format!(
                "(?:{BLANK_CLASS}*([+-][0-9]{}|[0-9]{{{width}}})|({BLANK_CLASS}*.))?",
                repeat(width - 1)
            ),
        });
        if ordinal {
            regex.push_str(".{0,2}");
        }
        let seen = groups
            .iter()
            .filter(|(_, known, _)| *known == field)
            .count();
        let lower = pattern.to_ascii_lowercase();
        let name = match seen {
            0 => lower,
            _ => format!("{lower}_{}", seen + 1),
        };
        groups.push((name, field, fixed));
    }
    Some((regex, groups))
}

/// A regular expression quantifier for exactly `count` of the item before it, nothing for one.
fn repeat(count: usize) -> String {
    match count {
        1 => String::new(),
        _ => format!("{{{count}}}"),
    }
}

/// The blanks PostgreSQL skips after a field, or before the template's first node, then the gap's separators and characters. A character is taken only where no blank is left over for it, so where one follows a separator or blank the pattern has one branch per count of blanks skipped that it tells apart, most first.
fn skipped_gap(gap: &[Node]) -> String {
    if !gap.iter().any(|node| matches!(node, Node::Char { .. })) {
        return format!("{BLANK_CLASS}*{}", gap_pattern(gap, 0));
    }
    let cap = gap.len() as i64;
    let mut branches: Vec<(i64, i64, String)> = Vec::new();
    for extra in (0..=cap).rev() {
        let body = gap_pattern(gap, extra);
        match branches.last_mut() {
            Some((low, _, known)) if *known == body => *low = extra,
            _ => branches.push((extra, extra, body)),
        }
    }
    let alternatives: Vec<String> = branches
        .into_iter()
        .map(|(low, high, body)| {
            let blanks = match (low, high == cap) {
                (0, true) => "*".to_owned(),
                (1, true) => "+".to_owned(),
                (_, true) => format!("{{{low},}}"),
                (0, false) if high == 0 => return body,
                _ if low == high => repeat(low as usize),
                _ => format!("{{{low},{high}}}"),
            };
            format!("{BLANK_CLASS}{blanks}{body}")
        })
        .collect();
    format!("(?:{})", alternatives.join("|"))
}

/// The gap's nodes after `extra` blanks were skipped: a separator or blank matches one separator or blank of the text or else nothing, one fewer blank then left over; a character takes any one character where no blank is left over, else uses one up.
fn gap_pattern(gap: &[Node], extra: i64) -> String {
    match gap.split_first() {
        None => String::new(),
        Some((Node::Char { .. }, rest)) if extra > 0 => gap_pattern(rest, extra - 1),
        Some((Node::Char { .. }, rest)) => format!(".?{}", gap_pattern(rest, extra)),
        Some((_, rest)) => {
            let (matched, unmatched) = (gap_pattern(rest, extra), gap_pattern(rest, extra - 1));
            match matched == unmatched {
                true => format!("{SEPARATOR_CLASS}?{matched}"),
                false => format!("(?:{SEPARATOR_CLASS}{matched}|{unmatched})"),
            }
        }
    }
}

/// The integer one field's group of the column text reads.
fn field_of(name: &str) -> String {
    format!("template_fields['{name}']")
}

/// The reading of the column text `text` by `nodes`: its fields' text taken by one regular expression, each read as an integer, then the checks PostgreSQL makes in its order, a missing field read as 0.
fn column_reader(nodes: &[Node], text: &str, stamp: bool, result: &PostgresType) -> String {
    let Some((regex, groups)) = pattern(nodes) else {
        let first = moment_literal(moment([0; 6], stamp).unwrap_or_default(), stamp);
        return format!("CASE WHEN {text} IS NOT NULL THEN {first} END");
    };
    let mut names: Vec<String> = Vec::new();
    let mut rejected: Vec<String> = Vec::new();
    let mut integers: Vec<String> = Vec::new();
    for (name, _, fixed) in &groups {
        names.push(quoted_text(name));
        integers.push(format!(
            "'{name}': TRY_CAST(template_text['{name}'] AS INTEGER)"
        ));
        match fixed {
            true => {
                names.push(quoted_text(&format!("{name}_bad")));
                rejected.push(format!("template_text['{name}_bad'] <> ''"));
            }
            false => rejected.push(format!(
                "{} IS NULL AND template_text['{name}'] <> ''",
                field_of(name)
            )),
        }
    }
    let read = |field: usize| -> Option<String> {
        let reads: Vec<&String> = groups
            .iter()
            .filter(|(_, known, _)| *known == field)
            .map(|(name, ..)| name)
            .collect();
        for pair in reads.windows(2) {
            rejected.push(format!(
                "{0} <> 0 AND {1} <> {0}",
                field_of(pair[0]),
                field_of(pair[1])
            ));
        }
        match reads.as_slice() {
            [] => None,
            [one] => Some(field_of(one)),
            many => Some(format!(
                "coalesce({})",
                many.iter()
                    .rev()
                    .map(|name| field_of(name))
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    };
    let fields: Vec<Option<String>> = (YEAR..=SECOND).map(read).collect();
    for (field, top) in [
        (MONTH, 12),
        (DAY, 31),
        (HOUR, 23),
        (MINUTE, 59),
        (SECOND, 59),
    ] {
        if let Some(value) = &fields[field] {
            rejected.push(format!("{value} NOT BETWEEN 0 AND {top}"));
        }
    }
    let year = fields[YEAR]
        .as_ref()
        .map(|value| format!("coalesce({value} + CAST({value} < 0 AS INTEGER), 0)"));
    if let (Some(raw), Some(internal), Some(month), Some(day)) =
        (&fields[YEAR], &year, &fields[MONTH], &fields[DAY])
    {
        rejected.push(format!(
            "{raw} <> 0 AND ({month} = 2 AND {day} > day(last_day(make_date(2000 + {internal} % 400, 2, 1))) OR {day} = 31 AND {month} IN (4, 6, 9, 11))"
        ));
    }
    let year = year.unwrap_or_else(|| "0".to_owned());
    let month = fields[MONTH]
        .as_ref()
        .map_or_else(|| "1".to_owned(), |value| format!("greatest({value}, 1)"));
    let mut date = format!("make_date({year}, {month}, 1)");
    if let Some(day) = &fields[DAY] {
        date.push_str(&format!(" + greatest({day} - 1, 0)"));
    }
    let last = if stamp {
        LAST_TIMESTAMP_YEAR
    } else {
        LAST_DATE_YEAR
    };
    let range = match fields[YEAR] {
        None => String::new(),
        Some(_) => format!(
            "WHEN {year} NOT BETWEEN {} AND {last} THEN {range} WHEN {date} < {} THEN {range} ",
            FIRST_YEAR.0,
            DATE_RANGE.0,
            range = raised(Failure::Range, result),
        ),
    };
    let clock: Vec<String> = [HOUR, MINUTE, SECOND]
        .iter()
        .map(|field| {
            fields[*field]
                .as_ref()
                .map_or_else(|| "0".to_owned(), |value| format!("coalesce({value}, 0)"))
        })
        .collect();
    let made = match stamp {
        false => date.clone(),
        true => format!("{date} + make_time({})", clock.join(", ")),
    };
    let value = match stamp {
        false => made,
        true => format!(
            "CASE WHEN try({made}) IS NULL THEN {} ELSE timezone('UTC', {made}) END",
            raised(Failure::Unread, result)
        ),
    };
    format!(
        "list_transform([regexp_extract({text}, {}, [{}])], lambda template_text: list_transform([{{{}}}], lambda template_fields: CASE WHEN template_text IS NULL THEN NULL \
         WHEN {} THEN {} {range}ELSE {value} END)[1])[1]",
        quoted_text(&regex),
        names.join(", "),
        integers.join(", "),
        rejected.join(" OR "),
        raised(Failure::Field, result),
    )
}
