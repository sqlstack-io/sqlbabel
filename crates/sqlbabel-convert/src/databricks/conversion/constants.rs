//! The Databricks conversion rules and the functions they accept.

use sqlbabel_diagnostics::failures::models::{ErrorKind, FailureMode};

use crate::databricks::conversion::models::{
    DatabricksType, Element, InertValue, IntervalField, Signature,
};

/// A query block: its source, filter, grouping, ordering and limit.
pub const SELECT_RULE: &str = "rule.databricks.select";
/// The rule converting `UNION`, `INTERSECT` and `EXCEPT` of blocks giving the same types.
pub const SET_OPERATION_RULE: &str = "rule.databricks.set_operation";
/// The rule converting the joins of a block's relations: inner, outer, cross, semi and anti joins on a condition, by USING keys or natural.
pub const JOIN_RULE: &str = "rule.databricks.join";
/// The input rows, `VALUES ... AS input(...)`, read as a parenthesised DuckDB `VALUES` list.
pub const FIXTURE_RULE: &str = "rule.databricks.fixture";
/// A column reference.
pub const COLUMN_RULE: &str = "rule.databricks.column";
/// A literal number, string, boolean, date, timestamp or `NULL`.
pub const LITERAL_RULE: &str = "rule.databricks.literal";
/// A cast whose source and target types DuckDB converts the same way.
pub const CAST_RULE: &str = "rule.databricks.cast";
/// `+`, `-` and `*` on numbers, which raise on integer overflow in both engines.
pub const ARITHMETIC_RULE: &str = "rule.databricks.arithmetic";
/// `/`, `%` and `DIV` on numbers, raising on a zero divisor as Databricks does in ANSI mode.
pub const DIVISION_RULE: &str = "rule.databricks.division";
/// `=`, `<>`, `<`, `<=`, `>`, `>=` and `<=>` on values of one type family.
pub const COMPARISON_RULE: &str = "rule.databricks.comparison";
/// `AND`, `OR` and `NOT` on booleans.
pub const BOOLEAN_RULE: &str = "rule.databricks.boolean";
/// `IS [NOT] NULL`.
pub const NULL_TEST_RULE: &str = "rule.databricks.null_test";
/// `[NOT] BETWEEN` on values of one type family.
pub const BETWEEN_RULE: &str = "rule.databricks.between";
/// Why NOT of NOT IN a subquery refuses: NOT IN reads a NULL answer as FALSE, and no recording shows what a negation of it gives.
pub const IN_SUBQUERY_NEGATED: &str =
    "no rule converts NOT of NOT IN a subquery, which no recording shows";
/// The most fraction digits Java's DecimalFormat writes for an integer, as FORMAT_NUMBER does past them.
pub const JAVA_FRACTION_DIGITS: u32 = 340;
/// What FORMAT_NUMBER of a DECIMAL raises for more places than [`JAVA_FRACTION_DIGITS`], which no recording shows.
pub const FORMAT_NUMBER_PLACES_UNREAD: &str =
    "no recording shows FORMAT_NUMBER of a DECIMAL with more than 340 places";
/// `[NOT] IN` a list of values of one type family.
pub const IN_LIST_RULE: &str = "rule.databricks.in_list";
/// A searched `CASE` whose branches share one type.
pub const CASE_RULE: &str = "rule.databricks.case";
/// Text Databricks reads as BIGINT the way DuckDB does: a sign and at most 18 digits, between spaces.
pub const WHOLE_NUMBER_TEXT: &str = " *[+-]?[0-9]{1,18} *";
/// Number-like text Databricks rejects as malformed: a fraction, or more digits than a BIGINT holds.
pub const MALFORMED_NUMBER_TEXT: &str = r" *[+-]?([0-9]+\.[0-9]+|0*[1-9][0-9]{19,}) *";
/// A character no number Databricks reads holds, outside digits, signs, the point, whitespace and controls.
pub const NOT_NUMBER_CHARACTER: &str = r"[^0-9+\-.\s\pZ\pC]";
/// What a raise for text holding no number says after the text-not-a-number fragment.
pub const MALFORMED_NUMBER_ERROR: &str = "the text compared with an integer is not a number";
/// The error text compared with an integer raises when no rule shows how Databricks reads it.
pub const UNREAD_NUMBER_ERROR: &str =
    "the text compared with an integer is not one no rule reads as Databricks does";
/// `[NOT] LIKE`, `LIKE ANY` and `LIKE ALL`, a backslash escaping and raising on an escape Databricks rejects.
pub const LIKE_RULE: &str = "rule.databricks.like";
/// The patterns whose every backslash escapes `_`, `%` or a backslash, as an RE2 expression.
pub const LIKE_ESCAPES: &str = r"([^\\]|\\[_%\\])*";
/// The error a pattern Databricks rejects for its escapes raises in DuckDB.
pub const LIKE_ESCAPE_ERROR: &str = "the LIKE pattern has an escape Databricks rejects";
/// `[NOT] ILIKE`, its `ANY` and `ALL` forms: `LIKE` of both sides lowered, raising on a character whose case no rule folds.
pub const ILIKE_RULE: &str = "rule.databricks.ilike";
/// The node kind of `ILIKE`, the `LIKE` that lowers both sides.
pub const ILIKE_KIND: &str = "i_like";
/// The code points below U+0800 and in the emoji blocks that DuckDB's `lower` maps as Java 17's does, as an RE2 class body.
pub const LOWERED_CHARACTERS: &str = r"\x{0}-\x{12f}\x{131}-\x{377}\x{37a}-\x{37f}\x{384}-\x{38a}\x{38c}\x{38e}-\x{3a1}\x{3a4}-\x{52f}\x{531}-\x{556}\x{559}-\x{58a}\x{58d}-\x{58f}\x{591}-\x{5c7}\x{5d0}-\x{5ea}\x{5ef}-\x{5f4}\x{600}-\x{61c}\x{61e}-\x{70d}\x{70f}-\x{74a}\x{74d}-\x{7b1}\x{7c0}-\x{7fa}\x{7fd}-\x{7ff}\x{1f300}-\x{1f6d7}\x{1f6e0}-\x{1f6ec}\x{1f6f0}-\x{1f6fc}\x{1f700}-\x{1f773}\x{1f780}-\x{1f7d8}\x{1f7e0}-\x{1f7eb}\x{1f800}-\x{1f80b}\x{1f810}-\x{1f847}\x{1f850}-\x{1f859}\x{1f860}-\x{1f887}\x{1f890}-\x{1f8ad}\x{1f8b0}-\x{1f8b1}\x{1f900}-\x{1f978}\x{1f97a}-\x{1f9cb}\x{1f9cd}-\x{1fa53}\x{1fa60}-\x{1fa6d}\x{1fa70}-\x{1fa74}\x{1fa78}-\x{1fa7a}\x{1fa80}-\x{1fa86}\x{1fa90}-\x{1faa8}\x{1fab0}-\x{1fab6}\x{1fac0}-\x{1fac2}\x{1fad0}-\x{1fad6}";
/// The code points below U+0800 and in the emoji blocks that DuckDB's `upper` maps as Java 17's does, as an RE2 class body.
pub const UPPERED_CHARACTERS: &str = r"\x{0}-\x{de}\x{e0}-\x{148}\x{14a}-\x{1ef}\x{1f1}-\x{377}\x{37a}-\x{37f}\x{384}-\x{38a}\x{38c}\x{38e}-\x{38f}\x{391}-\x{3a1}\x{3a3}-\x{3af}\x{3b1}-\x{52f}\x{531}-\x{556}\x{559}-\x{586}\x{588}-\x{58a}\x{58d}-\x{58f}\x{591}-\x{5c7}\x{5d0}-\x{5ea}\x{5ef}-\x{5f4}\x{600}-\x{61c}\x{61e}-\x{70d}\x{70f}-\x{74a}\x{74d}-\x{7b1}\x{7c0}-\x{7fa}\x{7fd}-\x{7ff}\x{1f300}-\x{1f6d7}\x{1f6e0}-\x{1f6ec}\x{1f6f0}-\x{1f6fc}\x{1f700}-\x{1f773}\x{1f780}-\x{1f7d8}\x{1f7e0}-\x{1f7eb}\x{1f800}-\x{1f80b}\x{1f810}-\x{1f847}\x{1f850}-\x{1f859}\x{1f860}-\x{1f887}\x{1f890}-\x{1f8ad}\x{1f8b0}-\x{1f8b1}\x{1f900}-\x{1f978}\x{1f97a}-\x{1f9cb}\x{1f9cd}-\x{1fa53}\x{1fa60}-\x{1fa6d}\x{1fa70}-\x{1fa74}\x{1fa78}-\x{1fa7a}\x{1fa80}-\x{1fa86}\x{1fa90}-\x{1faa8}\x{1fab0}-\x{1fab6}\x{1fac0}-\x{1fac2}\x{1fad0}-\x{1fad6}";
/// The ASCII code points, which every case-mapping class holds, as an RE2 class body: text holding only these never reaches the long class.
pub const ASCII_CHARACTERS: &str = r"\x{0}-\x{7f}";
/// The code points below U+0800 whose Java 17 title case is not DuckDB's `upper`: ß and the Latin digraphs, as an RE2 class body.
pub const UNTITLED_CHARACTERS: &str = r"\x{df}\x{1c4}-\x{1cc}\x{1f1}-\x{1f3}";
/// The code points below U+0800 and in the emoji blocks whose Java 17 general category RE2 reads alike, as an RE2 class body.
pub const KINDED_CHARACTERS: &str = r"\x{0}-\x{7ff}\x{1f300}-\x{1faff}";
/// The RE2 classes `MASK` replaces, in its argument order: upper-case letters, lower-case letters and decimal digits.
pub const MASKED_KINDS: [&str; 3] = [r"\p{Lu}", r"\p{Ll}", r"\p{Nd}"];
/// The masks `MASK` uses by default, in the order of `MASKED_KINDS` and then other characters, which stay as they are.
pub const DEFAULT_MASKS: [Option<&str>; 4] = [Some("X"), Some("x"), Some("n"), None];
/// The error a mask raises for text holding a character whose kind no rule reads as Databricks does.
pub const CHARACTER_KIND_ERROR: &str =
    "the text holds a character whose kind no rule reads as Databricks does";
/// How many distinct characters `LEVENSHTEIN` writes as ASCII, from U+0001, for DuckDB's byte distance to count characters.
pub const ASCII_ALPHABET: usize = 127;
/// The error `LEVENSHTEIN` raises for two texts holding more distinct characters than ASCII has.
pub const ALPHABET_ERROR: &str =
    "the two texts hold more distinct characters than a rule counts edits between";
/// The collation of every string without a COLLATE clause, as COLLATION names it.
pub const DEFAULT_COLLATION: &str = "SYSTEM.BUILTIN.UTF8_BINARY";
/// What FORMAT_STRING raises for a column format holding `%` without arguments, which no rule writes as Java's Formatter does.
pub const FORMAT_SPECIFIER_ERROR: &str =
    "the format holds a % no rule writes as the Java Formatter does without arguments";
/// The first code point outside UTF-16's basic plane, which Java holds as two UTF-16 units.
pub const UTF16_SUPPLEMENTARY: u32 = 0x10000;
/// The first UTF-16 high surrogate.
pub const HIGH_SURROGATE: u32 = 0xD800;
/// The first UTF-16 low surrogate.
pub const LOW_SURROGATE: u32 = 0xDC00;
/// The lambda parameter of a character split from a text, named so that `captured` refuses arguments that could name it.
pub const JARO_UNIT: &str = "total_unit";
/// JARO_WINKLER_SIMILARITY's lambda parameters: the longer and shorter units, the matching so far, a unit, a match, a place, the matching, the counts, the score, a prefix place and a matched pair.
pub const JARO_PARAMETERS: [&str; 10] = [
    "total_pair",
    "total_acc",
    "total_i",
    "total_hit",
    "total_x",
    "total_run",
    "total_counts",
    "total_j",
    "total_k",
    "total_z",
];
/// What JARO_WINKLER_SIMILARITY raises for a Jaro score below 2/3 with a common prefix, where no recording shows whether Databricks adds the prefix boost.
pub const JARO_BOOST_ERROR: &str =
    "no recording shows whether Databricks raises a Jaro score below 2/3 by its common prefix";
/// What SUBSTRING_INDEX raises for INT's least count, which Spark negates to itself and then fails on.
pub const SUBSTRING_INDEX_COUNT_ERROR: &str =
    "the count is the least INT value, which no recording shows Databricks reading";
/// What PARSE_URL raises after the rejected-argument fragment for a URL java.net.URI rejects.
pub const URL_INVALID_ERROR: &str = "the url is invalid";
/// What PARSE_URL raises for a URL outside the shapes a rule reads, or a query key holding a regular-expression character.
pub const URL_SHAPE_ERROR: &str = "no recording shows how Databricks reads this URL or query key";
/// What the IP functions raise after the rejected-argument fragment for text or bytes no reading takes as an address or block, as INVALID_IP_ADDRESS, INVALID_CIDR_BLOCK and INVALID_IP_ADDRESS_OR_CIDR_BLOCK.
pub const IP_INVALID_ERROR: &str = "the value is no IP address or CIDR block";
/// What the IP functions raise for a shape no recording shows Databricks reading: octets with leading zeros or fewer than four, an embedded IPv4 address, a zone, padding, a prefix other than a plain decimal in range, or an IPv4-mapped or IPv4-compatible address written out.
pub const IP_SHAPE_ERROR: &str =
    "no recording shows how Databricks reads this IP address or CIDR block";
/// The characters an address or block may hold; text holding any other is no address.
pub const IP_ADDRESS_CHARACTERS: &str = "[0-9A-Fa-f:.%/]+";
/// An IPv4 address of four decimal octets without leading zeros.
pub const IPV4_ADDRESS: &str = r"(0|[1-9][0-9]{0,2})(\.(0|[1-9][0-9]{0,2})){3}";
/// Text an IP function reads that starts or ends with whitespace or a control character, whose trimming no recording shows.
pub const IP_PADDING: &str = r"^[\s\pZ\pC]|[\s\pZ\pC]$";
/// Text of whitespace and control characters only, which no reading takes as an address.
pub const IP_BLANK: &str = r"[\s\pZ\pC]*";
/// One IPv6 group of up to four hexadecimal digits.
pub const IP_GROUP: &str = "[0-9A-Fa-f]{1,4}";
/// A CIDR prefix length: a decimal without leading zeros.
pub const IP_PREFIX: &str = "0|[1-9][0-9]{0,2}";
/// Text java.net.URI rejects in any URL: a space, a character it never allows, a control character, a malformed escape, or a second `#`.
pub const URL_INVALID_TEXT: &str =
    r##"[ "<>\\^`{|}\x00-\x1f\x7f]|%(?:[^0-9A-Fa-f]|[0-9A-Fa-f][^0-9A-Fa-f]|[0-9A-Fa-f]?$)|#.*#"##;
/// An absolute URL java.net.URI reads with a server authority: scheme (1), user information (2), a host name or IPv4 address (3), port (4), path (5), query (6) and fragment (7), in ASCII.
pub const URL_SHAPE: &str = concat!(
    r"^([A-Za-z][A-Za-z0-9+.\-]*)://",
    r"(?:([A-Za-z0-9\-._~!$&'()*+,;=:%]+)@)?",
    r"((?:(?:[A-Za-z0-9](?:[A-Za-z0-9\-]*[A-Za-z0-9])?\.)*[A-Za-z](?:[A-Za-z0-9\-]*[A-Za-z0-9])?\.?)",
    r"|(?:(?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9])\.){3}(?:25[0-5]|2[0-4][0-9]|1[0-9][0-9]|[1-9]?[0-9]))",
    r"(?::([0-9]{1,5}))?",
    r"((?:/[A-Za-z0-9\-._~!$&'()*+,;=:@%]*)*)",
    r"(?:\?([A-Za-z0-9\-._~!$&'()*+,;=:@%/?]*))?",
    r"(?:#([A-Za-z0-9\-._~!$&'()*+,;=:@%/?]*))?$"
);
/// A query key PARSE_URL reads alike in Java's and RE2's regular expressions, holding no metacharacter.
pub const URL_KEY_TEXT: &str = "[A-Za-z0-9_]*";
/// The most common leading units JARO_WINKLER_SIMILARITY raises its score by.
pub const JARO_WINKLER_PREFIX: usize = 4;
/// The charsets `ENCODE` and `DECODE` name, in lower case; a name is matched in any case.
pub const CHARSETS: &[&str] = &[
    "us-ascii",
    "iso-8859-1",
    "utf-8",
    "utf-16be",
    "utf-16le",
    "utf-16",
    "utf-32",
];
/// How many arguments `DECODE` takes in its charset form; more name search values and results.
pub const DECODE_CHARSET_ARGUMENTS: usize = 2;
/// A well-formed UTF-8 sequence, in upper-case hex.
pub const UTF8_SEQUENCE: &str = "[0-7][0-9A-F]|C[2-9A-F][89AB][0-9A-F]|D[0-9A-F][89AB][0-9A-F]|E0[AB][0-9A-F][89AB][0-9A-F]|E[1-9A-CEF][89AB][0-9A-F][89AB][0-9A-F]|ED[89][0-9A-F][89AB][0-9A-F]|F0[9AB][0-9A-F](?:[89AB][0-9A-F]){2}|F[1-3](?:[89AB][0-9A-F]){3}|F48[0-9A-F](?:[89AB][0-9A-F]){2}";
/// The bytes Java's UTF-8 decoder replaces with one U+FFFD: a truncated sequence, or a surrogate's lead and its continuation.
pub const UTF8_MALFORMED: &str = "E0[AB][0-9A-F]|E[1-9A-CEF][89AB][0-9A-F]|ED[89][0-9A-F]|F0[9AB][0-9A-F](?:[89AB][0-9A-F])?|F[1-3](?:[89AB][0-9A-F]){1,2}|F48[0-9A-F](?:[89AB][0-9A-F])?|ED[AB][0-9A-F](?:[89AB][0-9A-F])?";
/// The code point Java writes for bytes it cannot decode.
pub const REPLACEMENT_CHARACTER: u32 = 0xFFFD;
/// The one charset of `CHARSETS` DuckDB codes.
pub const UTF8_CHARSET: &str = "utf-8";
/// What a raise for a charset Databricks does not name says after the rejected-argument fragment.
pub const CHARSET_ERROR: &str = "the charset is not one Databricks codes";
/// The error a charset Databricks codes and no rule does raises.
pub const UNCODED_CHARSET_ERROR: &str = "no rule codes text in this charset as Databricks does";
/// The ASCII lower-case letters, which `SOUNDEX` alone upper-cases.
pub const ASCII_LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
/// The ASCII upper-case letters, in the order of `SOUNDEX_CODES`.
pub const ASCII_UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// The American Soundex code of each letter A to Z: 0 for a vowel, Y or a separator, 7 for H and W, which do not separate.
pub const SOUNDEX_CODES: &str = "01230127022455012623017202";
/// The error a case mapping raises for text holding a character outside the code points it maps as Databricks does.
pub const CASE_MAPPING_ERROR: &str =
    "the text holds a character whose case no rule maps as Databricks does";
