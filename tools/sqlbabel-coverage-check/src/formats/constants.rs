//! Syntax-coverage paths, closed vocabularies and id shapes.

/// The coverage root, relative to the repository.
pub const COVERAGE_ROOT: &str = "coverage/syntax";
/// Pinned documentation pages.
pub const SOURCES_FILE: &str = "sources.toml";
/// The documentation indexes the pages were read from.
pub const INDEXES_FILE: &str = "indexes.toml";
/// Renamed form ids; optional until the first rename.
pub const ALIASES_FILE: &str = "aliases.toml";
/// One TOML file per family.
pub const CATALOGUE_DIR: &str = "catalogue";
/// One TOML file per family.
pub const OBLIGATIONS_DIR: &str = "obligations";
/// One JSON Lines file per family.
pub const CASES_DIR: &str = "cases";
/// Optional JSON Lines files of reject rows that judge orphaned refusals and cite no obligation.
pub const ADOPTED_DIR: &str = "adopted";
/// Normalized receipts in JSON Lines files.
pub const RECEIPTS_DIR: &str = "receipts";
/// Review records in TOML files; optional until the first review.
pub const REVIEWS_DIR: &str = "reviews";
/// Obligations Snowflake answers only with an internal error, one optional TOML file per family.
pub const UNOBSERVABLE_DIR: &str = "unobservable";
/// The catalogue's case marks, one optional JSON Lines file per family.
pub const MARKS_DIR: &str = "marks";
/// A case that follows its documentation against Snowflake's syntax error.
pub const MARK_DOCUMENTED: &str = "documented";
/// Every mark a case can carry.
pub const MARKS: [&str; 3] = [MARK_DOCUMENTED, "settled accept", "settled reject"];
/// Receipted cases the parser contradicts today, by form; optional while there are none.
pub const DISAGREEMENTS_FILE: &str = "receipt-disagreements.toml";
/// Hand-added limits, suppressions and grammar readings; the checker loads the readings.
pub const LIMITS_FILE: &str = "limits.toml";
/// Every family, each with a catalogue, an obligation and a case file.
pub const FAMILIES: [&str; 10] = [
    "query",
    "dml",
    "ddl",
    "transaction_session",
    "security_admin",
    "utility",
    "scripting",
    "functions",
    "expressions",
    "classes",
];
/// `sf`, the family and the page slug.
pub const FORM_ID_MIN_PARTS: usize = 3;
/// Every form id starts with this.
pub const FORM_PREFIX: &str = "sf";
/// Every source id starts with this.
pub const SOURCE_PREFIX: &str = "doc";
/// Separates a definition's source from its name.
pub const DEFINITION_SEPARATOR: &str = "::";
/// Joins a form's productions before hashing.
pub const GRAMMAR_JOIN: &str = " || ";
/// A prose form's grammar hash is this followed by its heading.
pub const PROSE_HASH_PREFIX: &str = "prose:";
/// The obligation marker and its digits, as in `o001`.
pub const OBLIGATION_MARKER: char = 'o';
pub const OBLIGATION_DIGITS: usize = 3;
/// The obligation number never used.
pub const OBLIGATION_ZERO: &str = "000";
/// Members of an interaction obligation.
pub const INTERACTION_MEMBERS: usize = 2;
/// The format every receipt declares.
pub const RECEIPT_FORMAT: &str = "sqlquack-syntax-receipt/1";
/// The receipt format of engines other than Snowflake: engine fields instead of the warehouse.
pub const RECEIPT_FORMAT_ENGINE: &str = "sqlquack-syntax-receipt/2";
/// The published receipt format of every dialect: `/1` or `/2` without the run's identifiers.
pub const RECEIPT_FORMAT_PUBLIC: &str = "sqlquack-syntax-receipt/3";
/// Published receipt lines withdrawn later, one `{"receipt_sha256", "reason"}` per line.
pub const WITHDRAWN_FILE: &str = "withdrawn.jsonl";
/// Receipt statements that are no case's SQL, one `{"sql_sha256", "sql"}` per line.
pub const INPUTS_FILE: &str = "inputs.jsonl";
/// A root's dialect settings; a root without one is the Snowflake root.
pub const DIALECT_FILE: &str = "dialect.toml";
/// The format a dialect file declares.
pub const DIALECT_FORMAT: &str = "sqlbabel-syntax-dialect/1";
/// The dialect of a root without a dialect file.
pub const SNOWFLAKE_DIALECT: &str = "snowflake";
/// The message of the ClickHouse parser's depth checks, which fail a parse rather than reject it.
pub const CLICKHOUSE_DEPTH_EXCEEDED: &str = "Maximum parse depth exceeded";
/// The parser crate a root's reviews bind to unless its dialect file names another.
pub const SNOWFLAKE_PARSER_PATH: &str = "crates/sqlbabel-syntax";
/// The SQLBuild purposes a focus entry may name (A parsing … H the custom-rule API).
pub const FOCUS_USES: [&str; 8] = ["A", "B", "C", "D", "E", "F", "G", "H"];
/// The length of a SQLSTATE-style engine code.
pub const ENGINE_CODE_LENGTH: usize = 5;
/// Hex characters in a Git commit id.
pub const GIT_COMMIT_LENGTH: usize = 40;
/// The format every coverage snapshot, `baseline.json` included, declares.
pub const SNAPSHOT_FORMAT: &str = "sqlbabel-syntax-coverage-snapshot/1";
/// The committed baseline the CI gate diffs against, relative to the coverage root.
pub const BASELINE_FILE: &str = "baseline.json";
/// The run-report list of receipt lines the importer withdrew, each by `receipt_sha256`.
pub const REPORT_WITHDRAWN: &str = "withdrawn";
/// The run-report list of statements the importer read, each with `sql` and `sql_sha256`.
pub const REPORT_INPUTS: &str = "inputs";
/// The field of a withdrawn entry naming the receipt line's SHA-256.
pub const REPORT_RECEIPT_SHA256: &str = "receipt_sha256";
/// The importer's run report beside each receipts file.
pub const RECEIPT_REPORT_SUFFIX: &str = ".report.json";
/// The longest case id.
pub const CASE_ID_LIMIT: usize = 200;
/// Every second-precision timestamp has this shape, each `0` standing for any digit.
pub const UTC_SHAPE: &str = "0000-00-00T00:00:00Z";
/// The byte in `UTC_SHAPE` standing for any digit.
pub const DIGIT_PLACEHOLDER: u8 = b'0';
/// The UTC offsets an RFC 3339 receipt timestamp may end with.
pub const UTC_SUFFIXES: [&str; 2] = ["+00:00", "Z"];
/// Hex characters in a SHA-256 digest.
pub const SHA256_LENGTH: usize = 64;
/// Hex characters in a Git tree id.
pub const GIT_TREE_LENGTH: usize = 40;
/// The only URL scheme a source may use.
pub const HTTPS: &str = "https://";
/// Text that would identify an account, host or person; never allowed in a receipt.
pub const RECEIPT_FORBIDDEN_TEXT: [&str; 3] = ["@", "snowflakecomputing", "://"];
/// The lengths of a query id's hyphen-joined hex groups, which a published receipt never holds.
pub const QUERY_ID_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];
/// What an importer writes in place of a URL or stage location a message echoes.
pub const REDACTED_LOCATION: &str = "<location>";

/// What precedes the line number in a DCM inner error, as in `syntax error line 1 at position 61`.
pub const DCM_LINE: &str = "line ";

/// What separates an inner error's line from its position.
pub const DCM_POSITION: &str = " at position ";

/// Snowflake's errno for a syntax error; with a parse position it is a refusal by the parser.
pub const SYNTAX_ERRNO: i64 = 1003;

/// How many case ids a release line of the summary names before it gives only the rest's count.
pub const RELEASE_NAMED_CASES: usize = 20;
