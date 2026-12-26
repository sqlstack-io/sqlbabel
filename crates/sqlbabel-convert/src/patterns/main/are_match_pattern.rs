//! A PostgreSQL advanced regular expression as a match test the regex crate and RE2 read alike.

use crate::patterns::_helpers::are::Reader;
use crate::patterns::constants::DOT_ALL;
use crate::patterns::main::re2_subset::re2_subset;
use crate::patterns::models::Unread;

/// A PostgreSQL advanced regular expression, as `~` tests it, or `~*` when `case_insensitive`, written as a pattern the regex crate and RE2 match against the same text exactly when PostgreSQL 17 in its C locale does: `.` and a negated bracket expression match a newline, `\d`, `\s`, `\w` and POSIX classes match ASCII only, `[:cntrl:]` U+0080 to U+009F too, and `~*` folds ASCII letters only. Literals, `.`, `^` and `$`, groups, alternation, quantifiers, bounds, bracket expressions with ranges and POSIX classes, class escapes, `\A` and `\Z`, character entries such as `\n` and `\cA`, and octal entries such as `\12` outside a bracket expression, read as PostgreSQL reads an escape of digits that names no group, are read; a pattern PostgreSQL refuses is `Unread::Invalid` with its message; backreferences, lookaround, embedded options, directors, collating elements, equivalence classes, word-boundary, hexadecimal and Unicode escapes are `Unread::Unsupported`. Which match a test finds is not kept: PostgreSQL picks the longest, the regex crate and RE2 the first.
pub fn are_match_pattern(pattern: &str, case_insensitive: bool) -> Result<String, Unread> {
    let read: String = Reader::new(pattern, case_insensitive).read()?;
    let written: String = format!("{DOT_ALL}{read}");
    match re2_subset(&written) {
        true => Ok(written),
        false => Err(Unread::Unsupported(
            "a pattern RE2 and the regex crate read apart",
        )),
    }
}
