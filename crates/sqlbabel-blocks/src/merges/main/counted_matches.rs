//! `counted_matches`: which matches of a MERGE its match guard counts.

/// The condition a match must meet to count against the guard: the OR of every WHEN MATCHED clause's `conditions`, as a match counts where some clause acts on it; `None`, counting every match, when any clause has no condition.
pub fn counted_matches<'a>(
    conditions: impl IntoIterator<Item = Option<&'a str>>,
) -> Option<String> {
    let conditions: Vec<&str> = conditions.into_iter().collect::<Option<Vec<&str>>>()?;
    let parenthesized: Vec<String> = conditions
        .iter()
        .map(|condition| format!("({condition})"))
        .collect();
    Some(parenthesized.join(" OR "))
}
