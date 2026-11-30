//! Text patterns and trimming: `LIKE`, `LIKE ANY` and `ALL`, and `TRIM ... FROM`.

use serde_json::{Map, Value};
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside, refused, understood,
};
use crate::databricks::conversion::constants::{
    ASCII_CHARACTERS, CAPITAL_SIGMA, CASE_MAPPING_ERROR, ILIKE_KIND, ILIKE_RULE, LIKE_ESCAPE_ERROR,
    LIKE_ESCAPES, LIKE_RULE, LOWER_CASE_EXCEPTIONS, LOWERED_CHARACTERS, TRIM_RULE,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, Literal};

/// `[NOT] LIKE` or `ILIKE` a pattern, or `ANY` or `ALL` of patterns as an `OR` or `AND`; `ILIKE` lowers both sides first.
pub(crate) fn like(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let like = understood(
        payload,
        kind,
        &["left", "right", "negated", "quantifier", "escape"],
    )?;
    let folds = kind == ILIKE_KIND;
    let subject = expression(field(like, "left"), site)?;
    let _rule = site.log.rule(match folds {
        true => ILIKE_RULE,
        false => LIKE_RULE,
    });
    if let DatabricksType::Array(_) = subject.data_type {
        return Err(outside(
            "like",
            "Databricks rejects an array LIKE a pattern".to_owned(),
        ));
    }
    if subject.data_type != DatabricksType::String {
        return Err(refused(
            "like",
            "only a string LIKE a pattern converts".to_owned(),
        ));
    }
    let (patterns, joiner) = match field(like, "quantifier").as_str() {
        None => (vec![field(like, "right")], ""),
        Some(quantifier) => {
            let joiner = match quantifier {
                "ANY" => " OR ",
                "ALL" => " AND ",
                other => {
                    return Err(refused("like", format!("no rule reads LIKE {other}")));
                }
            };
            let Some(("tuple", tuple)) = node_kind(field(like, "right")) else {
                return Err(refused(
                    "like",
                    "LIKE ANY and ALL take a list of patterns".to_owned(),
                ));
            };
            let tuple = understood(tuple, "tuple", &["expressions"])?;
            (list(tuple, "expressions").iter().collect(), joiner)
        }
    };
    if !field(like, "escape").is_null() {
        if folds || !joiner.is_empty() {
            return Err(refused(
                "like",
                "only LIKE of one pattern converts with ESCAPE".to_owned(),
            ));
        }
        return escaped(like, subject, site);
    }
    let not = match flag(like, "negated") {
        true => "NOT ",
        false => "",
    };
    let subject = match folds {
        true => Emitted {
            sql: folded(&subject),
            ..subject
        },
        false => subject,
    };
    let mut tests: Vec<String> = Vec::with_capacity(patterns.len());
    for pattern in patterns {
        let pattern = expression(pattern, site)?;
        let test = match (&pattern.literal, pattern.data_type) {
            (Some(Literal::Text(text)), _) if folds && escapes_well(text, '\\') => {
                format!(
                    "({not}{} LIKE {} ESCAPE '\\')",
                    subject.sql,
                    folded(&pattern)
                )
            }
            (Some(Literal::Text(text)), _) if !text.contains('\\') => {
                format!("({not}{} LIKE {})", subject.sql, quoted_text(text))
            }
            (Some(Literal::Text(text)), _) if !escapes_well(text, '\\') => {
                return Err(refused(
                    "like",
                    "a constant pattern whose backslash Databricks rejects".to_owned(),
                ));
            }
            (Some(Literal::Text(_)), _) => {
                format!("({not}{} LIKE {} ESCAPE '\\')", subject.sql, pattern.sql)
            }
            (_, DatabricksType::Null) => format!("({not}{} LIKE NULL)", subject.sql),
            (_, DatabricksType::String) => format!(
                "(CASE WHEN NOT regexp_full_match({p}, '{LIKE_ESCAPES}') THEN error('{ARGUMENT_REJECTED}: {LIKE_ESCAPE_ERROR}') \
                 ELSE ({not}{s} LIKE {f} ESCAPE '\\') END)",
                p = pattern.sql,
                f = match folds {
                    true => folded(&pattern),
                    false => pattern.sql.clone(),
                },
                s = subject.sql
            ),
            _ => {
                return Err(refused("like", "only a string pattern converts".to_owned()));
            }
        };
        tests.push(test);
    }
    match tests.is_empty() {
        true => Err(refused(
            "like",
            "LIKE ANY and ALL need a pattern".to_owned(),
        )),
        false => Ok(typed(
            format!("({})", tests.join(joiner)),
            DatabricksType::Boolean,
        )),
    }
}

/// `text` lowered by DuckDB, raising for a character outside those whose lowering Java and DuckDB were seen to agree on.
fn folded(text: &Emitted) -> String {
    case_mapped(text, "lower", LOWERED_CHARACTERS)
}

/// `text` lowered as UTF8_LCASE lowers it, one code point at a time: capital I with dot above and final sigma as [`LOWER_CASE_EXCEPTIONS`] map them, raising for a character outside those whose lowering was seen to agree.
pub(crate) fn lower_cased(text: Emitted) -> Emitted {
    let literal = match &text.literal {
        Some(Literal::Text(value)) => Some(Literal::Text(
            LOWER_CASE_EXCEPTIONS
                .iter()
                .fold(value.clone(), |value, (from, to)| value.replace(from, to)),
        )),
        _ => None,
    };
    let replaced = Emitted {
        sql: LOWER_CASE_EXCEPTIONS
            .iter()
            .fold(text.sql, |sql, (from, to)| {
                format!("replace({sql}, '{from}', '{to}')")
            }),
        literal,
        ..text
    };
    Emitted {
        sql: case_mapped(
            &replaced,
            "lower",
            &format!("{LOWERED_CHARACTERS}{CAPITAL_SIGMA}"),
        ),
        literal: None,
        ..replaced
    }
}

