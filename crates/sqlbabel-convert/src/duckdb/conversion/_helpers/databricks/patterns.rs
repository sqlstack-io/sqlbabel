//! Translate the nonempty ASCII pattern subset shared by RE2 and Java.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::text::constants::RECORDED_PATTERN_SYNTAX;
use sqlbabel_blocks::text::main::guarded_pattern::guarded_pattern;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, expression, guard_failure, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::expressions::patterns::regex_groups;
use crate::duckdb::conversion::_helpers::support::tree::refused_function;
use crate::duckdb::conversion::constants::TEXT_RULE;
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType, Element};

/// RE2 whitespace. Java's `\s` also matches a vertical tab.
const SPACE: &str = r"\t\n\f\r ";
/// RE2's largest repeat count.
const MAX_REPEAT: u32 = 1000;

/// Only repeat single atoms. An empty match would advance differently on the two engines.
pub(super) fn common(pattern: &str) -> Option<String> {
    let body = pattern.replace("[[:alpha:]", "[a-zA-Z");
    let mut chars = body.strip_prefix('^').unwrap_or(&body).chars().peekable();
    let mut required = false;
    while let Some(c) = chars.next() {
        match c {
            '(' | ')' => continue,
            '[' => {
                let mut previous = None;
                loop {
                    let ch = chars.next()?;
                    if ch == ']' && previous.is_some() {
                        break;
                    }
                    if !ch.is_ascii_alphanumeric()
                        && !matches!(ch, ',' | ' ' | '_' | '-' | '(' | ')' | ']')
                    {
                        return None;
                    }
                    if ch == '-'
                        && let Some(start) = previous
                        && chars.peek() != Some(&']')
                    {
                        let end = chars.next()?;
                        if !end.is_ascii_alphanumeric() || end < start {
                            return None;
                        }
                    }
                    previous = Some(ch);
                }
            }
            '\\' if matches!(chars.next(), Some('w' | '.')) => (),
            _ if c.is_ascii_alphanumeric() || matches!(c, ',' | '-' | '_' | ' ' | '.') => (),
            _ => return None,
        }
        if chars.next_if_eq(&'*').is_some() {
            chars.next_if_eq(&'?');
        } else {
            chars.next_if_eq(&'+');
            required = true;
        }
    }
    required.then(|| {
        if body.contains('.') {
            format!("(?d){body}")
        } else {
            body
        }
    })
}

