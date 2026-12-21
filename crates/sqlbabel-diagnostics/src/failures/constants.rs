//! Which Snowflake errors and DuckDB messages mean which kind of failure.

use crate::failures::models::{ErrorKind, FailureMode, SnowflakeCode};

/// The prefix building blocks put before a Snowflake error number in the errors they raise.
pub const ERROR_TAG_PREFIX: &str = "sqlbabel:";
/// What separates a raised error's tag from the ID of the expression raising it.
pub const RAISE_ID_MARKER: char = '#';
/// The ID a raise carries until the expression it guards is converted and identifies it.
pub const UNIDENTIFIED_RAISE: &str = "?";
/// How many hexadecimal digits a raise ID has.
pub const RAISE_ID_DIGITS: usize = 12;
/// What ends a raised error's tag, before its message.
pub const TAG_END: &str = ": ";
/// What starts the message of an error converted SQL raises for an argument the source function rejects.
pub const ARGUMENT_REJECTED: &str = "argument rejected";
/// What starts the message of an error converted SQL raises for a statement the source warehouse does not run where it was sent.
pub const STATEMENT_UNSUPPORTED: &str = "statement unsupported";
/// What starts the message of an error converted SQL raises where the source creates an object under a name one already has, which DuckDB holds no object for.
pub const OBJECT_EXISTS_RAISED: &str = "object exists";
/// What starts the message of an error converted SQL raises where the source names an object that is missing, which DuckDB holds no object for.
pub const OBJECT_MISSING_RAISED: &str = "object missing";
/// What starts the message of an error converted SQL raises on purpose, where the source query raises its own message.
pub const USER_RAISED: &str = "raised by the query";
/// How DuckDB's `error()` starts the message it raises; a raise of converted SQL starts its own message with the marker that names its kind, which may quote names holding another marker.
pub const ERROR_FUNCTION_PREFIX: &str = "Invalid Input Error: ";
/// An explicit EXCEPTION-policy raise when only the legacy parser reads a date.
pub const TIME_PARSER_DISAGREEMENT: &str = "the corrected time parser rejected a legacy date";
/// How DuckDB's `error()` reports a message converted SQL raises on purpose; read only as a prefix, since the user's message that follows may hold any fragment below, and only `error()` writes it first.
pub const USER_RAISED_PREFIX: &str = "Invalid Input Error: raised by the query: ";
/// What starts the message of an error converted SQL raises for text the source reads as no number.
pub const TEXT_NOT_A_NUMBER: &str = "text rejected as a number";
/// What starts the message of an error converted SQL raises where the source refuses rows a constraint breaks, before DuckDB's own constraint would see them.
pub const CONSTRAINT_REJECTED: &str = "constraint rejected";

/// Numeric value out of representable range.
pub const NUMBER_OUT_OF_RANGE: SnowflakeCode = SnowflakeCode {
    errno: 100_046,
    sqlstate: "22003",
};
/// Numeric value out of range for the target type.
pub const NUMBER_TEXT_OUT_OF_RANGE: SnowflakeCode = SnowflakeCode {
    errno: 100_039,
    sqlstate: "22003",
};
/// Numeric value is not recognized.
pub const NUMBER_NOT_RECOGNIZED: SnowflakeCode = SnowflakeCode {
    errno: 100_038,
    sqlstate: "22018",
};
/// Boolean value is not recognized.
pub const BOOLEAN_NOT_RECOGNIZED: SnowflakeCode = SnowflakeCode {
    errno: 100_037,
    sqlstate: "22018",
};
/// Date is not recognized.
pub const DATE_NOT_RECOGNIZED: SnowflakeCode = SnowflakeCode {
    errno: 100_040,
    sqlstate: "22007",
};
/// Can't parse the text as a date with the format.
pub const DATE_FORMAT_MISMATCH: SnowflakeCode = SnowflakeCode {
    errno: 100_097,
    sqlstate: "22007",
};
/// Timestamp is not recognized.
pub const TIMESTAMP_NOT_RECOGNIZED: SnowflakeCode = SnowflakeCode {
    errno: 100_035,
    sqlstate: "22007",
};
/// Can't parse the text as a timestamp with the format.
pub const TIMESTAMP_FORMAT_MISMATCH: SnowflakeCode = SnowflakeCode {
    errno: 100_096,
    sqlstate: "22007",
};
/// Time is not recognized.
pub const TIME_NOT_RECOGNIZED: SnowflakeCode = SnowflakeCode {
    errno: 100_108,
    sqlstate: "22007",
};
/// Division by zero.
pub const DIVISION_BY_ZERO: SnowflakeCode = SnowflakeCode {
    errno: 100_051,
    sqlstate: "22012",
};
/// Error parsing XML.
pub const XML_NOT_PARSED: SnowflakeCode = SnowflakeCode {
    errno: 100_100,
    sqlstate: "22P02",
};
/// Error parsing JSON.
pub const JSON_NOT_PARSED: SnowflakeCode = SnowflakeCode {
    errno: 100_069,
    sqlstate: "22P02",
};
/// Failed to cast a variant value.
pub const VARIANT_NOT_CAST: SnowflakeCode = SnowflakeCode {
    errno: 100_071,
    sqlstate: "22000",
};
/// An element of a structured array violates NOT NULL.
pub const NULL_ELEMENT: SnowflakeCode = SnowflakeCode {
    errno: 100_072,
    sqlstate: "22000",
};
/// The JSON value does not fit the structured target schema.
pub const STRUCTURED_MISMATCH: SnowflakeCode = SnowflakeCode {
    errno: 220_000,
    sqlstate: "22000",
};
/// String is too long and would be truncated.
pub const STRING_TOO_LONG: SnowflakeCode = SnowflakeCode {
    errno: 100_078,
    sqlstate: "22000",
};

