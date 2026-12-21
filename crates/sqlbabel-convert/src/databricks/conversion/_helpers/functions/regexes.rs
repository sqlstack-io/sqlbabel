//! Regular-expression functions of text, or of a constant Java pattern written in the RE2 that matches the same text.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::_helpers::functions::strings::strings;
use crate::databricks::conversion::constants::{
    GROUP_INDEX_ERROR, GROUPLESS_PARTS, JAVA_DOT, JAVA_END, JAVA_SPACE, LAMBDA_ELEMENT,
    LINE_END_ERROR, MAX_GROUP, MAX_REPEAT, MAX_TREE_DEPTH, PATTERN_ERROR,
    REGEX_METACHARACTER_CLASS, REGEX_METACHARACTERS, REPLACEMENT_ERROR, SHARED_PATTERN,
    SUPPLEMENTARY_CHARACTERS, SURROGATE_ERROR,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, Literal};

/// The rewrite of the regular-expression function `name`, `None` when none handles it.
pub(crate) fn regex_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "RLIKE" | "REGEXP" | "REGEXP_LIKE" => like,
        "REGEXP_REPLACE" => replace,
        "REGEXP_EXTRACT" => |values| extract(values, false),
        "REGEXP_EXTRACT_ALL" => |values| extract(values, true),
        "REGEXP_SUBSTR" => substr,
        "REGEXP_INSTR" => instr,
        "REGEXP_COUNT" => count,
        "SPLIT" => split,
        _ => return None,
    };
    Some(rewrite)
}

/// A pattern as RE2 reads it.
enum Pattern {
    /// Text without a metacharacter, which both engines find as it is.
    Text {
        /// The pattern's SQL.
        sql: String,
        /// Whether a constant is empty; `None` for a column, which raises for a metacharacter.
        empty: Option<bool>,
    },
    /// A constant pattern with metacharacters, written for RE2.
    Regex(Translated),
}

/// A constant Java pattern written for RE2, with what its uses depend on.
struct Translated {
    /// The RE2 pattern.
    re2: String,
    /// How many capturing groups it has.
    groups: usize,
    /// Whether it can match empty text, after which Java and RE2 step to the next match differently.
    nullable: bool,
    /// Whether it ends in `$`, whose RE2 form also takes the line terminator Java's leaves.
    anchored_end: bool,
}

/// A test that raises `error` before the function runs, where it holds.
type Raise = (String, String);

/// The pattern `value` as RE2 reads it, `None` for a constant outside the syntax shown to match alike.
fn pattern(value: &Emitted) -> Option<Pattern> {
    match &value.literal {
        Some(Literal::Text(literal))
            if !literal.contains(|character| REGEX_METACHARACTERS.contains(character)) =>
        {
            Some(Pattern::Text {
                sql: value.sql.clone(),
                empty: Some(literal.is_empty()),
            })
        }
        Some(Literal::Text(literal)) => translated(literal).map(Pattern::Regex),
        Some(Literal::Number(_)) => None,
        None => Some(Pattern::Text {
            sql: value.sql.clone(),
            empty: None,
        }),
    }
}

impl Pattern {
    /// The pattern's SQL.
    fn sql(&self) -> String {
        match self {
            Pattern::Text { sql, .. } => sql.clone(),
            Pattern::Regex(regex) => quoted_text(&regex.re2),
        }
    }

    /// Whether the pattern is found in `text`.
    fn found(&self, text: &str) -> String {
        match self {
            Pattern::Text { sql, .. } => format!("contains({text}, {sql})"),
            Pattern::Regex(regex) => {
                format!("regexp_matches({text}, {})", quoted_text(&regex.re2))
            }
        }
    }

    /// The tests that raise before a use over `text`, for `stepped` uses also an empty pattern over UTF-16 pairs.
    fn raises(&self, text: &str, stepped: bool) -> Vec<Raise> {
        let surrogate = format!("regexp_matches({text}, '{SUPPLEMENTARY_CHARACTERS}')");
        match self {
            Pattern::Regex(regex) => match regex.anchored_end {
                true => vec![(
                    format!("suffix({text}, chr(13) || chr(10))"),
                    LINE_END_ERROR.to_owned(),
                )],
                false => Vec::new(),
            },
            Pattern::Text { sql, empty } => {
                let mut tests: Vec<Raise> = Vec::new();
                if empty.is_none() {
                    tests.push((
                        format!("regexp_matches({sql}, '[{REGEX_METACHARACTER_CLASS}]')"),
                        PATTERN_ERROR.to_owned(),
                    ));
                }
                match (stepped, empty) {
                    (true, None) => tests.push((
                        format!("{sql} = '' AND {surrogate}"),
                        SURROGATE_ERROR.to_owned(),
                    )),
                    (true, Some(true)) => tests.push((surrogate, SURROGATE_ERROR.to_owned())),
                    _ => {}
                }
                tests
            }
        }
    }