/// The characters with a meaning in a Java regular expression outside a class, and `]` and `}`; a pattern without them is text.
pub const REGEX_METACHARACTERS: &str = r"\.^$|?*+()[]{}";
/// [`REGEX_METACHARACTERS`] as an RE2 class body.
pub const REGEX_METACHARACTER_CLASS: &str = r"\\.^$|?*+()\[\]{}";
/// The error `RLIKE` raises for a pattern holding a metacharacter, whose Java meaning no rule shows RE2 sharing.
pub const PATTERN_ERROR: &str =
    "the pattern holds a regular-expression metacharacter no rule converts";
/// The error a column replacement raises for `$` or `\`, which Java reads as group references and escapes.
pub const REPLACEMENT_ERROR: &str =
    "the replacement holds $ or \\, which no rule reads as Java does";
/// The error an empty pattern raises over a character above U+FFFF, which Java steps through as two UTF-16 units.
pub const SURROGATE_ERROR: &str =
    "an empty pattern steps through a character above U+FFFF as Java's two UTF-16 units";
/// The error REGEXP_EXTRACT and REGEXP_EXTRACT_ALL raise for a match when the group index is outside the pattern's groups.
pub const GROUP_INDEX_ERROR: &str = "the group index is outside the pattern's groups";
/// The error a pattern ending in `$` raises over text ending in CR LF, where Java's `$` does not match between the two.
pub const LINE_END_ERROR: &str =
    "the text ends in a carriage return and line feed, between which Java's $ does not match";
/// Java's `.`, which matches any character but these line terminators, as an RE2 class.
pub const JAVA_DOT: &str = r"[^\n\r\x{85}\x{2028}\x{2029}]";
/// Java's `\s`, ASCII whitespace including the vertical tab RE2's leaves out, as an RE2 class body.
pub const JAVA_SPACE: &str = r" \t\n\x0B\f\r";
/// Java's final `$`, which also matches before a final line terminator, as RE2 that tests the same text.
pub const JAVA_END: &str = r"(?:\r\n|[\n\r\x{85}\x{2028}\x{2029}])?$";
/// The characters above U+FFFF, which Java counts as two UTF-16 units, as an RE2 class.
pub const SUPPLEMENTARY_CHARACTERS: &str = r"[\x{10000}-\x{10FFFF}]";
/// The largest repeat count RE2 takes.
pub const MAX_REPEAT: u32 = 1000;
/// The largest group index DuckDB's regexp_extract and replacements take.
pub const MAX_GROUP: usize = 9;
/// A window function over an ordered window, its null ordering and frame written out as Databricks applies them.
pub const WINDOW_RULE: &str = "rule.databricks.window";
/// The node kind of a window function call.
pub const WINDOW_KIND: &str = "window_function";
/// The node kind of a `VALUES` row list read as a table.
pub const VALUES_KIND: &str = "values";
/// The operators DuckDB folds to NULL when an operand is a NULL literal, without evaluating the other operand.
pub const NULL_FOLDED_OPERATORS: &[&str] = &[
    "add",
    "sub",
    "mul",
    "div",
    "mod",
    "eq",
    "neq",
    "lt",
    "lte",
    "gt",
    "gte",
    "bitwise_and",
    "bitwise_or",
    "bitwise_xor",
    "bitwise_left_shift",
    "bitwise_right_shift",
    "concat",
];
/// The functions whose recorded cases show a NULL literal argument beside one that can raise behaving alike on Databricks and DuckDB, each with such a case: DuckDB's list constructor evaluates every element. A call to any other function with that shape is refused, as DuckDB may fold it to NULL where Databricks evaluates the other argument and raises.
pub const NULL_ARGUMENTS_RECORDED: &[(&str, &str)] = &[(
    "ARRAY",
    "translation/functions/vector-norm.toml#t003_boundary_1",
)];
/// The operators and functions whose recorded cases show Databricks returning NULL, as DuckDB does, for a NULL literal as the first operand beside one that can raise, on rows a block reads: Databricks evaluates the NULL first and never the other operand. Each with such a case.
pub const NULL_FIRST_RECORDED: &[(&str, &str)] = &[
    (
        "add",
        "translation/functions/plussign.null-operand-left-join.hand.toml#t001_null_left_cast",
    ),
    (
        "REPEAT",
        "translation/functions/repeat.null-first.hand.toml#t001_null_first",
    ),
];
/// The operators whose recorded cases show Databricks folding a NULL literal operand away, as DuckDB does, on rows of a join or of a table an effect case stores, before it evaluates the other operand. Each with such a case.
pub const NULL_FOLDED_RECORDED: &[(&str, &str)] = &[(
    "add",
    "translation/functions/plussign.null-operand-left-join.hand.toml#t004_join_overflow",
)];
/// The operators whose recorded cases show Databricks evaluating the operand before a NULL literal second operand, on the input rows or on rows of a join, and raising where it raises, where DuckDB would fold the NULL away. Each with such a case.
pub const NULL_EVALUATED_RECORDED: &[(&str, &str)] = &[
    (
        "add",
        "translation/functions/plussign.null-operand.hand.toml#n001_overflow_input",
    ),
    (
        "add",
        "translation/functions/plussign.null-operand-left-join.hand.toml#t003_join_cast",
    ),
];
/// The operators whose recorded cases show Databricks returning NULL, as DuckDB does, for a NULL literal first operand beside an aggregate or a window over values that raise. Each with such a case.
pub const NULL_FIRST_SUMMARY_RECORDED: &[(&str, &str)] = &[
    (
        "add",
        "translation/functions/plussign.null-operand-aggregate.hand.toml#t001_null_left_sum",
    ),
    (
        "add",
        "translation/functions/plussign.null-operand-aggregate.hand.toml#t002_null_left_window_sum",
    ),
];
/// The parse tree's name for the TIMESTAMP type, which reads the session's time zone.
pub const TIMESTAMP_TYPE_NODE: &str = "timestamp";
/// Why an operator is refused when one operand is a NULL literal and the other can raise on rows the query reads.
pub const NULL_OPERAND_REASON: &str = "no rule converts a NULL literal beside an operand that can raise, on rows of inline VALUES or of a table: Databricks evaluates the operand and raises, where DuckDB folds the NULL away and returns NULL";
/// The window functions without arguments that return INT, which DuckDB returns as BIGINT.
pub const INTEGER_WINDOWS: &[&str] = &["ROW_NUMBER", "RANK", "DENSE_RANK"];
/// The window functions without arguments that return a DOUBLE fraction of the partition.
pub const FRACTION_WINDOWS: &[&str] = &["PERCENT_RANK", CUME_DIST_NAME];
/// The ranking functions Databricks spells in capitals in a column name.
pub const RANK_WINDOWS: &[&str] = &["RANK", "DENSE_RANK", "PERCENT_RANK"];
/// The ranking function that splits the partition into a given number of buckets.
pub const NTILE_NAME: &str = "NTILE";
/// The value function whose default frame Databricks names in its column name.
pub const NTH_VALUE_NAME: &str = "NTH_VALUE";
/// The window functions reading a row a given offset away, which take no frame.
pub const OFFSET_WINDOWS: &[&str] = &["LAG", "LEAD"];
/// COUNTER_DIFF: the rise of a counter since its last non-NULL value, NULL where it fell.
pub const COUNTER_DIFF_NAME: &str = "COUNTER_DIFF";
/// The counter types COUNTER_DIFF converts, whose difference keeps the counter's type in both engines.
pub const COUNTER_TYPES: &[DatabricksType] = &[
    DatabricksType::Int,
    DatabricksType::BigInt,
    DatabricksType::Double,
];
/// The frame of the rows before the current one, which COUNTER_DIFF reads its last value from.
pub const PREVIOUS_ROWS: &str = "ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING";
/// The largest offset, bucket count or frame bound a rule converts: the largest INT.
pub const MAX_WINDOW_COUNT: u64 = 2_147_483_647;
/// The one ranking function whose frame Databricks names RANGE rather than ROWS.
pub const CUME_DIST_NAME: &str = "CUME_DIST";
/// The aggregates converted as several DuckDB aggregates, which no rule converts over a window.
pub const WHOLE_AGGREGATES: &[&str] = &[
    "AVG",
    "MEAN",
    "TRY_AVG",
    "MEDIAN",
    "COLLECT_LIST",
    "ARRAY_AGG",
    "VAR_POP",
    "VAR_SAMP",
    "VARIANCE",
    "STDDEV_SAMP",
    "STDDEV",
    "STD",
    "STDDEV_POP",
];
/// The divergence of COLLECT_LIST and ARRAY_AGG, whose element order neither engine defines.
pub const COLLECT_ORDER: &str = "collect_list_order";
/// What COLLECT_LIST or ARRAY_AGG raises for several distinct values where their order could show.
pub const COLLECT_ORDER_ERROR: &str =
    "collect_list_order: COLLECT_LIST or ARRAY_AGG of several distinct values in no defined order";
/// The divergence of a schema's or catalog's comment and an informational key, which DuckDB is not told and only the script's own statements read.
pub const SCRIPT_ONLY_METADATA: &str = "script_only_metadata";
/// The construct of `CREATE VIEW`, whose column comments rely on SCRIPT_ONLY_METADATA.
pub const CREATE_VIEW_CONSTRUCT: &str = "node:create_view";
/// FIRST and LAST as aggregates, in each spelling, whose value depends on the order rows arrive.
pub const ORDERED_PICKS: &[&str] = &["FIRST", "FIRST_VALUE", "LAST", "LAST_VALUE"];
/// ANY_VALUE, which returns any one of its group's values.
pub const ANY_VALUE_NAME: &str = "ANY_VALUE";
/// CURRENT_TIMEZONE, which reads the session's time zone.
pub const CURRENT_TIMEZONE_NAME: &str = "CURRENT_TIMEZONE";
/// The zone DuckDB's session runs in, as it was set.
pub const DUCKDB_SESSION_ZONE: &str = "current_setting('TimeZone')";
/// The struct constructor, whose field names come from its arguments' aliases, columns and positions.
pub const STRUCT_NAME: &str = "STRUCT";
/// PARSE_JSON, which reads text as a VARIANT and raises for text it cannot start reading.
pub const PARSE_JSON_NAME: &str = "PARSE_JSON";
/// TRY_PARSE_JSON, which is NULL where PARSE_JSON raises.
pub const TRY_PARSE_JSON_NAME: &str = "TRY_PARSE_JSON";
/// IS_VARIANT_NULL, whether a VARIANT holds JSON null.
pub const IS_VARIANT_NULL_NAME: &str = "IS_VARIANT_NULL";
/// The VARIANT type's name, which the parser keeps as a custom type.
pub const VARIANT_TYPE_NAME: &str = "VARIANT";
/// VARIANT values held as DuckDB JSON: PARSE_JSON, TRY_PARSE_JSON, IS_VARIANT_NULL and casts to VARIANT.
pub const VARIANT_RULE: &str = "rule.databricks.variant";
/// VARIANT_GET, which reads a VARIANT's value at a path as a type and raises where it cannot.
pub const VARIANT_GET_NAME: &str = "VARIANT_GET";
/// TRY_VARIANT_GET, which is NULL where VARIANT_GET raises for a value it cannot cast.
pub const TRY_VARIANT_GET_NAME: &str = "TRY_VARIANT_GET";
/// TO_VARIANT_OBJECT, which casts an array, map or struct to a VARIANT.
pub const TO_VARIANT_OBJECT_NAME: &str = "TO_VARIANT_OBJECT";
/// SCHEMA_OF_VARIANT, the type of a VARIANT's value as Databricks names it.
pub const SCHEMA_OF_VARIANT_NAME: &str = "SCHEMA_OF_VARIANT";
/// VARIANT_EXPLODE, a table function returning a VARIANT array's elements or object's fields.
pub const VARIANT_EXPLODE_NAME: &str = "VARIANT_EXPLODE";
/// VARIANT_EXPLODE_OUTER, VARIANT_EXPLODE returning one row of NULLs for a value with no elements or fields.
pub const VARIANT_EXPLODE_OUTER_NAME: &str = "VARIANT_EXPLODE_OUTER";
/// What VARIANT_GET raises for a value it cannot cast to the type asked for.
pub const VARIANT_CAST_ERROR: &str = "the variant value cannot be cast to the type asked for";
/// FROM_JSON, which reads JSON text into a struct of a literal schema.
pub const FROM_JSON_NAME: &str = "FROM_JSON";
/// TO_JSON, which writes a struct, array, map or VARIANT as JSON text.
pub const TO_JSON_NAME: &str = "TO_JSON";
/// SCHEMA_OF_JSON, the schema Databricks infers from JSON text.
pub const SCHEMA_OF_JSON_NAME: &str = "SCHEMA_OF_JSON";
/// FROM_CSV, which reads CSV text into a struct of a literal schema.
pub const FROM_CSV_NAME: &str = "FROM_CSV";
/// TO_CSV, which writes a struct as one CSV line.
pub const TO_CSV_NAME: &str = "TO_CSV";
/// SCHEMA_OF_CSV, the schema Databricks infers from a literal CSV line.
pub const SCHEMA_OF_CSV_NAME: &str = "SCHEMA_OF_CSV";
/// SCHEMA_OF_AVRO, the type Databricks names for a literal Avro schema.
pub const SCHEMA_OF_AVRO_NAME: &str = "SCHEMA_OF_AVRO";
/// The Avro record type, which Databricks names as a struct.
pub const AVRO_RECORD: &str = "record";
/// The Avro array type, which Databricks names as an array.
pub const AVRO_ARRAY: &str = "array";
/// The Avro map type, which Databricks names as a map from STRING.
pub const AVRO_MAP: &str = "map";
/// The Avro type that, in a union with one other type, makes a record field nullable.
pub const AVRO_NULL: &str = "null";
/// The Avro primitive types a recording shows Databricks naming, and the names it gives them.
pub const AVRO_PRIMITIVES: &[(&str, &str)] = &[
    ("int", "INT"),
    ("long", "BIGINT"),
    ("double", "DOUBLE"),
    ("boolean", "BOOLEAN"),
    ("string", "STRING"),
];
/// TO_XML, which writes a struct or VARIANT as XML text.
pub const TO_XML_NAME: &str = "TO_XML";
/// The lambda parameter binding a document's text once.
pub const LAMBDA_TEXT: &str = "document_text";
/// The lambda parameter binding a JSON document once.
pub const LAMBDA_DOCUMENT: &str = "json_document";
/// The lambda parameter binding a JSON object's key.
pub const LAMBDA_KEY: &str = "json_key";
/// Text of only the whitespace Jackson skips, which no JSON reader reads as a value.
pub const JSON_BLANK: &str = r"[ \t\n\r]*";
/// A JSON number Databricks reads as an integer field: a whole number with no exponent or fraction.
pub const JSON_WHOLE_NUMBER: &str = r"-?[0-9]+";
/// A character whose JSON escape no recording shows Databricks writing: NUL, DEL, and the control characters Jackson writes as `\b`, `\f` or `\r` or whose `\u00XX` escape holds a hex letter, whose case no recording shows. Tab, line feed and the rest, written `\u0001` and so on, DuckDB's `to_json` writes as Jackson does.
pub const JSON_UNWRITTEN: &str = r"[\x00\x08\x0b-\x0f\x1a-\x1f\x7f]";
/// Compact JSON Jackson may write otherwise than DuckDB: a number with a fraction or exponent, or an escape.
pub const JSON_RESPELLED_TEXT: &str = r"[0-9][.eE]|\\";
/// A number DuckDB's JSON spells otherwise than its text: a fraction ending in zero, or an exponent.
pub const JSON_RESPELLED_NUMBER: &str = r"[0-9]\.[0-9]*0([^0-9]|$)|[0-9][eE]";
/// A decimal as DuckDB writes a double whose text it is exactly: up to nine whole digits, not zero, and one to five fraction digits ending in no zero.
pub const VARIANT_PLAIN_DECIMAL: &str = r"-?[1-9][0-9]{0,8}\.[0-9]{0,4}[1-9]";
/// A field name Databricks writes in a schema without backquotes.
pub const SCHEMA_PLAIN_NAME: &str = "[A-Za-z_][A-Za-z0-9_]*";
/// How the Databricks parser names a type it does not know, which Databricks rejects unless it is one of [`SCHEMA_UNMAPPED_NAMES`].
pub const UNKNOWN_TYPE_MESSAGE: &str = "unsupported data type";
/// Type names Databricks reads that the parser does not, so a schema naming one is no rejection.
pub const SCHEMA_UNMAPPED_NAMES: &[&str] = &["CHAR", "VARCHAR", "CHARACTER", "DEC", "NUMERIC"];
/// Words in a schema string whose reading this conversion does not judge: comments, constraints, collations and defaults.
pub const SCHEMA_UNJUDGED: &[&str] = &["COMMENT", "NOT NULL", "COLLATE", "DEFAULT", "`"];
/// The fields of the query block `SELECT CAST(NULL AS t)` may hold besides empty ones.
pub const SCHEMA_SELECT_FIELDS: &[&str] = &["expressions", "span"];
/// A quote or backslash in a JSON object's key, which DuckDB's JSON path cannot name as written.
pub const JSON_KEY_QUOTED: &str = r#"["\\]"#;
/// The node of a cast.
pub const CAST_KIND: &str = "cast";
/// A CSV field Databricks reads and writes as it is: no delimiter, quote, backslash, line break or whitespace at either end, and not empty.
pub const CSV_PLAIN_FIELD: &str = r#"[^,"\\\r\n \t]([^,"\\\r\n]*[^,"\\\r\n \t])?"#;
/// What a CSV or XML conversion raises for a value no recording shows Databricks reading or writing.
pub const DOCUMENT_RECORDING_ERROR: &str =
    "no recording shows how Databricks reads or writes this CSV or XML value";