/// A function's array argument is not an array.
pub const NOT_AN_ARRAY_ARGUMENT: SnowflakeCode = SnowflakeCode {
    errno: 100_098,
    sqlstate: "22000",
};
pub const UNEQUAL_ARRAY_LENGTHS: SnowflakeCode = SnowflakeCode {
    errno: 215_001,
    sqlstate: "22000",
};
pub const NON_STRING_KEY: SnowflakeCode = SnowflakeCode {
    errno: 215_002,
    sqlstate: "22000",
};

/// Text that does not match a TIME format.
pub const TIME_FORMAT_MISMATCH: SnowflakeCode = SnowflakeCode {
    errno: 100_136,
    sqlstate: "22007",
};

/// A time zone name no zone has.
pub const UNKNOWN_TIME_ZONE: SnowflakeCode = SnowflakeCode {
    errno: 100_094,
    sqlstate: "22000",
};

/// A code point no character has, given to CHR.
pub const INVALID_CHARACTER_CODE: SnowflakeCode = SnowflakeCode {
    errno: 100_062,
    sqlstate: "22021",
};

/// A regular expression Snowflake cannot read, such as a repetition operator with no argument.
pub const INVALID_REGULAR_EXPRESSION: SnowflakeCode = SnowflakeCode {
    errno: 100_048,
    sqlstate: "2201B",
};

/// A non-nullable structured map cannot accept a NULL value.
pub const NULL_MAP_VALUE: SnowflakeCode = SnowflakeCode {
    errno: 220_002,
    sqlstate: "22000",
};
/// Invalid entries in a structured map.
pub const MAP_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[OBJECT_KEY_EXISTS, NULL_MAP_VALUE],
}];

/// The object already holds the key.
pub const OBJECT_KEY_EXISTS: SnowflakeCode = SnowflakeCode {
    errno: 100_103,
    sqlstate: "22000",
};

/// Bytes that are not UTF-8, read as UTF-8 text.
pub const INVALID_UTF8: SnowflakeCode = SnowflakeCode {
    errno: 100_146,
    sqlstate: "22000",
};

/// A floating point operation outside its domain, such as the logarithm of zero.
pub const INVALID_FLOAT_OPERATION: SnowflakeCode = SnowflakeCode {
    errno: 100_043,
    sqlstate: "2201E",
};