    /// The capturing groups, none in text.
    fn groups(&self) -> usize {
        match self {
            Pattern::Text { .. } => 0,
            Pattern::Regex(regex) => regex.groups,
        }
    }

    /// Whether Java and RE2 step through the pattern's matches alike: text, or a regex that cannot match empty.
    fn steps_alike(&self) -> bool {
        match self {
            Pattern::Text { .. } => true,
            Pattern::Regex(regex) => !regex.nullable && !regex.anchored_end,
        }
    }

    /// Whether the first match is the same text in both engines.
    fn matches_alike(&self) -> bool {
        !matches!(
            self,
            Pattern::Regex(Translated {
                anchored_end: true,
                ..
            })
        )
    }
}

/// `WHEN ... THEN NULL ` for the values that are not literals, '' when all are.
fn null_when(values: &[&Emitted]) -> String {
    let mut nulls: Vec<String> = Vec::new();
    for value in values.iter().filter(|value| value.literal.is_none()) {
        let null = format!("{} IS NULL", value.sql);
        if !nulls.contains(&null) {
            nulls.push(null);
        }
    }
    match nulls.is_empty() {
        true => String::new(),
        false => format!("WHEN {} THEN NULL ", nulls.join(" OR ")),
    }
}

/// `sql`, NULL when any of `values` is and raising each test's error first where it holds.
fn guarded(values: &[&Emitted], tests: &[Raise], sql: String) -> String {
    if tests.is_empty() {
        return sql;
    }
    let raises: String = tests
        .iter()
        .map(|(test, error)| format!("WHEN {test} THEN error({}) ", quoted_text(error)))
        .collect();
    format!("(CASE {}{raises}ELSE {sql} END)", null_when(values))
}

/// `RLIKE(s, p)`: whether `p` matches anywhere in `s`.
fn like(values: &[Emitted]) -> Option<Emitted> {
    let [text, value] = strings::<2>(values)?;
    let pattern = pattern(value)?;
    let sql = guarded(
        &[text, value],
        &pattern.raises(&text.sql, false),
        pattern.found(&text.sql),
    );
    Some(typed(sql, DatabricksType::Boolean))
}

/// `REGEXP_REPLACE(s, p, r)`: every match replaced, `$n` in `r` naming a group.
fn replace(values: &[Emitted]) -> Option<Emitted> {
    let [text, value, with] = strings::<3>(values)?;
    let pattern = pattern(value)?;
    if !pattern.steps_alike() {
        return None;
    }
    let mut tests = pattern.raises(&text.sql, true);
    let s = &text.sql;
    let replaced =
        |replacement: &str| format!("regexp_replace({s}, {}, {replacement}, 'g')", pattern.sql());
    let sql = match &with.literal {
        Some(Literal::Text(literal)) => {
            replaced(&quoted_text(&replacement(literal, pattern.groups())?))
        }
        Some(Literal::Number(_)) => return None,
        None => {
            tests.push((
                format!(
                    "regexp_matches({}, '[$\\\\]') AND {}",
                    with.sql,
                    pattern.found(s)
                ),
                REPLACEMENT_ERROR.to_owned(),
            ));
            format!(
                "CASE WHEN regexp_matches({}, '[$\\\\]') THEN {s} ELSE {} END",
                with.sql,
                replaced(&with.sql)
            )
        }
    };
    Some(typed(
        guarded(&[text, value, with], &tests, sql),
        DatabricksType::String,
    ))
}

