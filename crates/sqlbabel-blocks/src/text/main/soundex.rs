//! Guarded ASCII phonetic keys for DuckDB expressions.

use crate::raises::main::raised::raised;

/// P123 skips the initial letter before merging runs; H and W do not separate adjacent codes.
pub fn soundex(name: &str, text: &str) -> String {
    let initial = if matches!(name, "SOUNDEX_P123") {
        "'0'"
    } else {
        "translate(upper(left(s, 1)), 'HW', '00')"
    };
    let unsupported = raised("SOUNDEX outside recorded ASCII letters and digits");
    format!(
        "list_transform([{text}], lambda s: CASE \
         WHEN NOT regexp_full_match(s, '[A-Za-z0-9]*') THEN {unsupported} ELSE \
         rpad(upper(left(s, 1)) || list_transform([string_split(translate(\
             upper({initial} || substr(s, 2)), 'BFPVCGJKQSXZDTLMNRAEIOUY0123456789HW', \
             '1111222222223345560000000000000000'), '')], lambda codes: \
             array_to_string(list_filter(codes, lambda c, i: i > 1 AND c <> '0' AND c <> codes[i-1]), '')\
         )[1], 4, '0') END)[1]"
    )
}