/// An argument outside the range allowed by HEX_ENCODE or FACTORIAL.
pub const ARGUMENT_OUT_OF_RANGE: SnowflakeCode = SnowflakeCode {
    errno: 100_045,
    sqlstate: "22003",
};
/// A negative base with a fractional exponent.
pub const INVALID_POWER: SnowflakeCode = SnowflakeCode {
    errno: 100_053,
    sqlstate: "2201F",
};
/// Equal endpoints or a nonpositive bucket count.
pub const INVALID_BUCKET: SnowflakeCode = SnowflakeCode {
    errno: 100_150,
    sqlstate: "22000",
};
/// NEXT_DAY or PREVIOUS_DAY with an unrecognized weekday.
pub const INVALID_WEEKDAY: SnowflakeCode = SnowflakeCode {
    errno: 100_059,
    sqlstate: "22007",
};
/// A truncated compressed block.
pub const INVALID_COMPRESSED_DATA: SnowflakeCode = SnowflakeCode {
    errno: 100_195,
    sqlstate: "22000",
};
/// Malformed dashed UUID text.
pub const INVALID_UUID: SnowflakeCode = SnowflakeCode {
    errno: 260_024,
    sqlstate: "22018",
};
/// Invalid address text.
pub const INVALID_IP: SnowflakeCode = SnowflakeCode {
    errno: 260_026,
    sqlstate: "22018",
};
/// A literal GET index outside the nonnegative signed 32-bit range.
pub const INVALID_EXTRACTION_PATH: SnowflakeCode = SnowflakeCode {
    errno: 1_852,
    sqlstate: "22023",
};
/// GET_PATH cannot start a compound field path with a decimal digit.
pub const INVALID_FIELD_PATH: SnowflakeCode = SnowflakeCode {
    errno: 100_073,
    sqlstate: "22000",
};
/// PARSE_IP rejected address text in strict mode.
pub const IP_PARSE_ERROR: SnowflakeCode = SnowflakeCode {
    errno: 100_188,
    sqlstate: "22000",
};
/// An invalid argument value, such as a network prefix or rounding mode.
pub const INVALID_ARGUMENT_VALUE: SnowflakeCode = SnowflakeCode {
    errno: 937,
    sqlstate: "22023",
};
/// Malformed well-known text.
pub const INVALID_WKT: SnowflakeCode = SnowflakeCode {
    errno: 100_255,
    sqlstate: "P0000",
};
/// Malformed well-known binary.
pub const INVALID_WKB: SnowflakeCode = SnowflakeCode {
    errno: 100_254,
    sqlstate: "P0000",
};
/// TO_GEOMETRY could not identify a supported input format.
pub const INVALID_GEOMETRY: SnowflakeCode = SnowflakeCode {
    errno: 100_256,
    sqlstate: "P0000",
};
/// Geohash precision must be between one and twenty.
pub const INVALID_GEOHASH_PRECISION: SnowflakeCode = SnowflakeCode {
    errno: 100_319,
    sqlstate: "P0000",
};
/// ST_TRANSFORM cannot resolve a coordinate reference system.
pub const UNSUPPORTED_SRID: SnowflakeCode = SnowflakeCode {
    errno: 100_404,
    sqlstate: "P0000",
};
/// ST_X needs a point.
pub const INVALID_X_ARGUMENT: SnowflakeCode = SnowflakeCode {
    errno: 100_281,
    sqlstate: "P0000",
};
/// ST_Y needs a point.
pub const INVALID_Y_ARGUMENT: SnowflakeCode = SnowflakeCode {
    errno: 100_282,
    sqlstate: "P0000",
};
/// ST_AZIMUTH requires two points.
pub const INVALID_AZIMUTH_ARGUMENT: SnowflakeCode = SnowflakeCode {
    errno: 100_344,
    sqlstate: "P0000",
};
/// The requested H3 hierarchy level is out of range for the cell.
pub const INVALID_H3_RESOLUTION: SnowflakeCode = SnowflakeCode {
    errno: 100_415,
    sqlstate: "P0000",
};
/// Resolution outside zero to fifteen.
pub const H3_LEVEL: SnowflakeCode = SnowflakeCode {
    errno: 100_410,
    sqlstate: "P0000",
};
/// Invalid latitude or longitude.
pub const H3_COORDINATES: SnowflakeCode = SnowflakeCode {
    errno: 100_411,
    sqlstate: "P0000",
};
/// Invalid grid radius.
pub const H3_DISK: SnowflakeCode = SnowflakeCode {
    errno: 100_412,
    sqlstate: "P0000",
};
/// Cell count above the coverage limit.
pub const H3_LIMIT: SnowflakeCode = SnowflakeCode {
    errno: 100_418,
    sqlstate: "P0000",
};
/// Incompatible cell resolutions.
pub const H3_MIXED: SnowflakeCode = SnowflakeCode {
    errno: 100_422,
    sqlstate: "P0000",
};
/// Line vertex access requires a line string.
pub const NOT_A_LINE: SnowflakeCode = SnowflakeCode {
    errno: 100_401,
    sqlstate: "P0000",
};
/// A line vertex index lies outside the line.
pub const POINT_INDEX_OUT_OF_RANGE: SnowflakeCode = SnowflakeCode {
    errno: 100_402,
    sqlstate: "P0000",
};
/// A planar operation requires a common spatial reference.
pub const INCOMPATIBLE_SRID: SnowflakeCode = SnowflakeCode {
    errno: 100_388,
    sqlstate: "P0000",
};
/// The bitwise operation has no padding direction and the byte counts differ.
pub const UNEQUAL_BINARY_LENGTHS: SnowflakeCode = SnowflakeCode {
    errno: 100_544,
    sqlstate: "22026",
};
/// A period whose end does not follow its beginning.
pub const INVALID_PERIOD: SnowflakeCode = SnowflakeCode {
    errno: 100_574,
    sqlstate: "22000",
};
/// Equal or reversed bounds in a text cast, distinct from PERIOD_CONSTRUCT.
pub const INVALID_PERIOD_TEXT: SnowflakeCode = SnowflakeCode {
    errno: 100_576,
    sqlstate: "22000",
};
/// An invalid Base64 sequence.
pub const BASE64_DECODE_FAILED: SnowflakeCode = SnowflakeCode {
    errno: 100_114,
    sqlstate: "22000",
};

/// ARRAY_FLATTEN of an array holding an element other than an array.
pub const FLATTEN_ELEMENT_NOT_ARRAY: SnowflakeCode = SnowflakeCode {
    errno: 100_107,
    sqlstate: "22000",
};