/// The element Databricks's XML writer wraps a row in.
pub const XML_ROW: &str = "ROW";
/// The indentation of a field inside an XML row.
pub const XML_INDENT: &str = "    ";
/// A character XML escapes, or a control character, neither of which a recording shows Databricks writing.
pub const XML_ESCAPED: &str = r#"[<>&\x27"\x00-\x1f\x7f]"#;
/// Text whose first character, after whitespace, can open a JSON value.
pub const JSON_STARTABLE: &str = r#"^\s*[\[{"0-9tfn-]"#;
/// Text that is one number token touching other characters, which Databricks reads as no JSON value.
pub const JSON_RUN_ON_NUMBER: &str = r"\s*[-0-9]\S*\s*";
/// Text that opens a string and never closes it.
pub const JSON_UNCLOSED_STRING: &str = r#"\s*"([^"\\]|\\.)*"#;
/// Text that starts with the letter of a JSON word: true, false or null.
pub const JSON_WORD_START: &str = r"^\s*[tfn]";
/// Text that starts with a whole JSON word, which Databricks reads before what follows.
pub const JSON_WHOLE_WORD: &str = r"^\s*(true|false|null)([^A-Za-z0-9_$]|$)";
/// What a VARIANT result raises when written with an escape no recording shows Databricks writing.
pub const VARIANT_ESCAPE_ERROR: &str = "json_fidelity: a VARIANT string holding a control character, which no recording shows Databricks writing";
/// The divergence of MAX_BY and MIN_BY, which break a tie on their ordering in an order neither engine defines.
pub const PICK_TIES: &str = "max_by_ties";
/// What MAX_BY or MIN_BY raises where rows tie on an ordering that decides the result.
pub const PICK_TIES_ERROR: &str = "max_by_ties: MAX_BY or MIN_BY over rows of several values tying on the ordering that decides the result";
/// What MAX_BY or MIN_BY with a count raises over no ordering value, which no recording shows.
pub const PICK_COUNT_EMPTY_ERROR: &str =
    "no recording shows what MAX_BY or MIN_BY with a count returns over no ordering value";
/// DuckDB's aggregate that LISTAGG and STRING_AGG within a group convert to.
pub const STRING_AGG_FUNCTION: &str = "string_agg";
/// The divergence of MODE without its deterministic flag, which breaks a tie in an order neither engine defines.
pub const MODE_TIES: &str = "mode_ties";
/// What MODE without its deterministic flag raises where several values are the most frequent.
pub const MODE_TIES_ERROR: &str =
    "mode_ties: MODE without its deterministic flag over several values tying as the most frequent";
/// The aggregates a rule of their own converts by name rather than through [`AGGREGATES`].
pub const OWN_AGGREGATES: &[&str] = &["REGR_COUNT", PERCENTILE_NAME, "MAX_BY", "MIN_BY", "MODE"];
/// The divergence of FIRST and LAST as aggregates, whose row order neither engine defines.
pub const PICK_ORDER: &str = "first_last_order";
/// What FIRST or LAST raises where the rows of a group give several values.
pub const PICK_ORDER_ERROR: &str = "first_last_order: FIRST or LAST over rows giving several values in no defined order; \
     MIN_BY, MAX_BY or ARRAY_SORT of the collected values picks one deterministically";
/// The functions whose result an array's element order cannot change, so a COLLECT_LIST passed straight in needs no check.
pub const ORDER_FREE_READERS: &[&str] = &[
    "SIZE",
    "CARDINALITY",
    "ARRAY_SIZE",
    "ARRAY_MAX",
    "ARRAY_MIN",
    "SORT_ARRAY",
];
/// ARRAY_SORT without a comparator, which reads its array without regard to order.
pub const ARRAY_SORT_NAME: &str = "ARRAY_SORT";
/// The frame bound at the current row, which is no offset.
pub const CURRENT_ROW: &str = "CURRENT ROW";
/// The frame kind counting rows.
pub const ROWS_FRAME: &str = "ROWS";
/// The frame kind counting peers of equal ordering.
pub const RANGE_FRAME: &str = "RANGE";
/// `ORDER BY` with the null ordering written out: Databricks puts NULLs first ascending.
pub const ORDER_RULE: &str = "rule.databricks.order";
/// `CONCAT` of strings as `||`, NULL when any argument is NULL.
pub const CONCAT_RULE: &str = "rule.databricks.concat";
/// `TRIM ... FROM` as DuckDB's trim, ltrim or rtrim with the characters written out.
pub const TRIM_RULE: &str = "rule.databricks.trim";
/// `&`, `|`, `~`, `^`, which is XOR in Databricks and DuckDB's `xor`, and shifts, which wrap as in Java.
pub const BITWISE_RULE: &str = "rule.databricks.bitwise";
/// A function DuckDB has under the same or another name with the same results.
pub const SAME_FUNCTION_RULE: &str = "rule.databricks.same_function";
/// A function rewritten for DuckDB, such as NVL2 as a CASE or LEFT with its zero length written out.
pub const REWRITE_RULE: &str = "rule.databricks.rewrite";
/// The digest length SHA2 reads as SHA-256.
pub const SHA2_SHA256_BITS: &str = "256";
/// The digest length SHA2 also reads as SHA-256.
pub const SHA2_DEFAULT_BITS: &str = "0";
/// The digest lengths SHA2 computes that DuckDB has no function for.
pub const SHA2_MISSING_BITS: &str = "224, 384, 512";
/// The error SHA2 raises for a digest length DuckDB has no function for.
pub const DIGEST_ERROR: &str = "the SHA2 digest length has no DuckDB function";
/// The SHA-256 block HMAC pads its key to, in bytes; a longer key is hashed first.
pub const HMAC_BLOCK: u8 = 64;
/// The bytes HMAC XORs into the padded key for its inner and its outer hash.
pub const HMAC_PADS: (u8, u8) = (0x36, 0x5C);
/// The error HMAC raises for an empty key, which Databricks rejects.
pub const HMAC_EMPTY_KEY_ERROR: &str = "HMAC needs a key of at least one byte";
/// The seed Databricks starts HASH and XXHASH64 from.
pub const HASH_SEED: u64 = 42;
/// The reflected CRC-32 polynomial.
pub const CRC32_POLYNOMIAL: u64 = 0xEDB8_8320;
/// 2^32 - 1, CRC32's start and final XOR.
pub const CRC32_ALL_ONES: u64 = 0xFFFF_FFFF;
/// Murmur3_x86_32's two block multipliers and the constant its hash adds after each block.
pub const MURMUR3_BLOCK: (u64, u64, u64) = (0xCC9E_2D51, 0x1B87_3593, 0xE654_6B64);
/// Murmur3_x86_32's two finishing multipliers.
pub const MURMUR3_FINISH: (u64, u64) = (0x85EB_CA6B, 0xC2B2_AE35);
/// xxHash64's five primes.
pub const XXHASH64_PRIMES: [u64; 5] = [
    0x9E37_79B1_85EB_CA87,
    0xC2B2_AE3D_27D4_EB4F,
    0x1656_67B1_9E37_79F9,
    0x85EB_CA77_C2B2_AE63,
    0x27D4_EB2F_1656_67C5,
];
/// What sign-extends a byte of 128 or more to a 32-bit word, as Spark reads the bytes past a hash's last word.
pub const SIGN_EXTENSION: u64 = 0xFFFF_FF00;
/// The sign bit of a 32-bit word.
pub const INT_SIGN: u64 = 1 << 31;
/// The sign bit of a 64-bit word.
pub const BIGINT_SIGN: u64 = 1 << 63;
/// An aggregate DuckDB computes the same way, its result cast to the type Databricks gives it.
pub const AGGREGATE_RULE: &str = "rule.databricks.aggregate";
/// A date or timestamp function: a field such as DAY or HOUR, or date arithmetic in whole days.
pub const DATE_FUNCTION_RULE: &str = "rule.databricks.date_function";
/// A string function, with Databricks's handling of empty, NULL and out-of-range arguments written out.
pub const STRING_FUNCTION_RULE: &str = "rule.databricks.string_function";
/// A regular-expression function of text or of a constant pattern in the part of Java's syntax RE2 reads alike.
pub const REGEX_RULE: &str = "rule.databricks.regex";
/// A number function such as MOD, CEIL or SIGN, typed and bounded as Databricks types and bounds it.
pub const NUMBER_FUNCTION_RULE: &str = "rule.databricks.number_function";
/// Each function relying on a divergence whenever it converts: a DOUBLE that may differ in its last bit, TO_BINARY's odd hex, or URL_DECODE's invalid UTF-8.
pub const FUNCTION_DIVERGENCES: [(&str, &str); 12] = [
    ("SIN", "sin_last_place"),
    ("COS", "cos_last_place"),
    ("ASIN", "asin_last_place"),
    ("ATAN", "atan_last_place"),
    ("POW", "pow_last_place"),
    ("POWER", "pow_last_place"),
    ("LN", "ln_last_place"),
    ("LOG", "ln_last_place"),
    ("TO_BINARY", "to_binary_odd_hex"),
    ("TRY_TO_BINARY", "to_binary_odd_hex"),
    ("URL_DECODE", "url_decode_invalid_utf8"),
    ("TRY_URL_DECODE", "url_decode_invalid_utf8"),
];
/// The functions whose conversion of a count wider than INT raises beyond the epoch bound, relying on the divergence EPOCH_RANGE.
pub const EPOCH_FUNCTIONS: &[&str] = &[
    "TIMESTAMP_SECONDS",
    "TIMESTAMP_MILLIS",
    "TIMESTAMP_MICROS",
    "PARSE_TIMESTAMP",
    "TRY_PARSE_TIMESTAMP",
];
/// The divergence an epoch count beyond the timestamps DuckDB holds relies on.
pub const EPOCH_RANGE: &str = "epoch_count_range";
/// The function that relies on LPAD_WINDOW.
pub const LPAD_FUNCTION: &str = "LPAD";
/// The divergence LPAD relies on when its length can reach the bytes below the JVM's limit where Databricks fails unpredictably.
pub const LPAD_WINDOW: &str = "lpad_jvm_window";
/// The functions that read a DOUBLE argument through Java's text of it, relying on JAVA_DOUBLE_DIGITS.
pub const JAVA_DOUBLE_FUNCTIONS: &[&str] = &["CONV", "FORMAT_NUMBER"];
/// The divergence a function reading Java's text of a DOUBLE relies on where those digits are ambiguous.
pub const JAVA_DOUBLE_DIGITS: &str = "java_double_digits";
/// What CONV of a DOUBLE raises where Java's first digit is ambiguous, relying on JAVA_DOUBLE_DIGITS. It holds no quote, as it is written inside a SQL string.
pub const CONV_DOUBLE_ERROR: &str = "java_double_digits: a DOUBLE just below the one-digit value it rounds to, such as 1e23, which Java prints starting with either digit";
/// What FORMAT_NUMBER of a DOUBLE raises where Java's digits are ambiguous, relying on JAVA_DOUBLE_DIGITS. It holds no quote, as it is written inside a SQL string.
pub const FORMAT_NUMBER_DOUBLE_ERROR: &str = "java_double_digits: a DOUBLE shown to more than 15 significant digits whose value is no short decimal, such as 1e23, which Java writes from its own digits of it";
/// The magnitudes Java's Double.toString writes without an exponent, from 10^-3 up to below 10^7, as DuckDB DOUBLE literals.
pub const JAVA_PLAIN_DOUBLE: (&str, &str) = ("1e-3", "1e7");
/// The significant digits of a DOUBLE that every reading of it agrees on, so FORMAT_NUMBER rounds its exact value to them.
pub const DOUBLE_SURE_DIGITS: i64 = 15;
/// The divergence a regular-expression function relies on when its pattern is no constant, raising for a metacharacter.
pub const COLUMN_PATTERN: &str = "regex_column_pattern";
/// The divergence of a shape no rule reads or writes as Databricks does, which a guard raises for.
pub const SHAPE_TEXT_DIVERGENCE: &str = "shape_text";
/// Each runtime guard's message and the divergence its raise is: where the emitted SQL holds the guard, it raises for a value no rule reads as Databricks does, so the conversion relies on that divergence.
pub const GUARD_DIVERGENCES: &[(&str, &str)] = &[
    (UNREAD_ZONE_ERROR, "zone_names"),
    (TIMESTAMP_READING_ERROR, "timestamp_text"),
    (UNCODED_CHARSET_ERROR, "charset_coding"),
    (IP_SHAPE_ERROR, "ip_text"),
    (IP_INVALID_ERROR, "ip_text"),
    (UNRECORDED_SHAPE_ERROR, SHAPE_TEXT_DIVERGENCE),
    (SHAPE_RESULT_ERROR, SHAPE_TEXT_DIVERGENCE),
];
/// A map function, raising where Databricks rejects a NULL or repeated key.
pub const MAP_RULE: &str = "rule.databricks.map";
/// A struct built from constant field names, written as Databricks returns it.
pub const STRUCT_RULE: &str = "rule.databricks.struct";
/// Functions whose rewrite types a bare NULL argument itself, as the common type of its other arguments: the `map(...)` constructor, whose NULL keys raise and whose NULL values take the other values' type.
pub const NULL_TYPED_FUNCTIONS: [&str; 1] = ["MAP"];
/// SEQUENCE of integer bounds and ARRAY_REPEAT, raising where Databricks rejects the step or the length.
pub const ARRAY_LENGTH_RULE: &str = "rule.databricks.array_length";
/// The IP address functions, rejecting text no reading takes as an address or block.
pub const IP_RULE: &str = "rule.databricks.ip";
/// RAISE_ERROR and ASSERT_TRUE, raising the query's own message with DuckDB's `error()`.
pub const RAISE_RULE: &str = "rule.databricks.raise";
/// What a raise for a NULL map key says after the rejected-argument fragment.
pub const MAP_NULL_KEY_ERROR: &str = "a map key is NULL";
/// What a raise for a map key given twice says after the rejected-argument fragment.
pub const MAP_DUPLICATE_KEY_ERROR: &str = "a map key appears twice";
/// What a raise for MAP_FROM_ARRAYS of arrays of different lengths says after the rejected-argument fragment.
pub const MAP_LENGTH_ERROR: &str = "the key and value arrays have different lengths";
/// The text between STR_TO_MAP's entries when no delimiter is given.
pub const STR_TO_MAP_ENTRY: &str = ",";
/// The text between a STR_TO_MAP entry's key and value when no delimiter is given.
pub const STR_TO_MAP_KEY: &str = ":";
/// The characters Java's regular expressions read specially, which a STR_TO_MAP delimiter may not hold, as Databricks splits by a pattern.
pub const STR_TO_MAP_METACHARACTERS: &[char] = &[
    '\\', '.', '[', ']', '{', '}', '(', ')', '*', '+', '?', '^', '$', '|',
];
/// A function taking a 1-based index, such as ELEMENT_AT or SPLIT_PART, raising where Databricks raises.
pub const INDEX_RULE: &str = "rule.databricks.index";
/// What a raise for an index of 0 says after the rejected-argument fragment.
pub const INDEX_ZERO_ERROR: &str = "the index 0 is invalid, as the first element has index 1";
/// The most elements a Databricks array holds, Java's largest array length rounded down to a multiple of 16.
pub const MAX_ARRAY_LENGTH: &str = "2147483632";
/// What a raise for an ARRAY_INSERT result longer than [`MAX_ARRAY_LENGTH`] says after the rejected-argument fragment.
pub const INSERT_LENGTH_ERROR: &str = "the array would exceed the most elements an array holds";
/// What a raise for a SLICE start of 0 says after the rejected-argument fragment.
pub const SLICE_START_ERROR: &str = "the slice start is 0, as the first element has index 1";
/// What a raise for a negative SLICE length says after the rejected-argument fragment.
pub const SLICE_LENGTH_ERROR: &str = "the slice length is negative";
/// What a raise for an index past either end of an array says after the rejected-argument fragment.
pub const INDEX_BOUNDS_ERROR: &str = "the index is outside the array";
/// What a raise for vectors of unequal dimensions says after the rejected-argument fragment, as VECTOR_DIMENSION_MISMATCH.
pub const VECTOR_DIMENSION_ERROR: &str = "the vectors have different dimensions";
/// How many products Databricks adds left to right into one block before adding the block to a vector sum.
pub const VECTOR_BLOCK: usize = 8;
/// The scales, as powers of two, at which VECTOR_SUM checks its FLOAT values are whole multiples, so every order of addition is exact.
pub const VECTOR_SUM_SCALES: [u32; 3] = [0, 8, 16];
/// The most whole units FLOAT adds exactly, 2^24, its significand.
pub const FLOAT_SUM_UNITS: u64 = 1 << 24;
/// The two terms VECTOR_SUM's lambda adds.
pub const VECTOR_SUM_TERMS: (&str, &str) = ("vector_sum_a", "vector_sum_b");
/// What VECTOR_SUM raises where the order of addition can change its value, relying on the divergence float_sum_order. It holds no quote, as it is written inside a SQL string.
pub const VECTOR_SUM_ORDER_ERROR: &str =
    "float_sum_order: a FLOAT vector sum whose value depends on the order of addition";

