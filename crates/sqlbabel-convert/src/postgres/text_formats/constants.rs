//! PostgreSQL's text formats: the patterns `to_char`, `to_date`, `to_timestamp` and `to_number` read, how numeric input text and json and jsonb text read and write, jsonpath steps, and the JSON functions that build records.

/// PostgreSQL's numeric input, case aside, between blanks: `NaN`; or a sign, then an infinity, a hexadecimal, octal or binary integer, or decimal digits with a point and an exponent, digits grouped by single underscores. Its groups name each part; text it does not match leaves every group empty.
pub(crate) const NUMERIC_TEXT: &str = r"(?i)^[ \t\n\x0B\f\r]*(?:(nan)|([+-]?)(?:(inf|infinity)|0x((?:_?[0-9a-f])+)|0o((?:_?[0-7])+)|0b((?:_?[01])+)|([0-9]+(?:_[0-9]+)*)?(?:\.([0-9]+(?:_[0-9]+)*)?)?(?:e([+-]?[0-9]+(?:_[0-9]+)*))?))[ \t\n\x0B\f\r]*$";
/// The start of decimal numeric text up to its exponent's digits, which PostgreSQL reads before any text after them: an exponent past its limit overflows even where the text goes on to be malformed.
pub(crate) const NUMERIC_EXPONENT_PREFIX: &str = r"(?i)^[ \t\n\x0B\f\r]*[+-]?(?:[0-9]+(?:_[0-9]+)*(?:\.(?:[0-9]+(?:_[0-9]+)*)?)?|\.[0-9]+(?:_[0-9]+)*)e[+-]?([0-9]+(?:_[0-9]+)*)";
/// The names of `NUMERIC_TEXT`'s groups, in order.
pub(crate) const NUMERIC_TEXT_GROUPS: &str =
    "['nan', 'sign', 'inf', 'hex', 'oct', 'bin', 'int', 'frac', 'exp']";
/// The digits after the point of the decimal unconstrained numeric text is read as, and the digits before it.
pub(crate) const NUMERIC_TEXT_SCALE: usize = 18;
pub(crate) const NUMERIC_TEXT_WHOLE: usize = 20;
/// PostgreSQL's largest exponent of numeric text, past which it raises an overflow, and the decimal places of the most and least significant digit its numeric holds.
pub(crate) const NUMERIC_EXPONENT_LIMIT: i64 = 1_073_741_823;
pub(crate) const NUMERIC_TOP_PLACE: i64 = 131_072;
/// The most digits after the point PostgreSQL's numeric holds.
pub(crate) const NUMERIC_SCALE_LIMIT: i64 = 16_383;
/// The divergence unconstrained numeric text relies on: a value no DuckDB DECIMAL(38,18) holds exactly, which the converted SQL raises for.
pub(crate) const NUMERIC_TEXT_DIVERGENCE: &str = "numeric_text";
/// The construct whose guard raises for it.
pub(crate) const NUMERIC_TEXT_CONSTRUCT: &str = "cast:DECIMAL";
/// What the guard says after its divergence's tag.
pub(crate) const NUMERIC_TEXT_RANGE_ERROR: &str = "PostgreSQL reads this text as NaN, an infinity or a numeric no DuckDB DECIMAL(38,18) holds exactly";
/// Writing a date, timestamp or integer by a literal `to_char` template, pattern by pattern, and reading text as a date, timestamp or number by a literal `to_date`, `to_timestamp` or `to_number` template.
pub(crate) const TEMPLATE_RULE: &str = "rule.postgres.template";
/// The functions that read a format template: `to_char` writes by one, the others read text by one.
pub(crate) const TEMPLATE_FUNCTIONS: &[&str] = &["to_char", "to_date", "to_number", "to_timestamp"];
/// PostgreSQL's number template patterns in the order of its keyword table, `NUM_keywords`, whose first match at a place is the pattern there; every one is matched so that one outside the subset is refused rather than read as text.
pub(crate) const NUMBER_PATTERNS: &[&str] = &[
    ",", ".", "0", "9", "B", "C", "D", "EEEE", "FM", "G", "L", "MI", "PL", "PR", "RN", "SG", "SP",
    "S", "TH", "V", "b", "c", "d", "eeee", "fm", "g", "l", "mi", "pl", "pr", "rn", "sg", "sp", "s",
    "th", "v",
];
/// The template functions that read text as a date or a timestamp.
pub(crate) const READER_FUNCTIONS: &[&str] = &["to_date", "to_timestamp"];
/// The template function that reads text as a number.
pub(crate) const TO_NUMBER_FUNCTION: &str = "to_number";
/// The one template function that writes a value by its template rather than reading text by one.
pub(crate) const TO_CHAR_FUNCTION: &str = "to_char";
/// PostgreSQL's datetime template patterns in the order of its keyword table, `DCH_keywords`, whose first match at a place is the pattern there; every one is matched so that one outside the subset is refused rather than read as text.
pub(crate) const DATETIME_PATTERNS: &[&str] = &[
    "A.D.", "A.M.", "AD", "AM", "B.C.", "BC", "CC", "DAY", "DDD", "DD", "DY", "Day", "Dy", "D",
    "FF1", "FF2", "FF3", "FF4", "FF5", "FF6", "FX", "HH24", "HH12", "HH", "IDDD", "ID", "IW",
    "IYYY", "IYY", "IY", "I", "J", "MI", "MM", "MONTH", "MON", "MS", "Month", "Mon", "OF", "P.M.",
    "PM", "Q", "RM", "SSSSS", "SSSS", "SS", "TZH", "TZM", "TZ", "US", "WW", "W", "Y,YYY", "YYYY",
    "YYY", "YY", "Y", "a.d.", "a.m.", "ad", "am", "b.c.", "bc", "cc", "day", "ddd", "dd", "dy",
    "d", "ff1", "ff2", "ff3", "ff4", "ff5", "ff6", "fx", "hh24", "hh12", "hh", "iddd", "id", "iw",
    "iyyy", "iyy", "iy", "i", "j", "mi", "mm", "month", "mon", "ms", "of", "p.m.", "pm", "q", "rm",
    "sssss", "ssss", "ss", "tzh", "tzm", "tz", "us", "ww", "w", "y,yyy", "yyyy", "yyy", "yy", "y",
];
/// The fill-mode prefix of a template pattern, which drops its padding.
pub(crate) const FILL_MODE_PREFIXES: &[&str] = &["FM", "fm"];
/// The ordinal suffixes of a numeric template pattern, and whether each writes capitals.
pub(crate) const ORDINAL_SUFFIXES: &[(&str, bool)] = &[("TH", true), ("th", false)];
/// The template prefixes no rule converts: `TM`, which writes names in the server's locale.
pub(crate) const UNSUPPORTED_AFFIXES: &[&str] = &["TM", "tm"];
/// The template patterns `to_date` and `to_timestamp` read, in capitals or in small letters, and the digits each reads when a digit follows it; their order is the order of the fields they set: year, month, day, hour, minute and second.
pub(crate) const READER_PATTERNS: &[(&str, usize)] = &[
    ("YYYY", 4),
    ("MM", 2),
    ("DD", 2),
    ("HH24", 2),
    ("MI", 2),
    ("SS", 2),
];
/// The regular expression class of a blank as PostgreSQL's `isspace` reads one in the C locale.
pub(crate) const BLANK_CLASS: &str = "[[:space:]]";
/// The regular expression class of a blank or a separator, which a template's separator or blank matches outside FX mode.
pub(crate) const SEPARATOR_CLASS: &str = "[[:space:][:punct:]]";
/// The error text read by a template raises where PostgreSQL rejects a field: text that is no number where one is read, too short for a field read to its width, a field read twice with two values, or a value out of its field's range.
pub(crate) const TEMPLATE_FIELD_ERROR: &str =
    "invalid date field format: PostgreSQL rejects this text's fields by the template";