/// ARRAY_GENERATE_RANGE with a step of zero.
pub const ZERO_RANGE_STEP: SnowflakeCode = SnowflakeCode {
    errno: 100_050,
    sqlstate: "22023",
};

/// HEX_DECODE_STRING of text that is not hexadecimal digits of UTF-8 bytes.
pub const HEX_DECODE_FAILED: SnowflakeCode = SnowflakeCode {
    errno: 100_115,
    sqlstate: "22000",
};

/// The square root of a negative number.
pub const SQUARE_ROOT_OF_NEGATIVE: SnowflakeCode = SnowflakeCode {
    errno: 100_044,
    sqlstate: "22P01",
};

/// REGEXP_SUBSTR with a position or occurrence below 1, or a negative capture group.
pub const INVALID_PARAMETER_VALUE: SnowflakeCode = SnowflakeCode {
    errno: 100_050,
    sqlstate: "22023",
};

/// A template is missing an argument or the field cannot format its value.
pub const INVALID_TEMPLATE: SnowflakeCode = SnowflakeCode {
    errno: 100_572,
    sqlstate: "22023",
};
/// A constant function parameter failed validation at compilation.
pub const INVALID_FUNCTION_PARAMETER: SnowflakeCode = SnowflakeCode {
    errno: 1046,
    sqlstate: "22023",
};
/// An explicit frame on an interpolation window.
pub const INTERPOLATION_FRAME: SnowflakeCode = SnowflakeCode {
    errno: 2303,
    sqlstate: "0A000",
};
/// SUM or AVG with DISTINCT and an ORDER BY in its window.
pub const ORDERED_DISTINCT_SUM: SnowflakeCode = SnowflakeCode {
    errno: 2336,
    sqlstate: "42601",
};
/// TRY_CAST received incompatible source and target types.
pub const INVALID_TRY_CAST: SnowflakeCode = SnowflakeCode {
    errno: 1065,
    sqlstate: "22023",
};
/// A numeric epoch needs a literal integer scale.
pub const INVALID_EPOCH_SCALE: SnowflakeCode = SnowflakeCode {
    errno: 1016,
    sqlstate: "22023",
};
/// A statement clock precision exceeds nine digits.
pub const CLOCK_PRECISION: SnowflakeCode = SnowflakeCode {
    errno: 1815,
    sqlstate: "42601",
};
/// Named ROUND requires SCALE alongside EXPR.
pub const MISSING_SCALE: SnowflakeCode = SnowflakeCode {
    errno: 944,
    sqlstate: "42601",
};
/// A function received more arguments than it accepts.
pub const TOO_MANY_ARGUMENTS: SnowflakeCode = SnowflakeCode {
    errno: 939,
    sqlstate: "22023",
};
/// A calendar unit cannot be applied to a clock without a date.
pub const INVALID_TIME_COMPONENT: SnowflakeCode = SnowflakeCode {
    errno: 2152,
    sqlstate: "22023",
};
/// A structured constructor cannot infer an element or field type.
pub const UNTYPED_ARGUMENT: SnowflakeCode = SnowflakeCode {
    errno: 2016,
    sqlstate: "22000",
};
/// TIME_SLICE with a zero slice length.
pub const INVALID_SLICE_LENGTH: SnowflakeCode = SnowflakeCode {
    errno: 1008,
    sqlstate: "22023",
};
/// A requested truncation larger than the source vector.
pub const VECTOR_TOO_LONG: SnowflakeCode = SnowflakeCode {
    errno: 1884,
    sqlstate: "22023",
};

