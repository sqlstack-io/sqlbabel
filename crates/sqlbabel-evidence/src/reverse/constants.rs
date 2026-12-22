/// Only this server build has been checked against the ClickHouse writer profile.
pub(crate) const CLICKHOUSE_VERSION: &str = "26.1.12.23";
/// Limit the disposable copy a file-backed effect may create.
pub(crate) const MAX_EFFECT_INPUT_BYTES: u64 = 1024 * 1024;
/// DuckDB needs a first element to seed an unseeded reduction.
pub(crate) const EMPTY_REDUCTION: &str =
    "Parameter Not Allowed Error: Cannot perform list_reduce on an empty input list";
/// Why a case the reverse arm cannot replay is refused.
pub(crate) const UNREPLAYED_CASE: &str = "statement unsupported: the reverse arm replays only a query case with no setup, effect, clock, typing or equivalence role";
/// The construct a refusal naming no construct is keyed by.
pub(crate) const STATEMENT_CONSTRUCT: &str = "statement";
/// DuckDB's aggregates that, with no ORDER BY, return the value of whichever row they meet first or last.
pub(crate) const ROW_PICKS: &[&str] = &["first", "arbitrary", "last", "any_value"];
/// Those of `ROW_PICKS` that skip NULLs, returning NULL only for a group holding nothing else.
pub(crate) const PICKS_SKIPPING_NULL: &[&str] = &["any_value"];
/// The observation is outside the supported reverse probes.
pub(crate) const EFFECT_PROBE_REFUSED: &str = "statement unsupported: the reverse arm reads only table rows or local table and column comments";
