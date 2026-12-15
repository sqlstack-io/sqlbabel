//! User configuration file identity.

/// A project's configuration file, beside its sources, functions and replacements.
pub const CONFIG_FILE_NAME: &str = "sqlbabel.toml";

/// The table naming known differences a project allows or refuses.
pub const ALLOW_TABLE: &str = "allow";

/// The default for differences that the caller has not named individually.
pub const ALLOW_ALL: &str = "all";
/// The command-line override, also named in conversion reports.
pub const ALLOW_DIFFERENCES_FLAG: &str = "--allow-differences";
