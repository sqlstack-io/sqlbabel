//! The DuckDB → BigQuery policy text and each of its known differences described in plain English.

use crate::known_differences::models::KnownDifference;
use crate::policy::constants::{
    APPROXIMATE_RESULT, CLOCK_PRECISION, DIGEST_DIGITS, INTERVAL_FIELDS, INTERVAL_RESULT,
    NANOSECOND_TRUNCATION, OPTIMIZER_STATISTICS, SIGNED_INTEGER_RESULT, UNORDERED_PICK,
};
use crate::policy::models::DivergenceFailure;

/// The DuckDB → BigQuery policy, compiled in.
pub const POLICY_TEXT: &str = include_str!("../../policy-duckdb.toml");
/// The DuckDB → Databricks policy, compiled in.
pub const DATABRICKS_POLICY_TEXT: &str = include_str!("../../policy-duckdb-databricks.toml");
/// The DuckDB → ClickHouse policy, compiled in.
pub const CLICKHOUSE_POLICY_TEXT: &str = include_str!("../../policy-duckdb-clickhouse.toml");
/// The DuckDB → Snowflake policy, compiled in.
pub const SNOWFLAKE_POLICY_TEXT: &str = include_str!("../../policy-duckdb-snowflake.toml");

/// Direct results for the Databricks target only.
pub const DATABRICKS_DIFFERENCES: &[KnownDifference] = &[
    KnownDifference {
        name: OPTIMIZER_STATISTICS,
        title: "Optimizer statistics can differ",
        differs: "Databricks computes its own column statistics. DuckDB can leave estimates unchanged even when Databricks refreshes them.",
        details: Some(
            "Table VACUUM becomes ANALYZE TABLE. Databricks VACUUM deletes old files and is never used to refresh statistics.",
        ),
        fine_when: "You want the target optimizer to collect statistics for the same columns.",
        wrong_when: "You depend on identical estimates or execution plans.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: CLOCK_PRECISION,
        title: "The timestamp type has finer precision",
        differs: "Databricks returns a microsecond timestamp after DuckDB's rounding to seconds or milliseconds.",
        details: None,
        fine_when: "You read the rounded value.",
        wrong_when: "You require the original column precision.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: NANOSECOND_TRUNCATION,
        title: "Times and timestamps lose nanosecond precision",
        differs: "Databricks drops digits after the sixth decimal place, including before the epoch.",
        details: Some(
            "Only the final result may lose precision. Distinct readings can become equal.",
        ),
        fine_when: "You need only the first six fractional digits.",
        wrong_when: "You need nanosecond values or distinguish events within one microsecond.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: APPROXIMATE_RESULT,
        title: "Estimates can differ across engines",
        differs: "Databricks estimates distinct counts and quantiles with different algorithms. The list conversion counts distinct non-NULL elements exactly.",
        details: None,
        fine_when: "An estimate is sufficient and you can accept a different result.",
        wrong_when: "A threshold or a downstream calculation depends on DuckDB's estimate.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: UNORDERED_PICK,
        title: "An unordered aggregate can pick another row",
        differs: "Databricks can read a group's rows in a different order from DuckDB.",
        details: Some(
            "FIRST, LAST and ARBITRARY keep NULLs. ANY_VALUE skips them unless every value is NULL.",
        ),
        fine_when: "Any eligible value in the group will do.",
        wrong_when: "You depend on input order or need a repeatable selection.",
        failure: DivergenceFailure::Member,
    },
    KnownDifference {
        name: SIGNED_INTEGER_RESULT,
        title: "Unsigned and arbitrary-size integers return in signed types",
        differs: "Databricks returns SMALLINT, BIGINT or DECIMAL(38,0) instead of an unsigned integer or BIGNUM.",
        details: Some(
            "The integer value stays exact. Conversion refuses values outside the supported range.",
        ),
        fine_when: "You read the numeric value without relying on the column type.",
        wrong_when: "You require the original integer type: the type changes with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: INTERVAL_RESULT,
        title: "Intervals return in a narrower type",
        differs: "Databricks returns a year-month or day-time interval instead of DuckDB's combined INTERVAL.",
        details: Some(
            "This representation requires a single interval family without carrying hours into days. Constructors can still raise on overflow.",
        ),
        fine_when: "You read the interval fields without relying on the column type.",
        wrong_when: "You need one column that can hold both months and days.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: INTERVAL_FIELDS,
        title: "Intervals return as three integers",
        differs: "Databricks returns an array of months, days and microseconds, in that order.",
        details: Some(
            "The fields stay separate. For example, 25 hours stays 90000000000 microseconds without adding a day.",
        ),
        fine_when: "You can read the three fields separately.",
        wrong_when: "You need a native interval column.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: DIGEST_DIGITS,
        title: "MD5_NUMBER returns decimal text",
        differs: "Databricks returns the unsigned integer's exact decimal digits as a string.",
        details: Some("The full number can need 39 digits. Databricks DECIMAL holds at most 38."),
        fine_when: "You use the digits as an identifier.",
        wrong_when: "You need numeric ordering or arithmetic.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "math_last_place",
        title: "A floating result can differ in its last bit",
        differs: "Databricks can round CBRT, LOG2 and SIN one representable DOUBLE away from DuckDB.",
        details: Some("Only direct results qualify. A larger finite difference raises an error."),
        fine_when: "You display rounded values away from a rounding boundary.",
        wrong_when: "You compare exact DOUBLE values or depend on their last bit.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "unnoticed_zero_division",
        title: "A divide by zero beside a NULL can go unnoticed",
        differs: "Databricks can return NULL for an operation beside a NULL without noticing a zero \
                  divisor in the other operand, where DuckDB raises an error.",
        details: Some(
            "It applies to a whole-number divide or remainder inside a larger operation. The \
             converted SQL normally works out both operands first, so the error is raised. \
             Databricks does not allow that where an operand holds a subquery.",
        ),
        fine_when: "No whole-number divide or remainder has a divisor of 0.",
        wrong_when: "A divisor is 0 in a row where another operand is NULL: Databricks can return \
                     NULL, with no error.",
        failure: DivergenceFailure::Value,
    },
];

