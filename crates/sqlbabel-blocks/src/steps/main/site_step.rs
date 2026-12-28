//! `site_step`: the step a site computes, as a conversion lists it.

use crate::steps::constants::CLICKHOUSE_ARRAY_ID;
use crate::steps::main::site_types::site_types;
use crate::steps::models::StepSite;

/// The step `site` computes, with its operands' concrete types when the step is typed, as `snowflake.divide(number(8,2),number(10,0))`: a route credits it only where the writer proved that type class.
pub fn site_step(site: &StepSite) -> String {
    let families: Vec<String> = site.operands.iter().map(|o| o.family.clone()).collect();
    match site.step != CLICKHOUSE_ARRAY_ID && site_types(&families).is_empty() {
        true => site.step.clone(),
        false => format!("{}({})", site.step, families.join(",")),
    }
}
