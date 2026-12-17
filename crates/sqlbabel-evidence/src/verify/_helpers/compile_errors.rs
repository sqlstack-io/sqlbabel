//! Recorded compile-class errors, which a case must declare so the recorder's pre-check lets it run.

use crate::cases::models::LoadedCase;
use crate::constants::COMPILE_ERROR_SQLSTATE_CLASSES;
use crate::dialects::main::evidence_profile::evidence_profile;
use crate::results::models::RecordedFailure;

/// Why `recorded` fails `case`: a compile-class error the case neither declares nor gets from setup.
pub(crate) fn undeclared_compile_error(
    case: &LoadedCase,
    recorded: Option<&RecordedFailure>,
) -> Option<String> {
    let sqlstate = recorded?.sqlstate.as_deref()?;
    (compile_class(sqlstate) && !case.compile_error && case.setup_sql.is_empty() && case.setup.is_empty()).then(|| {
        format!(
            "the recording is a compile-class Snowflake error (SQLSTATE {sqlstate}), which the case \
             must declare with compile_error = true"
        )
    })
}

/// A declared rejection must identify a compile failure, not just an error from the warehouse.
pub(crate) fn rejected_at_compile_time(
    case: &LoadedCase,
    recorded: Option<&RecordedFailure>,
    reasons: &[String],
) -> bool {
    case.compile_error
        && recorded.is_some_and(|recorded| match recorded.sqlstate.as_deref() {
            Some(sqlstate) => {
                compile_class(sqlstate)
                    || evidence_profile(case.source_dialect)
                        .is_ok_and(|profile| profile.compile_failure(recorded))
            }
            None => evidence_profile(case.source_dialect).is_ok_and(|profile| {
                recorded
                    .message
                    .as_deref()
                    .and_then(|message| profile.compile_rejection(message))
                    .is_some_and(|message| {
                        reasons
                            .iter()
                            .any(|reason| reason.ends_with(&format!(": {message}")))
                    })
            }),
        })
}

fn compile_class(sqlstate: &str) -> bool {
    COMPILE_ERROR_SQLSTATE_CLASSES
        .iter()
        .any(|class| sqlstate.starts_with(class))
}