/// COUNT, the one aggregate with a `*` argument and a DISTINCT form that changes its result.
pub const COUNT_NAME: &str = "COUNT";
/// The fewest arguments a variadic function such as COALESCE takes.
pub const MIN_LIST_ARGUMENTS: usize = 2;
/// The fewest arguments the function `in(x, item, ...)` takes: the value and one item.
pub const MIN_IN_ARGUMENTS: usize = 2;
/// The node kind of an ordered-set aggregate's `WITHIN GROUP (ORDER BY ...)`.
pub const WITHIN_GROUP_KIND: &str = "within_group";
/// The node kind of `EXTRACT(field FROM x)`.
pub const EXTRACT_KIND: &str = "extract";
/// The aggregates whose unaliased call on a column Databricks names as `sum(x2)` is written, lower-cased.
pub const NAMED_AGGREGATES: &[&str] = &["SUM", "MIN", "MAX"];
/// The node kind of a call the parser keeps by name.
pub const FUNCTION_KIND: &str = "function";
/// The node kind of an aggregate call with a FILTER clause.
pub const AGGREGATE_CALL_KIND: &str = "aggregate_function";
/// The node kind of a parenthesised list, such as one grouping set.
pub const TUPLE_KIND: &str = "tuple";
/// The node kind of one hint in a `/*+ ... */` comment.
pub const HINT_CALL_KIND: &str = "Function";
/// The hints Databricks documents as choosing how it joins or partitions, which leave a query's rows alone.
pub const RESULT_NEUTRAL_HINTS: &[&str] = &[
    "BROADCAST",
    "BROADCASTJOIN",
    "MAPJOIN",
    "MERGE",
    "SHUFFLE_MERGE",
    "MERGEJOIN",
    "SHUFFLE_HASH",
    "SHUFFLE_REPLICATE_NL",
    "COALESCE",
    "REPARTITION",
    "REPARTITION_BY_RANGE",
    "REBALANCE",
    "RANGE_JOIN",
    "SKEW",
];
/// The node kind of Hive's `GROUPING SETS (...)` after a GROUP BY list.
pub const HIVE_GROUPING_SETS_KIND: &str = "grouping_sets";
/// The most columns a CUBE converts, its 2^n grouping sets written out.
pub const MAX_CUBE_COLUMNS: usize = 10;
/// The rule converting a generator, EXPLODE, POSEXPLODE, JSON_TUPLE or STACK in a SELECT list, LATERAL VIEW or FROM, or RANGE in FROM, to DuckDB's unnest.
pub const GENERATOR_RULE: &str = "rule.databricks.generator";
/// The generators a SELECT list item may call, whose rows join each row the block reads.
pub const SELECT_GENERATORS: &[&str] = &[
    "EXPLODE",
    "EXPLODE_OUTER",
    "POSEXPLODE",
    "POSEXPLODE_OUTER",
    "JSON_TUPLE",
    "STACK",
];
/// The name a SELECT list's generator is read by, which no qualifier can name.
pub const SELECT_GENERATOR_NAME: &str = "__select_generator";
/// The column numbering a SELECT list generator's rows within one row it reads.
pub const SELECT_GENERATOR_POSITION: &str = "__position";
/// The table function returning a range of BIGINT `id`s.
pub const RANGE_NAME: &str = "RANGE";
/// The rule converting PIVOT to the grouped query Databricks rewrites it to, and UNPIVOT to a UNION ALL of its columns.
pub const PIVOT_RULE: &str = "rule.databricks.pivot";
/// The node kind of a column reference.
pub const COLUMN_KIND: &str = "column";
/// The node kind of a literal.
pub const LITERAL_KIND: &str = "literal";
/// The clause naming a column or table by a string, `IDENTIFIER('...')`.
pub const IDENTIFIER_NAME: &str = "IDENTIFIER";
/// The word `LIMIT ALL` reads as a variable, keeping every row.
pub const ALL_KEYWORD: &str = "ALL";
/// Capital sigma, which Java's LOWER lowers by its place in a word and UTF8_LCASE, like DuckDB, to sigma.
pub const CAPITAL_SIGMA: &str = r"\x{3a3}";
/// The node kind of a `name => value` argument.
pub const NAMED_ARGUMENT_KIND: &str = "named_argument";
/// The named argument choosing how SEARCH and ISEARCH match.
pub const SEARCH_MODE_NAME: &str = "mode";
/// Capital I with dot above, which UTF8_LCASE lowers to `i` and a combining dot.
pub const CAPITAL_DOTTED_I: char = '\u{130}';
/// The combining dot above that follows `i` in the lower case of capital I with dot above.
pub const COMBINING_DOT: char = '\u{307}';
/// The lower-case `i`, the first half of the lower case of capital I with dot above.
pub const LATIN_LOWER_I: char = 'i';
/// What ISEARCH raises where its pattern could match half of a capital I with dot above, which no recording shows.
pub const DOTTED_SPLIT_ERROR: &str =
    "no recording shows ISEARCH matching part of a capital I with dot above";
/// The SEARCH mode that matches the pattern anywhere in a value, the default.
pub const SUBSTRING_MODE: &str = "substring";
/// The most whole-number digits a DECIMAL may have for every value to fit BIGINT.
pub const BIGINT_WHOLE_DIGITS: u8 = 18;
/// The node kind of `x COLLATE name`.
pub const COLLATION_KIND: &str = "collation";
/// The node kind a refusal of a dot on a MAP names: it reads the value for a key, the dot sign's map form, not a STRUCT field (the reader keys it `node:map_dot`).
pub const MAP_DOT_KIND: &str = "map_dot";
/// The collation comparing strings byte by byte, the default.
pub const BINARY_COLLATION: &str = "UTF8_BINARY";
/// The collation comparing strings by their lower case, one code point at a time.
pub const LOWER_CASE_COLLATION: &str = "UTF8_LCASE";
/// The collation of ICU's root order, which tells case and accents apart but reads canonically equivalent and ignorable characters alike.
pub const UNICODE_COLLATION: &str = "UNICODE";
/// The code points over which equality under UNICODE is byte equality, as an RE2 class body: printable ASCII and the precomposed Latin-1 letters, none ignorable and no two strings of them canonically equivalent.
pub const UNICODE_PLAIN_CHARACTERS: &str = r"\x{20}-\x{7e}\x{c0}-\x{d6}\x{d8}-\x{f6}\x{f8}-\x{ff}";
/// The error equality under UNICODE raises for text holding a character outside UNICODE_PLAIN_CHARACTERS. It holds no quote, as it is written inside a SQL string.
pub const UNICODE_EQUALITY_ERROR: &str =
    "the text holds a character no rule compares under the UNICODE collation as Databricks does";
/// The schema option, and the ALTER SCHEMA action, setting the collation of the STRING columns of tables created in the schema afterwards.
pub const DEFAULT_COLLATION_PROPERTY: &str = "DEFAULT COLLATION";
/// The schemas Databricks or DuckDB holds before a case runs, which a case's CREATE SCHEMA would find.
pub const EXISTING_SCHEMAS: &[&str] = &[
    "default",
    "main",
    "information_schema",
    "temp",
    "pg_catalog",
];
/// The code points UTF8_LCASE lowers otherwise than the simple case mapping DuckDB's `lower` applies: capital I with dot above to `i` and a combining dot, and final sigma to sigma.
pub const LOWER_CASE_EXCEPTIONS: &[(&str, &str)] =
    &[("\u{130}", "i\u{307}"), ("\u{3c2}", "\u{3c3}")];
/// The start of the name a LATERAL VIEW without a table alias is read by, which no qualifier can name.
pub const LATERAL_VIEW_NAME: &str = "__lateral_view_";
/// The name Databricks gives a FROM subquery written without an alias.
pub const AUTO_SUBQUERY_NAME: &str = "__auto_generated_subquery_name";
/// The grouping-set call listing its sets.
pub const GROUPING_SETS: &str = "GROUPING SETS";
/// The calls in GROUP BY that stand for several grouping sets, kept by the parser as functions.
pub const GROUPING_SET_FUNCTIONS: &[&str] = &["ROLLUP", "CUBE", GROUPING_SETS];
/// The exact percentile aggregate of a value and a fraction.
pub const PERCENTILE_NAME: &str = "PERCENTILE";
/// The steps a percentile fraction moves in for both engines to interpolate integers up to INT exactly.
pub const EXACT_FRACTION_STEPS: u32 = 1024;
/// The one list function Databricks also takes with a single argument, which it returns.
pub const COALESCE_NAME: &str = "COALESCE";
/// Same-type functions that order their arguments, refused for arrays, whose NULL elements the engines order apart.
pub const ORDERING_FUNCTIONS: &[&str] = &["GREATEST", "LEAST"];
/// The functions whose STRING arguments Databricks reads under TRY evaluation: text no number reads gives NULL instead of raising.
pub const TRY_TEXT_FUNCTIONS: &[&str] = &[
    "TRY_ADD",
    "TRY_SUBTRACT",
    "TRY_MULTIPLY",
    "TRY_DIVIDE",
    "TRY_MOD",
];
/// Functions whose STRING arguments Databricks casts: the type the recorded cast errors name, and the argument positions it casts; a BIGINT reading of several arguments needs an integer beside the text.
pub const TEXT_READINGS: &[(&str, DatabricksType, &[usize])] = &[
    ("MINUTE", DatabricksType::Timestamp, &[0]),
    ("MONTH", DatabricksType::Date, &[0]),
    ("MONTHNAME", DatabricksType::Date, &[0]),
    ("DATE_TRUNC", DatabricksType::Timestamp, &[1]),
    ("TRUNC", DatabricksType::Date, &[0]),
    ("DATE_ADD", DatabricksType::Date, &[0]),
    ("DATEADD", DatabricksType::Date, &[0]),
    ("DATE_SUB", DatabricksType::Date, &[0]),
    ("NVL", DatabricksType::BigInt, &[0, 1]),
    ("IFNULL", DatabricksType::BigInt, &[0, 1]),
    ("NVL2", DatabricksType::BigInt, &[1, 2]),
    ("ZEROIFNULL", DatabricksType::BigInt, &[0]),
    ("PMOD", DatabricksType::BigInt, &[0, 1]),
    ("FACTORIAL", DatabricksType::Int, &[0]),
    ("ELT", DatabricksType::Int, &[0]),
    ("LPAD", DatabricksType::Int, &[1]),
    ("RPAD", DatabricksType::Int, &[1]),
    ("SPACE", DatabricksType::Int, &[0]),
    ("BITMAP_BIT_POSITION", DatabricksType::BigInt, &[0]),
    ("BITMAP_BUCKET_NUMBER", DatabricksType::BigInt, &[0]),
    ("MAKE_DATE", DatabricksType::Int, &[0, 1, 2]),
    ("MAKE_TIME", DatabricksType::Int, &[0, 1]),
    ("FROM_UTC_TIMESTAMP", DatabricksType::Timestamp, &[0]),
    ("TO_UTC_TIMESTAMP", DatabricksType::Timestamp, &[0]),
    ("MAKE_DT_INTERVAL", DatabricksType::Int, &[0, 1, 2]),
    ("MAKE_YM_INTERVAL", DatabricksType::Int, &[0, 1]),
    ("MAKE_INTERVAL", DatabricksType::Int, &[0, 1, 2, 3, 4, 5]),
    (
        "TRY_MAKE_INTERVAL",
        DatabricksType::Int,
        &[0, 1, 2, 3, 4, 5],
    ),
    ("MAKE_TIMESTAMP", DatabricksType::Int, &[0, 1, 2, 3, 4]),
    ("MAKE_TIMESTAMP_LTZ", DatabricksType::Int, &[0, 1, 2, 3, 4]),
    ("MAKE_TIMESTAMP_NTZ", DatabricksType::Int, &[0, 1, 2, 3, 4]),
    ("TRY_MAKE_TIMESTAMP", DatabricksType::Int, &[0, 1, 2, 3, 4]),
    (
        "TRY_MAKE_TIMESTAMP_LTZ",
        DatabricksType::Int,
        &[0, 1, 2, 3, 4],
    ),
    (
        "TRY_MAKE_TIMESTAMP_NTZ",
        DatabricksType::Int,
        &[0, 1, 2, 3, 4],
    ),
    ("ABS", DatabricksType::Double, &[0]),
    ("NEGATIVE", DatabricksType::Double, &[0]),
    ("POSITIVE", DatabricksType::Double, &[0]),
    ("SIGN", DatabricksType::Double, &[0]),
    ("SIGNUM", DatabricksType::Double, &[0]),
    ("WIDTH_BUCKET", DatabricksType::Double, &[0, 1, 2]),
    ("TRY_ADD", DatabricksType::BigInt, &[0, 1]),
    ("TRY_SUBTRACT", DatabricksType::BigInt, &[0, 1]),
    ("TRY_MULTIPLY", DatabricksType::BigInt, &[0, 1]),
    ("TRY_DIVIDE", DatabricksType::BigInt, &[0, 1]),
    ("TRY_MOD", DatabricksType::BigInt, &[0, 1]),
    ("DIV", DatabricksType::BigInt, &[0, 1]),
    ("SHIFTLEFT", DatabricksType::Int, &[0, 1]),
    ("SHIFTRIGHT", DatabricksType::Int, &[0, 1]),
    ("SHIFTRIGHTUNSIGNED", DatabricksType::Int, &[0, 1]),
    ("DEGREES", DatabricksType::Double, &[0]),
    ("RADIANS", DatabricksType::Double, &[0]),
    ("SIN", DatabricksType::Double, &[0]),
    ("COS", DatabricksType::Double, &[0]),
    ("ASIN", DatabricksType::Double, &[0]),
    ("ATAN", DatabricksType::Double, &[0]),
    ("RINT", DatabricksType::Double, &[0]),
    ("LN", DatabricksType::Double, &[0]),
    ("LOG", DatabricksType::Double, &[0]),
    ("POW", DatabricksType::Double, &[0, 1]),
    ("POWER", DatabricksType::Double, &[0, 1]),
    ("SQRT", DatabricksType::Double, &[0]),
    ("CEIL", DatabricksType::Double, &[0]),
    ("CEILING", DatabricksType::Double, &[0]),
    ("FLOOR", DatabricksType::Double, &[0]),
    ("ROUND", DatabricksType::Double, &[0]),
    ("BROUND", DatabricksType::Double, &[0]),
    ("ISNAN", DatabricksType::Double, &[0]),
    ("NANVL", DatabricksType::Double, &[0, 1]),
    ("BIN", DatabricksType::BigInt, &[0]),
    ("CHAR", DatabricksType::BigInt, &[0]),
    ("CHR", DatabricksType::BigInt, &[0]),
    ("FROM_UNIXTIME", DatabricksType::BigInt, &[0]),
    ("MOD", DatabricksType::BigInt, &[0, 1]),
    ("YEAR", DatabricksType::Date, &[0]),
    ("QUARTER", DatabricksType::Date, &[0]),
    ("DAY", DatabricksType::Date, &[0]),
    ("DAYOFMONTH", DatabricksType::Date, &[0]),
    ("DAYOFYEAR", DatabricksType::Date, &[0]),
    ("DAYOFWEEK", DatabricksType::Date, &[0]),
    ("WEEKDAY", DatabricksType::Date, &[0]),
    ("WEEKOFYEAR", DatabricksType::Date, &[0]),
    ("DAYNAME", DatabricksType::Date, &[0]),
    ("LAST_DAY", DatabricksType::Date, &[0]),
    ("ADD_MONTHS", DatabricksType::Date, &[0]),
    ("NEXT_DAY", DatabricksType::Date, &[0]),
    ("DATEDIFF", DatabricksType::Date, &[0, 1]),
    ("HOUR", DatabricksType::Timestamp, &[0]),
    ("SECOND", DatabricksType::Timestamp, &[0]),
    ("MONTHS_BETWEEN", DatabricksType::Timestamp, &[0, 1]),
    ("DATE_DIFF", DatabricksType::Date, &[0, 1]),
];
/// Functions with INT parameters a BIGINT argument narrows to, raising when it does not fit: the argument positions.
pub const INT_PARAMETERS: &[(&str, &[usize])] = &[
    ("MAKE_DT_INTERVAL", &[0, 1, 2]),
    ("MAKE_YM_INTERVAL", &[0, 1]),
    ("MAKE_INTERVAL", &[0, 1, 2, 3, 4, 5]),
    ("TRY_MAKE_INTERVAL", &[0, 1, 2, 3, 4, 5]),
    ("FACTORIAL", &[0]),
    ("ELT", &[0]),
    ("GET", &[1]),
    ("MAKE_DATE", &[0, 1, 2]),
    ("MAKE_TIMESTAMP", &[0, 1, 2, 3, 4]),
    ("MAKE_TIMESTAMP_LTZ", &[0, 1, 2, 3, 4]),
    ("MAKE_TIMESTAMP_NTZ", &[0, 1, 2, 3, 4]),
    ("TRY_MAKE_TIMESTAMP", &[0, 1, 2, 3, 4]),
    ("TRY_MAKE_TIMESTAMP_LTZ", &[0, 1, 2, 3, 4]),
    ("TRY_MAKE_TIMESTAMP_NTZ", &[0, 1, 2, 3, 4]),
    ("SHIFTLEFT", &[1]),
    ("SHIFTRIGHT", &[1]),
    ("SHIFTRIGHTUNSIGNED", &[1]),
    ("BIT_GET", &[1]),
    ("GETBIT", &[1]),
    ("SUBSTR", &[1, 2]),
    ("SUBSTRING", &[1, 2]),
    ("LEFT", &[1]),
    ("RIGHT", &[1]),
    ("SPLIT_PART", &[2]),
    ("SLICE", &[1, 2]),
];
/// The error text read as an integer type raises when it is a whole number outside that type.
pub const NARROW_NUMBER_ERROR: &str = "the text read as an integer is outside its type";
/// Text Databricks reads as TRUE in a cast to BOOLEAN, after lowering it.
pub const TRUE_TEXTS: &[&str] = &["t", "true", "y", "yes", "1"];
/// Text Databricks reads as FALSE in a cast to BOOLEAN, after lowering it.
pub const FALSE_TEXTS: &[&str] = &["f", "false", "n", "no", "0"];
/// What a raise for text that no trimming makes a boolean says; it names the cast to BOOLEAN.
pub const BOOLEAN_TEXT_ERROR: &str = "the text cast to BOOLEAN is not a boolean";
/// Text whose ends Databricks's trimming leaves alone: no space or control character first or last.
pub const UNTRIMMED_TEXT: &str = r"(?s)[^\s\pZ\pC](.*[^\s\pZ\pC])?";
/// The error text cast to BOOLEAN raises when no rule shows how Databricks reads it.
pub const BOOLEAN_READING_ERROR: &str = "no rule reads this text as Databricks reads a boolean";
/// Characters outside the base64 alphabet and padding, which Java's MIME decoder skips.
pub const BASE64_ALPHABET: &str = "[^A-Za-z0-9+/=]";
/// The characters of each line BASE64 writes, as Java's MIME encoder breaks them with CR LF.
pub const BASE64_LINE: u8 = 76;
/// Whole base64 units, the last possibly padded.
pub const BASE64_UNITS: &str = "([A-Za-z0-9+/]{4})*([A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?";
/// Base64 without padding whose last unit holds at least one byte.
pub const BASE64_UNPADDED: &str = "([A-Za-z0-9+/]{4})*[A-Za-z0-9+/]{2,3}";
/// The error base64 text raises when Java's decoder rejects it: one character left over, or data after padding.
pub const BASE64_UNIT_ERROR: &str =
    "the base64 text ends in a lone character or holds data after its padding";
/// The error base64 text of any other shape raises.
pub const BASE64_READING_ERROR: &str = "no rule reads this base64 text as Databricks decodes it";
/// What TO_BINARY raises, after the rejected-argument fragment, for ASCII text that is not hex digits.
pub const HEX_READING_ERROR: &str = "the text is not hex digits";
/// What TO_BINARY raises for text that is not hex digits and holds a non-ASCII character after its first, which no recording shows Databricks reading.
pub const HEX_MIXED_ERROR: &str =
    "no recording shows whether TO_BINARY of this text raises or is NULL in Databricks";
/// What TO_BINARY and TRY_TO_BINARY raise for an odd count of hex digits, which Databricks was recorded reading as neither UNHEX nor Spark does.
pub const ODD_HEX_ERROR: &str =
    "to_binary_odd_hex: an odd count of hex digits, which Databricks reads in a way no rule knows";