/// An ASCII pattern both leftmost-first engines read alike, for Java, and whether it matches empty text.
fn java_regex(pattern: &str) -> Option<(String, bool)> {
    let mut parser = Parser {
        chars: pattern.chars().collect(),
        at: 0,
        dot: false,
    };
    let (body, empty) = parser.alternatives()?;
    if parser.at != parser.chars.len() {
        return None;
    }
    Some((
        if parser.dot {
            format!("(?d){body}")
        } else {
            body
        },
        empty,
    ))
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    dot: bool,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += 1;
        Some(c)
    }

    fn eat(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        self.at += usize::from(found);
        found
    }

    fn alternatives(&mut self) -> Option<(String, bool)> {
        let (mut out, mut empty) = self.sequence()?;
        while self.eat('|') {
            let (next, nullable) = self.sequence()?;
            out = format!("{out}|{next}");
            empty |= nullable;
        }
        Some((out, empty))
    }

    fn sequence(&mut self) -> Option<(String, bool)> {
        let mut out = String::new();
        let mut empty = true;
        while let Some(c) = self.peek()
            && !matches!(c, '|' | ')')
        {
            let (atom, nullable, repeatable) = self.atom()?;
            let (quantifier, nullable) = self.quantifier(nullable)?;
            if !quantifier.is_empty() && !repeatable {
                return None;
            }
            out.push_str(&atom);
            out.push_str(&quantifier);
            empty &= nullable;
        }
        Some((out, empty))
    }

    fn quantifier(&mut self, nullable: bool) -> Option<(String, bool)> {
        let (mut out, empty) = match self.peek() {
            Some(c @ ('*' | '?')) => {
                self.at += 1;
                (c.to_string(), true)
            }
            Some('+') => {
                self.at += 1;
                ("+".to_owned(), nullable)
            }
            Some('{') => {
                self.at += 1;
                let low = self.number()?;
                let high = if !self.eat(',') {
                    Some(low)
                } else if self.peek() == Some('}') {
                    None
                } else {
                    Some(self.number()?)
                };
                if !self.eat('}') || high.is_some_and(|h| h < low) {
                    return None;
                }
                let text = match high {
                    Some(h) if h == low => format!("{{{low}}}"),
                    Some(h) => format!("{{{low},{h}}}"),
                    None => format!("{{{low},}}"),
                };
                (text, low == 0 || nullable)
            }
            _ => return Some((String::new(), nullable)),
        };
        if self.eat('?') {
            out.push('?');
        }
        Some((out, empty))
    }

    /// RE2 reads a repeat count with a leading zero as literal text.
    fn number(&mut self) -> Option<u32> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let digits: String = self.chars[start..self.at].iter().collect();
        let padded = digits.starts_with('0') && digits.len() > "0".len();
        let Ok(value) = digits.parse::<u32>() else {
            return None;
        };
        (!padded && value <= MAX_REPEAT).then_some(value)
    }

    /// One atom, whether it can match empty text, and whether a quantifier may follow it.
    fn atom(&mut self) -> Option<(String, bool, bool)> {
        match self.next()? {
            '(' => {
                let open = if self.eat('?') {
                    self.eat(':').then_some("(?:")?
                } else {
                    "("
                };
                let (inner, empty) = self.alternatives()?;
                self.eat(')')
                    .then(|| (format!("{open}{inner})"), empty, true))
            }
            '[' => Some((self.class()?, false, true)),
            '.' => {
                self.dot = true;
                Some((".".to_owned(), false, true))
            }
            '^' => Some(("^".to_owned(), true, false)),
            '$' => Some((r"\z".to_owned(), true, false)),
            '\\' => match self.next()? {
                c @ ('d' | 'D' | 'w' | 'W' | 't' | 'n' | 'r' | 'f') => {
                    Some((format!("\\{c}"), false, true))
                }
                's' => Some((format!("[{SPACE}]"), false, true)),
                'S' => Some((format!("[^{SPACE}]"), false, true)),
                c @ ('A' | 'z') => Some((format!("\\{c}"), true, false)),
                c if c.is_ascii_punctuation() => Some((format!("\\{c}"), false, true)),
                _ => None,
            },
            '*' | '+' | '?' | '{' | '}' | ']' | ')' | '|' => None,
            c if c.is_ascii_graphic() || c == ' ' => Some((c.to_string(), false, true)),
            _ => None,
        }
    }

    /// A bracket class of ASCII members, ranges and the shared escapes.
    fn class(&mut self) -> Option<String> {
        let mut out = "[".to_owned();
        if self.eat('^') {
            out.push('^');
        }
        let mut members = 0;
        loop {
            let c = self.next()?;
            let member = match c {
                ']' if members > 0 => break,
                '\\' => match self.next()? {
                    e @ ('d' | 'D' | 'w' | 'W' | 't' | 'n' | 'r' | 'f') => format!("\\{e}"),
                    's' => SPACE.to_owned(),
                    e if e.is_ascii_punctuation() => format!("\\{e}"),
                    _ => return None,
                },
                '[' | ']' => return None,
                c if c.is_ascii_alphanumeric() => {
                    if self.peek() == Some('-') && self.chars.get(self.at + 1) != Some(&']') {
                        self.at += 1;
                        let end = self.next()?;
                        if !end.is_ascii_alphanumeric() || end < c {
                            return None;
                        }
                        format!("{c}-{end}")
                    } else {
                        c.to_string()
                    }
                }
                c if c.is_ascii_graphic() || c == ' ' => {
                    if self.peek() == Some('-') && self.chars.get(self.at + 1) != Some(&']') {
                        return None;
                    }
                    if c.is_ascii_punctuation() {
                        format!("\\{c}")
                    } else {
                        c.to_string()
                    }
                }
                _ => return None,
            };
            out.push_str(&member);
            members += 1;
        }
        out.push(']');
        Some(out)
    }
}