/// Every Snowflake error the recordings hold, and its kind.
pub const SNOWFLAKE_ERRORS: &[(SnowflakeCode, ErrorKind)] = &[
    (NUMBER_OUT_OF_RANGE, ErrorKind::NumericOverflow),
    (NUMBER_TEXT_OUT_OF_RANGE, ErrorKind::NumericOverflow),
    (NUMBER_NOT_RECOGNIZED, ErrorKind::NumberText),
    (BOOLEAN_NOT_RECOGNIZED, ErrorKind::BooleanText),
    (DATE_NOT_RECOGNIZED, ErrorKind::DateText),
    (DATE_FORMAT_MISMATCH, ErrorKind::DateText),
    (TIMESTAMP_NOT_RECOGNIZED, ErrorKind::TimestampText),
    (TIMESTAMP_FORMAT_MISMATCH, ErrorKind::TimestampText),
    (TIME_NOT_RECOGNIZED, ErrorKind::TimeText),
    (TIME_FORMAT_MISMATCH, ErrorKind::TimeText),
    (DIVISION_BY_ZERO, ErrorKind::DivisionByZero),
    (JSON_NOT_PARSED, ErrorKind::JsonParse),
    (XML_NOT_PARSED, ErrorKind::XmlParse),
    (VARIANT_NOT_CAST, ErrorKind::VariantCast),
    (NULL_ELEMENT, ErrorKind::VariantCast),
    (STRUCTURED_MISMATCH, ErrorKind::VariantCast),
    (STRING_TOO_LONG, ErrorKind::StringTooLong),
    (NOT_AN_ARRAY_ARGUMENT, ErrorKind::InvalidArgument),
    (UNEQUAL_ARRAY_LENGTHS, ErrorKind::InvalidArgument),
    (NON_STRING_KEY, ErrorKind::InvalidArgument),
    (OBJECT_KEY_EXISTS, ErrorKind::InvalidArgument),
    (NULL_MAP_VALUE, ErrorKind::InvalidArgument),
    (INVALID_CHARACTER_CODE, ErrorKind::InvalidArgument),
    (INVALID_REGULAR_EXPRESSION, ErrorKind::InvalidArgument),
    (INVALID_UTF8, ErrorKind::InvalidArgument),
    (INVALID_FLOAT_OPERATION, ErrorKind::InvalidArgument),
    (ARGUMENT_OUT_OF_RANGE, ErrorKind::NumericOverflow),
    (INVALID_POWER, ErrorKind::InvalidArgument),
    (INVALID_BUCKET, ErrorKind::InvalidArgument),
    (INVALID_WEEKDAY, ErrorKind::InvalidArgument),
    (INVALID_PERIOD, ErrorKind::InvalidArgument),
    (INVALID_PERIOD_TEXT, ErrorKind::InvalidArgument),
    (INVALID_COMPRESSED_DATA, ErrorKind::InvalidArgument),
    (INVALID_WKT, ErrorKind::InvalidArgument),
    (INVALID_UUID, ErrorKind::InvalidArgument),
    (INVALID_IP, ErrorKind::InvalidArgument),
    (INVALID_EXTRACTION_PATH, ErrorKind::InvalidArgument),
    (INVALID_FIELD_PATH, ErrorKind::InvalidArgument),
    (IP_PARSE_ERROR, ErrorKind::InvalidArgument),
    (INVALID_ARGUMENT_VALUE, ErrorKind::InvalidArgument),
    (INVALID_WKB, ErrorKind::InvalidArgument),
    (INVALID_GEOMETRY, ErrorKind::InvalidArgument),
    (INCOMPATIBLE_SRID, ErrorKind::InvalidArgument),
    (H3_LEVEL, ErrorKind::InvalidArgument),
    (H3_COORDINATES, ErrorKind::InvalidArgument),
    (H3_DISK, ErrorKind::InvalidArgument),
    (H3_LIMIT, ErrorKind::InvalidArgument),
    (H3_MIXED, ErrorKind::InvalidArgument),
    (INVALID_H3_RESOLUTION, ErrorKind::InvalidArgument),
    (NOT_A_LINE, ErrorKind::InvalidArgument),
    (INVALID_AZIMUTH_ARGUMENT, ErrorKind::InvalidArgument),
    (INVALID_GEOHASH_PRECISION, ErrorKind::InvalidArgument),
    (UNSUPPORTED_SRID, ErrorKind::InvalidArgument),
    (INVALID_X_ARGUMENT, ErrorKind::InvalidArgument),
    (INVALID_Y_ARGUMENT, ErrorKind::InvalidArgument),
    (POINT_INDEX_OUT_OF_RANGE, ErrorKind::InvalidArgument),
    (UNEQUAL_BINARY_LENGTHS, ErrorKind::InvalidArgument),
    (BASE64_DECODE_FAILED, ErrorKind::InvalidArgument),
    (FLATTEN_ELEMENT_NOT_ARRAY, ErrorKind::InvalidArgument),
    (ZERO_RANGE_STEP, ErrorKind::InvalidArgument),
    (HEX_DECODE_FAILED, ErrorKind::InvalidArgument),
    (SQUARE_ROOT_OF_NEGATIVE, ErrorKind::InvalidArgument),
    (UNKNOWN_TIME_ZONE, ErrorKind::InvalidArgument),
    (INVALID_PARAMETER_VALUE, ErrorKind::InvalidArgument),
    (INVALID_FUNCTION_PARAMETER, ErrorKind::Compilation),
    (INVALID_TEMPLATE, ErrorKind::InvalidArgument),
    (INTERPOLATION_FRAME, ErrorKind::Compilation),
    (ORDERED_DISTINCT_SUM, ErrorKind::Compilation),
    (INVALID_TRY_CAST, ErrorKind::Compilation),
    (TOO_MANY_ARGUMENTS, ErrorKind::Compilation),
    (CLOCK_PRECISION, ErrorKind::Compilation),
    (INVALID_EPOCH_SCALE, ErrorKind::Compilation),
    (MISSING_SCALE, ErrorKind::Compilation),
    (INVALID_TIME_COMPONENT, ErrorKind::Compilation),
    (UNTYPED_ARGUMENT, ErrorKind::Compilation),
    (INVALID_SLICE_LENGTH, ErrorKind::Compilation),
    (VECTOR_TOO_LONG, ErrorKind::Compilation),
    (
        SnowflakeCode {
            errno: 1007,
            sqlstate: "22023",
        },
        ErrorKind::Compilation,
    ),
    (
        SnowflakeCode {
            errno: 1003,
            sqlstate: "42000",
        },
        ErrorKind::Compilation,
    ),
    (
        SnowflakeCode {
            errno: 2031,
            sqlstate: "42601",
        },
        ErrorKind::Compilation,
    ),
];

