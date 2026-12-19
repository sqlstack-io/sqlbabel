//! Inline local SQL data metrics over typed literal tables. No scheduled evaluation.

use crate::analysis::_helpers::snowflake_conversion::{
    metric_projection, metric_table, script_comment, script_identifier as name, script_words,
};
use crate::analysis::constants::{NUMBER_SIGNATURE, TERMINATOR, TEXT_SIGNATURE};
use crate::analysis::types::MetricTables;
use std::collections::BTreeSet;

pub(crate) fn metric_script(sql: &str, count: usize) -> Option<Vec<String>> {
    let tokens = script_words(sql)?;
    let words = tokens.iter().map(String::as_str).collect::<Vec<_>>();
    convert(&words, count)
}

fn convert(words: &[&str], count: usize) -> Option<Vec<String>> {
    let ["CREATE", "TRANSIENT", "TABLE", db, ".", schema, ".", ..] = words else {
        return None;
    };
    let scope = [name(db)?, ".", name(schema)?, "."];
    let mut statements = words
        .strip_suffix(&[";"])
        .unwrap_or(words)
        .split(|w| *w == TERMINATOR)
        .peekable();
    let mut tables = MetricTables::new();
    let mut output: Vec<String> = Vec::new();
    while statements
        .peek()?
        .starts_with(&["CREATE", "TRANSIENT", "TABLE"])
    {
        let (id, columns, create) = metric_table(statements.next()?, &scope)?;
        if tables.insert(id, columns).is_some() {
            return None;
        }
        output.push(create);
    }
    let mut functions: BTreeSet<&str> = BTreeSet::new();
    while let Some(statement) = statements.next() {
        if let [
            "SELECT",
            "SNOWFLAKE",
            ".",
            "CORE",
            ".",
            "NULL_COUNT",
            "(",
            query @ ..,
            ")",
        ] = statement
        {
            let t = metric_projection(query, &scope, &tables, (TEXT_SIGNATURE, false))?;
            output.push(format!("SELECT count(*) FROM {t} t(x) WHERE x IS NULL"));
            continue;
        }
        let [id, def @ ..] = statement
            .strip_prefix(&["CREATE", "DATA", "METRIC", "FUNCTION"])?
            .strip_prefix(&scope)?
        else {
            return None;
        };
        if !functions.insert(name(id)?) {
            return None;
        }
        let args = statements
            .next()?
            .strip_prefix(&["SELECT"])?
            .strip_prefix(&scope)?
            .strip_prefix(&[*id, "("])?
            .strip_suffix(&[")"])?;
        output.push(custom(def, args, &scope, &tables)?);
    }
    (output.len() + functions.len() == count).then_some(output)
}
fn custom(
    def: &[&str],
    args: &[&str],
    scope: &[&str],
    tables: &MetricTables<'_>,
) -> Option<String> {
    let [
        signature @ ..,
        "RETURNS",
        "NUMBER",
        "COMMENT",
        "=",
        comment,
        "AS",
        body,
    ] = def
    else {
        return None;
    };
    if !script_comment(comment) {
        return None;
    }
    let body = body.to_ascii_uppercase();
    if signature == ["(", "T", "TABLE", "(", "X", "NUMBER", ")", ")"] {
        let t = metric_projection(args, scope, tables, (NUMBER_SIGNATURE, false))?;
        return Some(match body.as_str() {
            "'SELECT COUNT(*) FROM T WHERE X <= 0'" => {
                format!("SELECT count(*) FROM {t} t(x) WHERE x <= 0")
            }
            "'SELECT 100 * COUNT_IF(X <= 0) / COUNT(*) FROM T'" => format!(
                "SELECT CAST(100 * count_if(x <= 0) / count(*) AS DECIMAL(38,6)) FROM {t} t(x)"
            ),
            _ => return None,
        });
    }
    let pair = match signature {
        [
            "(",
            "T",
            "TABLE",
            "(",
            "X",
            "NUMBER",
            ")",
            ",",
            "U",
            "TABLE",
            "(",
            "Y",
            "NUMBER",
            ")",
            ")",
        ] => false,
        [
            "(",
            "T",
            "TABLE",
            "(",
            "X",
            "NUMBER",
            ",",
            "A",
            "NUMBER",
            ")",
            ",",
            "U",
            "TABLE",
            "(",
            "Y",
            "NUMBER",
            ",",
            "B",
            "NUMBER",
            ")",
            ")",
        ] => true,
        _ => return None,
    };
    let split = args.iter().position(|w| matches!(*w, ")"))?;
    let left = args.get(1..split)?;
    args.strip_prefix(&["("])?;
    let right = args
        .get(split..)?
        .strip_prefix(&[")", ",", "("])?
        .strip_suffix(&[")"])?;
    let t = metric_projection(left, scope, tables, (NUMBER_SIGNATURE, pair))?;
    let u = metric_projection(right, scope, tables, (NUMBER_SIGNATURE, pair))?;
    Some(match (pair, body.as_str()) {
        (false, "'SELECT COUNT(*) FROM T WHERE X NOT IN (SELECT Y FROM U)'") => {
            format!("SELECT count(*) FROM {t} t(x) WHERE x NOT IN {u}")
        }
        (true, "'SELECT COUNT(*) FROM T WHERE (X, A) NOT IN (SELECT Y, B FROM U)'") => {
            format!("SELECT count(*) FROM {t} t(x,a) WHERE (x,a) NOT IN {u}")
        }
        (false, "'SELECT (SELECT COUNT(*) FROM T) - (SELECT COUNT(*) FROM U)'") => {
            format!("SELECT (SELECT count(*) FROM {t}) - (SELECT count(*) FROM {u})")
        }
        _ => return None,
    })
}
