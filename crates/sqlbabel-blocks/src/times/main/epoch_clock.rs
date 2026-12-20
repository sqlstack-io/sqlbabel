//! AUTO time columns can contain both clock spellings and integer epoch counts.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::{DATE_TEXT_SPELLING, EPOCH_SCALE_LIMITS, EPOCH_TEXT_PATTERN};
use crate::blocks::models::TextFailure;
use crate::raises::main::raised::raised;
use crate::times::_helpers::failures::time_failure;
use crate::times::_helpers::nanos::time_of_nanos;
use crate::times::constants::{
    AUTO_TIME_PATTERN, AUTO_TIME_REJECTED, NANOS_PER_DAY, TEXT_TO_TIME, TIME_SUBMICRO,
};

/// Reduce counts modulo a day before scaling and guard the raw TIME at the common result.
pub fn epoch_clock(
    input: &str,
    display: bool,
    failure: TextFailure,
    log: &ProvenanceLog,
) -> String {
    log.building_block(TEXT_TO_TIME);
    let [seconds, millis, micros] = EPOCH_SCALE_LIMITS;
    let failed = time_failure(failure, false);
    let unknown = raised(&format!("{DATE_TEXT_SPELLING}: unrecorded time spelling"));
    let clock = time_of_nanos("ns");
    let result = if display {
        clock
    } else {
        let lost = raised(&format!(
            "{TIME_SUBMICRO}: fractional microseconds in a raw TIME"
        ));
        format!("CASE WHEN ns % 1000 <> 0 THEN {lost} ELSE {clock} END")
    };
    let rejected = AUTO_TIME_REJECTED.join("|");
    let non_clock = match failure {
        TextFailure::Null => {
            r"WHEN x = '-0' THEN 0 WHEN regexp_full_match(x, '[a-zA-Z]+\[\d+\]|\+\d+|\d+[.eE]\d+') THEN NULL "
        }
        _ => "",
    };
    format!(
        "list_transform([{input}], lambda x: list_transform([CASE WHEN x IS NULL THEN NULL \
         {non_clock}WHEN regexp_full_match(x, '{EPOCH_TEXT_PATTERN}') THEN list_transform([CAST(x AS BIGINT)], lambda n: CASE \
         WHEN n < {seconds} THEN n % 86400 * 1000000000 WHEN n < {millis} THEN n % 86400000 * 1000000 \
         WHEN n < {micros} THEN n % 86400000000 * 1000 ELSE n % {NANOS_PER_DAY} END)[1] \
         WHEN NOT regexp_matches(x, '[0-9]') OR regexp_matches(x, '{rejected}') THEN {failed} \
         ELSE list_transform([regexp_extract(x, '{AUTO_TIME_PATTERN}', ['h','m','r','s','q','f'])], lambda g: CASE \
         WHEN TRY_CAST(g['h'] AS INTEGER) > 23 OR TRY_CAST(g['m'] AS INTEGER) > 59 THEN {failed} \
         WHEN g['h'] = '' OR TRY_CAST(g['s'] AS INTEGER) > 59 THEN {unknown} \
         ELSE epoch_ns(CAST(trim(x, ' ') AS TIME_NS)) END)[1] END], lambda ns: {result})[1])[1]"
    )
}