/// Full matches can accept empty strings without advancing to another match.
fn full_guard(pattern: &str) -> Option<String> {
    if matches!(
        pattern,
        "[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}"
            | "[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{11,12}"
    ) {
        return Some(pattern.to_owned());
    }
    let class = if let Some(class) = pattern.strip_suffix('*') {
        class
    } else {
        let (class, tail) = pattern.strip_prefix('(')?.split_once("+( ")?;
        if tail != format!("{class}+)*)?") || class.contains(' ') {
            return None;
        }
        class
    };
    let ranges = class.strip_prefix('[')?.strip_suffix(']')?;
    if !ranges
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b' '))
    {
        return None;
    }
    common(class)?;
    Some(pattern.to_owned())
}

/// A first-only replacement captures the prefix, shifting each source group by one.
fn replacement(text: &str, groups: usize, global: bool) -> Option<String> {
    let mut out = if global {
        String::new()
    } else {
        "$1".to_owned()
    };
    let mut after_group = !global;
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                let index = chars.next()?.to_digit(10)? as usize;
                if index == 0 || index > groups {
                    return None;
                }
                out.push_str(&format!("${}", index + usize::from(!global)));
                after_group = true;
            }
            '$' => return None,
            _ if after_group && ch.is_ascii_digit() => return None,
            _ => {
                out.push(ch);
                after_group = false;
            }
        }
    }
    Some(string_literal(&out))
}

/// Count groups before adding Java flags and pass case folding through the same checks as an explicit option.
fn literal_pattern(
    pattern: &str,
    allow_inline: bool,
    empty_matches: bool,
) -> Option<(String, usize, bool)> {
    let mut pattern = pattern;
    let mut inline = "";
    if allow_inline {
        for flag in ["(?i)", "(?s)", "(?is)"] {
            if let Some(body) = pattern.strip_prefix(flag) {
                pattern = body;
                inline = flag;
                break;
            }
        }
    }
    let shared = if let Some(prefix) = pattern.strip_suffix('$') {
        common(prefix).map(|body| format!(r"{body}\z"))
    } else if allow_inline && inline.is_empty() {
        full_guard(pattern).or_else(|| common(pattern))
    } else {
        common(pattern)
    };
    let mut body = match shared {
        Some(body) => body,
        None => {
            java_regex(pattern)
                .filter(|(_, empty)| empty_matches || !empty)?
                .0
        }
    };
    let groups = regex_groups(&body)?;
    if inline.contains('s') {
        body = format!("(?s){body}");
    }
    Some((body, groups, inline.contains('i')))
}

/// The tagged message a reader guard raises, if `node` is one.
fn message(node: &Value) -> Result<Option<String>, Refusal> {
    Ok(match guard_failure(node)? {
        Some(text) => Some(literal(text)?.to_owned()),
        None => None,
    })
}

/// Put each raised message's own tag in place of the unidentified one in a rebuilt formula.
fn tagged(mut formula: String, messages: &[&str]) -> Option<String> {
    for message in messages {
        let (tag, rest) = message.split_once('#')?;
        let (id, _) = rest.split_once(':')?;
        let placeholder = format!("'{tag}#?:");
        if !formula.contains(&placeholder) {
            return None;
        }
        formula = formula.replacen(&placeholder, &format!("'{tag}#{id}:"), 1);
    }
    Some(formula)
}