/// A character above U+FFFF, two UTF-16 units in Java.
pub const SUPPLEMENTARY_CHARACTER: &str = r"[\x{10000}-\x{10ffff}]";
/// Text of an odd count of hex digits.
pub const ODD_HEX_TEXT: &str = "[0-9A-Fa-f]([0-9A-Fa-f]{2})*";
/// What a JSON getter raises for text it may read, which no recording shows Databricks reading.
pub const JSON_RECORDING_ERROR: &str =
    "no recording shows what Databricks reads from this JSON text or path";
/// A JSON path Spark's path parser may accept: one starting with `$`, or with whitespace it skips.
pub const JSON_PATH_READ: &str = r"^[$ \t\n\x0B\f\r]";
/// The node of `text:path`, a JSON path read of JSON text or a VARIANT.
pub const JSON_EXTRACT_KIND: &str = "j_s_o_n_extract";
/// The lambda parameter a JSON path step reads the value it navigates from.
pub const LAMBDA_JSON: &str = "json_value";
/// JSON text whose first token, after the whitespace Jackson skips, cannot open an object: none, or a character that is no `{`, comment, byte order mark or control character.
pub const JSON_OBJECT_UNREAD: &str = r"(?s)[ \t\r\n]*([^{/#\x00-\x1f\x{FEFF} ].*)?";
/// JSON text whose first token cannot open an array, as [`JSON_OBJECT_UNREAD`] for `[`.
pub const JSON_ARRAY_UNREAD: &str = r"(?s)[ \t\r\n]*([^\[/#\x00-\x1f\x{FEFF} ].*)?";
/// Text of hex digits only, which UNHEX reads.
pub const HEX_TEXT: &str = "[0-9A-Fa-f]*";
/// A `%` not followed by two hex digits, which Java's URLDecoder rejects.
pub const URL_MALFORMED_ESCAPE: &str = "%([^0-9A-Fa-f]|.[^0-9A-Fa-f]|.?$)";
/// URL escapes whose digits Java reads with a sign or as non-ASCII digits, which DuckDB does not.
pub const URL_JAVA_DIGITS: &str = r"%(\+|-|[^\x00-\x7f]|.[^\x00-\x7f])";
/// The error an escape in [`URL_JAVA_DIGITS`] raises.
pub const URL_DIGIT_ERROR: &str =
    "the text holds a URL escape whose digits no rule reads as Java does";
/// The error a malformed URL escape raises.
pub const URL_ESCAPE_ERROR: &str = "the text holds a URL escape Databricks cannot decode";
/// The largest finite FLOAT; a DOUBLE beyond it is one no rule narrows as Databricks does.
pub const FLOAT_MAX: &str = "3.4028234663852886e38";
/// The midpoint between FLOAT's largest value and 2^128, from which Java's cast of a DOUBLE rounds to infinity.
pub const FLOAT_OVERFLOW: &str = "3.4028235677973366e38";
/// The error a DOUBLE beyond FLOAT's range raises when cast to FLOAT.
pub const FLOAT_RANGE_ERROR: &str =
    "no rule narrows a DOUBLE just beyond FLOAT's range as Databricks does";
/// The seconds from the epoch within which a BIGINT, DECIMAL or DOUBLE count converts: DuckDB's earliest timestamp, 290309-12-22 BC, about 292,000 years before 1970, and as far after, so the count in microseconds is a timestamp in both engines.
pub const EPOCH_SECONDS_BOUND: i64 = 9_223_372_022_400;
/// The error an epoch count beyond the bound raises, tagged with its divergence; Databricks reaches further, and saturates DOUBLE seconds. It holds no quote, as it is written inside a SQL string.
pub const EPOCH_RANGE_ERROR: &str = "epoch_count_range: an epoch count beyond the timestamps DuckDB holds, about 292,000 years from 1970, which Databricks reads further";
/// The function whose conversion of an INT day count raises at DuckDB's date sentinels, relying on the divergence EPOCH_RANGE.
pub const UNIX_DATE_FUNCTION: &str = "DATE_FROM_UNIX_DATE";
/// The day counts DuckDB keeps for its infinite dates, which Databricks reads as dates: 2^31-1 and its negation.
pub const DATE_SENTINEL_DAYS: i64 = 2_147_483_647;
/// The error a day count at DuckDB's date sentinels raises, tagged with its divergence. It holds no quote, as it is written inside a SQL string.
pub const DAY_RANGE_ERROR: &str = "epoch_count_range: a day count of 2147483647 or -2147483647, which DuckDB keeps for its infinite dates and Databricks reads as dates";
/// The most fraction digits a DECIMAL count of seconds may have: microseconds, which Databricks keeps exactly.
pub const EPOCH_DECIMAL_SCALE: u8 = 6;
/// Text DuckDB reads as the DOUBLE Databricks casts it to: a signed decimal of at most 30 digits and a two-digit exponent, between spaces.
pub const PLAIN_DOUBLE_TEXT: &str =
    r" *[+-]?([0-9]{1,30}|[0-9]{0,30}\.[0-9]{1,30})([eE][+-]?[0-9]{1,2})? *";
/// Text DuckDB reads as the DECIMAL Databricks casts it to, rounding half up: a signed decimal of at most 38 digits each side of the point, between spaces.
pub const PLAIN_DECIMAL_TEXT: &str = r" *[+-]?([0-9]{1,38}\.?[0-9]{0,38}|\.[0-9]{1,38}) *";
/// What a raise for text with no digit cast to DECIMAL says after the text-not-a-number fragment.
pub const DIGITLESS_DECIMAL_ERROR: &str = "the text cast to DECIMAL holds no number";
/// What text cast to a DECIMAL it does not fit raises, an overflow as Databricks's NUMERIC_VALUE_OUT_OF_RANGE.
pub const DECIMAL_TEXT_RANGE_ERROR: &str = "the text read as a decimal is out of range of its type";
/// The error text cast to DECIMAL raises when no rule shows how Databricks reads it.
pub const DECIMAL_READING_ERROR: &str =
    "the text cast to DECIMAL is not one no rule reads as Databricks does";
/// The magnitude below which a DOUBLE's text rounds to a finite FLOAT, under FLOAT's largest value.
pub const FLOAT_TEXT_LIMIT: &str = "3.4e38";
/// What a raise for text with no digit cast to FLOAT says after the text-not-a-number fragment.
pub const DIGITLESS_FLOAT_ERROR: &str = "the text cast to FLOAT holds no number";
/// The error text cast to FLOAT raises when no rule shows how Databricks reads it, such as a magnitude FLOAT cannot hold.
pub const FLOAT_READING_ERROR: &str =
    "the text cast to FLOAT is not one no rule reads as Databricks does";
/// Text that may hold a number Databricks reads: a digit, or the words of infinity and NaN.
pub const NUMBER_SHAPED_TEXT: &str = "(?i)[0-9]|inf|nan";
/// What a raise for text with no digit says after the text-not-a-number fragment.
pub const DIGITLESS_NUMBER_ERROR: &str = "the text cast to DOUBLE holds no number";
/// The error text cast to DOUBLE raises when no rule shows how Databricks reads it.
pub const NUMBER_READING_ERROR: &str =
    "the text cast to DOUBLE is not one no rule reads as Databricks does";
/// Text DuckDB reads as the DATE Databricks casts it to: `YYYY-MM-DD` with a four-digit year from 0001.
pub const PLAIN_DATE_TEXT: &str =
    "([1-9][0-9]{3}|0[1-9][0-9]{2}|00[1-9][0-9]|000[1-9])-[0-9]{2}-[0-9]{2}";
/// Text DuckDB reads as the timestamp Databricks casts it to: `YYYY-MM-DD[ HH:MM:SS]` with a four-digit year from 0001, an hour below 24 and up to six fraction digits.
pub const PLAIN_TIMESTAMP_TEXT: &str = "([1-9][0-9]{3}|0[1-9][0-9]{2}|00[1-9][0-9]|000[1-9])-[0-9]{2}-[0-9]{2}( ([01][0-9]|2[0-3]):[0-9]{2}:[0-9]{2}(\\.[0-9]{1,6})?)?";
/// Text DuckDB reads as the TIME Databricks reads in its format `HH:mm:ss.SSSSSS`: an hour below 24, and no fraction or all six digits.
pub const PLAIN_TIME_TEXT: &str = "([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](\\.[0-9]{6})?";
/// Text DuckDB reads as the TIME a cast of text gives in Databricks: `[H]H:[M]M:[S]S` before 24:00 with up to six fraction digits.
pub const CAST_TIME_TEXT: &str = "([01]?[0-9]|2[0-3]):[0-5]?[0-9]:[0-5]?[0-9](\\.[0-9]{1,6})?";
/// Text shaped as `[H]H:[M]M:[S]S[.f]` whose fields may be out of range, as `24:00:00` is.
pub const TIME_SHAPED_TEXT: &str = "[0-9]{1,2}:[0-9]{1,2}:[0-9]{1,2}(\\.[0-9]{1,6})?";
/// The error a cast of time-shaped text with a field out of range raises, a malformed cast to TIME.
pub const TIME_FIELD_RANGE_ERROR: &str = "the text cast to TIME holds a time field past its bounds";
/// Text Databricks reads as a timestamp in its default format `yyyy-MM-dd HH:mm:ss`, with a year from 1000.
pub const DEFAULT_FORMAT_TIMESTAMP_TEXT: &str =
    "[1-9][0-9]{3}-[0-9]{2}-[0-9]{2} ([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]";
/// What a raise for text cast to TIME that holds no `:`, which every time does, says; DuckDB's kinds read `to TIME`.
pub const TIMELESS_TEXT_ERROR: &str = "the text holds no time to cast to TIME";
/// The error text cast to TIME raises when no rule shows how Databricks reads it.
pub const TIME_READING_ERROR: &str = "no rule reads this text as Databricks reads a time";
/// What a raise for text without the `:` of the default timestamp format says after the timestamp-text fragment.
pub const UNFORMATTED_TIMESTAMP_ERROR: &str =
    "the text holds no time of the format yyyy-MM-dd HH:mm:ss";
/// The error a time count raises when no rule shows how Databricks rounds it to microseconds.
pub const TIME_ROUNDING_ERROR: &str =
    "no rule rounds this count of seconds to microseconds as Databricks does";
/// The microseconds in a day, the end of the range of a time of day.
pub const MICROS_PER_DAY: i64 = 86_400_000_000;
/// `INTERVAL DAY TO SECOND`, the type MAKE_DT_INTERVAL gives.
pub const DAY_TO_SECOND: DatabricksType = DatabricksType::DayTimeInterval {
    start: IntervalField::Day,
    end: IntervalField::Second,
};
/// `INTERVAL YEAR TO MONTH`, the type MAKE_YM_INTERVAL gives.
pub const YEAR_TO_MONTH: DatabricksType = DatabricksType::YearMonthInterval {
    start: IntervalField::Year,
    end: IntervalField::Month,
};
/// The microseconds in an hour.
pub const MICROS_PER_HOUR: i64 = 3_600_000_000;
/// The microseconds in a minute.
pub const MICROS_PER_MINUTE: i64 = 60_000_000;
/// Months per year, as an interval counts them.
pub const MONTHS_PER_YEAR: i64 = 12;
/// Days per week, as MAKE_INTERVAL counts them.
pub const DAYS_PER_WEEK: i64 = 7;
/// The most fields MAKE_DT_INTERVAL takes: days, hours, minutes and seconds.
pub const DAY_TIME_FIELDS: usize = 4;
/// The most fields MAKE_YM_INTERVAL takes: years and months.
pub const YEAR_MONTH_FIELDS: usize = 2;
/// The most fields MAKE_INTERVAL takes: years, months, weeks, days, hours, minutes and seconds.
pub const CALENDAR_FIELDS: usize = 7;
/// The most digits an interval literal's leading field has, enough for every value BIGINT microseconds hold.
pub const INTERVAL_LEADING_DIGITS: usize = 13;
/// The error a sum of intervals raises when its partial sums may leave the type's range in some order of the rows.
pub const INEXACT_INTERVAL_SUM_ERROR: &str = "the partial sums of the intervals may leave their range, in an order no rule shows Databricks summing in";
/// The fraction digits of an interval's seconds argument, DECIMAL(18,6).
pub const INTERVAL_SECONDS_SCALE: u8 = 6;
/// The whole digits of an interval's seconds argument, DECIMAL(18,6).
pub const INTERVAL_WHOLE_SECONDS_DIGITS: u8 = 12;
/// Zone names Java reads as a zone always at offset zero; only these convert, matched exactly.
pub const UTC_ZONE_NAMES: &[&str] = &["UTC", "GMT", "UT", "Z", "Etc/UTC", "Etc/GMT"];
/// Text that might name a zone to Java's `ZoneId.of` once control characters and spaces at its ends are trimmed: a region ID, an offset with or without a `UTC`, `GMT` or `UT` prefix, or `Z`; other text is no zone.
pub const ZONE_SHAPED_TEXT: &str =
    r"[\x00-\x20]*([A-Za-z][A-Za-z0-9~/._+-]+|(UTC|GMT|UT)[+-][0-9:]+|[+-][0-9:]+|Z)[\x00-\x20]*";
/// What a raise for text that names no zone says after the rejected-argument fragment; Databricks raises INVALID_TIMEZONE.
pub const INVALID_ZONE_ERROR: &str = "the text names no time zone";
/// The error a zone name raises when no rule shows Databricks reads it as a zone at offset zero.
pub const UNREAD_ZONE_ERROR: &str = "no rule reads this zone name as Databricks reads a zone";
/// Why grouping or DISTINCT refuses an INTERVAL of months, days and microseconds: DuckDB counts 30 days as a month when comparing, Databricks compares each field.
pub const CALENDAR_EQUALITY: &str =
    "no rule groups INTERVAL values as Databricks does: DuckDB counts 30 days equal to a month";
/// What a raise for an interval whose months or days leave INT says, with no quote in it as it sits in SQL text; Databricks raises an arithmetic overflow.
pub const INTERVAL_OVERFLOW_ERROR: &str =
    "the months or days of the interval are out of range of INT";
/// The one TO_DATE format a rule reads: four digits of year, two of month and two of day.
pub const ISO_DATE_FORMAT: &str = "yyyy-MM-dd";
/// What a raise for a timestamp text no timestamp reads says after the timestamp-text fragment.
pub const INVALID_TIMESTAMP_ERROR: &str = "the text is no valid timestamp";
/// What a raise for text with no digit cast to a timestamp says after the timestamp-text fragment.
pub const DIGITLESS_TIMESTAMP_ERROR: &str = "the text read as a timestamp holds no timestamp";
/// The error text cast to a timestamp raises when no rule shows how Databricks reads it.
pub const TIMESTAMP_READING_ERROR: &str = "no rule reads this text as Databricks reads a timestamp";
/// The error fragment a malformed date raises, which the evidence reads as malformed date text.
pub const DATE_TEXT_FRAGMENT: &str = "invalid date field format";
/// What a raise for a negative count of seconds read as a timestamp says after the timestamp-text fragment.
pub const NEGATIVE_EPOCH_ERROR: &str = "a Unix timestamp must not be negative";
/// What a raise for text with no digit read as a timestamp says after the timestamp-text fragment.
pub const UNPARSED_TIMESTAMP_ERROR: &str = "the text holds no timestamp to parse";
/// The special datetime words Databricks may read as a timestamp although they hold no digit, compared after lowering and trimming.
pub const SPECIAL_DATETIME_WORDS: &[&str] = &["epoch", "now", "today", "yesterday", "tomorrow"];
/// The error fragment a malformed timestamp raises, which the evidence reads as malformed timestamp text.
pub const TIMESTAMP_TEXT_FRAGMENT: &str = "invalid timestamp field format";
/// What a raise for text with no digit cast to DATE says after the date-text fragment.
pub const DIGITLESS_DATE_ERROR: &str = "the text read as a date holds no date";
/// The error text cast to DATE raises when no rule shows how Databricks reads it.
pub const DATE_READING_ERROR: &str = "no rule reads this text as Databricks reads a date";
/// The most digits a literal has for one rounding to DOUBLE to match Databricks's exact conversion.
pub const DOUBLE_EXACT_DIGITS: usize = 15;
/// The largest DECIMAL scale whose text Java's `BigDecimal` writes without an exponent for every value, as DuckDB writes it.
pub const DECIMAL_PLAIN_SCALE: u8 = 6;
/// The length of `YYYY-MM-DD`.
pub const DATE_TEXT_LENGTH: usize = 10;
/// The length of `HH:MM:SS`.
pub const CLOCK_TEXT_LENGTH: usize = 8;
/// The most fraction digits of a second both engines keep: microseconds.
pub const MAX_FRACTION_DIGITS: usize = 6;
/// The type the parser keeps as a custom name: a wall-clock timestamp.
pub const TIMESTAMP_NTZ_NAME: &str = "TIMESTAMP_NTZ";
/// The function joining its arguments' text, which IDENTIFIER may read as a constant.
pub const CONCAT_NAME: &str = "CONCAT";
/// The type the parser keeps as a custom name: the type of a bare NULL.
pub const VOID_NAME: &str = "VOID";
/// The text values both engines read as DOUBLE's special values.
pub const SPECIAL_DOUBLE_TEXTS: &[&str] = &["NaN", "Infinity", "-Infinity"];

/// Node kinds whose columns an ungrouped-column check cannot place: windows, lambdas and subqueries.
pub const UNGROUPED_SKIPS: &[&str] = &[WINDOW_KIND, LAMBDA_KIND, "subquery", "select"];

/// The node kinds of a nested query, whose rows no recorded NULL-operand case reads.
pub const SUBQUERY_KINDS: &[&str] = &["subquery", "select"];

/// The node kind of a window frame, which a frame's refusal names.
pub const FRAME_KIND: &str = "frame";