/// Java's replacement `text` as DuckDB's, `None` for a group it lacks or a reference DuckDB cannot write.
fn replacement(text: &str, groups: usize) -> Option<String> {
    if groups > MAX_GROUP {
        return None;
    }
    let mut written = String::new();
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => match characters.next()? {
                '\\' => written.push_str(r"\\"),
                escaped => written.push(escaped),
            },
            '$' => {
                let group = characters.next()?.to_digit(10)? as usize;
                if group > groups {
                    return None;
                }
                written.push('\\');
                written.push_str(&group.to_string());
            }
            character => written.push(character),
        }
    }
    Some(written)
}

/// `REGEXP_EXTRACT(s, p[, idx])`, or with `all` `REGEXP_EXTRACT_ALL`: group `idx` (default 1) of the first or each match.
fn extract(values: &[Emitted], all: bool) -> Option<Emitted> {
    let (text, value, index) = match values {
        [text, value] => (text, value, 1),
        [text, value, index] if index.data_type == DatabricksType::Int => match &index.literal {
            Some(Literal::Number(number)) => match number.parse::<i32>() {
                Ok(index) => (text, value, i64::from(index)),
                Err(_) => return None,
            },
            _ => return None,
        },
        _ => return None,
    };
    if text.data_type != DatabricksType::String || value.data_type != DatabricksType::String {
        return None;
    }
    if value.literal.is_none() {
        return column_extract(text, value, index, all);
    }
    let pattern = pattern(value)?;
    if all && !pattern.steps_alike() || !pattern.matches_alike() {
        return None;
    }
    let mut tests = pattern.raises(&text.sql, all && index == 0);
    let data_type = match all {
        true => DatabricksType::Array(Element::String),
        false => DatabricksType::String,
    };
    let sql = match usize::try_from(index) {
        Ok(index) if index <= pattern.groups() => {
            if index > MAX_GROUP {
                return None;
            }
            extracted(&text.sql, &pattern.sql(), index, all)
        }
        _ => {
            tests.push((
                pattern.found(&text.sql),
                format!("{ARGUMENT_REJECTED}: {GROUP_INDEX_ERROR}"),
            ));
            unmatched(&text.sql, all)
        }
    };
    Some(typed(guarded(&[text, value], &tests, sql), data_type))
}

/// [`extract`] of a column pattern, run by RE2 where it is a [`SHARED_PATTERN`]: raising for any other pattern, for `all` one that matches empty text (Java steps on after an empty match otherwise), and on a match for a group the pattern lacks.
fn column_extract(text: &Emitted, value: &Emitted, index: i64, all: bool) -> Option<Emitted> {
    let (s, p) = (&text.sql, &value.sql);
    let mut tests: Vec<Raise> = vec![(
        format!(
            "NOT regexp_full_match({p}, {})",
            quoted_text(SHARED_PATTERN)
        ),
        PATTERN_ERROR.to_owned(),
    )];
    if all {
        tests.push((
            format!("{p} <> '' AND regexp_matches('', {p})"),
            PATTERN_ERROR.to_owned(),
        ));
        if index == 0 {
            tests.push((
                format!("{p} = '' AND regexp_matches({s}, '{SUPPLEMENTARY_CHARACTERS}')"),
                SURROGATE_ERROR.to_owned(),
            ));
        }
    }
    let groups = format!(
        "length(regexp_replace(regexp_replace({p}, {}, '', 'g'), '[^(]', '', 'g'))",
        quoted_text(GROUPLESS_PARTS)
    );
    let missing = format!("{ARGUMENT_REJECTED}: {GROUP_INDEX_ERROR}");
    let found = format!("regexp_matches({s}, {p})");
    let sql = match usize::try_from(index) {
        Ok(index) if index <= MAX_GROUP => {
            if index > 0 {
                tests.push((format!("{groups} < {index} AND {found}"), missing));
            }
            extracted(s, p, index, all)
        }
        Ok(index) => {
            tests.push((format!("{groups} < {index} AND {found}"), missing));
            tests.push((format!("{groups} >= {index}"), PATTERN_ERROR.to_owned()));
            unmatched(s, all)
        }
        Err(_) => {
            tests.push((found, missing));
            unmatched(s, all)
        }
    };
    let data_type = match all {
        true => DatabricksType::Array(Element::String),
        false => DatabricksType::String,
    };
    Some(typed(guarded(&[text, value], &tests, sql), data_type))
}

