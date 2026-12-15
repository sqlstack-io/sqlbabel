/// Only an error raised by the statement itself is an observable SQL outcome.
pub(crate) enum QueryError {
    Engine(String),
    Export(String),
}
