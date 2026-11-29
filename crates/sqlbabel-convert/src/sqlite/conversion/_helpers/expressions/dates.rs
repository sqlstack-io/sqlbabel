//! SQLite's date and time functions to DuckDB.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::support::scope::Site;
use crate::sqlite::conversion::_helpers::support::tree::refused_function;
use crate::sqlite::conversion::models::Emitted;

/// `date_call`: a date and time function call.
pub(crate) fn date_call(
    name: &str,
    _args: &[Emitted],
    _site: Site<'_>,
) -> Result<Emitted, Refusal> {
    Err(refused_function(
        name,
        "no rule converts this function yet".to_owned(),
    ))
}