/// `text` mapped by DuckDB's `function`, raising for a character outside `characters`, the class body it maps as Java does: a literal is checked here, and a column reaches the long class only past an ASCII check.
pub(crate) fn case_mapped(text: &Emitted, function: &str, characters: &str) -> String {
    let t = &text.sql;
    match &text.literal {
        Some(Literal::Text(value)) => match value
            .chars()
            .all(|character| class_holds(characters, character))
        {
            true => format!("{function}({t})"),
            false => format!("CAST(error('{CASE_MAPPING_ERROR}') AS VARCHAR)"),
        },
        _ => format!(
            "(CASE WHEN regexp_matches({t}, '[^{ASCII_CHARACTERS}]') AND regexp_matches({t}, '[^{characters}]') \
             THEN error('{CASE_MAPPING_ERROR}') ELSE {function}({t}) END)"
        ),
    }
}

/// Whether the RE2 class body `characters`, of `\x{…}` code points and `\x{…}-\x{…}` ranges, holds `character`; a body it cannot read holds nothing.
fn class_holds(characters: &str, character: char) -> bool {
    let code = u32::from(character);
    let mut rest = characters;
    while !rest.is_empty() {
        let Some((start, after)) = code_point(rest) else {
            return false;
        };
        let (end, after) = match after.strip_prefix('-') {
            Some(ranged) => match code_point(ranged) {
                Some(read) => read,
                None => return false,
            },
            None => (start, after),
        };
        if (start..=end).contains(&code) {
            return true;
        }
        rest = after;
    }
    false
}

/// The `\x{…}` code point `text` starts with and the text after it, `None` when it starts with none.
fn code_point(text: &str) -> Option<(u32, &str)> {
    let (digits, after) = text.strip_prefix("\\x{")?.split_once('}')?;
    match u32::from_str_radix(digits, 16) {
        Ok(code) => Some((code, after)),
        Err(_) => None,
    }
}

/// `LIKE pattern ESCAPE 'c'`: a constant pattern whose every escape Databricks accepts, with a constant escape other than a wildcard.
fn escaped(
    like: &Map<String, Value>,
    subject: Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let escape = expression(field(like, "escape"), site)?;
    let pattern = expression(field(like, "right"), site)?;
    let mut characters = match &escape.literal {
        Some(Literal::Text(text)) => text.chars(),
        _ => {
            return Err(refused(
                "like",
                "only a constant ESCAPE converts".to_owned(),
            ));
        }
    };
    let (Some(character), None) = (characters.next(), characters.next()) else {
        return Err(refused(
            "like",
            "only a one-character ESCAPE converts".to_owned(),
        ));
    };
    if matches!(character, '_' | '%') {
        return Err(refused(
            "like",
            "no rule converts a wildcard as the ESCAPE".to_owned(),
        ));
    }
    match &pattern.literal {
        Some(Literal::Text(text)) if escapes_well(text, character) => Ok(typed(
            format!(
                "({}{} LIKE {} ESCAPE {})",
                match flag(like, "negated") {
                    true => "NOT ",
                    false => "",
                },
                subject.sql,
                quoted_text(text),
                quoted_text(&character.to_string())
            ),
            DatabricksType::Boolean,
        )),
        _ => Err(refused(
            "like",
            "only a constant pattern whose every escape Databricks accepts converts with ESCAPE"
                .to_owned(),
        )),
    }
}

/// Whether every `escape` in `pattern` escapes `_`, `%` or itself, as Databricks requires.
fn escapes_well(pattern: &str, escape: char) -> bool {
    let mut characters = pattern.chars();
    while let Some(character) = characters.next() {
        if character == escape
            && !matches!(characters.next(), Some(next) if matches!(next, '_' | '%') || next == escape)
        {
            return false;
        }
    }
    true
}

/// `TRIM([BOTH | LEADING | TRAILING] [chars] FROM s)`: every character of `chars`, spaces by default.
pub(crate) fn trim(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let trim = understood(
        payload,
        "trim",
        &[
            "this",
            "characters",
            "position",
            "sql_standard_syntax",
            "position_explicit",
        ],
    )?;
    let subject = expression(field(trim, "this"), site)?;
    let characters = match field(trim, "characters") {
        Value::Null => None,
        node => Some(expression(node, site)?),
    };
    let _rule = site.log.rule(TRIM_RULE);
    let function = match field(trim, "position").as_str() {
        None | Some("Both") => "trim",
        Some("Leading") => "ltrim",
        Some("Trailing") => "rtrim",
        Some(other) => return Err(refused("trim", format!("no rule reads TRIM {other}"))),
    };
    let characters_sql = match &characters {
        None => "' '".to_owned(),
        Some(characters) if text_or_null(characters.data_type) => characters.sql.clone(),
        Some(characters) => return Err(not_trimmed(characters.data_type)),
    };
    match text_or_null(subject.data_type) {
        true => Ok(typed(
            format!("{function}({}, {characters_sql})", subject.sql),
            DatabricksType::String,
        )),
        false => Err(not_trimmed(subject.data_type)),
    }
}

/// TRIM of a non-string: an array Databricks rejects at compile time, any other type lacks a rule.
fn not_trimmed(data_type: DatabricksType) -> Refusal {
    match data_type {
        DatabricksType::Array(_) => outside(
            "trim",
            "Databricks rejects TRIM of an array at compile time".to_owned(),
        ),
        _ => refused("trim", "only TRIM of strings converts".to_owned()),
    }
}

fn text_or_null(data_type: DatabricksType) -> bool {
    matches!(data_type, DatabricksType::String | DatabricksType::Null)
}
