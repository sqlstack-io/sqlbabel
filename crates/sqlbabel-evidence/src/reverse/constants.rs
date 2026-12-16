/// Why a case the reverse arm cannot replay is refused.
pub(crate) const UNREPLAYED_CASE: &str = "statement unsupported: the reverse arm replays only a query case with no setup, effect, clock, typing or equivalence role";
/// The construct a refusal naming no construct is keyed by.
pub(crate) const STATEMENT_CONSTRUCT: &str = "statement";
/// DuckDB's aggregates that, with no ORDER BY, return the value of whichever row they meet first or last.
pub(crate) const ROW_PICKS: &[&str] = &["first", "arbitrary", "last", "any_value"];
/// Those of `ROW_PICKS` that skip NULLs, returning NULL only for a group holding nothing else.
pub(crate) const PICKS_SKIPPING_NULL: &[&str] = &["any_value"];
