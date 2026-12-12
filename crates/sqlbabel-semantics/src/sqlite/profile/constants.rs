//! The values SQLite's profile and lineage rules read.

/// SQLite's name for the n-th column of a VALUES list, numbered from 1.
pub(crate) const SQLITE_VALUES_COLUMN: &str = "column";

/// LIKELIHOOD, whose second argument must be a floating-point literal no greater than `LIKELIHOOD_MOST`.
pub(crate) const LIKELIHOOD: &str = "likelihood";
/// The largest probability LIKELIHOOD takes.
pub(crate) const LIKELIHOOD_MOST: f64 = 1.0;

/// The code of the shared check that refuses a window name no WINDOW clause defines.
pub(crate) const UNKNOWN_WINDOW_CODE: &str = "E232";
/// How that check's unknown-window findings begin, for a call's window and a window's base alike.
pub(crate) const UNKNOWN_WINDOW: &str = "Unknown named window ";
/// The digits of an integer literal SQLite reads as 0 whatever its token: a single zero, written `0` or `0x0`.
pub(crate) const FALSE_DIGITS: &str = "0";
/// The digit an integer literal SQLite reads as 0 is written with alone, after any `0x`.
pub(crate) const ZERO_DIGIT: char = '0';
/// How SQLite's tokenizer starts a hexadecimal integer.
pub(crate) const HEX_PREFIXES: [&str; 2] = ["0x", "0X"];