/// How DuckDB starts the message of a row a constraint refuses; read only as a prefix, as the message quotes the key or the CHECK, whose text may hold any fragment below, and other messages may quote these words.
pub const CONSTRAINT_ERROR_PREFIX: &str = "Constraint Error:";

/// How DuckDB starts the message of a catalog failure; read only as a prefix, as the message quotes the object's name, which may hold any fragment below.
pub const CATALOG_ERROR_PREFIX: &str = "Catalog Error:";

/// How DuckDB ends the first line of a catalog failure naming an object, `<Type> with name <name> ...`, and the kind each ending gives; any other catalog failure has no kind.
pub const CATALOG_OBJECT_ENDINGS: &[(&str, ErrorKind)] = &[
    (" already exists!", ErrorKind::ObjectExists),
    (" does not exist!", ErrorKind::ObjectNotFound),
    (" does not exist.", ErrorKind::ObjectNotFound),
];

/// The words a catalog failure naming an object puts after its type.
pub const CATALOG_OBJECT_MARKER: &str = " with name ";

/// How DuckDB words a MERGE whose source matches one target row more than once under an UPDATE or DELETE, which the source rejects as a cardinality violation.
pub const MERGE_ROW_MATCHED_TWICE: &str =
    "MERGE INTO command cannot affect the same target row more than once";

/// The markers only a raise of converted SQL writes, read only at the start of its message, as DuckDB's own messages may quote the same words, and their kinds.
pub const RAISED_MARKER_KINDS: &[(&str, ErrorKind)] = &[
    (OBJECT_EXISTS_RAISED, ErrorKind::ObjectExists),
    (OBJECT_MISSING_RAISED, ErrorKind::ObjectNotFound),
];

/// Fragments of DuckDB's own messages, in the order they are tried, and their kinds.
pub const DUCKDB_MESSAGE_KINDS: &[(&str, ErrorKind)] = &[
    (STATEMENT_UNSUPPORTED, ErrorKind::Unsupported),
    (ARGUMENT_REJECTED, ErrorKind::InvalidArgument),
    (MERGE_ROW_MATCHED_TWICE, ErrorKind::InvalidArgument),
    (TEXT_NOT_A_NUMBER, ErrorKind::NumberText),
    (CONSTRAINT_REJECTED, ErrorKind::ConstraintViolation),
    ("Invalid input for hex digit", ErrorKind::InvalidArgument),
    ("Invalid input for binary digit", ErrorKind::InvalidArgument),
    ("'to_base' ", ErrorKind::InvalidArgument),
    (
        "Mismatch Function: Strings must be of equal length!",
        ErrorKind::InvalidArgument,
    ),
    (
        "Jaccard Function: An argument too short!",
        ErrorKind::InvalidArgument,
    ),
    ("JSON key cannot be NULL", ErrorKind::InvalidArgument),
    ("} does not have key \"", ErrorKind::InvalidArgument),
    (
        "json_group_object key cannot be NULL",
        ErrorKind::InvalidArgument,
    ),
    (
        "argument can not contain NULL values",
        ErrorKind::InvalidArgument,
    ),
    ("list dimensions must be equal", ErrorKind::InvalidArgument),
    ("Cannot cast list with length", ErrorKind::InvalidArgument),
    ("Period must be greater than 0", ErrorKind::InvalidArgument),
    (
        "Day intervals cannot have time component",
        ErrorKind::InvalidArgument,
    ),
    (
        "Month intervals cannot have day or time component",
        ErrorKind::InvalidArgument,
    ),
    ("Invalid UTF8 Codepoint", ErrorKind::InvalidArgument),
    ("Could not decode string", ErrorKind::InvalidArgument),
    ("Could not parse string", ErrorKind::InvalidArgument),
    ("Could not convert Timestamp(", ErrorKind::NumericOverflow),
    ("date field value out of range", ErrorKind::DateText),
    ("Overflow", ErrorKind::NumericOverflow),
    ("out of range", ErrorKind::NumericOverflow),
    ("Out of Range Error", ErrorKind::NumericOverflow),
    ("to BOOL", ErrorKind::BooleanText),
    ("invalid date field format", ErrorKind::DateText),
    ("invalid timestamp field format", ErrorKind::TimestampText),
    ("to DATE", ErrorKind::DateText),
    ("to TIMESTAMP", ErrorKind::TimestampText),
    ("to TIME", ErrorKind::TimeText),
    ("Failed to cast decimal value", ErrorKind::NumericOverflow),
    ("Could not cast value", ErrorKind::NumericOverflow),
    ("Could not convert string", ErrorKind::NumberText),
    ("Malformed JSON", ErrorKind::JsonParse),
    ("100100: Error parsing XML:", ErrorKind::XmlParse),
    ("Division by zero", ErrorKind::DivisionByZero),
    ("Unknown TimeZone", ErrorKind::InvalidArgument),
    ("Binder Error", ErrorKind::Compilation),
    ("Parser Error", ErrorKind::Compilation),
];