/// The `printf` conversion of a month or day name PostgreSQL pads to nine characters.
pub(crate) const NAME_WIDTH: &str = "%-9s";
/// The JSON functions returning `record`, whose row type PostgreSQL determines only from a column definition list in FROM, so it rejects them anywhere else.
pub(crate) const RECORD_FUNCTIONS: &[&str] = &[
    "json_to_record",
    "json_to_recordset",
    "jsonb_to_record",
    "jsonb_to_recordset",
];
/// How a jsonpath step reads in the DuckDB list of its steps: a key after `K`, `[*]`, `.*`, and a subscript after `I`.
pub(crate) const JSONPATH_KEY: &str = "K";
pub(crate) const JSONPATH_ALL: &str = "A";
pub(crate) const JSONPATH_VALUES: &str = "W";
pub(crate) const JSONPATH_INDEX: &str = "I";
/// What `jsonb_path_match` raises unless the path selects one boolean or null (SQLSTATE 22038).
pub(crate) const SINGLE_BOOLEAN_ERROR: &str = "single boolean result is expected";
/// The JSON functions filling the row type of their first argument, which PostgreSQL rejects for a first argument of any other type.
pub(crate) const POPULATE_FUNCTIONS: &[&str] = &[
    "json_populate_record",
    "jsonb_populate_record",
    "json_populate_recordset",
    "jsonb_populate_recordset",
    "jsonb_populate_record_valid",
];
/// The deepest nesting a JSON literal is read to at convert time; a deeper one is refused.
pub(crate) const JSON_MAX_DEPTH: usize = 64;
/// The most digits an integer in JSON has where DuckDB's JSON functions keep it as written.
pub(crate) const JSON_MAX_DIGITS: usize = 18;
/// A JSON string, which the run-time guards blank out before they look between tokens.
pub(crate) const JSON_STRING: &str = r#""(?:[^"\\]|\\.)*""#;
/// A `\u` escape of a UTF-16 surrogate, which DuckDB's JSON reader rejects unless paired.
pub(crate) const JSON_SURROGATE: &str = r"(?i)\\ud[89a-f]";
/// Between a JSON text's strings: what DuckDB's reader accepts and PostgreSQL's rejects, a comma before a closing bracket and NaN or Infinity.
pub(crate) const JSON_LENIENT: &str = "(?i),[ \\t\\n\\r]*[]}]|nan|inf";
/// Between a jsonb text's strings: what DuckDB's JSON does not hold as PostgreSQL's jsonb does: a fraction or exponent, an integer of 19 digits or more, a second key, whose order and repeats jsonb rewrites, and the numbers PostgreSQL rejects.
pub(crate) const JSONB_UNHELD_TOKENS: &str = "(?i)[.]|[0-9]e|[0-9]{19}|:.*:|nan|inf";
/// Between a json text's strings: the numbers DuckDB's `json()` writes otherwise than as written, a fraction or exponent, `-0` and an integer of 19 digits or more.
pub(crate) const JSON_REWRITTEN_TOKENS: &str = "(?i)[0-9][.e]|-0|[0-9]{19}";
/// A `\u` escape, which DuckDB's `json()` may write otherwise than PostgreSQL's json functions.
pub(crate) const JSON_UNICODE_ESCAPE: &str = r"\\u";
/// In a jsonb text: the escapes PostgreSQL's jsonb writes otherwise than as written, `\u0000`, which it rejects, and a control's escape in capitals.
pub(crate) const JSONB_UNHELD_ESCAPES: &str = r"\\u0000|\\u00[01][A-F]";
/// The controls whose `\u` escapes DuckDB spells in capitals and PostgreSQL in small letters.
pub(crate) const JSON_CONTROLS: &str = r"[\x0B\x0E\x0F\x1A-\x1F]";
/// A path step PostgreSQL reads as an array index, as `strtol` reads it.
pub(crate) const JSON_INDEX_STEP: &str = r"^[ \t\n\r\x0B\f]*([+-]?[0-9]+)$";
/// A member whose value is JSON null and a comma follows, or else a whole string, so a global scan never starts inside one; replaced by the string alone.
pub(crate) const NULL_MEMBER: &str = r#""(?:[^"\\]|\\.)*":null,|("(?:[^"\\]|\\.)*")"#;
/// An object's last member whose value is JSON null, with the comma before it, and the `}` after it, or else a whole string; replaced by the `}` or the string.
pub(crate) const LAST_NULL_MEMBER: &str = r#",?"(?:[^"\\]|\\.)*":null(})|("(?:[^"\\]|\\.)*")"#;
/// An empty object or array on a line of DuckDB's pretty JSON, after the line's indent and text: PostgreSQL's `jsonb_pretty` breaks it over two lines.
pub(crate) const EMPTY_CONTAINER: &str =
    r#"(^|\n)( *)((?:[^"\n{\[]|"(?:[^"\\]|\\.)*")*)([{\[])([}\]])"#;