/// DuckDB's group `index` of the first match of `pattern` in `text`, or with `all` of each, a group outside the match as ''.
fn extracted(text: &str, pattern: &str, index: usize, all: bool) -> String {
    let extracted = format!(
        "regexp_extract{}({text}, {pattern}, {index})",
        if all { "_all" } else { "" }
    );
    match all && index > 0 {
        true => format!(
            "list_transform({extracted}, lambda {LAMBDA_ELEMENT}: coalesce({LAMBDA_ELEMENT}, ''))"
        ),
        false => extracted,
    }
}

/// What extracting gives where the pattern does not match `text`: '', or with `all` no matches; NULL for NULL text.
fn unmatched(text: &str, all: bool) -> String {
    let none = match all {
        true => "CAST([] AS VARCHAR[])",
        false => "''",
    };
    format!("(CASE WHEN {text} IS NULL THEN NULL ELSE {none} END)")
}

/// `REGEXP_SUBSTR(s, p)`: the first match, NULL when there is none or it is empty.
fn substr(values: &[Emitted]) -> Option<Emitted> {
    let [text, value] = strings::<2>(values)?;
    let pattern = pattern(value)?;
    if !pattern.matches_alike() {
        return None;
    }
    let sql = guarded(
        &[text, value],
        &pattern.raises(&text.sql, false),
        format!(
            "nullif(regexp_extract({}, {}, 0), '')",
            text.sql,
            pattern.sql()
        ),
    );
    Some(typed(sql, DatabricksType::String))
}

/// `SPLIT(s, p)`: the text around each match, keeping empty ends; an empty pattern splits each character, as Databricks does. Empty text is one empty part, as Databricks splits it; DuckDB returns no part when the pattern is empty too, so a pattern that may be empty checks for empty text.
fn split(values: &[Emitted]) -> Option<Emitted> {
    let [text, value] = strings::<2>(values)?;
    let pattern = pattern(value)?;
    if !pattern.steps_alike() {
        return None;
    }
    let function = match pattern {
        Pattern::Text { .. } => "string_split",
        Pattern::Regex(_) => "regexp_split_to_array",
    };
    let split = format!("{function}({}, {})", text.sql, pattern.sql());
    let split = match pattern {
        Pattern::Text {
            empty: None | Some(true),
            ..
        } => format!("CASE WHEN {} = '' THEN [''] ELSE {split} END", text.sql),
        _ => split,
    };
    let sql = guarded(&[text, value], &pattern.raises(&text.sql, false), split);
    Some(typed(sql, DatabricksType::Array(Element::String)))
}

/// `REGEXP_INSTR(s, p)`: the 1-based character position where the first match starts, 0 if none.
fn instr(values: &[Emitted]) -> Option<Emitted> {
    let [text, value] = strings::<2>(values)?;
    let pattern = pattern(value)?;
    if !pattern.matches_alike() {
        return None;
    }
    let s = &text.sql;
    let before = match &pattern {
        Pattern::Text { sql, .. } => format!("left({s}, instr({s}, {sql}) - 1)"),
        Pattern::Regex(regex) => format!(
            "regexp_extract({s}, {}, 1)",
            quoted_text(&format!("^((?s:.*?))(?:{})", regex.re2))
        ),
    };
    let position = format!(
        "CAST(CASE {nulls}WHEN {found} THEN length({before}) + 1 ELSE 0 END AS INTEGER)",
        nulls = null_when(&[text, value]),
        found = pattern.found(s)
    );
    Some(typed(
        guarded(&[text, value], &pattern.raises(s, false), position),
        DatabricksType::Int,
    ))
}

/// `REGEXP_COUNT(s, p)`: how many matches Java finds, one more than the UTF-16 units for an empty pattern.
fn count(values: &[Emitted]) -> Option<Emitted> {
    let [text, value] = strings::<2>(values)?;
    let pattern = pattern(value)?;
    if !pattern.steps_alike() {
        return None;
    }
    let s = &text.sql;
    let counted = format!("len(regexp_extract_all({s}, {}, 0))", pattern.sql());
    let empty = format!("length({s}) + {} + 1", supplementary(s));
    let sql = match &pattern {
        Pattern::Text {
            empty: Some(true), ..
        } => empty,
        Pattern::Text { sql, empty: None } => {
            format!("CASE WHEN {sql} = '' THEN {empty} ELSE {counted} END")
        }
        _ => counted,
    };
    Some(typed(
        guarded(
            &[text, value],
            &pattern.raises(s, false),
            format!("CAST({sql} AS INTEGER)"),
        ),
        DatabricksType::Int,
    ))
}

