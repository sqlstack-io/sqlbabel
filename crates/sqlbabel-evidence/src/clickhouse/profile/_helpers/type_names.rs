//! ClickHouse type names as the policy's type patterns read them: wrappers dropped, upper case without spaces, the UTC zone dropped.

use crate::clickhouse::profile::constants::{
    DATETIME_TYPE, DATETIME_UTC_TYPE, DATETIME64_START, UTC_ZONE_END, WRAPPER_STARTS,
};

/// `type_name` without `Nullable(...)` and `LowCardinality(...)`, upper-cased without spaces, a `'UTC'` zone dropped: `Nullable(Decimal(9, 2))` is `DECIMAL(9,2)`, `DateTime64(3, 'UTC')` is `DATETIME64(3)`.
pub(crate) fn canonical_type(type_name: &str) -> String {
    let mut inner = type_name.trim();
    while let Some(wrapped) = WRAPPER_STARTS
        .iter()
        .find_map(|start| inner.strip_prefix(start))
        .and_then(|rest| rest.strip_suffix(')'))
    {
        inner = wrapped.trim();
    }
    let name: String = inner
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase();
    if name == DATETIME_UTC_TYPE {
        return DATETIME_TYPE.to_owned();
    }
    match name
        .strip_prefix(DATETIME64_START)
        .and_then(|rest| rest.strip_suffix(UTC_ZONE_END))
    {
        Some(precision) => format!("{DATETIME64_START}{precision})"),
        None => name,
    }
}

/// The name of canonical type `canonical` without its arguments, such as `DECIMAL` for `DECIMAL(9,2)`.
pub(crate) fn base_name(canonical: &str) -> &str {
    canonical
        .split_once('(')
        .map_or(canonical, |(base, _)| base)
}
