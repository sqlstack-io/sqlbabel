//! The Databricks policy text and each of its known differences described in plain English.

use crate::known_differences::models::KnownDifference;
use crate::policy::models::DivergenceFailure;

/// The Databricks policy, compiled in for the known differences its conversions rely on.
pub const POLICY_TEXT: &str = include_str!("../../policy-databricks.toml");

/// One entry per `[divergences.<name>]` of `policy-databricks.toml`, in its order.
pub const KNOWN_DIFFERENCES: &[KnownDifference] = &[
    KnownDifference {
        name: "sin_last_place",
        title: "SIN can differ from Databricks in the last bit",
        differs: "Databricks computes SIN with Java's Math.sin and DuckDB with the system's \
                  maths library. Each is within one unit in the last place of the exact value, so \
                  the two results can be one unit apart.",
        details: None,
        fine_when: "The result is compared or shown to fewer than 15 significant digits.",
        wrong_when: "An exact comparison or the last digit of the DOUBLE matters: DuckDB can \
                     return a value one unit in the last place from Databricks's, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "cos_last_place",
        title: "COS can differ from Databricks in the last bit",
        differs: "Databricks computes COS with Java's Math.cos and DuckDB with the system's \
                  maths library. Each is within one unit in the last place of the exact value, so \
                  the two results can be one unit apart.",
        details: None,
        fine_when: "The result is compared or shown to fewer than 15 significant digits.",
        wrong_when: "An exact comparison or the last digit of the DOUBLE matters: DuckDB can \
                     return a value one unit in the last place from Databricks's, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "asin_last_place",
        title: "ASIN can differ from Databricks in the last bit",
        differs: "Databricks computes ASIN with Java's Math.asin and DuckDB with the system's \
                  maths library. Each is within one unit in the last place of the exact value, so \
                  the two results can be one unit apart.",
        details: None,
        fine_when: "The result is compared or shown to fewer than 15 significant digits.",
        wrong_when: "An exact comparison or the last digit of the DOUBLE matters: DuckDB can \
                     return a value one unit in the last place from Databricks's, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "atan_last_place",
        title: "ATAN can differ from Databricks in the last bit",
        differs: "Databricks computes ATAN with Java's Math.atan and DuckDB with the system's \
                  maths library. Each is within one unit in the last place of the exact value, so \
                  the two results can be one unit apart.",
        details: None,
        fine_when: "The result is compared or shown to fewer than 15 significant digits.",
        wrong_when: "An exact comparison or the last digit of the DOUBLE matters: DuckDB can \
                     return a value one unit in the last place from Databricks's, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "pow_last_place",
        title: "POW and POWER can differ from Databricks in the last bit",
        differs: "Databricks computes POW and POWER with Java's StrictMath.pow and DuckDB with the system's \
                  maths library. Each is within one unit in the last place of the exact value, so \
                  the two results can be one unit apart.",
        details: None,
        fine_when: "The result is compared or shown to fewer than 15 significant digits.",
        wrong_when: "An exact comparison or the last digit of the DOUBLE matters: DuckDB can \
                     return a value one unit in the last place from Databricks's, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "ln_last_place",
        title: "LN and one-argument LOG can differ from Databricks in the last bit",
        differs: "Databricks computes LN and one-argument LOG with Java's StrictMath.log and DuckDB with the system's \
                  maths library. Each is within one unit in the last place of the exact value, so \
                  the two results can be one unit apart.",
        details: None,
        fine_when: "The result is compared or shown to fewer than 15 significant digits.",
        wrong_when: "An exact comparison or the last digit of the DOUBLE matters: DuckDB can \
                     return a value one unit in the last place from Databricks's, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "math_last_digits",
        title: "Other floating-point functions can differ from Databricks in their last digits",
        differs: "Databricks computes ACOS, ACOSH, ASINH, ATANH, ATAN2, CBRT, COSH, COT, CSC, EXP, \
                  EXPM1, HYPOT, LOG10, LOG1P, LOG2, SEC, SINH, TAN and TANH with Java's maths \
                  library, and DuckDB with the system's or a formula over exp, ln and sqrt. The two \
                  results can be up to 16 units in the last place apart.",
        details: None,
        fine_when: "The result is compared or shown to fewer than 14 significant digits.",
        wrong_when: "An exact comparison or the last digits of the DOUBLE matter: DuckDB can \
                     return a value a few units in the last place from Databricks's, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "central_moment_order",
        title: "VAR_POP and the moment and regression statistics vary with row order, as they do in Databricks",
        differs: "Databricks updates a running mean and second moment row by row in the order rows \
                  arrive, so the same rows in another order can give another result. The converted \
                  SQL repeats that arithmetic exactly in the order DuckDB reads the rows: its result \
                  is one Databricks returns for some order of the same rows, not necessarily the \
                  order a given Databricks run used.",
        details: Some(
            "VAR_POP, SKEWNESS and KURTOSIS, COVAR_POP, COVAR_SAMP and CORR, and REGR_SLOPE, \
             REGR_INTERCEPT, REGR_R2, REGR_SXX, REGR_SYY and REGR_SXY, of integers, DECIMAL of up \
             to 15 digits, FLOAT, DOUBLE and text read as DOUBLE, are affected, without DISTINCT \
             or OVER.",
        ),
        fine_when: "Any result Databricks itself could return for the same rows is acceptable, or the values vary widely next to their mean and the result is compared or shown to fewer than 15 significant digits.",
        wrong_when: "The result must equal one particular Databricks run exactly: the last digits can differ, and where the values share a large mean and vary little, so can digits well before the last, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "moment_spread",
        title: "VAR_SAMP, STDDEV_SAMP and STDDEV_POP can differ from Databricks as much as Databricks varies",
        differs: "Databricks's VAR_SAMP, STDDEV_SAMP and STDDEV_POP of the same rows change with row \
                  order, partitioning and file layout. The converted SQL computes them in two passes, \
                  and its result can differ from a given Databricks run by up to Databricks's own \
                  variation: about 3e-7 relative where the values share a large mean and vary little, \
                  and as much as 1e-4 relative over more than 4,096 such rows.",
        details: Some(
            "VAR_SAMP, VARIANCE, STDDEV_SAMP, STDDEV, STD and STDDEV_POP of integers, DECIMAL of up \
             to 15 digits, FLOAT, DOUBLE and text read as DOUBLE are affected, without DISTINCT or \
             OVER. Where the values vary widely next to their mean the results agree to the last \
             digit or within a few units of it.",
        ),
        fine_when: "Any result Databricks itself could return for the same rows is acceptable, or the result is compared or shown to the digits that agree: all but the last where values vary widely next to their mean.",
        wrong_when: "The result must equal one particular Databricks run exactly: where the values share a large mean and vary little, digits well before the last can differ, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "float_sum_order",
        title: "Sums of DOUBLE values raise an error unless every order gives the same total",
        differs: "Databricks adds DOUBLE values in an order DuckDB does not share, so totals can \
                  differ in the last digits.",
        details: Some(
            "Databricks sums each partition and merges the partial sums in no fixed order. The \
             converted SQL sums only where every order gives the exact total: values that are \
             whole multiples of one power of two, with a small enough total. AVG of integers \
             adds them as DOUBLE, so it converts where their absolute values total less than \
             2^53. VECTOR_SUM adds FLOAT vectors element by element in FLOAT, so it converts \
             at most two vectors, or values that are whole multiples of one power of two \
             totalling at most 2^24 of them. SUM and TRY_SUM of DOUBLE, FLOAT and text read as \
             DOUBLE, AVG, MEAN, TRY_AVG, REGR_AVGX and REGR_AVGY of integers, and VECTOR_SUM \
             are affected.",
        ),
        fine_when: "Every order of addition gives the exact total.",
        wrong_when: "Any other DOUBLE values: DuckDB raises an error where Databricks returns a \
                     value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "collect_list_order",
        title: "COLLECT_LIST, COLLECT_SET and ARRAY_AGG raise an error when the order of their values could show",
        differs: "Databricks collects values in the order rows arrive, and COLLECT_SET in the order \
                  of its hash set, neither of which it defines; DuckDB may collect them in another order.",
        details: Some(
            "Passed straight into SIZE, CARDINALITY, ARRAY_SIZE, ARRAY_MAX, ARRAY_MIN, \
             SORT_ARRAY or ARRAY_SORT without a comparator, the array converts \
             unchecked, as no order changes those results. Elsewhere the converted SQL returns \
             the array where it holds at most one distinct value, repeated or not. NULLs are \
             skipped as Databricks skips them. COLLECT_LIST and ARRAY_AGG without DISTINCT, and \
             COLLECT_SET, are affected.",
        ),
        fine_when: "Each group holds at most one distinct value, or the array goes straight \
                    into an order-free reader such as SIZE or ARRAY_SORT.",
        wrong_when: "A group holds several distinct values anywhere else: DuckDB raises an error \
                     where Databricks returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "first_last_order",
        title: "FIRST and LAST as aggregates raise an error when the order of their rows could show",
        differs: "Databricks returns the value of the first or last row to arrive, which it does \
                  not define, and DuckDB may see the rows in another order.",
        details: Some(
            "The converted SQL returns the value where every row of the group gives the same \
             one. NULLs count as a value unless the second argument is TRUE, which skips them. \
             FIRST, FIRST_VALUE, LAST and LAST_VALUE without OVER are affected. MIN_BY, MAX_BY \
             or ARRAY_SORT of the collected values picks a value deterministically instead.",
        ),
        fine_when: "Every row of each group gives the same value.",
        wrong_when: "A group gives several values: DuckDB raises an error where Databricks \
                     returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "any_value_choice",
        title: "ANY_VALUE can return another of the group's values",
        differs: "ANY_VALUE returns any value of the group, and Databricks and DuckDB may choose \
                  different ones.",
        details: Some(
            "NULLs count as a value unless the second argument is TRUE, which skips them. \
             ANY_VALUE without OVER is affected.",
        ),
        fine_when: "Any value of the group will do, as ANY_VALUE promises.",
        wrong_when: "A query relies on which value ANY_VALUE picks: DuckDB can return another of \
                     the group's values, never a value outside the group.",
        failure: DivergenceFailure::Member,
    },
    KnownDifference {
        name: "max_by_ties",
        title: "MAX_BY and MIN_BY raise an error when rows tie on the ordering that decides the result",
        differs: "Databricks returns the value of one of the tying rows, which it does not define, \
                  and DuckDB may see the rows in another order.",
        details: Some(
            "Rows whose ordering is NULL are skipped. With a count, a tie among the first rows or \
             just past them decides the result too.",
        ),
        fine_when: "No rows of different values tie on the ordering that decides the result.",
        wrong_when: "Rows of different values tie there: DuckDB raises an error where Databricks \
                     returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "mode_ties",
        title: "MODE raises an error when several values tie as the most frequent",
        differs: "Without its deterministic flag, Databricks returns one of the tying values, \
                  which it does not define, and DuckDB may see the rows in another order.",
        details: Some(
            "NULL values are skipped. With the flag TRUE, both return the least of them.",
        ),
        fine_when: "One value is the most frequent, or the flag is TRUE.",
        wrong_when: "Several values tie as the most frequent: DuckDB raises an error where \
                     Databricks returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "to_binary_odd_hex",
        title: "TO_BINARY and TRY_TO_BINARY raise an error for an odd count of hex digits",
        differs: "Databricks reads an odd count of hex digits in a way no rule knows: 'abc' gives \
                  X'BC00', where UNHEX gives X'0ABC'.",
        details: None,
        fine_when: "The text holds an even count of hex digits.",
        wrong_when: "An odd count of hex digits: DuckDB raises an error where Databricks returns a \
                     value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "url_decode_invalid_utf8",
        title: "URL_DECODE and TRY_URL_DECODE raise an error for escapes that are not UTF-8",
        differs: "Databricks decodes an escape whose bytes are not UTF-8 to the replacement \
                  character: '%FF' gives U+FFFD. DuckDB rejects such bytes.",
        details: None,
        fine_when: "Every escape decodes to UTF-8.",
        wrong_when: "An escape decodes to bytes that are not UTF-8: DuckDB raises an error where \
                     Databricks returns text, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "epoch_count_range",
        title: "Epoch counts beyond DuckDB's timestamps raise an error",
        differs: "Databricks reads an epoch count to the end of its own timestamps, and DuckDB's \
                  timestamps end sooner: TIMESTAMP_SECONDS(1e13) gives +294247-01-10T04:00:54.775807Z.",
        details: Some(
            "Only a count wider than INT can reach the bound. TIMESTAMP_SECONDS, \
             TIMESTAMP_MILLIS, TIMESTAMP_MICROS, PARSE_TIMESTAMP and TRY_PARSE_TIMESTAMP are \
             affected. DATE_FROM_UNIX_DATE raises for a day count of 2^31-1 or -(2^31-1), \
             which DuckDB keeps for its infinite dates.",
        ),
        fine_when: "The count stays within about 292,000 years of 1970.",
        wrong_when: "A count beyond about 292,000 years from 1970: DuckDB raises an error where \
                     Databricks returns a timestamp, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "lpad_jvm_window",
        title: "LPAD raises an error for a string longer than 2^31-17 bytes",
        differs: "Databricks fails unpredictably between 2^31-17 bytes and the JVM limit: some texts \
                  and pads fail with no message, and others return the string.",
        details: None,
        fine_when: "The padded string holds at most 2^31-17 bytes.",
        wrong_when: "A padded string longer than that: DuckDB raises an error where Databricks may \
                     return a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "java_double_digits",
        title: "CONV and FORMAT_NUMBER raise an error where Java's digits of a DOUBLE are ambiguous",
        differs: "Databricks reads a DOUBLE for CONV and FORMAT_NUMBER through Java's text of it, \
                  whose digits for some values are neither the shortest nor the exact ones: \
                  CONV(1e23, 10, 36) gives '9' and FORMAT_NUMBER(1e23, 0) gives \
                  99,999,999,999,999,990,000,000, from 9.999999999999999E22.",
        details: Some(
            "CONV is affected for a DOUBLE outside 10^-3 to 10^7 just below the one-digit value \
             it rounds to. FORMAT_NUMBER is affected for a DOUBLE shown to more than 15 \
             significant digits whose value is no short decimal.",
        ),
        fine_when: "FORMAT_NUMBER shows at most 15 significant digits, and CONV reads a DOUBLE \
                    that is not just below a one-digit value.",
        wrong_when: "Those digits are ambiguous: DuckDB raises an error where Databricks returns a \
                     value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "regex_column_pattern",
        title: "Regular-expression functions raise an error for a column pattern holding a metacharacter",
        differs: "Databricks reads regular expressions with Java's syntax and DuckDB with RE2's, \
                  which differ for some metacharacters, such as a dot and line breaks, a dollar \
                  before a final line break, and inline flags.",
        details: Some(
            "A constant pattern is translated when converted, or refused when no rule shows the \
             two engines agreeing. A pattern read from a column or expression is matched as \
             text. RLIKE, REGEXP, REGEXP_LIKE, REGEXP_REPLACE, REGEXP_EXTRACT, \
             REGEXP_EXTRACT_ALL, REGEXP_SUBSTR, REGEXP_INSTR, REGEXP_COUNT and SPLIT are \
             affected.",
        ),
        fine_when: "The pattern is a constant, or holds no metacharacter.",
        wrong_when: "A pattern that is no constant holds a metacharacter: DuckDB raises an error \
                     where Databricks returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "zone_names",
        title: "Time zone functions raise an error for a zone name other than one at offset zero",
        differs: "Databricks reads a zone name through Java's zone rules, which accept region \
                  names, abbreviations and offsets that DuckDB reads otherwise or not at all.",
        details: Some(
            "FROM_UTC_TIMESTAMP, TO_UTC_TIMESTAMP and CONVERT_TIMEZONE are affected. Text no \
             zone name can be raises the error Databricks raises.",
        ),
        fine_when: "Every zone the query names is UTC or another name always at offset zero, \
                    or a region name read from 1970 on while region names are allowed.",
        wrong_when: "A zone name is an abbreviation or offset, a region name before 1970, or a \
                     region name while region names are refused: DuckDB raises an error where \
                     Databricks returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "zone_rules",
        title: "Time zone functions read a region name by DuckDB's tz database release",
        differs: "Databricks reads a region name such as Asia/Tokyo by the rules of the tz \
                  database release its JVM carries, and DuckDB by the release its ICU carries. \
                  Releases change a region's rules when its government changes them.",
        details: Some(
            "FROM_UTC_TIMESTAMP, TO_UTC_TIMESTAMP and CONVERT_TIMEZONE of a region name are \
             affected. Refusing this difference, or --strict, raises for a region name instead.",
        ),
        fine_when: "The region's rules for the instants the query reads are the same in both \
                    releases, as they are for most regions and for instants well before a recent \
                    change.",
        wrong_when: "A region changed its rules between the two releases, such as America/Havana \
                     from 2026-11-01: DuckDB returns an instant an hour or more from \
                     Databricks's, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "timestamp_text",
        title: "Reading text as a timestamp raises an error for shapes other than the plain one",
        differs: "Databricks reads text as a timestamp with its own lenient parser, which takes \
                  shapes that DuckDB's cast reads otherwise or rejects.",
        details: Some(
            "Casts to TIMESTAMP and TIMESTAMP_NTZ and the functions that read text as a \
             timestamp, such as TO_TIMESTAMP, TIMESTAMP and MINUTE, are affected. Text without \
             digits raises the error Databricks raises.",
        ),
        fine_when: "The text is a date, optionally followed by a time of day with up to six \
                    fraction digits.",
        wrong_when: "The text has any other shape, such as a T separator or a zone: DuckDB raises \
                     an error where Databricks returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "charset_coding",
        title: "ENCODE and DECODE raise an error for a charset other than UTF-8",
        differs: "Databricks codes text in each charset it names through Java's charsets, and \
                  DuckDB codes text only as UTF-8.",
        details: Some(
            "A charset name Databricks does not know raises the error Databricks raises.",
        ),
        fine_when: "The charset is UTF-8.",
        wrong_when: "The charset is another one Databricks codes, such as US-ASCII or UTF-16: \
                     DuckDB raises an error where Databricks returns a value, never a different \
                     value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "ip_text",
        title: "IP functions raise an error for address spellings other than the plain ones",
        differs: "Databricks reads IP addresses and CIDR blocks in more spellings than SQLBabel \
                  reads, such as octets with leading zeros, embedded IPv4 addresses and zones.",
        details: Some(
            "IP_AS_BINARY, IP_AS_STRING, IP_CIDR, IP_CIDR_CONTAINS, IP_NETWORK, \
             IP_NETWORK_FIRST, IP_NETWORK_LAST and IP_PREFIX_LENGTH are affected.",
        ),
        fine_when: "Each address is written as four plain decimal octets or as plain IPv6 groups, \
                    with a plain decimal prefix.",
        wrong_when: "An address or block has any other spelling: DuckDB raises an error where \
                     Databricks returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "shape_text",
        title: "Spatial functions raise an error for shapes no recording shows Databricks reading",
        differs: "Databricks reads and writes GEOMETRY and GEOGRAPHY values with its own spatial \
                  library, and the recorded results show its readings and its text for some \
                  shapes only.",
        details: Some(
            "Functions reading WKT, WKB or GeoJSON, such as ST_GEOMFROMTEXT and TO_GEOGRAPHY, \
             and ST_ASTEXT are affected, as is a GEOMETRY or GEOGRAPHY value returned as a \
             result column.",
        ),
        fine_when: "Each shape is one the recorded results show, and spatial values are turned \
                    into text or numbers before they are returned.",
        wrong_when: "A shape is another one, or a spatial value is returned as it is: DuckDB \
                     raises an error where Databricks returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "databricks_session_zone",
        title: "Timestamps are read and written in the zone DuckDB runs in",
        differs: "Databricks reads, writes and returns TIMESTAMP values in its session's time \
                  zone, and the converted SQL uses the time zone of the DuckDB session that \
                  runs it.",
        details: Some(
            "TIMESTAMP literals and casts, CURRENT_TIMESTAMP, CURRENT_DATE, FROM_UNIXTIME, \
             UNIX_TIMESTAMP, MAKE_TIMESTAMP, TO_TIMESTAMP, FROM_UTC_TIMESTAMP and \
             TO_UTC_TIMESTAMP, CONVERT_TIMEZONE without a source zone, the UNIX_* counts of a \
             TIMESTAMP, and TO_JSON, FROM_JSON, \
             TO_CSV, FROM_CSV and TO_XML of a TIMESTAMP field are affected, as is \
             CURRENT_TIMEZONE. A default Databricks SQL warehouse session uses 'Etc/UTC'.",
        ),
        fine_when: "DuckDB runs in the Databricks session's time zone, spelled the same way.",
        wrong_when: "DuckDB runs in another zone, or spells the same zone differently, such as \
                     'UTC' for 'Etc/UTC': timestamps, their text and their counts of seconds \
                     shift by the zones' offset, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "json_fidelity",
        title: "JSON that DuckDB might read differently raises an error",
        differs: "DuckDB reads JSON numbers, spellings and repeated keys differently from \
                  Databricks, which also reads a valid start of longer text.",
        details: Some(
            "DuckDB's JSON keeps decimal numbers as doubles, accepts a different set of relaxed \
             spellings and keeps repeated keys. Databricks keeps exact decimals, keeps the last \
             of repeated keys and reads the valid start of text that goes on. PARSE_JSON and \
             TRY_PARSE_JSON are affected.",
        ),
        fine_when: "The JSON is one plain document both engines read the same way.",
        wrong_when: "The JSON holds a long decimal, a relaxed spelling, a repeated key or text \
                     after its first value: DuckDB raises an error where Databricks returns a \
                     value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "script_only_metadata",
        title: "Volumes, schema, catalog and column definition comments and informational keys stay in the script",
        differs: "Databricks stores a schema's or catalog's comment, the comment a column is \
                  defined with and a table's informational primary and foreign keys, and the \
                  converted SQL keeps them only for the statements of the same script that \
                  describe them.",
        details: Some(
            "DuckDB stores no comment on a schema or catalog, and it would enforce a primary or \
             foreign key that Databricks only records. A comment written in a table's or view's \
             column definition, or in ADD COLUMN, is not passed to DuckDB, while ALTER COLUMN \
             COMMENT and COMMENT ON TABLE are. DESCRIBE SCHEMA, DESCRIBE CATALOG and DESCRIBE \
             TABLE in the same script return the comment Databricks returns. DuckDB holds no \
             volume: the script keeps the volumes it creates for its own SHOW VOLUMES.",
        ),
        fine_when: "Only the converted script reads these comments and keys.",
        wrong_when: "A later query reads DuckDB's catalog for one of these comments, a \
                     table's keys or a volume: DuckDB returns none, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "random_draws",
        title: "Random functions draw other values than Databricks",
        differs: "Databricks draws RAND, RANDOM, RANDN, RANDSTR and UNIFORM from its own \
                  generator and DuckDB from another, so the values differ, as they do between \
                  two Databricks runs.",
        details: Some(
            "Only draws without a seed convert, over the range Databricks draws from. A seeded \
             draw, which Databricks repeats on every row, is refused, and so is a bound or length \
             that is not a constant, or UNIFORM of two integer bounds, whose drawn range no \
             recording yet shows.",
        ),
        fine_when: "The query needs only values drawn at random from the documented range.",
        wrong_when: "Something expects the exact values a Databricks run drew: DuckDB returns \
                     other values, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "estimate",
        title: "Approximate aggregates return exact values",
        differs: "APPROX_COUNT_DISTINCT, APPROX_PERCENTILE, PERCENTILE_APPROX and APPROX_TOP_K \
                  estimate on Databricks and compute exactly on DuckDB. A distinct count usually \
                  lies within the relative standard deviation the call gives (0.05 by default), a \
                  percentile's rank within 1/accuracy of the fraction (accuracy 10000 by default), \
                  and each top item's count within 2 * rows / maxItemsTracked (10000 by default).",
        details: Some(
            "APPROX_TOP_K can also return fewer than k items, or none, when the rows hold more \
             distinct items than it tracks, where DuckDB returns the k most frequent. Arguments \
             that are not constants, values Databricks rejects, and the functions used as windows \
             are refused. APPROX_PERCENTILE converts only for integers up to INT, and APPROX_TOP_K \
             only for integers, STRING, BOOLEAN and DATE.",
        ),
        fine_when: "The query needs the exact distinct count, percentile or most frequent items, \
                    not Databricks's estimate of them.",
        wrong_when: "Something expects the exact estimate a Databricks run returned: DuckDB \
                     returns the exact value, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "top_k_cutoff",
        title: "APPROX_TOP_K over many distinct items raises",
        differs: "Databricks's APPROX_TOP_K returns fewer than k items, or none, when the rows \
                  hold more distinct items than it tracks and the top counts are too small to \
                  tell apart from its error. DuckDB would return the k most frequent items.",
        details: None,
        fine_when: "The top items are frequent: each of the k most frequent appears in more than \
                    about 7 * rows / maxItemsTracked rows, or the rows hold fewer distinct items \
                    than maxItemsTracked.",
        wrong_when: "Neither holds: DuckDB raises an error where Databricks returns a value, \
                     never a different value.",
        failure: DivergenceFailure::Loud,
    },
];