/// How dividing by zero fails.
pub const DIVISION_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::DivisionByZero,
    snowflake: &[DIVISION_BY_ZERO],
}];

/// How reading text as a TIME fails, without and with a format.
pub const TIME_TEXT_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::TimeText,
    snowflake: &[TIME_NOT_RECOGNIZED, TIME_FORMAT_MISMATCH],
}];

/// How LN fails for zero or a negative number, and SQRT for a negative one.
pub const LOGARITHM_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[INVALID_FLOAT_OPERATION, SQUARE_ROOT_OF_NEGATIVE],
}];

/// How ARRAY_FLATTEN fails for an element other than an array.
pub const FLATTEN_FAILURES: &[FailureMode] = &[
    FailureMode {
        kind: ErrorKind::InvalidArgument,
        snowflake: &[FLATTEN_ELEMENT_NOT_ARRAY],
    },
    FailureMode {
        kind: ErrorKind::InvalidArgument,
        snowflake: &[NOT_AN_ARRAY_ARGUMENT],
    },
];

/// How ARRAY_GENERATE_RANGE fails for a step of zero.
pub const RANGE_STEP_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[ZERO_RANGE_STEP],
}];

/// How HEX_DECODE_STRING fails for text that is not hexadecimal UTF-8.
pub const HEX_DECODE_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[HEX_DECODE_FAILED],
}];

/// How REGEXP_SUBSTR fails for a position, occurrence or capture group out of range.
pub const REGEXP_PARAMETER_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[INVALID_PARAMETER_VALUE, INVALID_REGULAR_EXPRESSION],
}];

/// How CHR fails for a code point no character has.
pub const CHARACTER_CODE_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[INVALID_CHARACTER_CODE],
}];

/// How reading bytes as UTF-8 text fails for bytes that are not UTF-8.
pub const INVALID_UTF8_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[INVALID_UTF8],
}];

/// How an array function fails for an argument other than an array.
pub const NOT_AN_ARRAY_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[NOT_AN_ARRAY_ARGUMENT],
}];
pub const ARRAY_PAIR_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[UNEQUAL_ARRAY_LENGTHS, NON_STRING_KEY],
}];

/// How OBJECT_AGG fails for a repeated key.
pub const KEY_EXISTS_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[OBJECT_KEY_EXISTS],
}];

/// How a time zone conversion fails for a name no zone has.
pub const ZONE_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[UNKNOWN_TIME_ZONE],
}];

/// DATEADD can overflow, TIME rejects calendar units and TIME_SLICE rejects a zero length.
pub const DATE_ARITHMETIC_FAILURES: &[FailureMode] = &[
    FailureMode {
        kind: ErrorKind::NumericOverflow,
        snowflake: &[NUMBER_OUT_OF_RANGE],
    },
    FailureMode {
        kind: ErrorKind::Compilation,
        snowflake: &[INVALID_SLICE_LENGTH, INVALID_TIME_COMPONENT],
    },
];

/// FORMAT_STRING_TEMPLATE checks fields at compilation and arguments at execution.
pub const TEMPLATE_FAILURES: &[FailureMode] = &[
    FailureMode {
        kind: ErrorKind::Compilation,
        snowflake: &[INVALID_FUNCTION_PARAMETER],
    },
    FailureMode {
        kind: ErrorKind::InvalidArgument,
        snowflake: &[INVALID_TEMPLATE],
    },
];

/// Numeric overflow and invalid ROUND arguments.
pub const ROUND_FAILURES: &[FailureMode] = &[
    FailureMode {
        kind: ErrorKind::NumericOverflow,
        snowflake: &[NUMBER_OUT_OF_RANGE],
    },
    FailureMode {
        kind: ErrorKind::InvalidArgument,
        snowflake: &[INVALID_ARGUMENT_VALUE],
    },
    FailureMode {
        kind: ErrorKind::Compilation,
        snowflake: &[TOO_MANY_ARGUMENTS, MISSING_SCALE],
    },
];

