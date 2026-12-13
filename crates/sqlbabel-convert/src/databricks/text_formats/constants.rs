//! The patterns Databricks's JSON, CSV, XML and Avro text is read and written by.

/// The most digits of a whole number Databricks's JSON schema inference names as a DECIMAL.
pub(crate) const JSON_DECIMAL_DIGITS: usize = 38;
/// Text of only the whitespace Jackson skips, which no JSON reader reads as a value.
pub(crate) const JSON_BLANK: &str = r"[ \t\n\r]*";
/// A JSON number Databricks reads as an integer field: a whole number with no exponent or fraction.
pub(crate) const JSON_WHOLE_NUMBER: &str = r"-?[0-9]+";
/// A character whose JSON escape no recording shows Databricks writing: NUL, DEL, and the control characters Jackson writes as `\b`, `\f` or `\r` or whose `\u00XX` escape holds a hex letter, whose case no recording shows. Tab, line feed and the rest, written `\u0001` and so on, DuckDB's `to_json` writes as Jackson does.
pub(crate) const JSON_UNWRITTEN: &str = r"[\x00\x08\x0b-\x0f\x1a-\x1f\x7f]";
/// Compact JSON Jackson may write otherwise than DuckDB: a number with a fraction or exponent, or an escape.
pub(crate) const JSON_RESPELLED_TEXT: &str = r"[0-9][.eE]|\\";
/// A number DuckDB's JSON spells otherwise than its text: a fraction ending in zero, or an exponent.
pub(crate) const JSON_RESPELLED_NUMBER: &str = r"[0-9]\.[0-9]*0([^0-9]|$)|[0-9][eE]";
/// A JSON number as strict JSON writes it, which Databricks reads.
pub(crate) const JSON_STRICT_NUMBER: &str = r"-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?";
/// A JSON token: a string, its text in the first group, or a number, its text in the second.
pub(crate) const JSON_TOKEN: &str = r#""((?:[^"\\]|\\.)*)"|(-?[0-9][0-9.eE+-]*)"#;
/// Text holding the character that marks a number's text in JSON read as strings, raw or escaped.
pub(crate) const JSON_NUMBER_MARK: &str = r"\x01|\\u0001";
/// The whole digits of a BIGINT that Databricks widens with a DECIMAL.
pub(crate) const VARIANT_BIGINT_DIGITS: usize = 20;
/// A decimal as DuckDB writes a double whose text it is exactly: up to nine whole digits, not zero, and one to five fraction digits ending in no zero.
pub(crate) const VARIANT_PLAIN_DECIMAL: &str = r"-?[1-9][0-9]{0,8}\.[0-9]{0,4}[1-9]";
/// Text that may hold a number with an exponent, which DuckDB's JSON writes without it.
pub(crate) const JSON_EXPONENT_TEXT: &str = "[0-9][eE]";
/// A date FROM_JSON and FROM_CSV read as the recordings show: a four-digit year from 0001, and a month and day of one or two digits.
pub(crate) const TEXT_LENIENT_DATE: &str =
    r"([1-9][0-9]{3}|0[1-9][0-9]{2}|00[1-9][0-9]|000[1-9])-[0-9]{1,2}-[0-9]{1,2}";