/// The spelling a TIME literal's refusal names, which links to the TIME literal form.
pub const TIME_LITERAL_SPELLING: &str = "time_literal";
/// The length of a TIME literal of two-digit hours and minutes without seconds, `HH:MM`, which Databricks reads at zero seconds.
pub const HOURS_MINUTES_LENGTH: usize = 5;
/// The most significant bits a FLOAT holds.
pub const FLOAT_MANTISSA_BITS: u32 = 24;
/// The most significant bits a DOUBLE holds.
pub const DOUBLE_MANTISSA_BITS: u32 = 53;
/// A lambda such as `x -> x + 1`, which only a higher-order function's argument may be.
pub const LAMBDA_KIND: &str = "lambda";
/// The set operations joining query blocks.
pub const SET_OPERATION_KINDS: &[&str] = &["union", "intersect", "except"];
/// The names Databricks documents as built-in functions, one per line, which a SQL function the case creates may not take.
pub const BUILTIN_FUNCTIONS: &str = include_str!("builtin_functions.txt");
/// A higher-order function such as TRANSFORM or AGGREGATE, its lambdas' bodies converted as Databricks evaluates them per element.
pub const LAMBDA_RULE: &str = "rule.databricks.lambda";
/// What a map lambda's DuckDB parameter is named after its prefix and depth: the entry, or MAP_ZIP_WITH's key.
pub const MAP_ENTRY: &str = "entry";
/// What starts the DuckDB name of a lambda parameter, then the count of parameters around it.
pub const LAMBDA_PARAMETER_PREFIX: &str = "lambda_";
/// The higher-order functions over arrays a lambda rule converts.
pub const LAMBDA_FUNCTIONS: &[&str] = &[
    "TRANSFORM",
    "FILTER",
    "FORALL",
    "EXISTS",
    "AGGREGATE",
    "REDUCE",
    "ZIP_WITH",
    "MAP_FILTER",
    "TRANSFORM_KEYS",
    "TRANSFORM_VALUES",
    "MAP_ZIP_WITH",
];
/// The parameter name of the lambdas array rewrites emit.
pub const LAMBDA_ELEMENT: &str = "element";
/// What SEQUENCE raises for bounds further apart than BIGINT holds, where Databricks's 64-bit length arithmetic overflows and no recording shows the result.
pub const SEQUENCE_SPAN_ERROR: &str =
    "no recording shows SEQUENCE of bounds further apart than BIGINT holds";
/// What SEQUENCE raises for a step of 0 between different bounds, or a step away from the stop, as ILLEGAL_SEQUENCE_BOUNDARIES.
pub const SEQUENCE_STEP_ERROR: &str = "the step does not reach the stop of the sequence";
/// What ASSERT_TRUE without a message raises; Databricks names the assertion in its own SQL spelling, which no rule writes.
pub const ASSERTION_MESSAGE: &str = "the assertion is not true";
/// What SEQUENCE and ARRAY_REPEAT raise for more elements than an array holds, as COLLECTION_SIZE_LIMIT_EXCEEDED.
pub const ARRAY_LENGTH_ERROR: &str = "the array would hold more elements than an array holds";
/// The most elements a Databricks array holds: Spark's MAX_ROUNDED_ARRAY_LENGTH, Int.MaxValue - 15.
pub const ARRAY_LENGTH_LIMIT: i64 = 2_147_483_632;
/// The longest array of bytes the JVM allocates, HotSpot's limit of Int.MaxValue - 2: a longer string raises "Requested array size exceeds VM limit" on any machine, as recorded on either side of it for SPACE, REPEAT and RPAD.
pub const JVM_ARRAY_LIMIT: i64 = 2_147_483_645;
/// What a string longer than the JVM allocates raises, as Databricks rejects the length.
pub const JVM_ARRAY_ERROR: &str = "the string would hold more bytes than the JVM allocates";
/// The most bytes LPAD is converted to return, 2^31 - 17, the most Databricks returned before failing unpredictably.
pub const LPAD_WINDOW_LIMIT: i64 = 2_147_483_631;
/// The longest LPAD length whose string can never pass LPAD_WINDOW_LIMIT, as no character takes more than four bytes.
pub const LPAD_SAFE_LENGTH: i64 = LPAD_WINDOW_LIMIT / 4;
/// What LPAD raises past LPAD_WINDOW_LIMIT, relying on LPAD_WINDOW. It holds no quote, as it is written inside a SQL string.
pub const LPAD_WINDOW_ERROR: &str =
    "lpad_jvm_window: Databricks fails unpredictably between 2^31-17 bytes and the JVM limit";
/// What a string whose length in bytes INT cannot hold raises, as Spark's exact INT arithmetic on the length does. It holds no quote, as it is written inside a SQL string.
pub const JVM_LENGTH_OVERFLOW_ERROR: &str =
    "the length in bytes of the string is out of range of INT";
/// The length of FORMAT_NUMBER's pattern before its decimal places, `#,###,###,###,###,###,##0.`, which it builds with one more character per place.
pub const FORMAT_NUMBER_PATTERN_LENGTH: i64 = 26;
/// The lambda parameter of an element's 1-based place, such as ARRAY_DISTINCT's.
pub const LAMBDA_INDEX: &str = "slot";
/// The parameter name of the text joined so far in the lambdas that join array elements.
pub const JOINED: &str = "joined";
/// What a BIGINT count outside INT's range raises: no recording shows whether Databricks's implicit cast to INT raises or wraps.
pub const INT_COUNT_ERROR: &str =
    "the BIGINT count is outside INT's range, which no recording shows Databricks reading";
/// The array functions that compare, sort, dedup or hash elements, refused for FLOAT and DOUBLE elements.
pub const FLOAT_ELEMENT_FUNCTIONS: &[&str] = &[
    "ARRAY_CONTAINS",
    "ARRAY_DISTINCT",
    "ARRAY_EXCEPT",
    "ARRAY_INTERSECT",
    "ARRAY_MAX",
    "ARRAY_MIN",
    "ARRAY_POSITION",
    "ARRAY_REMOVE",
    "ARRAY_SORT",
    "ARRAY_UNION",
    "ARRAYS_OVERLAP",
    "SORT_ARRAY",
];
/// Why FLOAT and DOUBLE array elements are never compared, sorted, deduplicated or written as text.
pub const FLOAT_ELEMENTS: &str = "no rule compares, sorts, dedups or writes FLOAT or DOUBLE array elements as Databricks does: NaN, -0.0 and their text are unrecorded";
/// The array elements whose text DuckDB writes as Databricks returns it; strings raise on control characters.
pub const RENDERED_ELEMENTS: &[Element] = &[
    Element::String,
    Element::Boolean,
    Element::TinyInt,
    Element::SmallInt,
    Element::Int,
    Element::BigInt,
];
/// The magnitude from which Java's Float.toString keeps more digits than the shortest, 2^24, where every FLOAT is whole.
pub const JAVA_FLOAT_TEXT_LIMIT: &str = "16777216";
/// The least normal FLOAT, 2^-126; below it, and at a power of two below 10^-3, Java's Float.toString can keep more digits than the shortest.
pub const FLOAT_LEAST_NORMAL: &str = "1.1754943508222875e-38";
/// The most significant digits a FLOAT's shortest text needs, nine.
pub const FLOAT_TEXT_DIGITS: usize = 9;
/// What a FLOAT array element whose text no rule writes as Databricks does raises.
pub const FLOAT_TEXT_ERROR: &str = "no rule writes a FLOAT array element of 2^24 or more, a subnormal, a power of two below 10^-3, NaN, an infinity or -0.0 as Databricks returns it";
/// The control characters whose JSON escapes in an array no recording shows Databricks writing.
pub const CONTROL_CHARACTERS: &str = r"[\x00\x08\x0c\x0d]";
/// The error a string array holding a control character raises in DuckDB.
pub const CONTROL_ERROR: &str = "no recording shows how Databricks writes NUL, backspace, form feed or carriage return in an array";
/// How deep a tree may nest for conversion, which recurses once per level.
pub const MAX_TREE_DEPTH: usize = 128;
/// The most digits a Databricks decimal holds.
pub const MAX_DECIMAL_PRECISION: u8 = 38;
/// The smallest scale Databricks gives a decimal quotient, as Spark's `MINIMUM_ADJUSTED_SCALE`.
pub const DECIMAL_QUOTIENT_SCALE: u8 = 6;
/// The decimal type `DECIMAL` without a precision means.
pub const DEFAULT_DECIMAL: DatabricksType = DatabricksType::Decimal {
    precision: 10,
    scale: 0,
};

/// Functions DuckDB computes as Databricks does; case mapping is left out, as Java maps `ß` differently.
pub const SAME_FUNCTIONS: &[(&str, &str, Signature)] = &[
    ("ABS", "abs", Signature::SameNumber),
    ("COALESCE", "coalesce", Signature::SameType),
    ("GREATEST", "greatest", Signature::SameType),
    ("LEAST", "least", Signature::SameType),
    ("LTRIM", "ltrim", Signature::TrimSpaces),
    ("RTRIM", "rtrim", Signature::TrimSpaces),
    ("TRIM", "trim", Signature::TrimSpaces),
];

/// An overflow, which Databricks raises as `ARITHMETIC_OVERFLOW` or `CAST_OVERFLOW`.
const OVERFLOW: FailureMode = FailureMode {
    kind: ErrorKind::NumericOverflow,
    snowflake: &[],
};
/// A division by zero, which Databricks raises as `DIVIDE_BY_ZERO` or `REMAINDER_BY_ZERO`.
const DIVISION: FailureMode = FailureMode {
    kind: ErrorKind::DivisionByZero,
    snowflake: &[],
};
/// Text no number reads, a malformed cast to a number.
const NUMBER_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::NumberText,
    snowflake: &[],
};
/// Text no date reads, a malformed cast to DATE.
const DATE_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::DateText,
    snowflake: &[],
};
/// Text no timestamp reads, a malformed cast to a timestamp.
const TIMESTAMP_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::TimestampText,
    snowflake: &[],
};
/// Text no time reads, a malformed cast to TIME.
const TIME_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::TimeText,
    snowflake: &[],
};
/// Text no boolean reads, a malformed cast to BOOLEAN.
const BOOLEAN_TEXT: FailureMode = FailureMode {
    kind: ErrorKind::BooleanText,
    snowflake: &[],
};
/// An argument the function rejects, such as an index of 0.
const ARGUMENT: FailureMode = FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[],
};
/// Text no JSON reader starts, which Databricks rejects as a malformed record.
const JSON_PARSE: FailureMode = FailureMode {
    kind: ErrorKind::JsonParse,
    snowflake: &[],
};
/// A VARIANT value VARIANT_GET cannot cast to the type asked for.
const VARIANT_CAST: FailureMode = FailureMode {
    kind: ErrorKind::VariantCast,
    snowflake: &[],
};
/// An error the query raises on purpose with its own message.
const USER_RAISED_FAILURE: FailureMode = FailureMode {
    kind: ErrorKind::UserRaised,
    snowflake: &[],
};
/// A statement the warehouse does not run where the case sends it.
const UNSUPPORTED: FailureMode = FailureMode {
    kind: ErrorKind::Unsupported,
    snowflake: &[],
};
/// A drop of something missing, such as a bloom filter index or a function.
const OBJECT_NOT_FOUND: FailureMode = FailureMode {
    kind: ErrorKind::ObjectNotFound,
    snowflake: &[],
};
/// A create under a name an object already has, such as a schema or a function.
const OBJECT_EXISTS: FailureMode = FailureMode {
    kind: ErrorKind::ObjectExists,
    snowflake: &[],
};
/// How each rule's DuckDB SQL may fail as Databricks does; Databricks errors carry no Snowflake code.
pub const FAILURE_MODES: &[(&str, &[FailureMode])] = &[
    (ARITHMETIC_RULE, &[OVERFLOW]),
    (GEOMETRY_RULE, &[ARGUMENT]),
    (SAME_FUNCTION_RULE, &[OVERFLOW]),
    (DIVISION_RULE, &[DIVISION, OVERFLOW]),
    (AGGREGATE_RULE, &[OVERFLOW, ARGUMENT]),
    (WINDOW_RULE, &[ARGUMENT]),
    (
        DATE_FUNCTION_RULE,
        &[OVERFLOW, ARGUMENT, DATE_TEXT, TIMESTAMP_TEXT, TIME_TEXT],
    ),
    (COMPARISON_RULE, &[NUMBER_TEXT]),
    (BETWEEN_RULE, &[NUMBER_TEXT]),
    (IN_LIST_RULE, &[NUMBER_TEXT]),
    (CASE_RULE, &[NUMBER_TEXT]),
    (STRING_FUNCTION_RULE, &[OVERFLOW, ARGUMENT]),
    (REGEX_RULE, &[ARGUMENT]),
    (LIKE_RULE, &[ARGUMENT]),
    (ILIKE_RULE, &[ARGUMENT]),
    (NUMBER_FUNCTION_RULE, &[OVERFLOW, DIVISION, ARGUMENT]),
    (INDEX_RULE, &[ARGUMENT]),
    (MAP_RULE, &[ARGUMENT]),
    (ARRAY_LENGTH_RULE, &[ARGUMENT]),
    (RAISE_RULE, &[USER_RAISED_FAILURE]),
    (NAMESPACE_RULE, &[ARGUMENT]),
    (
        REJECTED_RULE,
        &[UNSUPPORTED, OBJECT_NOT_FOUND, OBJECT_EXISTS],
    ),
    (VARIANT_RULE, &[JSON_PARSE, VARIANT_CAST]),
    (IP_RULE, &[ARGUMENT]),
    (
        CAST_RULE,
        &[
            OVERFLOW,
            NUMBER_TEXT,
            DATE_TEXT,
            TIMESTAMP_TEXT,
            TIME_TEXT,
            BOOLEAN_TEXT,
        ],
    ),
];

/// The bits in one Databricks bitmap, which BITMAP_BIT_POSITION and BITMAP_BUCKET_NUMBER split a value by.
pub const BITMAP_BITS: u16 = 32768;
/// What BITMAP_CONSTRUCT_AGG raises, after the argument-rejected fragment, for a bit position outside a bitmap.
pub const BITMAP_POSITION_ERROR: &str = "the bit position is outside the bitmap";
/// What COUNTER_DIFF raises for a negative counter value, which Databricks rejects.
pub const NEGATIVE_COUNTER_ERROR: &str = "the counter value is negative";
/// The largest BIGINT, where Java's cast of a larger DOUBLE saturates.
pub const BIGINT_MAX: &str = "9223372036854775807";
/// The smallest BIGINT, where Java's cast of a smaller DOUBLE saturates.
pub const BIGINT_MIN: &str = "-9223372036854775808";
/// The digits CONV reads and writes, upper case, by value.
pub const BASE_DIGITS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// [`BASE_DIGITS`] with lower-case letters, which CONV also reads.
pub const LOWER_BASE_DIGITS: &str = "0123456789abcdefghijklmnopqrstuvwxyz";
/// 2^64, one more than the largest unsigned 64-bit value CONV computes in.
pub const UNSIGNED_SPAN: &str = "18446744073709551616";
/// 2^63, from which CONV's unsigned 64-bit value is negative as a signed one.
pub const SIGN_BIT: &str = "9223372036854775808";
/// The lambda parameter of a running total, such as CONV's value as it reads each digit.
pub const LAMBDA_TOTAL: &str = "total";
/// The lambda parameter of a hash as it reads each byte or word.
pub const LAMBDA_HASHED: &str = "hashed";
/// The lambda parameter of xxHash64's four accumulators.
pub const LAMBDA_ACCUMULATORS: &str = "accumulators";
/// Java's `Math.E` as a DuckDB DOUBLE: its shortest decimal text, which reads back as the same DOUBLE.
pub const EULER: &str = "CAST('2.718281828459045' AS DOUBLE)";
/// The largest argument FACTORIAL takes; it returns NULL above it, as 21! exceeds BIGINT.
pub const FACTORIAL_MAX: u8 = 20;

/// The modulus CHR takes its code by: it returns the character of the code's low byte.
pub const CHR_MODULUS: u16 = 256;
/// The pad LPAD and RPAD use when none is given, a space.
pub const DEFAULT_PAD: &str = "' '";
/// The length SUBSTR takes when none is given, INT's largest.
pub const SUBSTRING_LENGTH: &str = "2147483647";
/// The years whose every day both engines hold as a date, well inside DuckDB's and Java's day counts.
pub const DATE_YEARS: (i32, i32) = (-5_000_000, 5_000_000);
/// The largest year Java's dates take; Databricks raises for a field past it.
pub const JAVA_YEAR_MAX: i64 = 999_999_999;
/// What a raise for a date or time field out of bounds says after the rejected-argument fragment.
pub const FIELD_BOUNDS_ERROR: &str = "a date or time field is out of bounds";
/// The years whose every second both engines hold as a timestamp; the year on each side holds only part.
pub const TIMESTAMP_YEARS: (i32, i32) = (-290_307, 294_246);
/// Microseconds per second.
pub const MICROS_PER_SECOND: i64 = 1_000_000;
/// Nanoseconds per second, which Databricks counts a DOUBLE of seconds in before truncating.
pub const NANOS_PER_SECOND: i64 = 1_000_000_000;
/// Nanoseconds per microsecond.
pub const NANOS_PER_MICRO: i64 = 1_000;
/// Microseconds per millisecond.
pub const MICROS_PER_MILLI: i64 = 1_000;
/// The units TRUNC takes, by DuckDB's date part; weeks start on Monday in both engines.
pub const DATE_TRUNC_UNITS: &[(&str, &[&str])] = &[
    ("year", &["YEAR", "YYYY", "YY"]),
    ("quarter", &["QUARTER"]),
    ("month", &["MONTH", "MM", "MON"]),
    ("week", &["WEEK"]),
];
/// Raised for TIME_BUCKET of a time before 1970, whose bucket no recording shows Databricks counting.
pub const TIME_BUCKET_ORIGIN_ERROR: &str =
    "no rule writes TIME_BUCKET of a time before 1970-01-01, which no recording shows";
/// The fields DATE_PART names other than SECOND, as Spark spells them, with the DuckDB SQL of each and whether it needs a time of day.
pub const DATE_PART_FIELDS: &[(&[&str], &str, bool)] = &[
    (&["YEAR", "Y", "YEARS", "YR", "YRS"], "year({x})", false),
    (&["QUARTER", "QTR"], "quarter({x})", false),
    (&["MONTH", "MON", "MONS", "MONTHS"], "month({x})", false),
    (&["WEEK", "W", "WEEKS"], "weekofyear({x})", false),
    (&["DAY", "D", "DAYS"], "day({x})", false),
    (&["DAYOFWEEK", "DOW"], "dayofweek({x}) + 1", false),
    (&["DAYOFWEEK_ISO", "DOW_ISO"], "isodow({x})", false),
    (&["DOY"], "dayofyear({x})", false),
    (&["HOUR", "H", "HOURS", "HR", "HRS"], "hour({x})", true),
    (
        &["MINUTE", "M", "MIN", "MINS", "MINUTES"],
        "minute({x})",
        true,
    ),
];
/// DATE_PART's spellings of SECOND, whose value keeps its microseconds as DECIMAL(8,6).
pub const DATE_PART_SECONDS: &[&str] = &["SECOND", "S", "SEC", "SECONDS", "SECS"];
/// The units `TIME_TRUNC` names, each with the microseconds it truncates to.
pub const TIME_TRUNC_UNITS: &[(&str, i64)] = &[
    ("HOUR", 3_600_000_000),
    ("MINUTE", 60_000_000),
    ("SECOND", 1_000_000),
    ("MILLISECOND", 1_000),
    ("MICROSECOND", 1),
];
/// What `TIME_TRUNC` raises for a unit it does not name, as Databricks's `INVALID_PARAMETER_VALUE.TIME_UNIT`.
pub const TIME_UNIT_ERROR: &str =
    "the unit is none of 'HOUR', 'MINUTE', 'SECOND', 'MILLISECOND' and 'MICROSECOND'";
