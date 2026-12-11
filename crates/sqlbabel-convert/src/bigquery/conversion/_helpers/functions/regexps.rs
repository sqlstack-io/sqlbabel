//! `REGEXP_EXTRACT`, `REGEXP_SUBSTR`, `REGEXP_INSTR` and `REGEXP_EXTRACT_ALL`: DuckDB's `regexp_extract_all`, which finds the matches BigQuery's iterator finds where none is empty, of the text from the position on, as BigQuery cuts it before matching.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::functions::strings::{
    case_folding, from_latin1, latin1,
};
use crate::bigquery::conversion::_helpers::support::guards::{
    conditions, guarded, part, quoted_text,
};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::outside_function;
use crate::bigquery::conversion::constants::{
    EXTRACTION_GROUPS_ERROR, OCCURRENCE_ERROR, POSITION_PARAMETER, POSITIVE_POSITION_ERROR,
    REGEXP_EMPTY_MATCH_ERROR, REGEXP_INSTR_GROUP_ERROR,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

use BigqueryType::{ArrayBytes, ArrayString, Bytes, Int64};

/// `name(values)` for one of this module's functions, its arguments a STRING or BYTES value and pattern of one type then INT64s.
pub(crate) fn extracted(
    name: &str,
    values: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [x, p, rest @ ..] = values else {
        return Err(outside_function(
            name,
            format!("{name} takes a value and a pattern"),
        ));
    };
    let kind = x.data_type;
    let most = match name {
        "REGEXP_EXTRACT_ALL" => 0,
        "REGEXP_INSTR" => 3,
        _ => 2,
    };
    if rest.len() > most {
        return Err(outside_function(
            name,
            format!("no rule converts {name} with {} arguments", values.len()),
        ));
    }
    let result_type = match (name, kind) {
        ("REGEXP_INSTR", _) => Int64,
        ("REGEXP_EXTRACT_ALL", Bytes) => ArrayBytes,
        ("REGEXP_EXTRACT_ALL", _) => ArrayString,
        _ => kind,
    };
    if values
        .iter()
        .any(|value| value.constant == Some(Constant::Null))
    {
        return Ok(null_of(result_type));
    }
    let groups = pattern_text(p).map(|pattern| capture_groups(&pattern));
    match groups {
        Some(None) => {
            return Err(outside_function(
                name,
                format!("no rule converts {name} of a pattern this rule cannot read"),
            ));
        }
        Some(Some(count)) if count > 1 => {
            return Err(outside_function(
                name,
                format!(
                    "no rule converts {name} of a pattern of {count} capturing groups, which BigQuery rejects"
                ),
            ));
        }
        _ => {}
    }
    let returned = match rest.get(2) {
        None => false,
        Some(Emitted {
            constant: Some(Constant::Int(value @ (0 | 1))),
            ..
        }) => *value == 1,
        Some(_) => {
            return Err(outside_function(
                name,
                "no rule converts REGEXP_INSTR of a return position other than a literal 0 or 1"
                    .to_owned(),
            ));
        }
    };
    let (text, pattern) = match kind {
        Bytes => (latin1(x), latin1(p)),
        _ => (x.sql.clone(), p.sql.clone()),
    };
    let mut checks: Vec<(Option<Vec<String>>, String)> = Vec::new();
    if kind == Bytes {
        let (folding, message) = case_folding(name, x, p, site);
        checks.push((folding, message));
    }
    let position = rest.first();
    let occurrence = rest.get(1);
    if let Some(position) = position {
        checks.push((below_one(position), POSITIVE_POSITION_ERROR.to_owned()));
    }
    if let Some(occurrence) = occurrence {
        checks.push((below_one(occurrence), OCCURRENCE_ERROR.to_owned()));
    }
    if groups.is_none() {
        checks.push((
            Some(vec![format!(
                "list_count(regexp_extract_all('', {}, 2)) = 0",
                joined(p, &pattern, "(?:", "){0}()()")
            )]),
            EXTRACTION_GROUPS_ERROR.to_owned(),
        ));
    }
    let first = |value: Option<&Emitted>| {
        value.is_none_or(|value| value.constant == Some(Constant::Int(1)))
    };
    let from = match position {
        Some(position) if !first(Some(position)) => {
            format!("substring({text}, {})", position.sql)
        }
        _ => text.clone(),
    };
    let nth = occurrence.map_or("1".to_owned(), |occurrence| occurrence.sql.clone());
    let matches = format!("regexp_extract_all({from}, {pattern})");
    let never = pattern_text(p).is_some_and(|text| never_empty(&text));
    let empty = match (name, first(occurrence)) {
        _ if never || name == "REGEXP_INSTR" => None,
        ("REGEXP_EXTRACT_ALL", _) => Some(vec![format!(
            "len({matches}) > 1 AND list_contains({matches}, '')"
        )]),
        (_, true) => None,
        _ => Some(vec![format!(
            "{nth} > 1 AND list_contains({matches}[:{nth}], '')"
        )]),
    };
    checks.push((empty, REGEXP_EMPTY_MATCH_ERROR.to_owned()));
    let by_group = |group: u8| match name {
        "REGEXP_EXTRACT_ALL" => {
            let all = match group {
                0 => format!("regexp_extract_all({text}, {pattern})"),
                _ => format!(
                    "list_transform(regexp_extract_all({text}, {pattern}, 1), lambda v: coalesce(v, ''))"
                ),
            };
            match kind {
                Bytes => format!(
                    "list_transform({all}, lambda v: {})",
                    from_latin1("v".to_owned())
                ),
                _ => all,
            }
        }
        "REGEXP_INSTR" => instr_at(&Instr {
            from: &from,
            p,
            pattern: &pattern,
            start: &position.map_or("1".to_owned(), |position| position.sql.clone()),
            nth: &nth,
            first: first(occurrence),
            returned,
            group,
            never,
        }),
        _ => {
            let found = match group {
                0 => format!("{matches}[{nth}]"),
                _ => format!("regexp_extract_all({from}, {pattern}, 1)[{nth}]"),
            };
            match kind {
                Bytes => from_latin1(found),
                _ => found,
            }
        }
    };
    let mut result = match groups {
        Some(Some(1)) => by_group(1),
        Some(_) => by_group(0),
        None => format!(
            "(CASE WHEN list_count(regexp_extract_all('', {}, 1)) = 0 THEN {} ELSE {} END)",
            joined(p, &pattern, "(?:", "){0}()()"),
            by_group(1),
            by_group(0)
        ),
    };
    let beyond = position.filter(|position| !first(Some(position)));
    result = match (name, beyond) {
        ("REGEXP_INSTR", beyond) => {
            let mut none: Vec<String> = match never {
                true => Vec::new(),
                false => vec![format!("length({text}) = 0")],
            };
            none.extend(beyond.map(|position| format!("{} > length({text})", position.sql)));
            if pattern_text(p).is_none_or(|pattern| pattern.is_empty()) {
                none.push(format!("{pattern} = ''"));
            }
            let unknown: Vec<String> = [Some(p), occurrence]
                .into_iter()
                .flatten()
                .filter(|value| value.constant.is_none())
                .map(|value| format!("{} IS NULL", value.sql))
                .collect();
            let null = match unknown.is_empty() {
                true => String::new(),
                false => format!("WHEN {} THEN NULL ", unknown.join(" OR ")),
            };
            match none.is_empty() {
                true => result,
                false => format!(
                    "(CASE {null}WHEN {} THEN 0 ELSE {result} END)",
                    none.join(" OR ")
                ),
            }
        }
        ("REGEXP_EXTRACT_ALL", _) | (_, None) => result,
        (_, Some(position)) => format!(
            "(CASE WHEN {} > greatest(length({text}), 1) THEN NULL ELSE {result} END)",
            position.sql
        ),
    };
    let checks: Vec<(Option<Vec<String>>, &str)> = checks
        .iter()
        .map(|(condition, message)| (condition.clone(), message.as_str()))
        .collect();
    Ok(guarded(checks, result, result_type, false))
}

/// What REGEXP_INSTR's position needs: the text from the position on, the pattern and its SQL, the position, the occurrence and whether it is 1, whether the end is returned, the capturing group read, and whether no match can be empty.
struct Instr<'a> {
    from: &'a str,
    p: &'a Emitted,
    pattern: &'a str,
    start: &'a str,
    nth: &'a str,
    first: bool,
    returned: bool,
    group: u8,
    never: bool,
}

