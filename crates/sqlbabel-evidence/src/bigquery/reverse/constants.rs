//! Names and texts of the reverse verify arm.

/// What the recording key of a converted case starts with; a new version re-keys every recording.
pub const REVERSE_KEY_FORMAT: &str = "sqlbabel-reverse/1";
/// The dialect a reverse pending file names, so the BigQuery recorder and importer read it.
pub const RECORDED_DIALECT: &str = "bigquery";
/// Why a case the reverse arm cannot replay is refused.
pub const UNREPLAYED_CASE: &str = "statement unsupported: the reverse arm replays only a query case with no setup, effect, clock, typing or equivalence role";
/// Why a conversion that needs setup statements is refused.
pub const SETUP_UNRECORDED: &str =
    "statement unsupported: a BigQuery conversion needing setup statements is not recorded";
/// The construct a refusal naming no construct is keyed by.
pub const STATEMENT_CONSTRUCT: &str = "statement";
/// Why an effect case reading catalogue facts is refused: BigQuery's catalogue views name nothing DuckDB's do.
pub const EFFECT_PROBE_REFUSED: &str = "statement unsupported: the reverse arm reads only a table's rows after an effect, no catalogue facts";
/// DuckDB's aggregates that, with no ORDER BY, return the value of whichever row they meet first or last.
pub const ROW_PICKS: &[&str] = &["first", "arbitrary", "last", "any_value"];
/// Those of `ROW_PICKS` that skip NULLs, returning NULL only for a group holding nothing else.
pub const PICKS_SKIPPING_NULL: &[&str] = &["any_value"];