/// What `TIME_TRUNC` raises for a unit written in another case or with spaces, whose reading no recording shows.
pub const TIME_UNIT_SPELLING_ERROR: &str = "no recording shows how Databricks reads a TIME_TRUNC unit written in another case or with spaces";
/// The units DATE_TRUNC takes, by DuckDB's date part.
pub const TIMESTAMP_TRUNC_UNITS: &[(&str, &[&str])] = &[
    ("year", &["YEAR", "YYYY", "YY"]),
    ("quarter", &["QUARTER"]),
    ("month", &["MONTH", "MM", "MON"]),
    ("week", &["WEEK"]),
    ("day", &["DAY", "DD"]),
    ("hour", &["HOUR"]),
    ("minute", &["MINUTE"]),
    ("second", &["SECOND"]),
    ("millisecond", &["MILLISECOND"]),
    ("microsecond", &["MICROSECOND"]),
];
/// Seconds per day.
pub const SECONDS_PER_DAY: i64 = 86_400;
/// The seconds of an hour.
pub const SECONDS_PER_HOUR: i64 = 3_600;
/// The seconds of a minute.
pub const SECONDS_PER_MINUTE: i64 = 60;
/// The seconds MONTHS_BETWEEN counts a month's fraction by, 31 days, as a DOUBLE.
pub const SECONDS_PER_MONTH: &str = "2.6784e6";
/// What MONTHS_BETWEEN scales its result by before rounding it to a whole number: 8 places.
pub const MONTHS_BETWEEN_SCALE: &str = "1e8";
/// 2^63, at or above which a Java cast of a DOUBLE to BIGINT saturates.
pub const BIGINT_SPAN_DOUBLE: &str = "9.223372036854775808e18";
/// The names NEXT_DAY reads, upper-cased, for each weekday from Monday, ISO day 1.
pub const WEEKDAY_NAMES: &[&[&str]] = &[
    &["MO", "MON", "MONDAY"],
    &["TU", "TUE", "TUESDAY"],
    &["WE", "WED", "WEDNESDAY"],
    &["TH", "THU", "THURSDAY"],
    &["FR", "FRI", "FRIDAY"],
    &["SA", "SAT", "SATURDAY"],
    &["SU", "SUN", "SUNDAY"],
];
/// What a raise for a weekday name NEXT_DAY does not read says after the rejected-argument fragment.
pub const WEEKDAY_ERROR: &str = "the text names no day of the week";
/// What a raise for a bit position outside the value's width says after the rejected-argument fragment.
pub const BIT_POSITION_ERROR: &str = "the bit position is outside the value";
/// What a shift by a BIGINT count outside INT raises, where no rule shows whether Databricks casts the count or raises.
pub const SHIFT_COUNT_ERROR: &str =
    "the shift count is outside INT, where no rule shows how Databricks reads it";
/// The seconds since 1970 of 0001-01-01 00:00:00 and 9999-12-31 23:59:59, whose years Java writes as four digits.
pub const UNIX_SECONDS_YEARS_1_TO_9999: (i64, i64) = (-62_135_596_800, 253_402_300_799);
/// The Java datetime pattern letters DATE_FORMAT takes, by count, with the `strftime` field that writes them alike.
pub const DATE_PATTERN_LETTERS: &[(&str, &str)] = &[
    ("yyyy", "%Y"),
    ("yy", "%y"),
    ("MMMM", "%B"),
    ("MMM", "%b"),
    ("MM", "%m"),
    ("M", "%-m"),
    ("dd", "%d"),
    ("d", "%-d"),
    ("DDD", "%j"),
    ("EEEE", "%A"),
    ("EEE", "%a"),
    ("E", "%a"),
    ("a", "%p"),
    ("HH", "%H"),
    ("H", "%-H"),
    ("hh", "%I"),
    ("h", "%-I"),
    ("mm", "%M"),
    ("m", "%-M"),
    ("ss", "%S"),
    ("s", "%-S"),
    ("SSS", "%g"),
    ("SSSSSS", "%f"),
];
/// The Java pattern letters of [`DATE_PATTERN_LETTERS`] that write a time of day, the only ones DATE_FORMAT of a TIME is converted with.
pub const TIME_PATTERN_LETTERS: &[&str] = &[
    "a", "HH", "H", "hh", "h", "mm", "m", "ss", "s", "SSS", "SSSSSS",
];
/// The date a TIME is written on as a timestamp, which a pattern of [`TIME_PATTERN_LETTERS`] never shows.
pub const TIME_EPOCH_DATE: &str = "DATE '1970-01-01'";
/// What TO_CHAR raises for a value with more digits than its format, which Spark writes as `#` and no recording shows.
pub const NUMBER_FORMAT_OVERFLOW_ERROR: &str =
    "the value has more digits than the number format, which no recording shows Databricks writing";
/// What TO_CHAR raises for zero under a format without fraction digits, which Spark versions write differently.
pub const ZERO_FORMAT_ERROR: &str = "zero under a number format without fraction digits is written differently across Spark versions";
/// What TO_NUMBER raises for text its format does not match.
pub const NUMBER_FORMAT_MISMATCH_ERROR: &str = "the text does not match the number format";
/// What TO_NUMBER raises for text holding a digit or space outside ASCII, which Java may read and no rule does.
pub const UNREAD_NUMBER_TEXT_ERROR: &str =
    "the text holds a digit or space outside ASCII, which no rule reads as Databricks does";
/// The ASCII characters Java's `Character.isWhitespace` accepts, as the inside of a regular-expression class.
pub const JAVA_ASCII_WHITESPACE: &str = "\\t\\n\\x0B\\f\\r\\x1C-\\x1F ";
/// The error FROM_UNIXTIME raises for a time whose year no rule shows Databricks writing.
pub const UNFORMATTED_YEAR_ERROR: &str =
    "the year of the time is outside those no rule shows Databricks writing";
/// 2^53, below which a sum of integers as DOUBLE is exact in any order, as Databricks sums them.
pub const DOUBLE_EXACT_INTEGERS: &str = "9007199254740992";
/// The error AVG of integers raises for a total too large to sum exactly as DOUBLE.
pub const INEXACT_SUM_ERROR: &str =
    "the total is too large for an exact DOUBLE sum no rule shows Databricks matching";
/// What MEDIAN of DOUBLE values raises where its middle value is a zero of either sign: Spark orders -0.0 and 0.0 as equal, DuckDB apart.
pub const MEDIAN_ZERO_ERROR: &str =
    "the median is a zero whose sign depends on how equal zeros are ordered";
/// The date day counts start from.
pub const EPOCH_DATE: &str = "1970-01-01";
/// 2^31: an INT day count wraps past it, as Databricks's DATE_ADD does.
pub const INT_RANGE: u64 = 2_147_483_648;
/// 2^32, the span of INT values.
pub const INT_SPAN: u64 = 4_294_967_296;

/// The aggregates converted, with the DuckDB function computing each.
pub const AGGREGATES: &[(&str, &str)] = &[
    ("COLLECT_LIST", "list"),
    ("ARRAY_AGG", "list"),
    ("COUNT", "count"),
    ("MIN", "min"),
    ("MAX", "max"),
    ("SUM", "sum"),
    ("BOOL_AND", "bool_and"),
    ("EVERY", "bool_and"),
    ("BOOL_OR", "bool_or"),
    ("SOME", "bool_or"),
    ("ANY", "bool_or"),
    ("COUNT_IF", "count_if"),
    ("AVG", "avg"),
    ("MEAN", "avg"),
    ("TRY_AVG", "avg"),
    ("TRY_SUM", "sum"),
    ("MEDIAN", "median"),
    ("BIT_AND", "bit_and"),
    ("BIT_OR", "bit_or"),
    ("BIT_XOR", "bit_xor"),
    ("BITMAP_OR_AGG", "bit_or"),
    ("BITMAP_AND_AGG", "bit_and"),
    ("BITMAP_CONSTRUCT_AGG", "bitstring_agg"),
    ("VECTOR_SUM", "list"),
    ("VAR_POP", "var_pop"),
    ("VAR_SAMP", "var_samp"),
    ("VARIANCE", "var_samp"),
    ("STDDEV_SAMP", "stddev_samp"),
    ("STDDEV", "stddev_samp"),
    ("STD", "stddev_samp"),
    ("STDDEV_POP", "stddev_pop"),
];
/// The divergence of VAR_POP, whose result depends on the order rows arrive, as in Databricks.
pub const MOMENT_ORDER: &str = "central_moment_order";
/// The divergence of the two-pass VAR_SAMP, STDDEV_SAMP, STDDEV_POP and their aliases.
pub const MOMENT_SPREAD: &str = "moment_spread";
/// The sample moments, dividing by one less than the count: VAR_SAMP, STDDEV_SAMP and aliases.
pub const SAMPLE_MOMENTS: &[&str] = &["VAR_SAMP", "VARIANCE", "STDDEV_SAMP", "STDDEV", "STD"];
/// The moments whose result is a standard deviation, the square root of the variance.
pub const DEVIATIONS: &[&str] = &["STDDEV_SAMP", "STDDEV", "STD", "STDDEV_POP"];

/// The functions named after a type, which cast their one argument to it.
pub const CAST_FUNCTIONS: &[(&str, DatabricksType)] = &[
    ("BOOLEAN", DatabricksType::Boolean),
    ("TINYINT", DatabricksType::TinyInt),
    ("SMALLINT", DatabricksType::SmallInt),
    ("INT", DatabricksType::Int),
    ("BIGINT", DatabricksType::BigInt),
    ("FLOAT", DatabricksType::Float),
    ("DOUBLE", DatabricksType::Double),
    ("DECIMAL", DEFAULT_DECIMAL),
    ("STRING", DatabricksType::String),
    ("BINARY", DatabricksType::Binary),
    ("DATE", DatabricksType::Date),
    ("TIMESTAMP", DatabricksType::Timestamp),
    ("TIME", DatabricksType::Time),
];

/// The names of `TIMESTAMPADD`, whose first argument is a datetime unit keyword.
pub const UNIT_ADD_NAMES: [&str; 3] = ["TIMESTAMPADD", "DATEADD", "DATE_ADD"];
/// Every function taking a datetime unit keyword first, when called with three arguments.
pub const UNIT_FUNCTIONS: [&str; 7] = [
    "TIMESTAMPADD",
    "DATEADD",
    "DATE_ADD",
    "TIMESTAMPDIFF",
    "DATEDIFF",
    "DATE_DIFF",
    "TIMEDIFF",
];
/// The datetime units of a fixed length, with the microseconds each holds.
pub const TIME_UNITS: [(&str, i64); 7] = [
    ("MICROSECOND", 1),
    ("MILLISECOND", 1_000),
    ("SECOND", 1_000_000),
    ("MINUTE", 60_000_000),
    ("HOUR", 3_600_000_000),
    ("DAY", 86_400_000_000),
    ("WEEK", 604_800_000_000),
];
/// TIME_DIFF, whose unit Databricks reads as a string, so a unit keyword written as a name is a column it cannot resolve.
pub const TIME_DIFF_NAME: &str = "TIME_DIFF";
/// The microseconds of TIME_DIFF's largest unit, an hour; a TIME spans less than a day.
pub const TIME_DIFF_UNIT_MICROS: i64 = 3_600_000_000;
/// The datetime units counted in months, with the months each holds.
pub const MONTH_UNITS: [(&str, i64); 3] = [("MONTH", 1), ("QUARTER", 3), ("YEAR", 12)];
/// The unit TIMESTAMPADD reads as DAY and TIMESTAMPDIFF rejects.
pub const UNIT_DAY_ALIAS: &str = "DAYOFYEAR";
/// Microseconds in 10,000 years of 366 days: a unit count past it leaves the years the rules read.
pub const UNIT_SPAN_MICROS: i64 = 10_000 * 366 * 86_400_000_000;
/// Months in 10,000 years.
pub const UNIT_SPAN_MONTHS: i64 = 120_000;
/// The years datetime unit arithmetic reads; outside them it raises.
pub const UNIT_YEARS: (i32, i32) = (1, 9_999);
/// What a raise for datetime unit arithmetic outside `UNIT_YEARS` says.
pub const UNIT_RANGE_ERROR: &str =
    "no rule reads datetime unit arithmetic outside the years 1 to 9999";
/// How many arguments a call taking a datetime unit keyword first has.
pub const UNIT_ARGUMENTS: usize = 3;
/// The fraction digits of Databricks's TIME, which DuckDB's TIME holds alike: microseconds.
pub const TIME_PRECISION: u64 = 6;
/// The name a `TIMESTAMP_LTZ '...'` literal casts its text to: Databricks's TIMESTAMP.
pub const TIMESTAMP_LTZ_NAME: &str = "TIMESTAMP_LTZ";
/// The format `yyyy-MM-dd HH:mm:ss` that `TO_UNIX_TIMESTAMP` reads text in by default.
pub const DEFAULT_TIMESTAMP_FORMAT: &str = "yyyy-MM-dd HH:mm:ss";
/// The format `yyyy-MM-dd` of a date alone, read by `TO_UNIX_TIMESTAMP` as midnight UTC.
pub const DATE_ONLY_FORMAT: &str = "yyyy-MM-dd";
/// The precision of the DECIMAL seconds `MAKE_TIME` takes, DECIMAL(16, 6), wider seconds being refused.
pub const MAKE_TIME_SECONDS_PRECISION: u8 = 16;
/// Why `UNIX_NANOS` is a rejection: Databricks takes only a TIMESTAMP of 7 to 9 fraction digits, and every timestamp here holds microseconds.
pub const NANOS_TIMESTAMP_ERROR: &str = "UNIX_NANOS takes a TIMESTAMP of 7 to 9 fraction digits, so Databricks rejects a microsecond TIMESTAMP or TIMESTAMP_NTZ and text";
/// The field of a query block holding its WINDOW clause's named window definitions.
pub const WINDOW_CLAUSE_FIELD: &str = "windows";
/// The calls Databricks rejects when it compiles the query, one `NAME(TYPES)` per line, each a recorded compile-class error.
pub const RECORDED_REJECTIONS: &str = include_str!("recorded_rejections.txt");
/// The field of a query block holding its SELECT list, the only place a WINDOW definition is inlined.
pub const SELECT_LIST_FIELD: &str = "expressions";
/// The field of an `OVER` clause naming a WINDOW definition rather than giving its own specification.
pub const WINDOW_NAME_FIELD: &str = "window_name";
/// The node kind of a nested query block, which inlines only its own WINDOW clause.
pub const QUERY_BLOCK_FIELD: &str = "select";
/// Why `COUNTER_DIFF` without `OVER` is a rejection: Databricks reads it only as a window function.
pub const UNWINDOWED_COUNTER_ERROR: &str =
    "COUNTER_DIFF is a window function, so Databricks rejects it without OVER";
/// The rule converting an effect case's tables and views.
pub const DDL_RULE: &str = "rule.databricks.ddl";
/// The rule converting the rows an effect case inserts, updates, merges and deletes.
pub const DML_RULE: &str = "rule.databricks.dml";
/// The rule converting an effect case's transactions, time zone and session variables.
pub const SESSION_RULE: &str = "rule.databricks.session";
/// The rule converting the catalogs and schemas an effect case creates, drops and moves the session to, which raises for a DROP SCHEMA Databricks rejects.
pub const NAMESPACE_RULE: &str = "rule.databricks.namespace";
/// The rule converting statements Databricks rejects where an effect case runs them into DuckDB SQL raising the same kind of error.
pub const REJECTED_RULE: &str = "rule.databricks.rejected_statement";
/// The statements `BEGIN ATOMIC` may hold, by the parser's node: writes of a table's rows, each naming the table it writes in its `table` field.
pub const ATOMIC_STATEMENTS: &[&str] = &["insert", "update", "delete"];
/// What starts the name of the DuckDB index a converted `DROP BLOOMFILTER INDEX` drops, which no conversion creates.
pub const BLOOM_FILTER_INDEX_PREFIX: &str = "sqlbabel_bloomfilter_";
/// The statistics `ANALYZE TABLES` computes of every table in a schema, which no rule reads otherwise.
pub const ANALYZE_TABLES_STATISTICS: &[&str] = &["COMPUTE STATISTICS", "COMPUTE STATISTICS NOSCAN"];
/// The utility kind of `ANALYZE TABLES COMPUTE STATISTICS` written without a schema, whose operands are only `NOSCAN`.
pub const ANALYZE_TABLES_COMPUTED: &str = "ANALYZE TABLES COMPUTE STATISTICS";
/// The option `ANALYZE TABLES ... COMPUTE STATISTICS` may end with, which skips reading the rows.
pub const NOSCAN_OPTION: &str = "NOSCAN";
/// The rule converting caching, statistics and refreshes of a table the case created, which change nothing a later read sees.
pub const MAINTENANCE_RULE: &str = "rule.databricks.maintenance";
/// The statistics `ANALYZE TABLE` computes that no rule reads otherwise: of the table, or of all its columns too.
pub const ANALYZE_STATISTICS: &[&str] =
    &["COMPUTE STATISTICS", "COMPUTE STATISTICS FOR ALL COLUMNS"];
/// The probe reading the tables and views of the case's schema.
pub const TABLES_PROBE: &str = "tables";
/// Where a CREATE SCHEMA's tree holds the one name it creates.
pub const CREATED_SCHEMA_NAME: &str = "/create_schema/name/0/name";
/// Where a CREATE SCHEMA's tree holds the parts of the name it creates.
pub const CREATED_SCHEMA_PARTS: &str = "/create_schema/name";
/// Where a utility statement's tree holds the words the parser keeps for it.
pub const UTILITY_KIND: &str = "/utility_statement/kind";
/// The words the parser keeps for `CREATE CATALOG`.
pub const CREATE_CATALOG: &str = "CREATE CATALOG";
/// Where a CREATE CATALOG's tree holds the name it creates.
pub const CREATED_CATALOG_NAME: &str = "/utility_statement/operands/0/table/name/name";
/// The schema Databricks creates in every new catalog, where `USE CATALOG` moves the session.
pub const DEFAULT_SCHEMA: &str = "default";
/// The catalogs Databricks or DuckDB holds before a case runs, which a case's CREATE CATALOG would find.
pub const EXISTING_CATALOGS: &[&str] = &[
    "memory",
    "system",
    "temp",
    "main",
    "hive_metastore",
    "samples",
];
/// The DuckDB database a replay runs in, which holds the case's schema.
pub const HOME_DATABASE: &str = "memory";
/// The DuckDB schema a replay runs in, the case's schema.
pub const HOME_SCHEMA: &str = "main";
/// The message of the error converted SQL raises for `DROP SCHEMA` without CASCADE of a schema still holding objects, which Databricks rejects as an invalid parameter.
pub const SCHEMA_NOT_EMPTY_ERROR: &str = "DROP SCHEMA without CASCADE of a schema holding objects:";
/// The statements a case may run after `USE` moved the session out of its schema: those whose names resolve where it moved to, by the parser's node.
pub const MOVED_STATEMENTS: &[&str] =
    &["use", "show", "create_table", "insert", "utility_statement"];
