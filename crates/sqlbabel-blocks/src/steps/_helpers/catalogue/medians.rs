//! The upper middle integer is the first discrete half-rank in descending order.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::QUANTILE_DISC;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::EXACT_MEDIAN_ID;
use crate::steps::models::{ArrayStep, ElementKind, ScalarOperand, TypedStep};

impl ScalarOperand {
    /// Resolve the exact variant and preserve both the input width and the empty-group result.
    pub fn exact_median(
        self,
        name: &str,
        level: &str,
        sql: &str,
        log: &ProvenanceLog,
    ) -> Option<String> {
        if !matches!(level, "0.5") || !matches!(self.kind, ElementKind::Integer { .. }) {
            return None;
        }
        let fraction = match name {
            "quantileExact" | "medianExact" | "quantileExactHigh" | "medianExactHigh" => "-0.5",
            "quantileExactLow" | "medianExactLow" => "0.5",
            _ => return None,
        };
        let Ok(array) = ArrayStep::resolve(&[self]) else {
            return None;
        };
        let target = array.target;
        let family = self.family();
        let signature = format!("Aggregate({name},0.5,{family})->{family}");
        let step = TypedStep {
            id: EXACT_MEDIAN_ID,
            block: QUANTILE_DISC,
        };
        let (site, marked) = step.open(vec![signature], &[sql], log);
        let value = format!("quantile_disc({}, {fraction})", marked[0]);
        let result = match self.nullable {
            true => value,
            false => format!("coalesce({value}, CAST(0 AS {target}))"),
        };
        Some(closed(site, &result, log))
    }
}
