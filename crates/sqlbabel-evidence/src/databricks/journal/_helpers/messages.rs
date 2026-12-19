//! What a Databricks failure message or returned cell is stored as: the names the case ran under written as its own, and what is not public masked.

use std::sync::LazyLock;

use regex::Regex;

use crate::databricks::journal::constants::{MESSAGE_MASKS, SCHEMA_PREFIXES};

/// `MESSAGE_MASKS` compiled, or why a pattern does not compile.
static MASKS: LazyLock<Result<Vec<(Regex, &'static str)>, String>> = LazyLock::new(|| {
    MESSAGE_MASKS
        .iter()
        .map(|(pattern, mask)| {
            Regex::new(pattern)
                .map(|compiled| (compiled, *mask))
                .map_err(|error| format!("message mask `{pattern}`: {error}"))
        })
        .collect()
});

/// `message` as a receipt stores it: each name in `names` written as what it maps to, then what is not public masked; or why it cannot be stored, a name of another run or case remaining before anything is masked.
pub(crate) fn published_message(message: &str, names: &[(&str, &str)]) -> Result<String, String> {
    let renamed = with_run_names(message, names)?;
    match SCHEMA_PREFIXES
        .iter()
        .any(|prefix| renamed.contains(prefix))
    {
        true => Err("the error message names an object of another run or case".to_owned()),
        false => masked(&renamed),
    }
}

/// `text` with what is not public masked.
pub(crate) fn masked(text: &str) -> Result<String, String> {
    let masks = MASKS.as_ref().map_err(Clone::clone)?;
    Ok(masks
        .iter()
        .fold(text.to_owned(), |written, (pattern, mask)| {
            pattern.replace_all(&written, *mask).into_owned()
        }))
}

/// `message` with each name in `names` written as what it maps to: a schema the recorder named, `sqb_e2_…`, wherever it stands as a whole word, and the home catalog only as a quoted identifier, a dot-separated part or a part of a volume path, also unquoted at a word's start before a dot, so the same word in the message's prose stays.
fn with_run_names(message: &str, names: &[(&str, &str)]) -> Result<String, String> {
    let recorder_named = |name: &&(&str, &str)| {
        SCHEMA_PREFIXES
            .iter()
            .any(|prefix| name.0.starts_with(prefix))
    };
    let run: Vec<&(&str, &str)> = names.iter().filter(recorder_named).collect();
    let home: Vec<&(&str, &str)> = names.iter().filter(|name| !recorder_named(name)).collect();
    let words = alternatives(&run).map(|names| format!(r"\b(?:{names})\b"));
    let parts = alternatives(&home).map(|names| {
        [
            format!(r#"(^|[`'"./])({names})([`'"./]|$)"#),
            format!(r#"([\s(])({names})(\.[\w`'"<])"#),
        ]
    });
    let renamed = match words {
        Some(pattern) => compiled(&pattern)?
            .replace_all(message, |found: &regex::Captures| {
                case_name_of(&found[0], names)
            })
            .into_owned(),
        None => message.to_owned(),
    };
    parts
        .into_iter()
        .flatten()
        .try_fold(renamed, |written, pattern| {
            Ok(compiled(&pattern)?
                .replace_all(&written, |found: &regex::Captures| {
                    format!(
                        "{}{}{}",
                        &found[1],
                        case_name_of(&found[2], names),
                        &found[3]
                    )
                })
                .into_owned())
        })
}

/// The names in `names` as alternatives of one pattern; none when there are none.
fn alternatives(names: &[&(&str, &str)]) -> Option<String> {
    let escaped: Vec<String> = names.iter().map(|(name, _)| regex::escape(name)).collect();
    (!escaped.is_empty()).then(|| escaped.join("|"))
}

/// `pattern` compiled, or why the run's names do not form one.
fn compiled(pattern: &str) -> Result<Regex, String> {
    Regex::new(pattern).map_err(|error| format!("the run's names do not form a pattern: {error}"))
}

/// What `run` is written as: the case name `names` maps it to.
fn case_name_of(run: &str, names: &[(&str, &str)]) -> String {
    names
        .iter()
        .find(|(name, _)| *name == run)
        .map_or(run, |(_, case)| case)
        .to_owned()
}