/// How many characters of `text` lie above U+FFFF, the extra UTF-16 unit each takes.
fn supplementary(text: &str) -> String {
    format!(
        "length(regexp_replace({text}, '[^{}]', '', 'g'))",
        &SUPPLEMENTARY_CHARACTERS[1..SUPPLEMENTARY_CHARACTERS.len() - 1]
    )
}

/// The Java pattern `pattern` in RE2, `None` outside the syntax shown to match the same text.
fn translated(pattern: &str) -> Option<Translated> {
    let mut parser = Parser {
        characters: pattern.chars().collect(),
        at: 0,
        groups: 0,
        depth: 0,
        anchored_end: false,
    };
    let (re2, nullable, _) = parser.alternation()?;
    (parser.at == parser.characters.len()).then_some(Translated {
        re2,
        groups: parser.groups,
        nullable,
        anchored_end: parser.anchored_end,
    })
}

/// A reader of a Java pattern, writing RE2 as it goes.
struct Parser {
    /// The pattern's characters.
    characters: Vec<char>,
    /// The next character's place.
    at: usize,
    /// The capturing groups read so far.
    groups: usize,
    /// How deep the groups nest here.
    depth: usize,
    /// Whether the pattern ended in `$`.
    anchored_end: bool,
}

impl Parser {
    /// The character `offset` places ahead.
    fn peek(&self, offset: usize) -> Option<char> {
        self.characters.get(self.at + offset).copied()
    }

    /// The next character, consumed.
    fn next(&mut self) -> Option<char> {
        let character = self.peek(0)?;
        self.at += 1;
        Some(character)
    }

    /// Branches separated by `|`, whether any can match empty text, and their largest nested repeat count.
    fn alternation(&mut self) -> Option<(String, bool, u32)> {
        let (mut written, mut nullable, mut weight) = self.sequence()?;
        while self.peek(0) == Some('|') {
            self.at += 1;
            let (branch, empty, heavy) = self.sequence()?;
            written = format!("{written}|{branch}");
            nullable |= empty;
            weight = weight.max(heavy);
        }
        Some((written, nullable, weight))
    }

    /// Quantified atoms up to `|`, `)` or the end, whether all can match empty, and their largest nested repeat count.
    fn sequence(&mut self) -> Option<(String, bool, u32)> {
        let mut written = String::new();
        let mut nullable = true;
        let mut weight = 1;
        while let Some(character) = self.peek(0) {
            match character {
                '|' | ')' => break,
                '$' if self.depth == 0 && self.at + 1 == self.characters.len() => {
                    self.at += 1;
                    self.anchored_end = true;
                    written.push_str(JAVA_END);
                }
                _ => {
                    let (atom, empty, inner) = self.atom()?;
                    let (quantifier, empty, count) = self.quantifier(empty)?;
                    let nested = inner * count;
                    if nested > MAX_REPEAT {
                        return None;
                    }
                    written.push_str(&atom);
                    written.push_str(&quantifier);
                    nullable &= empty;
                    weight = weight.max(nested);
                }
            }
        }
        Some((written, nullable, weight))
    }

    /// One atom, whether it can match empty text, and its largest nested repeat count.
    fn atom(&mut self) -> Option<(String, bool, u32)> {
        let (written, nullable) = match self.next()? {
            '(' => return self.group(),
            '[' => (self.class()?, false),
            '.' => (JAVA_DOT.to_owned(), false),
            '^' => ("^".to_owned(), true),
            '\\' => (self.escape(false)?, false),
            character if REGEX_METACHARACTERS.contains(character) => return None,
            character => (character.to_string(), false),
        };
        Some((written, nullable, 1))
    }

    /// A group after its `(`: capturing, or non-capturing with `?:`; other `(?` constructs are refused.
    fn group(&mut self) -> Option<(String, bool, u32)> {
        let capturing = match self.peek(0) {
            Some('?') => {
                self.at += 1;
                (self.next()? == ':').then_some(false)?
            }
            _ => {
                self.groups += 1;
                true
            }
        };
        self.depth += 1;
        if self.depth > MAX_TREE_DEPTH {
            return None;
        }
        let (inner, nullable, weight) = self.alternation()?;
        self.depth -= 1;
        (self.next()? == ')').then_some(())?;
        let opening = if capturing { "(" } else { "(?:" };
        Some((format!("{opening}{inner})"), nullable, weight))
    }