/// A pattern column behind the reader's recorded-syntax guard, as the guarded Java pattern.
/// Both engines run the same guard; only its end anchor needs Java's `\z`.
fn guarded_column(node: &Value, input: &DatabricksInput) -> Result<Option<String>, Refusal> {
    let args = &node["subscript"]["this"]["function"]["args"];
    let Some(column) = args[0]["array"]["expressions"][0].get("column") else {
        return Ok(None);
    };
    let case = &args[1]["lambda"]["body"]["case"];
    let (Some(invalid), Some(unsupported)) =
        (message(&case["whens"][1][1])?, message(&case["else_"])?)
    else {
        return Ok(None);
    };
    let Ok((key, DuckdbType::Varchar)) = bound_column(column, input) else {
        return Ok(None);
    };
    let reader = guarded_pattern(&qualified(column)?, "", &ProvenanceLog::default());
    let Some(reader) = tagged(reader, &[&invalid, &unsupported]) else {
        return Ok(None);
    };
    if !matches_formula(node, &reader)? {
        return Ok(None);
    }
    let syntax = string_literal(&format!(r"(?d)\A(?:{RECORDED_PATTERN_SYNTAX})\z"));
    let opening = string_literal(r"(?d)\A(?:[+*?]|\w*\[\z)");
    Ok(Some(format!(
        "TRANSFORM(ARRAY(`{key}`), p -> CASE WHEN p IS NULL OR p RLIKE {syntax} THEN p WHEN p RLIKE {opening} THEN RAISE_ERROR({}) ELSE RAISE_ERROR({}) END)[0]",
        string_literal(&invalid),
        string_literal(&unsupported)
    )))
}

/// The reader's c, i and s parameter column as inline flags, raising for other letters.
fn flag_column(node: &Value, input: &DatabricksInput) -> Result<Option<String>, Refusal> {
    let args = &node["subscript"]["this"]["function"]["args"];
    let Some(column) = args[0]["array"]["expressions"][0]["cast"]["this"].get("column") else {
        return Ok(None);
    };
    let Some(outside) = message(&args[1]["lambda"]["body"]["case"]["else_"]["cast"]["this"])?
    else {
        return Ok(None);
    };
    let Ok((key, DuckdbType::Varchar)) = bound_column(column, input) else {
        return Ok(None);
    };
    let reader = format!(
        "list_transform([CAST({} AS VARCHAR)], lambda opts: CASE WHEN opts IS NULL THEN NULL \
         WHEN regexp_full_match(opts, '[cis]*') THEN if(regexp_matches(opts, 'is*$'), '(?i)', '') \
         || if(contains(opts, 's'), '(?s)', '') ELSE CAST({} AS VARCHAR) END)[1]",
        qualified(column)?,
        raised(&outside)
    );
    if !matches_formula(node, &reader)? {
        return Ok(None);
    }
    Ok(Some(format!(
        "TRANSFORM(ARRAY(`{key}`), o -> CASE WHEN o IS NULL THEN NULL WHEN o RLIKE {} THEN CONCAT(IF(o RLIKE {}, '(?i)', ''), IF(o LIKE '%s%', '(?s)', '')) ELSE RAISE_ERROR({}) END)[0]",
        string_literal(r"\A[cis]*\z"),
        string_literal(r"is*\z"),
        string_literal(&outside)
    )))
}

