//! `canonical_tokens`: the token stream a fingerprint hashes.

use crate::dialects::main::profile::profile;
use crate::fingerprint::_helpers::calls::{
    calls, is_unquoted_word, matching_closers, name_positions,
};
use crate::fingerprint::_helpers::context::folds_in_context;
use crate::fingerprint::_helpers::parse_folds::parse_folds;
use crate::fingerprint::_helpers::significant_texts::significant_texts;
use crate::fingerprint::errors::FingerprintError;
use crate::fingerprint::main::is_reserved_keyword::is_reserved_keyword;
use crate::fingerprint::models::FingerprintDialect;

/// Significant token texts of `sql`, with unquoted reserved keywords, context keywords where they act as keywords and called names, outside name positions, upper-cased; where the dialect's parse decides, only those it reads the same upper-cased.
pub fn canonical_tokens(
    sql: &str,
    dialect: FingerprintDialect,
) -> Result<Vec<String>, FingerprintError> {
    let raws: Vec<&str> = significant_texts(sql, dialect)?;
    let uppers: Vec<String> = raws.iter().map(|raw| raw.to_ascii_uppercase()).collect();
    let names: Vec<bool> = name_positions(&uppers);
    let closers: Vec<Option<usize>> = matching_closers(&uppers);
    let mut folds: Vec<usize> = (0..raws.len())
        .filter(|&index| {
            !names[index]
                && is_unquoted_word(raws[index])
                && (is_reserved_keyword(dialect, &uppers[index])
                    || folds_in_context(dialect, &uppers, index)
                    || calls(raws[index], &uppers, &closers, index))
        })
        .collect();
    if let Some(parse) = profile(dialect).and_then(|profile| profile.parse) {
        folds = parse_folds(sql, &raws, folds, parse);
    }
    let mut texts: Vec<String> = raws.iter().map(|raw| (*raw).to_owned()).collect();
    for index in folds {
        if let (Some(text), Some(upper)) = (texts.get_mut(index), uppers.get(index)) {
            text.clone_from(upper);
        }
    }
    Ok(texts)
}
