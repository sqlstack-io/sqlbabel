//! `guard_outcome`: what one run of a guard row gave, as a step proof records it.

use std::collections::BTreeMap;

use crate::steps::models::GuardOutcome;

/// The outcome of a guard row whose run gave `result`, its one value or its error's text: the value, or the guard of `guards` whose message comes first in the error, if any; an engine that quotes the failing expression after its message holds the other guards' messages too.
pub fn guard_outcome(
    result: Result<Option<String>, &str>,
    guards: &BTreeMap<String, String>,
) -> GuardOutcome {
    match result {
        Ok(value) => GuardOutcome::Value(value),
        Err(error) => {
            // ClickHouse quotes the expression even when an unrelated engine error raised.
            let error = error
                .split_once(": while executing ")
                .map_or(error, |(message, _)| message);
            let mut first: Option<(usize, &String)> = None;
            for (name, message) in guards {
                let Some(at) = error.find(message.as_str()) else {
                    continue;
                };
                if first.is_none_or(|(earliest, _)| at < earliest) {
                    first = Some((at, name));
                }
            }
            GuardOutcome::Raised(first.map(|(_, name)| name.clone()))
        }
    }
}