/// Full matches against a guarded pattern column, behind optional parameter flags. UNIX_LINES
/// gives `.` RE2's meaning, `&\&` keeps `&&` literal in a bracket expression, and a
/// case-insensitive match is limited to ASCII text, where Java and RE2 fold case alike.
fn column_match(
    subject: &str,
    pattern: &Value,
    input: &DatabricksInput,
) -> Result<Option<String>, Refusal> {
    let (flags, guarded) = match pattern.get("concat") {
        Some(concat) => {
            let (Some(flags), Some(guarded)) = (
                flag_column(&concat["left"], input)?,
                guarded_column(&concat["right"], input)?,
            ) else {
                return Ok(None);
            };
            (Some(flags), guarded)
        }
        None => match guarded_column(pattern, input)? {
            Some(guarded) => (None, guarded),
            None => return Ok(None),
        },
    };
    let java = format!(
        "CONCAT({}, {}, REPLACE({guarded}, '&&', {}), {})",
        string_literal(r"(?d)\A(?:"),
        flags.as_deref().unwrap_or("''"),
        string_literal(r"&\&"),
        string_literal(r")\z")
    );
    // An array evaluates the pattern, so its guards raise even beside a NULL subject, as in
    // DuckDB; RLIKE alone would skip its pattern there.
    let Some(flags) = flags else {
        return Ok(Some(format!(
            "TRANSFORM(ARRAY({java}), q -> {subject} RLIKE q)[0]"
        )));
    };
    let ascii = string_literal(r"[^\x00-\x7F]");
    Ok(Some(format!(
        "TRANSFORM(ARRAY({java}), q -> CASE WHEN q LIKE '%(?i)%' AND ({subject} RLIKE {ascii} OR q RLIKE {ascii}) THEN CAST(RAISE_ERROR('Outside the supported case-insensitive pattern domain') AS BOOLEAN) ELSE {subject} RLIKE q END)[0]"
    )))
}