/// Between JSON tokens outside strings, the `,` and `:` after which PostgreSQL's jsonb text puts a space.
pub(crate) const JSON_RESPACE: &str = r#"((?:"(?:[^"\\]|\\.)*"|[^",:])*)([,:])"#;
/// The error a JSON literal PostgreSQL rejects raises, read as malformed JSON.
pub(crate) const JSON_TEXT_ERROR: &str = "Malformed JSON: invalid input syntax for type json";
/// The error of JSON text DuckDB's reading does not match PostgreSQL's in, such as text with spaces between tokens.
pub(crate) const UNREAD_JSON_ERROR: &str = "no rule reads this text as PostgreSQL reads JSON";
/// The error of text holding a control whose JSON escape DuckDB writes otherwise than PostgreSQL.
pub(crate) const UNREAD_JSON_TEXT_ERROR: &str =
    "no rule writes this text's controls as PostgreSQL's JSON escapes them";
/// The last month the readers' calendar, which counts each year from March so a leap day ends it, counts in the year before: February.
pub(crate) const LAST_MONTH_OF_PRIOR_YEAR: i64 = 2;
/// The months from March to December, the first months of a year the readers' calendar counts from March.
pub(crate) const MONTHS_FROM_MARCH: i64 = 10;
/// The template reader that reads text as a timestamp with time zone; the other, `to_date`, reads a date.
pub(crate) const TO_TIMESTAMP_FUNCTION: &str = "to_timestamp";
/// The function that writes a record as a JSON object, whose second argument asks for pretty printing.
pub(crate) const ROW_TO_JSON_FUNCTION: &str = "row_to_json";
/// The populate function that answers whether every field of its object reads, rather than the record.
pub(crate) const POPULATE_VALID_FUNCTION: &str = "jsonb_populate_record_valid";
/// The jsonb edit that reads a fifth argument, what to do with a NULL value.
pub(crate) const SET_LAX_FUNCTION: &str = "jsonb_set_lax";
/// The SQL/JSON function that alone takes a wrapper clause.
pub(crate) const JSON_QUERY_KIND: &str = "JSON_QUERY";