/// VECTOR_TRUNCATE bounds are known at compilation, array dimensions at conversion.
pub const VECTOR_FAILURES: &[FailureMode] = &[
    FailureMode {
        kind: ErrorKind::Compilation,
        snowflake: &[VECTOR_TOO_LONG],
    },
    FailureMode {
        kind: ErrorKind::VariantCast,
        snowflake: &[STRUCTURED_MISMATCH],
    },
];

/// Structured casts check every value and enforce element nullability.
pub const STRUCTURED_FAILURES: &[FailureMode] = &[
    FailureMode {
        kind: ErrorKind::Compilation,
        snowflake: &[UNTYPED_ARGUMENT],
    },
    FailureMode {
        kind: ErrorKind::VariantCast,
        snowflake: &[NULL_ELEMENT, STRUCTURED_MISMATCH],
    },
    FailureMode {
        kind: ErrorKind::NumberText,
        snowflake: &[NUMBER_NOT_RECOGNIZED],
    },
];

/// Failure codes for UUID text and paths through a VARIANT.
pub const UUID_FAILURES: &[FailureMode] = &[
    FailureMode {
        kind: ErrorKind::InvalidArgument,
        snowflake: &[INVALID_UUID],
    },
    FailureMode {
        kind: ErrorKind::VariantCast,
        snowflake: &[VARIANT_NOT_CAST],
    },
];
/// Invalid address text or a prefix length outside the address family.
pub const IP_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[INVALID_IP, INVALID_ARGUMENT_VALUE],
}];
/// Failures of casts from VARIANT to scalar types.
pub const VARIANT_CAST_FAILURES: &[FailureMode] = &[
    FailureMode {
        kind: ErrorKind::VariantCast,
        snowflake: &[VARIANT_NOT_CAST],
    },
    FailureMode {
        kind: ErrorKind::NumericOverflow,
        snowflake: &[NUMBER_OUT_OF_RANGE],
    },
    FailureMode {
        kind: ErrorKind::StringTooLong,
        snowflake: &[STRING_TOO_LONG],
    },
];
/// Invalid numeric TRY_CAST signatures fail before individual values are read.
pub const TRY_CAST_FAILURE: FailureMode = FailureMode {
    kind: ErrorKind::Compilation,
    snowflake: &[INVALID_TRY_CAST],
};
pub const CAST_TYPE_FAILURES: &[FailureMode] = &[
    TRY_CAST_FAILURE,
    FailureMode {
        kind: ErrorKind::StringTooLong,
        snowflake: &[STRING_TOO_LONG],
    },
];
/// Statement clocks reject extra precision arguments.
pub const CLOCK_ARGUMENT_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::Compilation,
    snowflake: &[TOO_MANY_ARGUMENTS, CLOCK_PRECISION],
}];
/// Invalid H3 target level or a cell outside signed integer range.
pub const H3_FAILURES: &[FailureMode] = &[
    FailureMode {
        kind: ErrorKind::InvalidArgument,
        snowflake: &[
            INVALID_H3_RESOLUTION,
            H3_LEVEL,
            H3_COORDINATES,
            H3_DISK,
            H3_LIMIT,
            H3_MIXED,
        ],
    },
    FailureMode {
        kind: ErrorKind::NumericOverflow,
        snowflake: &[NUMBER_OUT_OF_RANGE],
    },
];
/// Spatial readers reject incompatible shapes, references and indices.
pub const GEOMETRY_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::InvalidArgument,
    snowflake: &[
        INVALID_WKT,
        INVALID_WKB,
        INVALID_GEOMETRY,
        INCOMPATIBLE_SRID,
        NOT_A_LINE,
        INVALID_AZIMUTH_ARGUMENT,
        INVALID_GEOHASH_PRECISION,
        UNSUPPORTED_SRID,
        INVALID_X_ARGUMENT,
        INVALID_Y_ARGUMENT,
        POINT_INDEX_OUT_OF_RANGE,
    ],
}];
pub const STRING_LENGTH_FAILURES: &[FailureMode] = &[FailureMode {
    kind: ErrorKind::StringTooLong,
    snowflake: &[STRING_TOO_LONG],
}];
pub const PARSED_TEXT_FAILURES: &[FailureMode] = &[
    FailureMode {
        kind: ErrorKind::NumberText,
        snowflake: &[NUMBER_NOT_RECOGNIZED],
    },
    FailureMode {
        kind: ErrorKind::BooleanText,
        snowflake: &[BOOLEAN_NOT_RECOGNIZED],
    },
    FailureMode {
        kind: ErrorKind::DateText,
        snowflake: &[DATE_NOT_RECOGNIZED],
    },
    FailureMode {
        kind: ErrorKind::TimestampText,
        snowflake: &[TIMESTAMP_NOT_RECOGNIZED],
    },
    FailureMode {
        kind: ErrorKind::NumericOverflow,
        snowflake: &[NUMBER_OUT_OF_RANGE, NUMBER_TEXT_OUT_OF_RANGE],
    },
];