/// REGEXP_INSTR's position, 0 where there is no such match: past the text before the match, and for a capturing group past the text before the group in its match, which must appear there once.
fn instr_at(instr: &Instr<'_>) -> String {
    let Instr {
        from,
        p,
        pattern,
        start,
        nth,
        first,
        returned,
        group,
        never,
    } = *instr;
    let matches = format!("regexp_extract_all({from}, {pattern})");
    let through = format!(
        "regexp_extract_all({from}, {})",
        joined(p, pattern, "(?s:.*?)(?:", ")")
    );
    let at = match (group, first) {
        (0, true) => {
            let before = match returned {
                true => through.clone(),
                false => format!(
                    "regexp_extract_all({from}, {}, 1)",
                    joined(p, pattern, "((?s:.*?))(?:", ")")
                ),
            };
            format!("(CASE WHEN len({before}) = 0 THEN 0 ELSE {start} + length({before}[1]) END)")
        }
        _ => {
            let end = format!("{start} + length(array_to_string({through}[:{nth}], ''))");
            let at = match group {
                0 if returned => end,
                0 => format!("{end} - length({matches}[{nth}])"),
                _ => {
                    let sql = [from, pattern, nth, start].concat();
                    let (m, i) = (fresh(&sql, "m"), fresh(&sql, POSITION_PARAMETER));
                    let group_start =
                        format!("{end} - length({m}[1]) + strpos({m}[1], {m}[2]) - 1");
                    let found = match returned {
                        true => format!("{group_start} + length({m}[2])"),
                        false => group_start,
                    };
                    format!(
                        "list_transform([[{matches}[{nth}], regexp_extract_all({from}, {pattern}, 1)[{nth}]]], lambda {m}: CASE WHEN {m}[1] IS NOT NULL AND {m}[2] IS NULL THEN 0 WHEN len(list_filter(range(1, length({m}[1]) - length({m}[2]) + 2), lambda {i}: substring({m}[1], {i}, length({m}[2])) = {m}[2])) > 1 THEN error({}) ELSE {found} END)[1]",
                        quoted_text(REGEXP_INSTR_GROUP_ERROR)
                    )
                }
            };
            format!("(CASE WHEN len({through}) < {nth} THEN 0 ELSE {at} END)")
        }
    };
    match never {
        true => at,
        false => format!(
            "(CASE WHEN list_contains({matches}[:{nth}], '') THEN error({}) ELSE {at} END)",
            quoted_text(REGEXP_EMPTY_MATCH_ERROR)
        ),
    }
}

