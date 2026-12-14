//! Recorded compile-class errors, which a case must declare so the recorder's pre-check lets it run.

use crate::cases::models::LoadedCase;
use crate::constants::COMPILE_ERROR_SQLSTATE_CLASSES;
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

/// Whether `recorded` shows the source refusing to compile `case`'s statement, as the case declares: an error of a compile class, or one naming no SQLSTATE whose message, without the position Databricks appends, one of the conversion's refusal `reasons` quotes whole, as the converter's own reason for that rejection.
pub(crate) fn rejected_at_compile_time(
    case: &LoadedCase,
    recorded: Option<&RecordedFailure>,
    reasons: &[String],
) -> bool {
    case.compile_error
        && recorded.is_some_and(|recorded| match recorded.sqlstate.as_deref() {
            Some(sqlstate) => compile_class(sqlstate),
            None => recorded
                .message
                .as_deref()
                .and_then(unpositioned)
                .is_some_and(|message| {
                    reasons
                        .iter()
                        .any(|reason| reason.ends_with(&format!(": {message}")))
                }),
        })
}

/// `message` without the `; line N pos M` Databricks appends to an error naming no class; `None` for a message without one or with nothing before it.
fn unpositioned(message: &str) -> Option<&str> {
    let (text, position) = message.rsplit_once("; line ")?;
    let (line, column) = position.split_once(" pos ")?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    (!text.is_empty() && digits(line) && digits(column)).then_some(text)
}

fn compile_class(sqlstate: &str) -> bool {
    COMPILE_ERROR_SQLSTATE_CLASSES
        .iter()
        .any(|class| sqlstate.starts_with(class))
}