    /// A greedy or lazy quantifier, whether the result can match empty, and the count RE2 bounds nesting by.
    fn quantifier(&mut self, atom_nullable: bool) -> Option<(String, bool, u32)> {
        let (mut written, nullable, count) = match self.peek(0) {
            Some(character @ ('*' | '+' | '?')) => {
                self.at += 1;
                (character.to_string(), character != '+', 1)
            }
            Some('{') => {
                self.at += 1;
                let (written, least, count) = self.bounds()?;
                (written, least == 0, count)
            }
            _ => return Some((String::new(), atom_nullable, 1)),
        };
        if atom_nullable {
            return None;
        }
        match self.peek(0) {
            Some('?') => {
                self.at += 1;
                written.push('?');
            }
            Some('+') => return None,
            _ => {}
        }
        Some((written, nullable, count))
    }

    /// `{n}`, `{n,}` or `{n,m}` after its `{`, its least count, and the count RE2 bounds nesting by.
    fn bounds(&mut self) -> Option<(String, u32, u32)> {
        let least = self.number()?;
        match self.next()? {
            '}' => Some((format!("{{{least}}}"), least, least.max(1))),
            ',' if self.peek(0) == Some('}') => {
                self.at += 1;
                Some((format!("{{{least},}}"), least, least.max(1)))
            }
            ',' => {
                let most = self.number()?;
                (self.next()? == '}' && most >= least)
                    .then(|| (format!("{{{least},{most}}}"), least, most.max(1)))
            }
            _ => None,
        }
    }

    /// A decimal count of at most [`MAX_REPEAT`].
    fn number(&mut self) -> Option<u32> {
        let start = self.at;
        let mut number: u32 = 0;
        while let Some(digit) = self.peek(0).and_then(|character| character.to_digit(10)) {
            self.at += 1;
            number = number * 10 + digit;
            if number > MAX_REPEAT {
                return None;
            }
        }
        (self.at > start).then_some(number)
    }

    /// A class after its `[`: characters, ranges and `\d`, `\w`, `\s`, without nesting or intersection.
    fn class(&mut self) -> Option<String> {
        let negated = self.peek(0) == Some('^');
        if negated {
            self.at += 1;
        }
        let mut body = String::new();
        let mut first = true;
        loop {
            match self.next()? {
                ']' if !first => break,
                '[' | ']' => return None,
                '&' if self.peek(0) == Some('&') => return None,
                '-' if first || self.peek(0) == Some(']') => body.push_str(r"\-"),
                '-' => return None,
                '\\' => body.push_str(&self.escape(true)?),
                low if self.peek(0) == Some('-') && self.peek(1) != Some(']') => {
                    self.at += 1;
                    let high = self.next()?;
                    if matches!(high, '\\' | '[' | ']') || high < low {
                        return None;
                    }
                    body.push_str(&format!("{}-{}", member(low), member(high)));
                }
                character => body.push_str(&member(character)),
            }
            first = false;
        }
        Some(format!("[{}{body}]", if negated { "^" } else { "" }))
    }

    /// An escape after its `\`, inside a class when `in_class`; `None` for one whose Java meaning RE2 lacks.
    fn escape(&mut self, in_class: bool) -> Option<String> {
        let escaped = match self.next()? {
            character @ ('d' | 'w' | 't' | 'n' | 'r' | 'f') => format!("\\{character}"),
            character @ ('D' | 'W') if !in_class => format!("\\{character}"),
            's' if in_class => JAVA_SPACE.to_owned(),
            's' => format!("[{JAVA_SPACE}]"),
            'S' if !in_class => format!("[^{JAVA_SPACE}]"),
            character if character.is_ascii_punctuation() && in_class => member(character),
            character if REGEX_METACHARACTERS.contains(character) => format!("\\{character}"),
            character if character.is_ascii_punctuation() => character.to_string(),
            _ => return None,
        };
        Some(escaped)
    }
}

/// `character` matched as itself inside a class.
fn member(character: char) -> String {
    match character {
        '\\' | ']' | '[' | '^' | '-' => format!("\\{character}"),
        character => character.to_string(),
    }
}
