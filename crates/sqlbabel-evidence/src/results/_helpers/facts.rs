//! Which columns of returned rows hold facts, and how a fact's words are written as the case's names.

use crate::constants::{FACT_ROW_COLUMNS, FACT_TEXT_COLUMNS, LISTED_FACT_KEYS};

/// Whether `column` is a fact text column or a fact row's value column, compared without case.
pub(crate) fn is_fact_column(column: &str) -> bool {
    let value_columns = FACT_ROW_COLUMNS.iter().map(|(_, value)| value);
    FACT_TEXT_COLUMNS
        .iter()
        .chain(value_columns)
        .any(|fact| fact.eq_ignore_ascii_case(column))
}

/// `row` of `columns` with each fact cell written as a receipt writes it: a listed fact's value as `LISTED_FACT_KEYS` names it, in a fact row or a `Key: value` line of a fact text, and every whole word `names` maps as its case name; every other cell unchanged.
pub(crate) fn fact_row(
    columns: &[&str],
    row: &[Option<String>],
    names: &[(&str, &str)],
) -> Vec<Option<String>> {
    let mut written: Vec<Option<String>> = Vec::with_capacity(row.len());
    for (column, cell) in columns.iter().zip(row) {
        let key = fact_key_index(columns.iter().copied(), column)
            .and_then(|index| row.get(index))
            .and_then(Option::as_deref);
        written.push(
            cell.as_deref()
                .map(|cell| fact_cell(column, key, cell, names)),
        );
    }
    written
}

/// `cell` of `column`, whose row's fact key is `key` where `column` holds a fact row's value, written as `fact_row` writes it.
fn fact_cell(column: &str, key: Option<&str>, cell: &str, names: &[(&str, &str)]) -> String {
    if fact_key_column(column).is_some() {
        return match key.and_then(listed_fact) {
            Some(written) => written.to_owned(),
            None => named_words(cell, names),
        };
    }
    if !is_fact_text_column(column) {
        return cell.to_owned();
    }
    let mut lines: Vec<String> = Vec::new();
    for line in cell.split('\n') {
        let listed = line
            .split_once(':')
            .and_then(|(key, _)| listed_fact(key.trim()).map(|written| (key, written)));
        lines.push(match listed {
            Some((key, written)) => format!("{key}: {written}"),
            None => named_words(line, names),
        });
    }
    lines.join("\n")
}

/// Whether `column` holds one fact a line, `Key: value`.
fn is_fact_text_column(column: &str) -> bool {
    FACT_TEXT_COLUMNS
        .iter()
        .any(|fact| fact.eq_ignore_ascii_case(column))
}

/// The column holding the key of the fact in value column `column`, if `column` is one.
fn fact_key_column(column: &str) -> Option<&'static str> {
    FACT_ROW_COLUMNS
        .iter()
        .find(|(_, value)| value.eq_ignore_ascii_case(column))
        .map(|(key, _)| *key)
}

/// The index in `columns` of the column holding the key of the fact in `column`, if `column` holds a fact row's value.
fn fact_key_index<'a>(columns: impl Iterator<Item = &'a str>, column: &str) -> Option<usize> {
    let key = fact_key_column(column)?;
    for (index, other) in columns.enumerate() {
        if other.eq_ignore_ascii_case(key) {
            return Some(index);
        }
    }
    None
}

/// What a receipt writes for the value of fact `key`, if `LISTED_FACT_KEYS` lists it.
fn listed_fact(key: &str) -> Option<&'static str> {
    LISTED_FACT_KEYS
        .iter()
        .find(|(listed, _)| listed.eq_ignore_ascii_case(key))
        .map(|(_, written)| *written)
}

/// `text` with each whole word, letters, digits and `_`, that `names` maps written as its case name.
fn named_words(text: &str, names: &[(&str, &str)]) -> String {
    let mut written = String::with_capacity(text.len());
    let mut word = String::new();
    for character in text.chars() {
        if character.is_alphanumeric() || character == '_' {
            word.push(character);
            continue;
        }
        written.push_str(case_word(&word, names));
        word.clear();
        written.push(character);
    }
    written.push_str(case_word(&word, names));
    written
}

/// `word` written as the case name `names` maps it to, or unchanged.
fn case_word<'a>(word: &'a str, names: &'a [(&'a str, &'a str)]) -> &'a str {
    names
        .iter()
        .find(|(run, _)| *run == word)
        .map_or(word, |(_, case)| case)
}