/// `name`, with `_` appended until `sql` does not hold it.
fn fresh(sql: &str, name: &str) -> String {
    let mut name = name.to_owned();
    while sql.contains(&name) {
        name.push('_');
    }
    name
}

/// The check that `value` is below 1, folded where it is a literal.
fn below_one(value: &Emitted) -> Option<Vec<String>> {
    conditions(vec![part(
        value,
        |constant| matches!(constant, Constant::Int(number) if *number < 1),
        format!("{} < 1", value.sql),
    )])
}

/// The pattern's text where conversion knows it: a STRING, or BYTES as the Latin-1 text DuckDB matches.
fn pattern_text(p: &Emitted) -> Option<String> {
    match &p.constant {
        Some(Constant::Text(text)) => Some(text.clone()),
        Some(Constant::Bytes(bytes)) => Some(bytes.iter().map(|byte| char::from(*byte)).collect()),
        _ => None,
    }
}

/// The pattern `p`, whose SQL is `pattern`, between `before` and `after`: one literal where conversion knows it.
fn joined(p: &Emitted, pattern: &str, before: &str, after: &str) -> String {
    match pattern_text(p) {
        Some(text) if matches!(p.constant, Some(Constant::Text(_))) => {
            quoted_text(&format!("{before}{text}{after}"))
        }
        _ => format!(
            "{} || {pattern} || {}",
            quoted_text(before),
            quoted_text(after)
        ),
    }
}

/// How many capturing groups RE2 reads in `pattern`, skipping escapes, `\Q...\E` and classes; `None` where a class does not close.
fn capture_groups(pattern: &str) -> Option<usize> {
    let characters: Vec<char> = pattern.chars().collect();
    let at = |index: usize| characters.get(index).copied();
    let mut count = 0;
    let mut index = 0;
    while let Some(character) = at(index) {
        match character {
            '\\' if at(index + 1) == Some('Q') => {
                let rest: String = characters[index + 2..].iter().collect();
                index = match rest.find("\\E") {
                    Some(end) => index + 2 + rest[..end].chars().count() + 2,
                    None => characters.len(),
                };
            }
            '\\' => index += 2,
            '[' => {
                index += 1;
                if at(index) == Some('^') {
                    index += 1;
                }
                if at(index) == Some(']') {
                    index += 1;
                }
                loop {
                    match at(index)? {
                        '\\' => index += 2,
                        '[' if at(index + 1) == Some(':') => {
                            let rest: String = characters[index..].iter().collect();
                            index += rest
                                .find(":]")
                                .map_or(1, |end| rest[..end].chars().count() + 2);
                        }
                        ']' => {
                            index += 1;
                            break;
                        }
                        _ => index += 1,
                    }
                }
            }
            '(' => {
                let named = at(index + 1) == Some('?')
                    && (at(index + 2) == Some('<')
                        || (at(index + 2) == Some('P') && at(index + 3) == Some('<')));
                if at(index + 1) != Some('?') || named {
                    count += 1;
                }
                index += 1;
            }
            _ => index += 1,
        }
    }
    Some(count)
}

