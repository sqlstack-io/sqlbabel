//! Step sites the Snowflake reader marks where several of its conversions compute the same meaning.

use sqlbabel_blocks::semi_structured::constants::VARIANT_CHAIN_TYPE;
use sqlbabel_blocks::semi_structured::main::json_text::json_text;
use sqlbabel_blocks::steps::main::marked::marked;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::models::Refusal;

/// Whether the statement has read a chained VARIANT, whose upstream spelling no VARIANT step proves.
pub(crate) fn chained_read(log: &ProvenanceLog) -> bool {
    log.divergence_uses()
        .iter()
        .any(|used| used.id == VARIANT_CHAIN_TYPE)
}

/// The JSON-held VARIANT `sql` as `::VARCHAR` writes it, marked as a site of `snowflake.variant_text` unless the statement read a chained VARIANT; refused at `construct` only if the step is not registered.
pub(crate) fn varchar_of_variant(
    sql: &str,
    construct: &Construct,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    if chained_read(log) {
        return Ok(json_text(sql, log));
    }
    marked("snowflake.variant_text", &[sql], &[], log)
        .map_err(|reason| missing(construct.clone(), reason))
}