/// One entry per `[divergences.<name>]` of `policy-duckdb.toml`, in its order.
pub const KNOWN_DIFFERENCES: &[KnownDifference] = &[
    KnownDifference {
        name: "math_last_digits",
        title: "Cube roots and base-two logarithms can round differently",
        differs: "BigQuery can round CBRT and LOG2 differently from DuckDB.",
        details: Some(
            "Only direct result columns qualify. Recorded comparisons allow up to 16 units in the last place on those columns alone.",
        ),
        fine_when: "You display a rounded result well away from a rounding boundary.",
        wrong_when: "You need the exact DOUBLE value: BigQuery can round it differently, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "unproven_step_class",
        title: "Some exact decimal arithmetic is not yet verified",
        differs: "BigQuery computes this NUMBER arithmetic at Snowflake's result type, but no recorded proof covers these operand precisions and scales yet.",
        details: None,
        fine_when: "You accept a result built to match that has not been checked on BigQuery.",
        wrong_when: "You need every decimal result checked: BigQuery can return another value, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "sample_different_rows",
        title: "BigQuery samples different rows",
        differs: "BigQuery draws a new sample. A percentage samples individual rows even when DuckDB samples whole blocks.",
        details: Some(
            "Use an unseeded row count to draw up to that many rows. A percentage gives each row that chance of appearing and can return a different number of rows.",
        ),
        fine_when: "You want a fresh sample for exploration.",
        wrong_when: "You need the same rows or groups: BigQuery can select others, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "numeric_result_precision",
        title: "Decimal results use BigQuery's precision and scale",
        differs: "BigQuery drops decimal parameters. A DECIMAL(18,0) count comes back as NUMERIC with precision 38 and scale 9.",
        details: None,
        fine_when: "You read the numeric value without using its declared precision or scale.",
        wrong_when: "Your client formats amounts by scale: BigQuery can change that scale, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "microsecond_result",
        title: "Time results have microsecond precision",
        differs: "BigQuery returns times and timestamps with at most six fractional digits. The result type cannot preserve nanosecond precision.",
        details: None,
        fine_when: "Your values fit in microseconds and you do not depend on the declared precision.",
        wrong_when: "You need a nanosecond column: BigQuery returns a microsecond type, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "wide_integer_as_text",
        title: "Oversized integers come back as text",
        differs: "A BIGNUM literal outside BigQuery's numeric range returns its exact decimal digits as text.",
        details: Some(
            "Only a direct result qualifies. You cannot use this text to calculate, group or sort by the number.",
        ),
        fine_when: "You display the digits or read them into an arbitrary-precision integer.",
        wrong_when: "Your application expects a number: BigQuery returns text, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "bit_as_text",
        title: "Bit strings come back as text",
        differs: "The result column for a BIT literal comes back as text, including leading zeros.",
        details: Some(
            "Only direct output qualifies. You cannot compare, combine, join, group or sort by this result.",
        ),
        fine_when: "You display the sequence of zeros and ones.",
        wrong_when: "Your application expects a BIT column: BigQuery returns text, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "time_with_offset_as_text",
        title: "Times with offsets come back as text",
        differs: "The TIMETZ column comes back as text with its numeric offset, such as 12:34:56+02.",
        details: Some(
            "Only direct output qualifies. You cannot compare, combine, join, group or sort by this result. Use HH:MM:SS with optional fractional seconds and a signed HH or HH:MM offset. Other formats raise an error.",
        ),
        fine_when: "You display the local time and offset together.",
        wrong_when: "Your application compares instants: BigQuery returns text, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "gamma_rounding",
        title: "Gamma and log gamma can differ in the last bits",
        differs: "BigQuery uses a temporary function for gamma and lgamma that can round a \
                  DOUBLE differently from DuckDB.",
        details: Some(
            "Conversion accepts these functions only as direct result columns without DISTINCT. \
             The recorded comparisons allow up to 16 units in the last place for those columns.",
        ),
        fine_when: "You only need rounded values well away from a rounding boundary.",
        wrong_when: "You need an exact match: BigQuery can return a nearby value, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "float_raise",
        title: "BigQuery raises where DuckDB returns an infinity or NaN",
        differs: "BigQuery raises on a FLOAT64 overflow and on an argument outside a function's \
                  domain, such as SQRT(-1) or LN(0), where DuckDB returns an infinity or NaN.",
        details: None,
        fine_when: "No DOUBLE in the query overflows or leaves a function's domain.",
        wrong_when: "A value overflows or leaves a function's domain: the converted SQL raises an \
                     error where DuckDB returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "numeric_range_raise",
        title: "DECIMAL results can exceed the range of NUMERIC",
        differs: "BigQuery NUMERIC holds 29 digits before the decimal point and nine after it.",
        details: Some(
            "DuckDB sums DECIMAL values with up to 38 digits and returns 12 decimal places for decimal_division on DECIMAL(9,2) inputs. The converted query raises if storing the result would lose digits.",
        ),
        fine_when: "Sums fit in 29 whole digits and quotients need at most nine fractional digits.",
        wrong_when: "A sum or quotient needs more digits: the converted SQL raises an error, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "text_raise",
        title: "BigQuery reads less text as a number or a boolean",
        differs: "BigQuery's CAST rejects text DuckDB reads, such as '1.5' or '1e3' as an integer, \
                  '1_000' as any number, 't' or 'yes' as a boolean and '12:34' as a time.",
        details: None,
        fine_when: "The text cast holds plain digits, a plain decimal, true and false, or a date \
                    and time written YYYY-MM-DD HH:MM:SS.",
        wrong_when: "The text uses a spelling only DuckDB reads: the converted SQL raises an error \
                     where DuckDB returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "int64_raise",
        title: "BigQuery raises beyond its one integer type",
        differs: "BigQuery computes every integer as an INT64 and raises beyond it, where DuckDB's \
                  UBIGINT or HUGEINT holds the value.",
        details: None,
        fine_when: "Every integer stays between -9223372036854775808 and 9223372036854775807.",
        wrong_when: "An integer leaves that range: the converted SQL raises an error where DuckDB \
                     returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "unnoticed_zero_division",
        title: "A divide by zero beside a NULL can go unnoticed",
        differs: "BigQuery can return NULL for an operation beside a NULL without noticing a zero \
                  divisor in the other operand, where DuckDB raises an error.",
        details: Some(
            "It applies to a whole-number divide or remainder inside a larger operation. The \
             converted SQL normally works out both operands first, so the error is raised. \
             BigQuery does not allow that around an aggregate or a window function, in an \
             expression of a query that uses GROUP BY or DISTINCT, or in a join condition.",
        ),
        fine_when: "No whole-number divide or remainder has a divisor of 0.",
        wrong_when: "A divisor is 0 in a row where another operand is NULL: BigQuery can return \
                     NULL, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "size_raise",
        title: "BigQuery's REPEAT, LPAD and RPAD raise past 1 MB",
        differs: "BigQuery's REPEAT, LPAD and RPAD raise once their output passes 1 MB, where DuckDB \
                  returns up to 4 GB.",
        details: Some(
            "BigQuery raises \"Output of REPEAT exceeds max allowed output size of 1MB\" or \
             \"Output of LPAD/RPAD exceeds max allowed output size of 1MB\" for an output longer \
             than 1,048,576 bytes. A call whose arguments are all literals is measured when it \
             converts and relies on nothing when its output fits.",
        ),
        fine_when: "Every repeated or padded value stays within 1 MB.",
        wrong_when: "A value passes 1 MB: the converted SQL raises an error where DuckDB returns a \
                     value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "null_list_raise",
        title: "A NULL list in a result raises",
        differs: "BigQuery returns a NULL array in a result column as an empty array, where DuckDB \
                  returns NULL.",
        details: Some(
            "A result column holding a list that may be NULL raises where it is NULL. A list \
             known never to be NULL, such as a literal or a list the query builds, returns as \
             it is, and inside the query a NULL list stays NULL.",
        ),
        fine_when: "No list returned in a result column is NULL.",
        wrong_when: "A list returned in a result column is NULL: the converted SQL raises an error \
                     where DuckDB returns NULL, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "null_element_raise",
        title: "A list holding NULL in a result raises",
        differs: "BigQuery cannot return an array holding a NULL element, where DuckDB returns the \
                  list with its NULLs.",
        details: Some(
            "BigQuery raises \"Array cannot have a null element\" as it writes the result. \
             Inside the query a NULL element works alike in both.",
        ),
        fine_when: "No list returned in a result column holds a NULL element.",
        wrong_when: "A returned list holds a NULL element: BigQuery raises an error where DuckDB \
                     returns the list, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "list_size_raise",
        title: "list_resize and repeat of a list raise past 1,048,576 elements",
        differs: "The converted list_resize and repeat of a list raise past 1,048,576 elements, \
                  where DuckDB builds longer lists. A size known within that limit converts with \
                  no raise.",
        details: None,
        fine_when: "Every resized or repeated list holds at most 1,048,576 elements.",
        wrong_when: "A list grows past that: the converted SQL raises an error where DuckDB returns \
                     a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "recursion_limit_raise",
        title: "A recursive CTE raises at 500 iterations",
        differs: "BigQuery stops a recursive CTE with an error once it reaches 500 iterations, \
                  where DuckDB runs until a round adds no row.",
        details: Some(
            "The first term counts as one iteration, so a step that runs 499 times returns the \
             same rows in both.",
        ),
        fine_when: "Every recursive CTE ends within 500 iterations.",
        wrong_when: "A recursion runs longer: BigQuery raises an error where DuckDB returns the \
                     rows, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "update_match_raise",
        title: "UPDATE ... FROM raises where a row matches several source rows",
        differs: "Where a target row matches several source rows, BigQuery raises an error, \
                  where DuckDB writes the value of one of them.",
        details: None,
        fine_when: "Each target row matches at most one source row.",
        wrong_when: "A target row matches several: BigQuery raises an error where DuckDB writes \
                     one of their values, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "nul_text_raise",
        title: "A split by a regular expression raises on text holding NUL",
        differs: "string_split_regex and regexp_split_to_array raise on text holding a NUL \
                  character, where DuckDB splits it.",
        details: Some(
            "BigQuery has no split by a regular expression, so the converted SQL replaces each \
             match with a NUL character and splits at it. Literal text with no NUL needs no \
             guard.",
        ),
        fine_when: "No text split by a regular expression holds a NUL character.",
        wrong_when: "The text holds a NUL: the converted SQL raises an error where DuckDB returns \
                     a list, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "float_sum_order",
        title: "DOUBLE sums and vector products raise unless every order gives the same total",
        differs: "DuckDB adds a DOUBLE list's elements, and a vector function's products, in list \
                  order, and a group's values in the order it reads its rows, and a DuckDB built \
                  with fused multiply-add may fuse each product into the sum, where BigQuery adds \
                  them in no fixed order, so a total can differ in its last digits.",
        details: Some(
            "The converted SQL adds only where every order gives the exact total: every value \
             is a whole multiple of 2^-16, the absolute values of a list's elements or a group's \
             values sum below 2^37, and a vector function's absolute products, each side's \
             squares, or their squared differences, sum below 2^20. DOUBLE sums and averages of lists and of groups, \
             regr_avgx, regr_avgy and weighted_avg, and the vector functions, are affected.",
        ),
        fine_when: "Every value is a whole multiple of 2^-16, the absolute values of a list's \
                    elements or a group's values sum below 2^37, and a vector function's absolute \
                    products, each side's squares, or their squared differences, sum below 2^20.",
        wrong_when: "Any other DOUBLE values: the converted SQL raises an error where DuckDB returns \
                     a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "average_rounding_raise",
        title: "Integer and DECIMAL averages raise from 2,048 values or a sum of magnitude 2^53",
        differs: "DuckDB divides an integer list's or group's sum by its count in long double and \
                  rounds the quotient again, which can differ from BigQuery's one rounding. A \
                  DECIMAL average it computes one of two ways: where its optimizer rewrites avg \
                  as sum / count, the sum as a DOUBLE divided by ten per decimal place and then \
                  by the count; elsewhere the sum and count, scaled by ten per decimal place, \
                  divided in long double.",
        details: Some(
            "The two roundings agree for fewer than 2,048 values whose sum lies between -2^53 \
             and 2^53, so the converted SQL divides there. A DECIMAL average with no GROUP BY, \
             FILTER, DISTINCT, ORDER BY or window is rewritten, and BigQuery repeats its steps \
             at any count. Any other is not, and converts only below 2,048 / 5^s values for s \
             places, and in a grouped query only as its one aggregate, since the optimizer \
             rewrites an avg beside another; an average of a DECIMAL with more than 4 places is \
             refused. Every DECIMAL sum, scaled to a whole number, stays below 2^53.",
        ),
        fine_when: "Every averaged list or group has fewer than 2,048 values, fewer than \
                    2,048 / 5^s for a DECIMAL with s places that is not rewritten, and a sum \
                    whose scaled magnitude is below 2^53.",
        wrong_when: "A list or group is longer or its sum larger: the converted SQL raises an error \
                     where DuckDB returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "json_integer_text_raise",
        title: "JSON transforms can raise when reading integers from strings",
        differs: "DuckDB accepts different number formats in json_transform and json_transform_strict.",
        details: Some(
            "For example, json_transform reads the string 1e2 as 100. The converted SQL raises on that string.",
        ),
        fine_when: "Strings containing digits use decimal integers without a plus sign, spaces or leading zeros.",
        wrong_when: "Other strings contain digits: the converted SQL raises an error where DuckDB can return an integer, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "json_key_order_raise",
        title: "json_normalize raises on repeated object keys",
        differs: "DuckDB sorts the keys of each JSON object without specifying the order of equal keys.",
        details: None,
        fine_when: "Each object has distinct keys, including objects inside arrays.",
        wrong_when: "An object repeats a key: the converted SQL raises an error where DuckDB returns an object, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "json_syntax_raise",
        title: "BigQuery rejects four kinds of JSON DuckDB reads, and misreads escaped surrogates",
        differs: "DuckDB reads a trailing comma, NaN or Infinity, a number past the double \
                  range, and nesting past 500 levels in JSON, which BigQuery's JSON parser \
                  rejects. BigQuery's reads of JSON text also turn an escaped surrogate pair, \
                  such as \\ud83d\\ude00, into replacement characters.",
        details: Some(
            "The converted SQL raises \"BigQuery cannot parse this JSON, which DuckDB reads\" \
             where json_type, json_exists, json_array_length or json_valid reads such JSON, \
             and where a cast to JSON cannot tell it from text DuckDB rejects. A JSON read \
             raises \"BigQuery reads an escaped surrogate in this JSON\" where the document \
             escapes a surrogate. JSON written as a literal is read when it converts and relies \
             on nothing when it is standard and escapes no surrogate.",
        ),
        fine_when: "Every JSON text the query reads is standard JSON nested at most 500 levels, \
                    with characters past U+FFFF written as themselves.",
        wrong_when: "A JSON text holds one of the four or escapes a surrogate: the converted SQL \
                     raises an error where DuckDB returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "json_number_raise",
        title: "JSON number reads raise on a few doubles BigQuery cannot print as DuckDB does",
        differs: "DuckDB re-prints each number it reads out of JSON, such as 2.50 as 2.5 and 1E2 as \
                  100.0, and the converted SQL writes each number again the same way. It raises where \
                  BigQuery cannot, on a real whose shortest form has 16 significant digits or one \
                  below 2.2e-308, and keeps this guard in strict mode.",
        details: Some(
            "Integers keep their digits, -0 aside. Reals take DuckDB's shortest round-trip digits, \
             fixed while 1e-6 <= |x| < 1e21 with .0 on a whole value and exponent form outside. A \
             cast of a JSON read to DOUBLE or DECIMAL also raises on a string, boolean, array or \
             object, which DuckDB reads, and a cast to DECIMAL raises on a real of 1e21 or more \
             past the type's range, which DuckDB casts without checking the precision. A JSON literal folds when it converts; otherwise each read \
             adds a few hundred characters of SQL. Set json_number_text = true under [allow] in \
             sqlbabel.toml to write plain JSON_VALUE and JSON_QUERY instead. Under --strict the \
             exact rewrite is used, json_number_text is ignored and the guard can still raise.",
        ),
        fine_when: "The JSON's reals have at most 15 significant digits, as most stored values do.",
        wrong_when: "A real has exactly 16 significant digits or is subnormal: the converted SQL \
                     raises an error where DuckDB returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "json_number_text",
        title: "Plain JSON reads keep each number's text as stored",
        differs: "Allowed, JSON reads convert to BigQuery's JSON_VALUE and JSON_QUERY, which keep \
                  a number's text as stored, such as 2.50 where DuckDB gives 2.5 and 1E2 where it \
                  gives 100.0.",
        details: None,
        fine_when: "The numbers are compared or cast as numbers, or their text is already DuckDB's.",
        wrong_when: "The number's text is used as text: BigQuery returns the stored spelling, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "case_raise",
        title: "lower and upper raise on a few rare characters",
        differs: "DuckDB and BigQuery map a few rare characters to another case differently, such as \
                  the capital I with a dot, a word-final sigma and the sharp s. Converted lower and \
                  upper raise on text holding one, and keep this guard in strict mode.",
        details: Some(
            "The guard tests a short class of code points that holds every character the engines \
             map differently; the few extra characters it holds only raise and never change a value. \
             Set case_mapping = true under [allow] in sqlbabel.toml to write BigQuery's LOWER and UPPER instead.",
        ),
        fine_when: "The text holds none of the rare characters, as most text does not.",
        wrong_when: "The text holds one: the converted SQL raises an error where DuckDB returns a \
                     value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "array_agg_any_order",
        title: "BigQuery can reorder the elements of an unordered list",
        differs: "DuckDB collects rows in input order. BigQuery can return them in any order for list or array_agg without ORDER BY.",
        details: None,
        fine_when: "You treat the result as a multiset.",
        wrong_when: "Reading by position returns another element or an array comparison flips, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "listagg_any_order",
        title: "BigQuery can join strings in another order",
        differs: "BigQuery can concatenate strings in a different order for string_agg, listagg and group_concat without ORDER BY.",
        details: None,
        fine_when: "Any permutation of the strings is acceptable.",
        wrong_when: "A string comparison flips or a join on the result matches different rows, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "list_any_order",
        title: "BigQuery chooses the order of distinct and shared elements",
        differs: "DuckDB reads distinct or shared elements in hash table order. BigQuery can return those elements in any order.",
        details: None,
        fine_when: "Only membership matters or you sort the result before reading it.",
        wrong_when: "Reading by position returns another element or a list comparison flips, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "float_sum_any_order",
        title: "Floating totals and statistics can change with input order",
        differs: "BigQuery can add floating values in a different order for sums, averages, variance, covariance, correlation and regression. Cancellation can lose an entire term.",
        details: None,
        fine_when: "Your calculation tolerates changes in the result.",
        wrong_when: "A comparison or HAVING filter flips, or grouping or joining on the result changes row counts, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "uncompensated_sum",
        title: "Ordinary sums and averages can lose small terms",
        differs: "BigQuery uses ordinary SUM and AVG where DuckDB compensates for rounding in fsum and favg. Small terms can disappear when larger terms cancel.",
        details: None,
        fine_when: "The values have similar magnitudes and rounding is acceptable.",
        wrong_when: "A comparison flips or a HAVING filter drops a group, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "statistic_rounding",
        title: "Statistical calculations can round differently",
        differs: "Rounding and multiplication order can change standard errors and geometric means. The same applies to products, entropy, skewness, kurtosis, median absolute deviations and interpolated quantiles computed by temporary JavaScript functions.",
        details: None,
        fine_when: "Your calculation tolerates rounding.",
        wrong_when: "A comparison against a threshold flips or a filter selects different rows, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "case_mapping",
        title: "Plain LOWER and UPPER map a few rare characters differently",
        differs: "Allowed, lower and upper convert to BigQuery's LOWER and UPPER with no guard. \
                  DuckDB and BigQuery map 57 characters' lower case and 157 characters' upper case \
                  differently, such as the sharp s, which BigQuery uppercases to SS.",
        details: Some(
            "Lower case differs for U+0130, U+03A3, U+1C89, U+A7CB, U+A7CC, U+A7CE, U+A7D2, U+A7D4, U+A7DA, U+A7DC, U+10D50, U+10D51, U+10D52, U+10D53, U+10D54, U+10D55, U+10D56, U+10D57, U+10D58, U+10D59, U+10D5A, U+10D5B, U+10D5C, U+10D5D, U+10D5E, U+10D5F, U+10D60, U+10D61, U+10D62, U+10D63, U+10D64, U+10D65, U+16EA0, U+16EA1, U+16EA2, U+16EA3, U+16EA4, U+16EA5, U+16EA6, U+16EA7, U+16EA8, U+16EA9, U+16EAA, U+16EAB, U+16EAC, U+16EAD, U+16EAE, U+16EAF, U+16EB0, U+16EB1, U+16EB2, U+16EB3, U+16EB4, U+16EB5, U+16EB6, U+16EB7, U+16EB8 (U+03A3 only at the end of a word). \
             Upper case differs for U+00DF, U+0149, U+019B, U+01F0, U+0264, U+0390, U+03B0, U+0587, U+1C8A, U+1E96, U+1E97, U+1E98, U+1E99, U+1E9A, U+1F50, U+1F52, U+1F54, U+1F56, U+1F80, U+1F81, U+1F82, U+1F83, U+1F84, U+1F85, U+1F86, U+1F87, U+1F88, U+1F89, U+1F8A, U+1F8B, U+1F8C, U+1F8D, U+1F8E, U+1F8F, U+1F90, U+1F91, U+1F92, U+1F93, U+1F94, U+1F95, U+1F96, U+1F97, U+1F98, U+1F99, U+1F9A, U+1F9B, U+1F9C, U+1F9D, U+1F9E, U+1F9F, U+1FA0, U+1FA1, U+1FA2, U+1FA3, U+1FA4, U+1FA5, U+1FA6, U+1FA7, U+1FA8, U+1FA9, U+1FAA, U+1FAB, U+1FAC, U+1FAD, U+1FAE, U+1FAF, U+1FB2, U+1FB3, U+1FB4, U+1FB6, U+1FB7, U+1FBC, U+1FC2, U+1FC3, U+1FC4, U+1FC6, U+1FC7, U+1FCC, U+1FD2, U+1FD3, U+1FD6, U+1FD7, U+1FE2, U+1FE3, U+1FE4, U+1FE6, U+1FE7, U+1FF2, U+1FF3, U+1FF4, U+1FF6, U+1FF7, U+1FFC, U+A7CD, U+A7CF, U+A7D3, U+A7D5, U+A7DB, U+FB00, U+FB01, U+FB02, U+FB03, U+FB04, U+FB05, U+FB06, U+FB13, U+FB14, U+FB15, U+FB16, U+FB17, U+10D70, U+10D71, U+10D72, U+10D73, U+10D74, U+10D75, U+10D76, U+10D77, U+10D78, U+10D79, U+10D7A, U+10D7B, U+10D7C, U+10D7D, U+10D7E, U+10D7F, U+10D80, U+10D81, U+10D82, U+10D83, U+10D84, U+10D85, U+16EBB, U+16EBC, U+16EBD, U+16EBE, U+16EBF, U+16EC0, U+16EC1, U+16EC2, U+16EC3, U+16EC4, U+16EC5, U+16EC6, U+16EC7, U+16EC8, U+16EC9, U+16ECA, U+16ECB, U+16ECC, U+16ECD, U+16ECE, U+16ECF, U+16ED0, U+16ED1, U+16ED2, U+16ED3.",
        ),
        fine_when: "The text holds none of those characters, or BigQuery's case for them is wanted.",
        wrong_when: "The text holds one: BigQuery returns its own case for it, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "double_text_raise",
        title: "A few DOUBLE values raise when written as text",
        differs: "DuckDB writes a DOUBLE as text by its shortest round-trip digits, which the \
                  converted SQL rebuilds from BigQuery's text. It cannot for a 16-digit shortest \
                  form, a value below 2.2e-308 or a NaN, whose sign BigQuery cannot read.",
        details: Some(
            "The converted SQL raises \"DuckDB writes this DOUBLE as text in a form BigQuery \
             cannot write\". Casts to text and the JSON builders, such as to_json and \
             json_object, write a DOUBLE's text.",
        ),
        fine_when: "No DOUBLE written as text has a 16-digit shortest form, lies below 2.2e-308 \
                    or is NaN.",
        wrong_when: "A DOUBLE written as text is one of those: the converted SQL raises an error \
                     where DuckDB returns text, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "grapheme_raise",
        title: "Grapheme functions and reverse raise on joined characters",
        differs: "DuckDB's grapheme functions and reverse count text by grapheme clusters, where a \
                  combining mark, a joiner or another joining character joins its neighbour. \
                  BigQuery counts characters.",
        details: Some(
            "The converted SQL raises \"DuckDB counts this text by grapheme clusters\" where the \
             text holds a joining character, or a code point BigQuery's patterns know no \
             category of. Text holding neither counts the same in both engines, since DuckDB \
             keeps a carriage return and a line feed apart.",
        ),
        fine_when: "The text holds no combining mark, joiner, variation selector, regional \
                    indicator, emoji modifier, conjoining Hangul jamo, spacing mark or prepended \
                    letter.",
        wrong_when: "The text holds one: the converted SQL raises an error where DuckDB returns a \
                     value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "unicode_normalization",
        title: "Normalization raises on characters newer than DuckDB's Unicode tables",
        differs: "DuckDB 2.0 normalizes text with Unicode 15.1's tables and leaves alone a \
                  character Unicode 16, 17 or 18 added, which BigQuery's NFC may compose, reorder \
                  or decompose.",
        details: Some(
            "The converted nfc_normalize is BigQuery's NFC, and strip_accents is NFC of NFD less \
             every mark; both give DuckDB's result for every character Unicode 15.1 assigns. \
             The converted SQL raises \"DuckDB's Unicode tables predate a character of this \
             text\" on any other.",
        ),
        fine_when: "The text holds only characters Unicode 15.1 assigns.",
        wrong_when: "The text holds a character added later: the converted SQL raises an error \
                     where DuckDB returns text, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "temporal_range_raise",
        title: "BigQuery holds no infinite or out-of-range date, time or interval",
        differs: "BigQuery's dates, datetimes and timestamps hold years 1 to 9999 with no \
                  infinity, its times stop before 24:00:00 and its intervals hold at most 10,000 \
                  years, where DuckDB holds infinity, years outside 1 to 9999, 24:00:00, larger \
                  intervals and nanoseconds.",
        details: Some(
            "The converted SQL raises where DuckDB's value lies outside BigQuery's range, or where \
             date arithmetic, an interval or a move to a time zone leaves it. A date, time or interval written as a \
             literal is read when it converts and relies on nothing when it lies within range.",
        ),
        fine_when: "Every date and time lies between years 1 and 9999 and before 24:00:00 with \
                    no digit below a microsecond, every interval within 10,000 years, and every \
                    named time zone's rules are the same in DuckDB's and BigQuery's copies of the \
                    time zone database.",
        wrong_when: "A value is infinite or out of range: the converted SQL raises an error where \
                     DuckDB returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "non_finite_interval_raise",
        title: "to_seconds and to_milliseconds raise another kind of error on NaN and infinity",
        differs: "DuckDB and the converted SQL both raise on a NaN or infinite amount, DuckDB with \
                  an out-of-range interval and BigQuery with an invalid conversion to BIGNUMERIC.",
        details: None,
        fine_when: "Every amount is finite, or code needs only to know that the statement raised.",
        wrong_when: "Code reads the error's kind: the converted SQL raises another kind of error \
                     where DuckDB raises, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "zone_name_raise",
        title: "A time zone name known only when the query runs must be UTC or Area/Place",
        differs: "DuckDB reads more time zone names than BigQuery reads alike: POSIX names such as \
                  EST5EDT, names in another case such as america/new_york, and abbreviations \
                  such as EST. The converted SQL raises on a zone name of any shape but UTC or \
                  Area/Place.",
        details: Some(
            "The converted SQL raises \"Invalid time zone: BigQuery reads only UTC and Area/Place \
             names as DuckDB does\" for timezone, AT TIME ZONE and make_timestamptz. An \
             Area/Place name BigQuery does not know, such as Etc/Unknown, raises BigQuery's own \
             invalid time zone error. A zone written as a literal is read when the query \
             converts: UTC and Area/Place names convert with no check, and Etc/Unknown and any \
             other name are refused. Each engine updates its own copy of the time zone \
             database, so a zone whose rules changed between the two copies gives a different \
             value with no error.",
        ),
        fine_when: "Every zone name is UTC or a region's name as the time zone database spells \
                    it, such as America/New_York, with the same rules in DuckDB's and BigQuery's \
                    copies of that database.",
        wrong_when: "A zone name is a POSIX name, an abbreviation or another case of a region's \
                     name: the converted SQL raises an error where DuckDB returns a value, never \
                     a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "duckdb_session_zone_utc",
        title: "Local dates, times and parts of a TIMESTAMPTZ read in UTC",
        differs: "DuckDB reads a TIMESTAMPTZ's date, wall time and parts, offset-less timestamp \
                  text and its local clock in its session time zone, and the converted SQL reads \
                  them in UTC, BigQuery's default.",
        details: Some(
            "A TIMESTAMPTZ's epoch, and a TIMESTAMPTZ moved by hours, minutes or seconds, are \
             the same in every zone and rely on nothing. current_timestamp and now() return the \
             same instant in every zone.",
        ),
        fine_when: "DuckDB's TimeZone setting is UTC.",
        wrong_when: "DuckDB runs in another time zone, such as America/New_York: the converted \
                     SQL returns the UTC reading, with no error.",
        failure: DivergenceFailure::Value,
    },
    KnownDifference {
        name: "row_choice",
        title: "first, last and any_value without ORDER BY can return another of the group's values",
        differs: "DuckDB's first, last and any_value without ORDER BY take a value from the order \
                  DuckDB reads rows in, and the converted SQL's ANY_VALUE takes one from BigQuery's \
                  order.",
        details: Some(
            "first and last can return NULL where the group holds one. any_value and the \
             converted SQL return NULL only where the group holds no other value. A call with \
             ORDER BY on a column of distinct values, or on the value itself, picks the same row \
             in both engines and relies on nothing.",
        ),
        fine_when: "Any value of the group will do, or the group holds one value.",
        wrong_when: "A query relies on which row's value is picked: the converted SQL can return \
                     another of the group's values, never a value outside the group.",
        failure: DivergenceFailure::Member,
    },
    KnownDifference {
        name: "nan_sign_raise",
        title: "signbit and fixed-point formatting raise for a NaN",
        differs: "DuckDB reads the sign bit of a NaN in signbit, printf and format, which depends on how the NaN arose, and \
                  BigQuery has no function that reads it.",
        details: Some(
            "The converted SQL raises \"DuckDB reads the sign bit of a NaN\" and returns DuckDB's \
             answer for every other value, -0.0 included.",
        ),
        fine_when: "No value whose sign bit is read is NaN.",
        wrong_when: "A value is NaN: the converted SQL raises an error where DuckDB returns a \
                     value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "pattern_quote_raise",
        title: "regexp_full_match raises for a column pattern that quotes or escapes past its end",
        differs: "DuckDB matches the whole text against the pattern. The converted SQL anchors a \
                  pattern from a column inside a group, which a \\Q quote left open or a lone \
                  trailing backslash would swallow.",
        details: Some(
            "The converted SQL raises \"DuckDB matches this whole pattern, which quotes or \
             escapes past its end\" for such a pattern and returns DuckDB's answer for every \
             other. A pattern written in the statement is anchored at conversion.",
        ),
        fine_when: "No pattern read from a column opens a \\Q quote it never closes or ends in a \
                    lone backslash.",
        wrong_when: "A pattern does: the converted SQL raises an error where DuckDB returns a \
                     value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "zero_sign_ties",
        title: "min and max of DOUBLE values raise where zeros of both signs tie",
        differs: "DuckDB's min and max treat 0.0 and -0.0 as equal and return whichever the order \
                  it reads rows in reaches, where BigQuery returns its own pick.",
        details: Some(
            "The converted SQL orders NaN after every number, as DuckDB does, and raises \
             \"DuckDB returns either signed zero where min or max reaches a zero\" where the \
             result is zero and the values hold zeros of both signs.",
        ),
        fine_when: "The result is not zero, or the values hold zeros of one sign.",
        wrong_when: "The result is zero and the values hold both 0.0 and -0.0: the converted SQL \
                     raises an error where DuckDB returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "mode_ties",
        title: "MODE raises when distinct values tie for first place",
        differs: "DuckDB can choose any of several equally frequent values. BigQuery returns the unique most frequent non-NULL value or NULL for no values.",
        details: None,
        fine_when: "One value wins or all values are NULL.",
        wrong_when: "Distinct values tie for first place: the converted SQL raises an error where DuckDB returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "arg_max_ties",
        title: "arg_max and arg_min raise where tied rows hold several values",
        differs: "arg_max, arg_min and their kin return the value of any one of the rows tying on \
                  the value that decides the result, and list the top n rows' values with tied \
                  rows in the order DuckDB reads them.",
        details: Some(
            "The converted SQL raises \"DuckDB returns the value of any one of the rows tying on \
             the value deciding arg_max or arg_min, and these rows hold several values\". Rows \
             tying on one value return it, a top-n list raises only where breaking ties by the \
             value up or down lists different values, and a deciding column of distinct values \
             never ties.",
        ),
        fine_when: "The rows tying on the deciding value hold one value.",
        wrong_when: "Tied rows hold several values: the converted SQL raises an error where DuckDB \
                     returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "neighbour_raise",
        title: "A nearest join or fill can raise on uncertain results",
        differs: "DuckDB can choose any row tied for nearest. Its fill function can round differently across builds.",
        details: Some(
            "For interpolation, order keys must be between −1,000,000 and 1,000,000 and the two known keys must differ by a power of two. Values must be multiples of 1/1024 between −500,000 and 500,000.",
        ),
        fine_when: "The closest row is unique and interpolation stays within the exact range.",
        wrong_when: "Two rows tie for nearest or interpolation leaves the exact range: the converted SQL raises an error, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "row_order_raise",
        title: "JSON aggregates can raise when row order affects the result",
        differs: "json_group_array and json_group_object write a group's values in the order \
                  DuckDB reads rows, which BigQuery does not keep, and take no ORDER BY.",
        details: Some(
            "The converted SQL raises \"DuckDB writes a group's values in the order rows \
             arrive\" where a group holds different values. For json_group_structure, it raises \
             only if the result also contains object fields. DuckDB lists those fields in the \
             order it first sees them.",
        ),
        fine_when: "Each group holds one row, or values that are all alike.",
        wrong_when: "A group's values differ: the converted SQL can raise an error where DuckDB \
                     returns JSON, never a different value.",
        failure: DivergenceFailure::Loud,
    },
    KnownDifference {
        name: "reservoir_raise",
        title: "reservoir_quantile raises past its sample size",
        differs: "DuckDB's reservoir_quantile keeps a random sample of a group holding more values \
                  than its sample size, 8192 unless given, and the converted SQL raises there.",
        details: Some(
            "The converted SQL raises \"DuckDB's reservoir_quantile samples at random past its \
             reservoir of 8192 values, and this group holds more\", naming the sample size. A \
             group of at most that many values keeps them all and gives the same value in both \
             engines.",
        ),
        fine_when: "Every group holds at most the sample size of values.",
        wrong_when: "A group holds more values: the converted SQL raises an error where DuckDB \
                     returns a value, never a different value.",
        failure: DivergenceFailure::Loud,
    },
];
