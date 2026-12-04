//! How the PostgreSQL recording tool writes its journals.

/// The client every PostgreSQL journal was recorded through.
pub const POSTGRES_CONNECTOR: &str = "libpq simple query protocol, text results";
/// What names the importer in the results it writes.
pub const IMPORTER: &str = "sqlbabel import-postgres";
/// The journal state of a statement that returned rows.
pub const SUCCEEDED: &str = "SUCCEEDED";
/// The journal state of a statement that raised an error.
pub const FAILED: &str = "FAILED";
/// The length of a SQLSTATE.
pub const SQLSTATE_LENGTH: usize = 5;
/// The length of a SQLSTATE's class.
pub const SQLSTATE_CLASS_LENGTH: usize = 2;
/// How the type text of a time or timestamp column starts, its precision in parentheses after the word when declared.
pub const CLOCK_TYPE_STARTS: &[&str] = &["timestamp", "time"];
/// The fractional-second digits PostgreSQL keeps when a time or timestamp declares none.
pub const MICROSECOND_DIGITS: u8 = 6;
/// The SQLSTATE classes a PostgreSQL case records beyond the shared ones: `2B`, dependent objects still exist, which a `DROP` of an object another one uses raises from the case's own objects alone.
pub const POSTGRES_RECORDABLE_SQLSTATE_CLASSES: &[&str] = &["2B"];
/// The SQLSTATEs a PostgreSQL case records outside the recordable classes: `23505`, a duplicate key, and `23502`, a NULL in a NOT NULL column, which the case's own rows and constraints alone raise and the profile reads as a constraint violation; the rest of class `23`, such as a foreign key's `23503`, stays no outcome; and `55006`, an object in use, which a statement altering, dropping or truncating a table the case's own open cursor reads raises, the rest of class `55` staying no outcome.
pub const POSTGRES_RECORDABLE_SQLSTATES: &[&str] = &["23505", "23502", "55006"];