pub(super) fn regex_call(
    name: &str,
    raw: &[Value],
    input: &DatabricksInput,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    use DuckdbType::{Boolean, Varchar};
    let _rule = log.rule(TEXT_RULE);
    let invalid = || {
        refused_function(
            name,
            "expected a shared nonempty literal pattern and constant options".to_owned(),
        )
    };
    let [arg, pattern, rest @ ..] = raw else {
        return Err(invalid());
    };
    let (sql, ty) = expression(arg, input, log)?;
    if ty != Varchar {
        return Err(invalid());
    }
    if matches!(name, "regexp_full_match")
        && rest.is_empty()
        && let Some(sql) = column_match(&sql, pattern, input)?
    {
        return Ok((sql, Boolean));
    }
    if matches!(name, "regexp_full_match")
        && rest.is_empty()
        && let Some(node) = pattern.get("column")
    {
        let (key, ty) = bound_column(node, input)?;
        let Some((_, values)) = input.text_values.iter().find(|(k, _)| *k == key) else {
            return Err(invalid());
        };
        if ty != Varchar {
            return Err(invalid());
        }
        if !values.is_empty()
            && values
                .iter()
                .all(|s| s.starts_with(r"\Q") && !s.contains(r"\E"))
        {
            return Ok((format!("({sql} = SUBSTRING(`{key}`, 3))"), Boolean));
        }
        if values
            .iter()
            .flat_map(|s| s.split('|'))
            .any(|part| part.contains(['(', ')', ':']) || common(part).is_none())
        {
            if let Some(col) = arg.get("column") {
                let (subject, _) = bound_column(col, input)?;
                if input
                    .text_values
                    .iter()
                    .any(|(k, rows)| *k == subject && rows.is_empty())
                {
                    return Ok(("CAST(NULL AS BOOLEAN)".to_owned(), Boolean));
                }
            }
            return Err(invalid());
        }
        let start = string_literal(r"(?d)\A(?:");
        let end = string_literal(r")\z");
        return Ok((
            format!("({sql} RLIKE CONCAT({start}, `{key}`, {end}))"),
            Boolean,
        ));
    }
    if matches!(name, "regexp_extract_all")
        && rest.is_empty()
        && let Some(width) = literal(pattern)?
            .strip_prefix(".{1,")
            .and_then(|s| s.strip_suffix('}'))
        && let Ok(n @ 1..=1000) = width.parse::<u16>()
        && width == n.to_string()
    {
        return Ok((
            format!("REGEXP_EXTRACT_ALL({sql}, '(?d).{{1,{n}}}', 0)"),
            DuckdbType::list_of(Varchar),
        ));
    }
    let (mut body, groups, ignore_case) = literal_pattern(
        literal(pattern)?,
        matches!(name, "regexp_full_match") && rest.is_empty(),
        matches!(
            name,
            "regexp_matches" | "regexp_full_match" | "regexp_extract"
        ),
    )
    .ok_or_else(invalid)?;
    if let ("regexp_extract_all", [names]) = (name, rest)
        && let Some(fields) = names["array"]["expressions"].as_array()
    {
        let [first, second] = fields.as_slice() else {
            return Err(invalid());
        };
        let (a, b) = (literal(first)?, literal(second)?);
        let simple = |key: &str| {
            !key.is_empty() && key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        };
        if groups != fields.len() || !simple(a) || !simple(b) || a.eq_ignore_ascii_case(b) {
            return Err(invalid());
        }
        let regex = string_literal(&body);
        let text = Element::of(Varchar).ok_or_else(invalid)?;
        return Ok((
            format!(
                "ZIP_WITH(REGEXP_EXTRACT_ALL({sql}, {regex}, 1), REGEXP_EXTRACT_ALL({sql}, {regex}, 2), (x, y) -> NAMED_STRUCT('{a}', x, '{b}', y))"
            ),
            DuckdbType::Pairs(text, text),
        ));
    }
    let (index, options) = match (name, rest) {
        ("regexp_extract" | "regexp_extract_all", [group, opts @ ..]) => {
            let Some("number") = group["literal"]["literal_type"].as_str() else {
                return Err(invalid());
            };
            let Some([digit @ b'0'..=b'9']) = group["literal"]["value"].as_str().map(str::as_bytes)
            else {
                return Err(invalid());
            };
            (usize::from(digit - b'0'), opts)
        }
        ("regexp_replace", [_, opts @ ..]) => (0, opts),
        _ => (0, rest),
    };
    if index > groups && !matches!(name, "regexp_extract") {
        return Err(invalid());
    }
    let flags = match options {
        [] if ignore_case => "i",
        [] => "",
        [option] => literal(option)?,
        _ => return Err(invalid()),
    };
    match flags {
        "" | "c" => (),
        "g" if matches!(name, "regexp_replace") => (),
        "i" => {
            let safe = |s: &str| !s.contains(['K', 'ſ']);
            if let Some(col) = arg.get("column") {
                let (key, _) = bound_column(col, input)?;
                let (_, values) = input
                    .text_values
                    .iter()
                    .find(|(k, _)| *k == key)
                    .ok_or_else(invalid)?;
                if !values.iter().all(|s| safe(s)) {
                    return Err(invalid());
                }
            } else if !safe(literal(arg)?) {
                return Err(invalid());
            }
            body = format!("(?i){body}");
        }
        _ => return Err(invalid()),
    }
    let regex = string_literal(&body);
    let list = DuckdbType::list_of(Varchar);
    Ok(match name {
        "regexp_matches" => (format!("({sql} RLIKE {regex})"), Boolean),
        "regexp_full_match" => {
            let full = string_literal(&format!(r"\A(?:{body})\z"));
            (format!("({sql} RLIKE {full})"), Boolean)
        }
        "regexp_split_to_array" => (format!("SPLIT({sql}, {regex}, -1)"), list),
        "regexp_extract" if index > groups => (format!("IF({sql} IS NULL, NULL, '')"), Varchar),
        "regexp_extract" => (format!("REGEXP_EXTRACT({sql}, {regex}, {index})"), Varchar),
        "regexp_extract_all" => (format!("REGEXP_EXTRACT_ALL({sql}, {regex}, {index})"), list),
        "regexp_replace" if !rest.is_empty() => {
            let rewrite = literal(&rest[0])?;
            let global = matches!(flags, "g");
            let replacement = replacement(rewrite, groups, global).ok_or_else(invalid)?;
            let pattern = if global {
                regex
            } else {
                string_literal(&format!(r"\A(?s:(.*?))(?:{body})"))
            };
            (
                format!("REGEXP_REPLACE({sql}, {pattern}, {replacement})"),
                Varchar,
            )
        }
        _ => return Err(invalid()),
    })
}
