//! Names and texts of the reverse verify arm.

/// What the recording key of a converted case starts with; a new version re-keys every recording.
pub const REVERSE_KEY_FORMAT: &str = "sqlbabel-reverse/1";
/// The dialect a reverse pending file names, so the BigQuery recorder and importer read it.
pub const RECORDED_DIALECT: &str = "bigquery";
/// Why an effect case reading catalogue facts is refused: BigQuery's catalogue views name nothing DuckDB's do.
pub const EFFECT_PROBE_REFUSED: &str = "statement unsupported: the reverse arm reads only a table's rows after an effect, no catalogue facts";