/// Whether every match of `pattern` holds a character: an alternation all of whose branches, or a sequence one of whose items, must consume one; `false` wherever this reading of RE2's syntax is unsure.
fn never_empty(pattern: &str) -> bool {
    let characters: Vec<char> = pattern.chars().collect();
    let mut index = 0;
    let consumes = sequence(&characters, &mut index);
    consumes == Some(true) && index == characters.len()
}

/// Whether the alternation from `index` up to a closing `)` or the end must consume a character, `index` left at that `)`; `None` where it cannot tell.
fn sequence(characters: &[char], index: &mut usize) -> Option<bool> {
    let mut every_branch = true;
    let mut this_branch = false;
    while let Some(&character) = characters.get(*index) {
        let item = match character {
            ')' => break,
            '|' => {
                every_branch &= this_branch;
                this_branch = false;
                *index += 1;
                continue;
            }
            '^' | '$' => {
                *index += 1;
                false
            }
            '\\' => match characters.get(*index + 1)? {
                'b' | 'B' | 'A' | 'z' => {
                    *index += 2;
                    false
                }
                'd' | 'D' | 's' | 'S' | 'w' | 'W' | 'n' | 't' | 'r' | 'f' | 'v' => {
                    *index += 2;
                    true
                }
                letter if letter.is_ascii_alphanumeric() => return None,
                _ => {
                    *index += 2;
                    true
                }
            },
            '[' => {
                *index += 1;
                if characters.get(*index) == Some(&'^') {
                    *index += 1;
                }
                if characters.get(*index) == Some(&']') {
                    *index += 1;
                }
                loop {
                    match characters.get(*index)? {
                        '\\' => *index += 2,
                        '[' => return None,
                        ']' => break,
                        _ => *index += 1,
                    }
                }
                *index += 1;
                true
            }
            '(' => {
                *index += 1;
                if characters.get(*index) == Some(&'?') {
                    match characters.get(*index + 1)? {
                        ':' => *index += 2,
                        _ => return None,
                    }
                }
                let inner = sequence(characters, index)?;
                if characters.get(*index) != Some(&')') {
                    return None;
                }
                *index += 1;
                inner
            }
            '*' | '+' | '?' | '{' => return None,
            _ => {
                *index += 1;
                true
            }
        };
        let required = match characters.get(*index) {
            Some('*' | '?') => {
                *index += 1;
                false
            }
            Some('+') => {
                *index += 1;
                item
            }
            Some('{') => {
                let close = characters[*index..].iter().position(|c| *c == '}')? + *index;
                let least: String = characters[*index + 1..close]
                    .iter()
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                *index = close + 1;
                item && least.parse::<u32>().ok()? > 0
            }
            _ => item,
        };
        if characters.get(*index) == Some(&'?') {
            *index += 1;
        }
        this_branch |= required;
    }
    Some(every_branch && this_branch)
}

#[cfg(test)]
mod tests {
    use super::{capture_groups, never_empty};

    /// A pattern reads as never empty only where one of its items, or one in every branch, must consume a character.
    #[test]
    fn reads_patterns_that_never_match_empty() {
        for (pattern, never) in [
            ("[a-z]+", true),
            ("(B)ig", true),
            ("^a*$", false),
            ("x*", false),
            ("a|b", true),
            ("a|", false),
            ("(?:ab)?c", true),
            ("(a)?", false),
            ("a{0,2}", false),
            ("a{2}", true),
            (r"\bfoo", true),
            (r"\b", false),
            ("", false),
            ("(?i)a", false),
        ] {
            assert_eq!(never_empty(pattern), never, "{pattern}");
        }
    }

    /// RE2's capturing groups, not the parentheses an escape, a class, a quote or a non-capturing group holds.
    #[test]
    fn counts_capturing_groups() {
        for (pattern, groups) in [
            ("ab", Some(0)),
            ("(a)b", Some(1)),
            ("(a)(b)", Some(2)),
            ("(?:a)(?P<n>b)(?<m>c)", Some(2)),
            ("(?i)a", Some(0)),
            (r"[(]\(\Q(\E", Some(0)),
            (r"[]()][[:alpha:](]\Q(", Some(0)),
            ("[^](]+(x)", Some(1)),
            ("[a", None),
        ] {
            assert_eq!(capture_groups(pattern), groups, "{pattern}");
        }
    }
}
