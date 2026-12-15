//! `configured_options`: the built-in defaults with the user's `[allow]` and Python runtime.

use crate::snowflake::analysis::main::confirm_assumption::confirm_assumption;
use crate::snowflake::analysis::models::ConversionChoices;
use crate::snowflake::conversion::models::{ConversionBudget, ConversionOptions};
use crate::snowflake::session::main::builtin_conversion_options::builtin_conversion_options;
use sqlbabel_policy::config::main::expand_allow::expand_allow;
use sqlbabel_policy::policy::constants::PROJECT_UDF;
use sqlbabel_policy::policy::main::evidence_policy::evidence_policy;

/// The defaults with the user's `[allow]` and Python runtime; under strict, only its refusals.
pub fn configured_options(choices: &ConversionChoices) -> ConversionOptions {
    let evidence = evidence_policy();
    let mut options = builtin_conversion_options(choices.strict);
    options.max_call_depth = choices.max_call_depth;
    if let Some(budget) = evidence.conversion_budget {
        options.budget = ConversionBudget {
            milliseconds: budget.milliseconds,
            size_ratio: budget.size_ratio,
            minimum_bytes: budget.minimum_bytes,
        };
    }
    if choices.strict {
        choices
            .allow
            .iter()
            .filter(|(_, allowed)| !**allowed)
            .for_each(|(id, _)| {
                options.divergences.remove(id);
            });
        return options;
    }
    let allow = expand_allow(choices.allow.clone(), evidence);
    for (id, allowed) in &allow {
        options = match allowed {
            true => confirm_assumption(options, evidence, id),
            false => {
                options.divergences.remove(id);
                options
            }
        };
    }
    match choices.python_runtime {
        true => confirm_assumption(options, evidence, PROJECT_UDF),
        false => options,
    }
}