/// A timestamp FROM_JSON and FROM_CSV read in the session's zone as the recordings show: a date from year 0001 and a time with an hour below 24, joined by `T` or a space, with up to six fractional digits and no zone.
pub(crate) const TEXT_LOCAL_TIMESTAMP: &str = r"([1-9][0-9]{3}|0[1-9][0-9]{2}|00[1-9][0-9]|000[1-9])-[0-9]{2}-[0-9]{2}[T ]([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\.[0-9]{1,6})?";
/// A field name Databricks writes in a schema without backquotes.
pub(crate) const SCHEMA_PLAIN_NAME: &str = "[A-Za-z_][A-Za-z0-9_]*";
/// A quote or backslash in a JSON object's key, which DuckDB's JSON path cannot name as written.
pub(crate) const JSON_KEY_QUOTED: &str = r#"["\\]"#;
/// A CSV field Databricks reads and writes as it is: no delimiter, quote, backslash, line break or whitespace at either end, and not empty.
pub(crate) const CSV_PLAIN_FIELD: &str = r#"[^,"\\\r\n \t]([^,"\\\r\n]*[^,"\\\r\n \t])?"#;
/// One CSV field as the recordings show Databricks splitting a line: double-quoted without a quote, backslash or line break inside, or unquoted without a delimiter, quote, backslash or line break.
pub(crate) const CSV_FIELD: &str = r#""[^"\\\r\n]*"|[^,"\\\r\n]*"#;
/// The FROM_CSV option naming the character between fields, a comma without it. The CSV patterns here are written for a comma; FROM_CSV puts the option's character in its place.
pub(crate) const CSV_SEPARATOR_OPTION: &str = "sep";
/// A CSV line of fields as `CSV_FIELD` reads them, separated by commas.
pub(crate) const CSV_LINE: &str = r#"("[^"\\\r\n]*"|[^,"\\\r\n]*)(,("[^"\\\r\n]*"|[^,"\\\r\n]*))*"#;
/// A CSV field Databricks writes as it is: no delimiter, quote, backslash or line break, and no character up to U+0020 at either end, all of which univocity trims as whitespace.
pub(crate) const CSV_WRITTEN_FIELD: &str = r#"[^,"\\\x00-\x20]([^,"\\\r\n]*[^,"\\\x00-\x20])?"#;
/// A CSV field Databricks writes double-quoted, a backslash before each quote: no backslash or carriage return, and no character up to U+0020 at either end.
pub(crate) const CSV_QUOTED_FIELD: &str = r#"[^\\\x00-\x20]([^\\\r]*[^\\\x00-\x20])?"#;
/// The start of a CSV line's first field that univocity quotes as its comment character `#`, after any characters it trims.
pub(crate) const CSV_COMMENT_START: &str = r"^[\x00-\x20]*#";
/// The text inside a quoted CSV field that Databricks reads as it is: not empty, and no blank at either end.
pub(crate) const CSV_QUOTED_TEXT: &str = r#"[^"\\\r\n \t]([^"\\\r\n]*[^"\\\r\n \t])?"#;
/// A CSV number Databricks reads into DOUBLE as the recordings show: a whole number or a plain decimal.
pub(crate) const CSV_PLAIN_NUMBER: &str = r"-?[0-9]+(\.[0-9]+)?";
/// An integer CSV field Databricks reads as NULL alone: ASCII text with no digit, quote or apostrophe, or a whole number with blanks at an edge. Java also reads other scripts' digits, so any other text raises.
pub(crate) const CSV_UNREAD_INTEGER: &str =
    r#"[\t !#-&(-/:-~]+|[ \t]+-?[0-9]+[ \t]*|[ \t]*-?[0-9]+[ \t]+"#;
