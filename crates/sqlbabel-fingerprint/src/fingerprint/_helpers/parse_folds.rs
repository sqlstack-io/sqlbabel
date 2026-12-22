//! Folds a dialect's parse confirms: upper-casing those words leaves its parse unchanged.

use sqlbabel_syntax::Parsed;

/// The words of `folds`, indexes into `raws`, whose upper-casing leaves `parse` of `sql` unchanged; none when `sql` does not parse. Groups that change the parse are split in halves until each word is judged alone.
pub(crate) fn parse_folds(
    sql: &str,
    raws: &[&str],
    folds: Vec<usize>,
    parse: fn(&str) -> Option<Parsed>,
) -> Vec<usize> {
    let Some(base) = parse(sql) else {
        return Vec::new();
    };
    let unchanged = |group: &[usize]| parse(&upper_cased(sql, raws, group)).as_ref() == Some(&base);
    let mut confirmed: Vec<usize> = Vec::new();
    let mut pending: Vec<Vec<usize>> = vec![folds];
    while let Some(mut group) = pending.pop() {
        if group.is_empty() {
            continue;
        }
        if unchanged(&group) {
            confirmed.append(&mut group);
        } else if group.len() > 1 {
            let second: Vec<usize> = group.split_off(group.len() / 2);
            pending.push(second);
            pending.push(group);
        }
    }
    if unchanged(&confirmed) {
        confirmed
    } else {
        Vec::new()
    }
}

/// `sql` with the words of `group`, slices of it, upper-cased in place.
fn upper_cased(sql: &str, raws: &[&str], group: &[usize]) -> String {
    let mut text: String = sql.to_owned();
    for &index in group {
        let Some(raw) = raws.get(index) else {
            continue;
        };
        let start: usize = raw.as_ptr().addr().wrapping_sub(sql.as_ptr().addr());
        if let Some(word) = text.get_mut(start..start.saturating_add(raw.len())) {
            word.make_ascii_uppercase();
        }
    }
    text
}