/// The statements a case may run after it created a materialized view, by the parser's node: those that neither drop, replace nor describe it, each naming the table it writes in its `table` field; a utility statement only as `MATERIALIZED_VIEW_UTILITIES`.
pub const MATERIALIZED_STATEMENTS: &[&str] = &[
    "create_table",
    "insert",
    "update",
    "delete",
    "utility_statement",
];
/// The utility statements that create, alter or refresh a materialized view.
pub const MATERIALIZED_VIEW_UTILITIES: &[&str] = &[
    "CREATE MATERIALIZED VIEW",
    REPLACE_MATERIALIZED_VIEW,
    ALTER_MATERIALIZED_VIEW,
    REFRESH_MATERIALIZED_VIEW,
];
/// The utility statement replacing a materialized view.
pub const REPLACE_MATERIALIZED_VIEW: &str = "CREATE OR REPLACE MATERIALIZED VIEW";
/// The utility statement scheduling a materialized view.
pub const ALTER_MATERIALIZED_VIEW: &str = "ALTER MATERIALIZED VIEW";
/// The utility statement refreshing a materialized view.
pub const REFRESH_MATERIALIZED_VIEW: &str = "REFRESH MATERIALIZED VIEW";
/// The refresh policies `CREATE MATERIALIZED VIEW` may name: each decides only how a later refresh runs, not the rows it returns when created.
pub const REFRESH_POLICIES: &[&str] = &[
    "REFRESH POLICY INCREMENTAL",
    "REFRESH POLICY FULL",
    "REFRESH POLICY AUTO",
];
/// The units a materialized view's `SCHEDULE EVERY n unit` may name, and the largest `n` Databricks accepts for each.
pub const SCHEDULE_UNITS: &[(&str, u64)] = &[
    ("HOUR", 72),
    ("HOURS", 72),
    ("DAY", 31),
    ("DAYS", 31),
    ("WEEK", 8),
    ("WEEKS", 8),
];
/// The statements a case may run after it defined an informational foreign key: those that neither drop, replace, rename nor describe the tables and keys it ties, by the parser's node.
pub const FOREIGN_KEYED_STATEMENTS: &[&str] = &["create_table", "insert"];
/// The column `SHOW CATALOGS` returns each catalog's name in.
pub const SHOWN_CATALOG_COLUMN: &str = "catalog";
/// The column `SHOW SCHEMAS` and `SHOW DATABASES` return each schema's name in.
pub const SHOWN_SCHEMA_COLUMN: &str = "databaseName";
/// The statement kind that may write a temporary table: the recordings show only INSERT doing so.
pub const TEMPORARY_WRITE_KIND: &str = "insert";
/// The parser's node of an INSERT.
pub const INSERT_KIND: &str = "insert";
/// The parser's node of a statement it reads only as words and operands, such as CLEAR CACHE or REFRESH.
pub const UTILITY_STATEMENT_KIND: &str = "utility_statement";
/// The field of a query block holding its common tables.
pub const COMMON_TABLES_FIELD: &str = "with";
/// The operands of a comparison node.
pub const COMPARISON_OPERANDS: &[&str] = &["left", "right"];
/// The DuckDB catalog that holds temporary tables.
pub const TEMPORARY_CATALOG: &str = "temp";
/// The probe reading session settings.
pub const SESSION_PROBE: &str = "session";
/// The one setting a session probe reads.
pub const TIME_ZONE_SETTING: &str = "timezone";
/// DuckDB's tables and views with their comments, as the Databricks tables probe reads them: of the session's catalog, which leaves out the temporary tables DuckDB keeps in its `temp` catalog, as Databricks leaves them out.
pub const TABLES_QUERY: &str = "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, \
     table_name AS name, TABLE_COMMENT AS comment FROM information_schema.tables \
     WHERE table_catalog = current_database() AND table_schema = current_schema() ORDER BY 1, 2";
/// `TABLES_QUERY` reading the case's schema by name, as after `USE` moved the session.
pub const HOME_TABLES_QUERY: &str = "SELECT CASE table_type WHEN 'VIEW' THEN 'view' ELSE 'table' END AS kind, \
     table_name AS name, TABLE_COMMENT AS comment FROM information_schema.tables \
     WHERE table_catalog = 'memory' AND table_schema = 'main' ORDER BY 1, 2";
/// The zone a Databricks warehouse session starts in, which its probe reads as `Etc/UTC` and an explicit `SET TIME ZONE 'UTC'` as `UTC`.
pub const SESSION_START: &str = "SET TimeZone = 'Etc/UTC'";
/// DuckDB's time zone, as the Databricks session probe reads it.
pub const SESSION_QUERY: &str = "SELECT 'timezone' AS name, current_setting('TimeZone') AS value";
/// The settings that change only how the warehouse splits files, reuses cached results or labels queries, never a statement's result, so their SET and RESET change nothing on DuckDB: each with whether its value is a boolean.
pub const INERT_SETTINGS: &[(&str, InertValue)] = &[
    ("MAX_FILE_PARTITION_BYTES", InertValue::ByteSize),
    ("USE_CACHED_RESULT", InertValue::Boolean),
    ("QUERY_TAGS", InertValue::Tag),
    ("STATEMENT_TIMEOUT", InertValue::Seconds),
];
/// The longest statement timeout Databricks accepts, in seconds.
pub const STATEMENT_TIMEOUT_MAX: u64 = 172_800;
/// The settings whose SET changes how Databricks evaluates later statements, which no rule converts while set; a RESET restores the default.
pub const EVALUATION_SETTINGS: &[&str] = &["ANSI_MODE", "LEGACY_TIME_PARSER_POLICY"];
/// The settings `RESET` names to restore the session's time zone.
pub const TIME_ZONE_RESETS: &[&str] = &["TIMEZONE", "TIME ZONE"];
/// The statements a session under `SET COLLATION UTF8_LCASE` may run, by the parser's node: an INSERT, and the session statements.
pub const LOWER_CASE_SESSION_STATEMENTS: &[&str] = &[
    "insert",
    "set_statement",
    "reset_statement",
    "utility_statement",
];
/// The comparison nodes whose string literal operands a UTF8_LCASE session compares by their lower case.
pub const COMPARISON_KINDS: &[&str] = &["eq", "neq", "lt", "lte", "gt", "gte", "null_safe_eq"];
/// The units a byte size may end with, compared without case.
pub const BYTE_SIZE_UNITS: &[&str] = &["", "b", "k", "kb", "m", "mb", "g", "gb", "t", "tb"];
/// What a statement converts to when nothing a probe or a later statement reads changes on DuckDB: it reports no count.
pub const INERT_STATEMENT: &str = "CHECKPOINT";
/// The longest table, view or variable name an effect case defines.
pub const MAX_EFFECT_NAME_BYTES: usize = 63;
/// The table format every effect case's tables use, Databricks's default.
pub const DELTA_FORMAT: &str = "DELTA";
/// The table property that lets a table's columns have defaults.
pub const COLUMN_DEFAULTS_PROPERTY: &str = "delta.feature.allowColumnDefaults";
/// The table property that commits a table through the catalog, which transactions need.
pub const CATALOG_MANAGED_PROPERTY: &str = "delta.feature.catalogManaged";
/// The table property that names columns by name in the files, which dropping and renaming columns need.
pub const COLUMN_MAPPING_PROPERTY: &str = "delta.columnMapping.mode";
/// The value of a feature property that turns the feature on.
pub const FEATURE_SUPPORTED: &str = "supported";
/// The column mapping mode that lets columns be dropped and renamed.
pub const COLUMN_MAPPING_NAME: &str = "name";
/// The prefixes of the property keys Databricks reserves; a key without one is the user's own, which changes nothing.
pub const RESERVED_PROPERTY_PREFIXES: &[&str] = &[
    "delta.", "spark.", "option.", "external", "location", "owner", "provider", "comment",
];
/// The spellings of the time zone setting in `SET`.
pub const TIME_ZONE_NAMES: &[&str] = &["TIME ZONE", "TIMEZONE"];
/// ICU's placeholder for a zone it does not know: DuckDB sets it without an error and reads times in UTC there.
pub const UNKNOWN_ICU_ZONE: &str = "Etc/Unknown";
/// The zone both engines name alike besides `Area/Place` names.
pub const UTC_ZONE: &str = "UTC";
/// Why a statement reading or writing times is refused once the script sets a zone other than UTC, before the zone.
pub const SCRIPT_ZONE_REASON: &str = "session_zone: no rule converts a statement reading or writing times after the script sets the session time zone to";
/// The functions a statement may call under a session zone other than UTC: those recorded reading times in that zone as DuckDB, set to it, reads them.
pub const ZONE_RECORDED_READS: &[&str] = &["FROM_UNIXTIME", "HOUR", "TO_DATE"];
/// The calls of ZONE_RECORDED_READS recorded reading ZONE_RECORDED_INSTANT of a literal under a session zone.
pub const ZONE_INSTANT_READERS: &[&str] = &["HOUR", "TO_DATE"];
/// The instant ZONE_INSTANT_READERS are recorded reading under a session zone.
pub const ZONE_RECORDED_INSTANT: &str = "TIMESTAMP_SECONDS";
/// The node kinds of a call, whose `name` ZONE_RECORDED_READS is matched against.
pub const CALL_KINDS: &[&str] = &["function", "aggregate_function"];
/// The literal kinds TIMESTAMP, on both sides of `=`, and ZONE_RECORDED_INSTANT are recorded reading under any session zone: epoch seconds, an instant.
pub const ZONE_RECORDED_TIMESTAMP_ARGUMENTS: &[&str] = &["number"];
/// The literal kind TIMESTAMP reads as the start of its day in the session zone, recorded only under ZONE_RECORDED_MIDNIGHTS.
pub const ZONE_MIDNIGHT_ARGUMENT: &str = "date";
/// The session zones recorded reading a DATE's start of day as DuckDB does: zones whose local midnight is never repeated. Where a transition repeats midnight, DuckDB takes the later offset and Java's start of day probably the earlier one.
pub const ZONE_RECORDED_MIDNIGHTS: &[&str] = &["Asia/Kolkata"];
/// Why, after the zone: the conversions of times hold for a UTC session only, beyond ZONE_RECORDED_READS.
pub const SCRIPT_ZONE_DETAIL: &str =
    "where Databricks reads and writes times in that zone and the converted SQL reads them in UTC";
/// The node of the keyword `DEFAULT` written in a value's place.
pub const DEFAULT_KEYWORD_KIND: &str = "default_keyword";
/// The node of a bare keyword, such as `DEFAULT` or `DELETE`.
pub const KEYWORD_KIND: &str = "var";
/// The keyword `DEFAULT`.
pub const DEFAULT_KEYWORD: &str = "DEFAULT";
/// The MERGE action `DELETE`.
pub const DELETE_KEYWORD: &str = "DELETE";
/// The MERGE action `INSERT`.
pub const INSERT_KEYWORD: &str = "INSERT";
/// The node of `*`.
pub const STAR_KIND: &str = "star";
/// The node of `NULL`.
pub const NULL_KIND: &str = "null";
/// What a `COMMENT ON` names when it comments on a table.
pub const TABLE_COMMENT_KIND: &str = "TABLE";
/// The name of the one-row relation a `SET VAR (...) = (query)` reads each variable's column from.
pub const QUERY_ROW_NAME: &str = "sqlbabel_set_row";

/// The name an `INSERT ... REPLACE USING` reads its query's rows by while it deletes the rows they match.
pub const REPLACE_SOURCE: &str = "sqlbabel_replace_source";
/// The keywords of `EXECUTE IMMEDIATE`, whose one string literal holds the statement it runs.
pub const EXECUTE_IMMEDIATE: &str = "EXECUTE IMMEDIATE";
/// What names an unaliased column of an INSERT's query, followed by its position: the INSERT writes it by position, so no name reaches Databricks' result.
pub const POSITIONAL_COLUMN: &str = "sqlbabel_column_";
/// Why a read of a UTF8_LCASE column is refused anywhere but as a comparison's side, a NULL test's subject or a projected value.
pub const LOWER_CASE_READ: &str = "no rule converts this read of a UTF8_LCASE column, which Databricks groups, orders, joins, deduplicates and passes to functions by its lower case";
/// Why CACHE TABLE, UNCACHE TABLE and REFRESH FUNCTION are refused: each runs only on classic compute, which no case records.
pub const WAREHOUSE_REJECTED: &str = "no rule converts a statement that runs only on classic compute, which a Databricks SQL warehouse rejects";
/// The statements Databricks answers with an empty one-column `Result`, as a case recording what each statement returns shows.
pub const RETURNED_STATEMENTS: &[&str] = &[
    "create_schema",
    "alter_object",
    "create_table",
    "drop_schema",
    "use",
];
/// The utility statements Databricks answers with the same empty `Result`, by the words the parser keeps for them.
pub const RETURNED_UTILITIES: &[&str] = &[
    "CREATE CATALOG",
    "DROP CATALOG",
    "ANALYZE TABLES",
    "ANALYZE TABLES COMPUTE STATISTICS",
];
/// The empty `Result` Databricks returns for a schema statement or a CREATE TABLE.
pub const DDL_RESULT: &str = "SELECT CAST(NULL AS VARCHAR) AS \"Result\" WHERE false";
/// The DuckDB variable holding the rows an INSERT writes, counted before it writes them, which Databricks returns as both its affected and inserted rows.
pub const INSERTED_ROWS_VARIABLE: &str = "sqlbabel_inserted_rows";
/// The column DuckDB reports an INSERT's affected rows in, which a converted statement ending in a query of its own names to report them alike.
pub const COUNT_COLUMN: &str = "Count";
/// The field of a SELECT holding its FROM clause, whose relations a table function may stand among.
pub const FROM_CLAUSE: &str = "from";
/// The field of a FROM clause listing its relations, where a table function's call converts to a subquery.
pub const FROM_RELATIONS: &str = "expressions";
/// The set operation that, with ALL, keeps every row without comparing them.
pub const UNION_KIND: &str = "union";
/// The words that open a materialized view's refresh policy option, as the parser keeps it.
pub const REFRESH_POLICY_OPTION: &str = "REFRESH POLICY";
/// The words that open a materialized view's column action, its comment or mask, as the parser keeps them.
pub const ALTER_COLUMN_OPTION: &str = "ALTER COLUMN";
/// The words that open a streaming table's AUTO CDC flow, as the parser keeps them.
pub const AUTO_CDC_OPTION: &str = "FLOW AUTO CDC";
/// The words of an AUTO CDC flow reading a snapshot, after an optional `ONCE`, rather than a source.
pub const AUTO_CDC_SNAPSHOT_SOURCE: &str = "FROM SNAPSHOT";
/// The keyword of `CHANGE COLUMN`, a form apart from `ALTER COLUMN`.
pub const CHANGE_KEYWORD: &str = "CHANGE";
/// The keyword `DEFAULT` in a value's place, as the parser writes it.
pub const DEFAULT_KEYWORD_NODE: &str = "default_keyword";
/// The SRID of every Databricks GEOGRAPHY and of the shapes ST_GEOMFROMGEOJSON reads: WGS 84 longitude and latitude.
pub const GEOGRAPHY_SRID: u32 = 4326;
/// Why a GEOMETRY(ANY) or a GEOGRAPHY of another SRID is refused as a declared type.
pub const GEOMETRY_ANY_REFUSAL: &str = "no rule maps a GEOMETRY(ANY), which keeps an SRID on each value, or a GEOGRAPHY of an SRID other than 4326 to DuckDB";
/// The geometry functions, reading and writing WKT, WKB and GeoJSON as Databricks does.
pub const GEOMETRY_RULE: &str = "rule.databricks.geometry";
/// The lambda parameter a geometry conversion binds the shape it read to.
pub const GEOMETRY_BOUND: &str = "geo_shape";
/// A coordinate in DuckDB's WKT whose Databricks text no recording shows: an exponent, NaN, an infinity or -0; more than 15 significant digits are refused apart.
pub const UNRECORDED_COORDINATE: &str = r"e|nan|inf|^-0$";
/// The most significant digits a coordinate's text may have, past which digit choices could differ.
pub const COORDINATE_DIGITS: usize = 15;
/// A GEOGRAPHY coordinate past longitude 180 or latitude 90, which no recording shows Databricks reading.
pub const GEOGRAPHY_RANGE_ERROR: &str =
    "no recording shows how Databricks reads a GEOGRAPHY longitude past 180 or latitude past 90";
/// What a shape no recording shows Databricks reading raises: EWKT or EWKB, Z or M coordinates, a shape other than a POINT, LINESTRING or POLYGON, an empty one, a line of fewer than two points, a ring that is open or has fewer than four points, or a coordinate whose text no recording shows.
pub const UNRECORDED_SHAPE_ERROR: &str = "no recording shows how Databricks reads this shape";
/// What a GeoJSON coordinate that is not a whole number raises, whose text no recording shows.
pub const GEOJSON_NUMBER_ERROR: &str =
    "no recording shows how Databricks writes a GeoJSON coordinate that is not a whole number";
/// What text no WKT reading takes raises.
pub const WKT_REJECTED: &str = "the text is no WKT shape";
/// What bytes no WKB reading takes raise.
pub const WKB_REJECTED: &str = "the bytes are no WKB shape";
/// What text no GeoJSON reading takes raises.
pub const GEOJSON_REJECTED: &str = "the text is no GeoJSON shape";
/// Why a GEOMETRY or GEOGRAPHY value is refused where values are compared, ordered, grouped or deduplicated.
pub const SHAPE_EQUALITY: &str = "no rule compares, orders, groups or deduplicates GEOMETRY or GEOGRAPHY values as Databricks does";
/// What a non-NULL GEOMETRY or GEOGRAPHY result column raises, whose text no recording shows.
pub const SHAPE_RESULT_ERROR: &str =
    "no recording shows how Databricks returns a GEOMETRY or GEOGRAPHY value";