/// The text Databricks's CSV inference reads as a DOUBLE NaN.
pub(crate) const CSV_NAN: &str = "NaN";
/// The element Databricks's XML writer wraps a row in.
pub(crate) const XML_ROW: &str = "ROW";
/// The indentation of a field inside an XML row.
pub(crate) const XML_INDENT: &str = "    ";
/// A character XML escapes, a control character, or a noncharacter Woodstox writes as a character reference, none of which a recording shows Databricks writing.
pub(crate) const XML_ESCAPED: &str = r#"[<>&\x27"\x00-\x1f\x7f\x{80}-\x{9f}\x{fffe}\x{ffff}]"#;
/// Element text Databricks's XML writer, Woodstox, escapes in ways no recording shows: a control character, a C1 control or noncharacter it writes as a character reference, and a `>` at the start of the text or after `]`, which it writes `&gt;`. A `>` anywhere else is written as it is.
pub(crate) const XML_UNWRITTEN_TEXT: &str = r"[\x00-\x1f\x7f\x{80}-\x{9f}\x{fffe}\x{ffff}]|^>|\]>";
/// The prefix of a struct field Databricks's XML writer writes as an attribute of its element.
pub(crate) const XML_ATTRIBUTE_PREFIX: &str = "_";
/// The struct field Databricks's XML writer writes as its element's text, which no recording shows.
pub(crate) const XML_VALUE_TAG: &str = "_VALUE";
/// The TO_XML option naming the row's element.
pub(crate) const XML_ROW_TAG_OPTION: &str = "rowTag";
/// Text whose first character, after whitespace, can open a JSON value.
pub(crate) const JSON_STARTABLE: &str = r#"^\s*[\[{"0-9tfn-]"#;
/// Text that is one number token touching other characters, which Databricks reads as no JSON value.
pub(crate) const JSON_RUN_ON_NUMBER: &str = r"\s*[-0-9]\S*\s*";
/// Text that starts, after whitespace, with what only a lenient JSON reader reads: a single quote, a plus sign, or NaN or infinity, signed or not.
pub(crate) const JSON_LENIENT_START: &str = r"^\s*(\x27|\+|-?(NaN|INF|Infinity))";
/// Text that opens a string and never closes it.
pub(crate) const JSON_UNCLOSED_STRING: &str = r#"\s*"([^"\\]|\\.)*"#;
/// Text that starts with the letter of a JSON word: true, false or null.
pub(crate) const JSON_WORD_START: &str = r"^\s*[tfn]";
/// Text that starts with a whole JSON word, which Databricks reads before what follows.
pub(crate) const JSON_WHOLE_WORD: &str = r"^\s*(true|false|null)([^A-Za-z0-9_$]|$)";
/// The Avro record type, which Databricks names as a struct.
pub(crate) const AVRO_RECORD: &str = "record";
/// The Avro array type, which Databricks names as an array.
pub(crate) const AVRO_ARRAY: &str = "array";
/// The Avro map type, which Databricks names as a map from STRING.
pub(crate) const AVRO_MAP: &str = "map";
/// The Avro type that, in a union with one other type, makes a record field nullable.
pub(crate) const AVRO_NULL: &str = "null";
/// The Avro primitive types a recording shows Databricks naming, and the names it gives them.
pub(crate) const AVRO_PRIMITIVES: &[(&str, &str)] = &[
    ("int", "INT"),
    ("long", "BIGINT"),
    ("double", "DOUBLE"),
    ("boolean", "BOOLEAN"),
    ("string", "STRING"),
];
/// A JSON path Spark's path parser may accept: one starting with `$`, or with whitespace it skips.
pub(crate) const JSON_PATH_READ: &str = r"^[$ \t\n\x0B\f\r]";
/// JSON text whose first token, after the whitespace Jackson skips, cannot open an object: none, or a character that is no `{`, comment, byte order mark or control character.
pub(crate) const JSON_OBJECT_UNREAD: &str = r"(?s)[ \t\r\n]*([^{/#\x00-\x1f\x{FEFF} ].*)?";
/// JSON text whose first token cannot open an array, as [`JSON_OBJECT_UNREAD`] for `[`.
pub(crate) const JSON_ARRAY_UNREAD: &str = r"(?s)[ \t\r\n]*([^\[/#\x00-\x1f\x{FEFF} ].*)?";
/// What a CSV or XML conversion raises for a value no recording shows Databricks reading or writing.
pub(crate) const DOCUMENT_RECORDING_ERROR: &str =
    "no recording shows how Databricks reads or writes this CSV or XML value";
/// The DuckDB format of a timestamp as Spark's CSV and JSON writers write it, `yyyy-MM-dd'T'HH:mm:ss.SSS`, before its zone.
pub(crate) const JAVA_ISO_MILLIS: &str = "%Y-%m-%dT%H:%M:%S.%g";
/// The largest DECIMAL scale, six, whose Java BigDecimal text is never scientific, so DuckDB's text of it is Java's.
pub(crate) const JAVA_PLAIN_DECIMAL_SCALE: u8 = 6;
/// FROM_JSON, which reads JSON text into a struct of a literal schema.
pub(crate) const FROM_JSON_NAME: &str = "FROM_JSON";
/// TO_JSON, which writes a struct, array, map or VARIANT as JSON text.
pub(crate) const TO_JSON_NAME: &str = "TO_JSON";
/// SCHEMA_OF_JSON, the schema Databricks infers from JSON text.
pub(crate) const SCHEMA_OF_JSON_NAME: &str = "SCHEMA_OF_JSON";
/// FROM_CSV, which reads CSV text into a struct of a literal schema.
pub(crate) const FROM_CSV_NAME: &str = "FROM_CSV";
/// TO_CSV, which writes a struct as one CSV line.
pub(crate) const TO_CSV_NAME: &str = "TO_CSV";
/// SCHEMA_OF_CSV, the schema Databricks infers from a literal CSV line.
pub(crate) const SCHEMA_OF_CSV_NAME: &str = "SCHEMA_OF_CSV";
/// SCHEMA_OF_AVRO, the type Databricks names for a literal Avro schema.
pub(crate) const SCHEMA_OF_AVRO_NAME: &str = "SCHEMA_OF_AVRO";
/// TO_XML, which writes a struct or VARIANT as XML text.
pub(crate) const TO_XML_NAME: &str = "TO_XML";
