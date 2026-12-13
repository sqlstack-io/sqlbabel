//! DuckDB's string functions over parts of a string, written as BigQuery computes them alike: joining, searching, trimming, slicing, padding, hashing and encoding.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::patterns::regex_literal;
use crate::duckdb::conversion::_helpers::expressions::text::{arity, text};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::duckdb::conversion::constants::{
    BASE64_ERROR, BASE64_GROUP, BASE64_MAX_PADDING, BIGQUERY_OUTPUT_LIMIT, DUCKDB_STRING_LIMIT,
    GRAPHEME_ERROR, GRAPHEME_JOINER_PATTERN, GRAPHEME_RAISE_DIVERGENCE, HAMMING_EMPTY_ERROR,
    HAMMING_LENGTH_ERROR, INT64_RAISE_DIVERGENCE, INTEGER_OVERFLOW_ERROR, JACCARD_EMPTY_ERROR,
    LEFT_FUNCTION, PARSE_FILENAME_FUNCTION, SIZE_RAISE_DIVERGENCE, SUBSTRING_HIGH,
    SUBSTRING_LENGTH_ERROR, SUBSTRING_LOW, SUBSTRING_OFFSET_ERROR, TEXT_RULE, URL_DECODE_ERROR,
    URL_DECODE_ERROR_END,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// The string function `name` of converted arguments; `None` when `name` is none of these.
pub(crate) fn string_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let converted = match name {
        "concat" => joined(name, args, site),
        "concat_ws" => separated(name, args, site),
        "contains" => strict((name, args), (2, DuckdbType::Boolean), site, |a| {
            (format!("STRPOS({}, {}) > 0", a[0].sql, a[1].sql), false)
        }),
        "starts_with" | "prefix" => strict((name, args), (2, DuckdbType::Boolean), site, |a| {
            (format!("STARTS_WITH({}, {})", a[0].sql, a[1].sql), true)
        }),
        "ends_with" | "suffix" => strict((name, args), (2, DuckdbType::Boolean), site, |a| {
            (format!("ENDS_WITH({}, {})", a[0].sql, a[1].sql), true)
        }),
        "instr" | "strpos" => strict((name, args), (2, DuckdbType::BIGINT), site, |a| {
            (format!("STRPOS({}, {})", a[0].sql, a[1].sql), true)
        }),
        "replace" => strict((name, args), (3, DuckdbType::Varchar), site, |a| {
            (
                format!("REPLACE({}, {}, {})", a[0].sql, a[1].sql, a[2].sql),
                true,
            )
        }),
        "trim" | "ltrim" | "rtrim" => trimmed(name, args, site),
        "translate" => translated(name, args, site),
        "left" | "right" => sided(name, args, site),
        "substring" | "substr" => substring(name, args, site),
        "left_grapheme" | "right_grapheme" | "substring_grapheme" | "length_grapheme"
        | "reverse" => clustered(name, args, site),
        "md5_number_upper" | "md5_number_lower" => md5_half(name, args, site),
        "split_part" => split_part(name, args, site),
        "hive_partition_component" => partition_component(name, args, site),
        "path_join" => joined_path(name, args),
        "repeat" => repeated(name, args, site),
        "lpad" | "rpad" => padded(name, args, site),
        "md5" | "sha1" | "sha256" => hashed(name, args, site),
        "to_base64" | "base64" => blob_function(name, args, DuckdbType::Varchar, |x| {
            format!("TO_BASE64({x})")
        }),
        "decode" => blob_function(name, args, DuckdbType::Varchar, |x| {
            format!("CAST({x} AS STRING)")
        }),
        "unhex" | "from_hex" => strict((name, args), (1, DuckdbType::Blob), site, |a| {
            (format!("FROM_HEX({})", a[0].sql), true)
        }),
        "encode" => strict((name, args), (1, DuckdbType::Blob), site, |a| {
            (format!("CAST({} AS BYTES)", a[0].sql), true)
        }),
        "chr" => character(name, args, site),
        "hex" | "to_hex" => hexadecimal(name, args, site),
        "from_base64" => strict((name, args), (1, DuckdbType::Blob), site, |a| {
            let x = &a[0];
            let valid = known_text(x).map(base64_text);
            let raise = format!("ERROR({})", string_literal(BASE64_ERROR));
            match valid {
                Some(true) => (format!("FROM_BASE64({})", x.sql), true),
                Some(false) => (raise, true),
                None => (
                    format!(
                        r"IF(NOT REGEXP_CONTAINS({0}, r'\A(?:[A-Za-z0-9+/]{{4}})*(?:[A-Za-z0-9+/]{{2}}==|[A-Za-z0-9+/]{{3}}=)?\z'), {raise}, FROM_BASE64({0}))",
                        x.sql
                    ),
                    true,
                ),
            }
        }),
        "regexp_escape" => strict((name, args), (1, DuckdbType::Varchar), site, |a| {
            (
                format!(
                    r"REPLACE(REGEXP_REPLACE({}, r'([^0-9A-Za-z_\x{{80}}-\x{{10FFFF}}\x00])', r'\\\1'), '\x00', r'\x00')",
                    a[0].sql
                ),
                true,
            )
        }),
        "levenshtein" | "editdist3" => strict((name, args), (2, DuckdbType::BIGINT), site, |a| {
            (
                format!(
                    "EDIT_DISTANCE(CAST({} AS BYTES), CAST({} AS BYTES))",
                    a[0].sql, a[1].sql
                ),
                true,
            )
        }),
        "hamming" | "mismatches" => strict((name, args), (2, DuckdbType::BIGINT), site, |a| {
            let (x, y) = (&a[0].sql, &a[1].sql);
            let raise = |message| format!("ERROR({})", string_literal(message));
            (
                format!(
                    "CASE WHEN BYTE_LENGTH({x}) <> BYTE_LENGTH({y}) THEN {} WHEN BYTE_LENGTH({x}) + BYTE_LENGTH({y}) = 0 THEN {} WHEN BYTE_LENGTH({x}) = BYTE_LENGTH({y}) THEN (SELECT COUNTIF(SUBSTR(CAST({x} AS BYTES), i, 1) <> SUBSTR(CAST({y} AS BYTES), i, 1)) FROM UNNEST(GENERATE_ARRAY(1, BYTE_LENGTH({x}))) AS i) END",
                    raise(HAMMING_LENGTH_ERROR),
                    raise(HAMMING_EMPTY_ERROR)
                ),
                true,
            )
        }),
        "jaccard" => strict((name, args), (2, DuckdbType::Double), site, |a| {
            let (x, y) = (&a[0].sql, &a[1].sql);
            (
                format!(
                    "CASE SIGN(LEAST(BYTE_LENGTH({x}), BYTE_LENGTH({y}))) WHEN 0 THEN ERROR({}) WHEN 1 THEN (SELECT COUNT(DISTINCT b) FROM UNNEST(TO_CODE_POINTS(CAST({x} AS BYTES))) AS b WHERE b IN UNNEST(TO_CODE_POINTS(CAST({y} AS BYTES)))) / (SELECT COUNT(DISTINCT b) FROM UNNEST(TO_CODE_POINTS(CAST({x} || {y} AS BYTES))) AS b) END",
                    string_literal(JACCARD_EMPTY_ERROR)
                ),
                true,
            )
        }),
        "url_encode" => strict((name, args), (1, DuckdbType::Varchar), site, |a| {
            let x = &a[0].sql;
            (
                format!(
                    "IF({x} = '', {x}, (SELECT STRING_AGG(IF(b IN (45, 46, 95, 126) OR b BETWEEN 48 AND 57 OR b BETWEEN 65 AND 90 OR b BETWEEN 97 AND 122, CODE_POINTS_TO_STRING([b]), '%' || UPPER(TO_HEX(CODE_POINTS_TO_BYTES([b])))), '' ORDER BY o) FROM UNNEST(TO_CODE_POINTS(CAST({x} AS BYTES))) AS b WITH OFFSET AS o))"
                ),
                true,
            )
        }),
        "url_decode" => strict((name, args), (1, DuckdbType::Varchar), site, |a| {
            let x = &a[0].sql;
            (
                format!(
                    r"WITH(b AS (SELECT STRING_AGG(IF(REGEXP_CONTAINS(t, r'\A%[0-9A-Fa-f]{{2}}\z'), FROM_HEX(SUBSTR(t, 2)), CAST(t AS BYTES)), b'' ORDER BY o) FROM UNNEST(REGEXP_EXTRACT_ALL({x}, r'%[0-9A-Fa-f]{{2}}|[^%]+|%')) AS t WITH OFFSET AS o), IF(b IS NOT NULL AND SAFE_CAST(b AS STRING) IS NULL, ERROR({} || {x} || {}), IF({x} = '', {x}, SAFE_CAST(b AS STRING))))",
                    string_literal(URL_DECODE_ERROR),
                    string_literal(URL_DECODE_ERROR_END)
                ),
                true,
            )
        }),
        "overlay" => overlaid(name, args, site),
        "parse_dirname" | "parse_dirpath" | "parse_filename" => path_part(name, args, site),
        "array_extract" => match args {
            [x, index] => subscripted(name, x.clone(), index.clone(), site),
            _ => Err(arity(name, args.len())),
        },
        "array_slice" | "list_slice" => match args {
            [x, start, end] if is_null(start) || is_null(end) => {
                text(name, x, site).map(|_| constant(Constant::Null, DuckdbType::Varchar))
            }
            [x, start, end] => sliced(
                name,
                x.clone(),
                (Some(start.clone()), Some(end.clone())),
                site,
            ),
            _ => Err(arity(name, args.len())),
        },
        _ => return None,
    };
    Some(converted)
}

/// `x || y`: text joined, NULL when either is NULL, or two BLOBs joined.
pub(crate) fn concatenated(
    left: Emitted,
    right: Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEXT_RULE);
    if left.data_type == DuckdbType::Blob || right.data_type == DuckdbType::Blob {
        return match (left.data_type, right.data_type) {
            (DuckdbType::Blob | DuckdbType::Null, DuckdbType::Blob | DuckdbType::Null)
                if is_null(&left) || is_null(&right) =>
            {
                Ok(constant(Constant::Null, DuckdbType::Blob))
            }
            (DuckdbType::Blob, DuckdbType::Blob) => Ok(computed(
                format!("{} || {}", left.operand(), right.operand()),
                DuckdbType::Blob,
                false,
            )),
            _ => Err(outside_function(
                "||",
                "no rule joins a BLOB with another type".to_owned(),
            )),
        };
    }
    let (left, right) = (text("||", &left, site)?, text("||", &right, site)?);
    match (&left.constant, &right.constant) {
        (Some(Constant::Null), _) | (_, Some(Constant::Null)) => {
            Ok(constant(Constant::Null, DuckdbType::Varchar))
        }
        (Some(Constant::Text(a)), Some(Constant::Text(b))) => Ok(constant(
            Constant::Text(format!("{a}{b}")),
            DuckdbType::Varchar,
        )),
        _ => Ok(computed(
            format!("{} || {}", left.operand(), right.operand()),
            DuckdbType::Varchar,
            false,
        )),
    }
}

/// `concat`: the non-NULL arguments' text joined, `''` when every one is NULL.
fn joined(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    if args.is_empty() {
        return Err(arity(name, 0));
    }
    let _rule = site.log.rule(TEXT_RULE);
    let parts = present(name, args, site)?;
    if let Some(known) = known_texts(&parts) {
        return Ok(constant(
            Constant::Text(known.concat()),
            DuckdbType::Varchar,
        ));
    }
    Ok(array_to_string(&parts, "''"))
}

/// `concat_ws`: the non-NULL arguments after the first joined by it; NULL when it is NULL.
fn separated(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [separator, rest @ ..] = args else {
        return Err(arity(name, 0));
    };
    if rest.is_empty() {
        return Err(arity(name, 1));
    }
    let _rule = site.log.rule(TEXT_RULE);
    let separator = text(name, separator, site)?;
    if is_null(&separator) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let parts = present(name, rest, site)?;
    if let (Some(Constant::Text(between)), Some(known)) = (&separator.constant, known_texts(&parts))
    {
        return Ok(constant(
            Constant::Text(known.join(between)),
            DuckdbType::Varchar,
        ));
    }
    Ok(array_to_string(&parts, &separator.sql))
}

/// The arguments as text, without the NULL constants `concat` skips.
fn present(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Vec<Emitted>, Refusal> {
    let mut parts = Vec::with_capacity(args.len());
    for arg in args {
        let part = text(name, arg, site)?;
        if !is_null(&part) {
            parts.push(part);
        }
    }
    Ok(parts)
}

/// Each part's text when every part is a known one.
fn known_texts(parts: &[Emitted]) -> Option<Vec<&str>> {
    parts
        .iter()
        .map(|part| match &part.constant {
            Some(Constant::Text(value)) => Some(value.as_str()),
            _ => None,
        })
        .collect()
}

/// `ARRAY_TO_STRING`, which skips NULL elements as DuckDB's `concat` does.
fn array_to_string(parts: &[Emitted], separator: &str) -> Emitted {
    let elements: Vec<&str> = parts.iter().map(|part| part.sql.as_str()).collect();
    let array = match elements.is_empty() {
        true => "ARRAY<STRING>[]".to_owned(),
        false => format!("[{}]", elements.join(", ")),
    };
    computed(
        format!("ARRAY_TO_STRING({array}, {separator})"),
        DuckdbType::Varchar,
        true,
    )
}

/// A function of `count` text arguments, as `sql` writes it; NULL when any argument is NULL.
fn strict(
    (name, args): (&str, &[Emitted]),
    (count, result): (usize, DuckdbType),
    site: Site<'_>,
    sql: impl Fn(&[Emitted]) -> (String, bool),
) -> Result<Emitted, Refusal> {
    if args.len() != count {
        return Err(arity(name, args.len()));
    }
    let _rule = site.log.rule(TEXT_RULE);
    let texts = args
        .iter()
        .map(|arg| text(name, arg, site))
        .collect::<Result<Vec<_>, _>>()?;
    if texts.iter().any(is_null) {
        return Ok(constant(Constant::Null, result));
    }
    let (sql, atomic) = sql(&texts);
    Ok(computed(sql, result, atomic))
}

/// `trim`, `ltrim` and `rtrim`: of spaces only, which BigQuery's one-argument form exceeds by stripping all whitespace.
fn trimmed(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let function = name.to_ascii_uppercase();
    match args {
        [_] => strict((name, args), (1, DuckdbType::Varchar), site, |a| {
            (format!("{function}({}, ' ')", a[0].sql), true)
        }),
        [_, _] => strict((name, args), (2, DuckdbType::Varchar), site, |a| {
            (format!("{function}({}, {})", a[0].sql, a[1].sql), true)
        }),
        _ => Err(arity(name, args.len())),
    }
}

/// `translate` of known characters: BigQuery raises on a character listed twice, where DuckDB keeps its first mapping, so only the first is written.
fn translated(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x, from, to] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let (x, from, to) = (
        text(name, x, site)?,
        text(name, from, site)?,
        text(name, to, site)?,
    );
    if [&x, &from, &to].into_iter().any(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let (Some(Constant::Text(from)), Some(Constant::Text(to))) = (&from.constant, &to.constant)
    else {
        return Err(refused_function(
            name,
            "no rule converts translate of characters known only when it runs; BigQuery raises \
             on a character listed twice"
                .to_owned(),
        ));
    };
    let targets: Vec<char> = to.chars().collect();
    let mut kept_from = String::new();
    let mut kept_to = String::new();
    for (index, character) in from.chars().enumerate() {
        if kept_from.contains(character) {
            continue;
        }
        kept_from.push(character);
        if let Some(target) = targets.get(index) {
            kept_to.push(*target);
        }
    }
    Ok(computed(
        format!(
            "TRANSLATE({}, {}, {})",
            x.sql,
            string_literal(&kept_from),
            string_literal(&kept_to)
        ),
        DuckdbType::Varchar,
        true,
    ))
}

/// `left` and `right`: a negative count keeps all but that many characters, where BigQuery raises; `left` raises past DuckDB's longest substring.
fn sided(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x, n] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, x, site)?;
    let n = integer(name, n, 64)?;
    if is_null(&x) || is_null(&n) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let function = name.to_ascii_uppercase();
    let left = name == LEFT_FUNCTION;
    let count = match known_integer(&n) {
        Some(count) if left && count > SUBSTRING_HIGH => {
            return Err(refused_function(
                name,
                format!("DuckDB's left raises for a count above {SUBSTRING_HIGH}"),
            ));
        }
        Some(count) if count >= 0 => count.to_string(),
        Some(count) if count < SUBSTRING_LOW => "0".to_owned(),
        Some(count) => format!("GREATEST(LENGTH({}) - {}, 0)", x.sql, -count),
        None => {
            let kept = match left {
                true => raising_above(&n.sql, &x, SUBSTRING_HIGH, SUBSTRING_LENGTH_ERROR),
                false => n.sql.clone(),
            };
            format!(
                "IF({0} < 0, GREATEST(LENGTH({1}) + {0}, 0), {kept})",
                n.sql, x.sql
            )
        }
    };
    Ok(computed(
        format!("{function}({}, {count})", x.sql),
        DuckdbType::Varchar,
        true,
    ))
}

/// The grapheme functions and `reverse`, which DuckDB computes over grapheme clusters: the same function over characters, where the text holds no character that may join a cluster, and a raise of the `grapheme_raise` divergence where it may. ASCII text never joins one, since DuckDB keeps a carriage return and line feed apart.
fn clustered(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some(x) = args.first() else {
        return Err(arity(name, 0));
    };
    let x = text(name, x, site)?;
    let by_character = match (name, args) {
        ("left_grapheme", _) => sided(LEFT_FUNCTION, args, site)?,
        ("right_grapheme", _) => sided("right", args, site)?,
        ("substring_grapheme", _) => substring("substring", args, site)?,
        (_, [_]) => {
            let _rule = site.log.rule(TEXT_RULE);
            let (sql, data_type) = match name {
                "length_grapheme" => (format!("LENGTH({})", x.sql), DuckdbType::BIGINT),
                _ => (format!("REVERSE({})", x.sql), DuckdbType::Varchar),
            };
            computed(sql, data_type, true)
        }
        _ => return Err(arity(name, args.len())),
    };
    if is_null(&x) || is_null(&by_character) || known_text(&x).is_some_and(str::is_ascii) {
        return Ok(by_character);
    }
    site.log.divergence(GRAPHEME_RAISE_DIVERGENCE, name);
    Ok(computed(
        format!(
            "IF(REGEXP_CONTAINS({}, {}), ERROR({}), {})",
            x.sql,
            regex_literal(GRAPHEME_JOINER_PATTERN),
            string_literal(GRAPHEME_ERROR),
            by_character.sql
        ),
        by_character.data_type,
        true,
    ))
}

/// `md5_number_upper(x)` and `md5_number_lower(x)`: the first or last 8 bytes of the MD5 digest read little-endian as a UBIGINT, which INT64 holds below 2^63; past that the SQL raises, relying on int64_raise.
fn md5_half(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = match x.data_type {
        DuckdbType::Blob => x.clone(),
        _ => text(name, x, site)?,
    };
    let data_type = DuckdbType::Unsigned { bits: 64 };
    if is_null(&x) {
        return Ok(constant(Constant::Null, data_type));
    }
    let start = match name {
        "md5_number_upper" => 1,
        _ => 9,
    };
    site.log.divergence(INT64_RAISE_DIVERGENCE, name);
    Ok(computed(
        format!(
            "WITH(b AS REVERSE(SUBSTR(MD5({}), {start}, 8)), IF(b >= b'\\x80', ERROR({}), CAST(CONCAT('0x', TO_HEX(b)) AS INT64)))",
            x.sql,
            string_literal(&format!("{INTEGER_OVERFLOW_ERROR} in {name}"))
        ),
        data_type,
        true,
    ))
}

/// `substring` and `substr`: DuckDB takes the characters of the window from the start, clipped to the string, where BigQuery moves a start before the string to its first character.
fn substring(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (x, start, length) = match args {
        [x, start] => (x, start, None),
        [x, start, length] => (x, start, Some(length)),
        _ => return Err(arity(name, args.len())),
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, x, site)?;
    let start = integer(name, start, 64)?;
    let length = length.map(|length| integer(name, length, 64)).transpose()?;
    if is_null(&x) || is_null(&start) || length.as_ref().is_some_and(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let whole = length.is_none();
    let length = match &length {
        None => SUBSTRING_HIGH,
        Some(length) => match known_integer(length) {
            Some(length) if (SUBSTRING_LOW..=SUBSTRING_HIGH).contains(&length) => length,
            _ => {
                return Err(refused_function(
                    name,
                    "no rule converts a substring length known only when it runs".to_owned(),
                ));
            }
        },
    };
    let sql = match known_integer(&start) {
        Some(start) if !(SUBSTRING_LOW..=SUBSTRING_HIGH).contains(&start) => {
            return Err(refused_function(
                name,
                format!(
                    "DuckDB's substring raises for a start outside {SUBSTRING_LOW} to {SUBSTRING_HIGH}"
                ),
            ));
        }
        Some(start) if start < 0 && length < 0 => {
            return Err(refused_function(
                name,
                "no rule converts a negative substring length from a negative start".to_owned(),
            ));
        }
        Some(start) => known_window(&x.sql, start, length, whole),
        None if length < 0 => {
            return Err(refused_function(
                name,
                "no rule converts a negative substring length from a start known only when it runs"
                    .to_owned(),
            ));
        }
        None => {
            let guarded = format!(
                "IF({0} NOT BETWEEN {SUBSTRING_LOW} AND {SUBSTRING_HIGH}{1}, ERROR({2}), {0})",
                start.sql,
                present_test(&x),
                string_literal(SUBSTRING_OFFSET_ERROR)
            );
            format!(
                "SUBSTR({0}, {guarded}, GREATEST({length} + LEAST(IF({1} < 0, LENGTH({0}) + {1}, {1} - 1), 0), 0))",
                x.sql, start.sql
            )
        }
    };
    Ok(computed(sql, DuckdbType::Varchar, true))
}

/// The window of `length` characters from the known `start`, as BigQuery's SUBSTR writes it; `whole` when DuckDB's two-argument form takes the rest of the string. A negative length takes the characters before the start, which is never negative here.
fn known_window(x: &str, start: i128, length: i128, whole: bool) -> String {
    match (start, length) {
        (0.., length) if length < 0 => {
            let first = (start + length).max(1);
            format!("SUBSTR({x}, {first}, {})", (start - first).max(0))
        }
        (1.., _) if whole => format!("SUBSTR({x}, {start})"),
        (1.., length) => format!("SUBSTR({x}, {start}, {length})"),
        (0, _) if whole => format!("SUBSTR({x}, 1)"),
        (0, length) => format!("SUBSTR({x}, 1, {})", (length - 1).max(0)),
        (SUBSTRING_LOW, _) if whole => format!("LEFT({x}, GREATEST(LENGTH({x}) - 1, 0))"),
        (_, _) if whole => format!("SUBSTR({x}, {start})"),
        (_, length) => {
            format!("SUBSTR({x}, {start}, GREATEST({length} + LEAST(LENGTH({x}) + {start}, 0), 0))")
        }
    }
}

/// `split_part` by a known separator: DuckDB gives `''` past the last part, where BigQuery's SAFE_ORDINAL gives NULL.
/// `text` percent-encoded as DuckDB's `hive_partition_component` writes a partition's name and value: each UTF-8 byte other than an ASCII letter, digit or one of `-._~` as `%` and two upper-case hex digits.
fn partition_encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            byte => format!("%{byte:02X}"),
        })
        .collect()
}

/// `hive_partition_component(name, value)` with a name known when converting: `name=value`, both percent-encoded as DuckDB writes them, a NULL value as `__HIVE_DEFAULT_PARTITION__`. A known value is written out; a VARCHAR is encoded byte by byte, and an integer, whose text needs no encoding, is cast.
fn partition_component(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [key, value] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let Some(key) = known_text(key) else {
        return Err(refused_function(
            name,
            "no rule converts hive_partition_component of a name other than known text".to_owned(),
        ));
    };
    let prefix = format!("{}=", partition_encoded(key));
    let fallback = string_literal(&format!("{prefix}__HIVE_DEFAULT_PARTITION__"));
    if is_null(value) {
        return Ok(constant(
            Constant::Text(format!("{prefix}__HIVE_DEFAULT_PARTITION__")),
            DuckdbType::Varchar,
        ));
    }
    if let Some(known) = known_text(value) {
        return Ok(constant(
            Constant::Text(format!("{prefix}{}", partition_encoded(known))),
            DuckdbType::Varchar,
        ));
    }
    let x = value.operand();
    let encoded = match value.data_type {
        DuckdbType::Varchar => {
            let (b, o) = (site.scope.fresh("b"), site.scope.fresh("o"));
            format!(
                "IFNULL((SELECT STRING_AGG(IF({b} BETWEEN 48 AND 57 OR {b} BETWEEN 65 AND 90 OR {b} BETWEEN 97 AND 122 OR {b} IN (45, 46, 95, 126), CODE_POINTS_TO_STRING([{b}]), FORMAT('%%%02X', {b})), '' ORDER BY {o}) FROM UNNEST(TO_CODE_POINTS(CAST({x} AS BYTES))) AS {b} WITH OFFSET AS {o}), '')"
            )
        }
        data_type
            if data_type.integer_range().is_some_and(|(low, high)| {
                low >= i128::from(i64::MIN) && high <= i128::from(i64::MAX)
            }) =>
        {
            format!("CAST({x} AS STRING)")
        }
        other => {
            return Err(outside_function(
                name,
                format!(
                    "no rule writes a {} partition value as DuckDB does",
                    other.name()
                ),
            ));
        }
    };
    let sql = format!(
        "IF({x} IS NULL, {fallback}, CONCAT({}, {encoded}))",
        string_literal(&prefix)
    );
    Ok(computed(sql, DuckdbType::Varchar, true))
}

/// `path_join(parts...)` of parts known when converting, each a plain name: joined by `/`, which is what DuckDB returns for them; NULL where a part is NULL. A part that is empty, `.` or `..`, or holds a separator, DuckDB normalises or rejects, so it is refused.
fn joined_path(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    if args.is_empty() {
        return Err(arity(name, 0));
    }
    if args.iter().any(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let parts: Option<Vec<&str>> = args.iter().map(known_text).collect();
    match parts {
        Some(parts)
            if parts.iter().all(|part| {
                !part.is_empty() && !matches!(*part, "." | "..") && !part.contains(['/', '\\'])
            }) =>
        {
            Ok(constant(Constant::Text(parts.join("/")), DuckdbType::Varchar))
        }
        _ => Err(refused_function(
            name,
            "no rule converts path_join of other than known names holding no separator, which DuckDB joins without normalising".to_owned(),
        )),
    }
}

fn split_part(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x, separator, index] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, x, site)?;
    let separator = text(name, separator, site)?;
    let index = integer(name, index, 64)?;
    if [&x, &separator, &index].into_iter().any(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    if !matches!(&separator.constant, Some(Constant::Text(known)) if !known.is_empty()) {
        return Err(refused_function(
            name,
            "no rule converts split_part by a separator that is empty or known only when it runs"
                .to_owned(),
        ));
    }
    let parts = format!("SPLIT({}, {})", x.sql, separator.sql);
    let empty = format!("LEFT({}, 0)", x.sql);
    let sql = match known_integer(&index) {
        Some(0) => empty,
        Some(index) if index < -i128::from(i64::MAX) => empty,
        Some(index) if index > 0 => format!("IFNULL({parts}[SAFE_ORDINAL({index})], {empty})"),
        Some(index) => format!(
            "IFNULL(ARRAY_REVERSE({parts})[SAFE_ORDINAL({})], {empty})",
            -index
        ),
        None => format!(
            "IFNULL({parts}[SAFE_ORDINAL(IF({0} < 0, ARRAY_LENGTH({parts}) + 1 + {0}, {0}))], IF({0} IS NULL, NULL, {empty}))",
            index.sql
        ),
    };
    Ok(computed(sql, DuckdbType::Varchar, true))
}

/// `repeat` of text or a BLOB: a negative count gives an empty value, where BigQuery raises.
fn repeated(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x, n] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = match x.data_type {
        DuckdbType::Blob => x.clone(),
        _ => text(name, x, site)?,
    };
    let n = integer(name, n, 64)?;
    if is_null(&x) || is_null(&n) {
        return Ok(constant(Constant::Null, x.data_type));
    }
    let count = match known_integer(&n) {
        Some(count) if count <= 0 => "0".to_owned(),
        Some(count) => {
            let size = known_bytes(&x).map(|bytes| bytes * count);
            if let Some(size) = size.filter(|size| *size > DUCKDB_STRING_LIMIT) {
                let message = format!(
                    "Out of Range Error: Cannot create a string of size: '{size}', the maximum supported string size is: '{DUCKDB_STRING_LIMIT}'"
                );
                return Ok(computed(
                    format!("ERROR({})", string_literal(&message)),
                    x.data_type,
                    true,
                ));
            }
            if size.is_none_or(|size| size > BIGQUERY_OUTPUT_LIMIT) {
                site.log.divergence(SIZE_RAISE_DIVERGENCE, name);
            }
            count.to_string()
        }
        None => {
            if known_bytes(&x) != Some(0) {
                site.log.divergence(SIZE_RAISE_DIVERGENCE, name);
            }
            format!("GREATEST({}, 0)", n.sql)
        }
    };
    Ok(computed(
        format!("REPEAT({}, {count})", x.sql),
        x.data_type,
        true,
    ))
}

/// `lpad` and `rpad` with a known pad: a negative length gives `''`, where BigQuery raises.
fn padded(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x, n, pad] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, x, site)?;
    let n = integer(name, n, 32)?;
    let pad = text(name, pad, site)?;
    if [&x, &n, &pad].into_iter().any(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let Some(Constant::Text(fill)) = &pad.constant else {
        return Err(refused_function(
            name,
            "no rule converts a pad known only when it runs; BigQuery raises on an empty one"
                .to_owned(),
        ));
    };
    if fill.is_empty() {
        return Err(refused_function(
            name,
            "no rule converts an empty pad, which BigQuery always rejects".to_owned(),
        ));
    }
    let count = match known_integer(&n) {
        Some(count) if count <= 0 => "0".to_owned(),
        Some(count) => {
            let widest = match known_text(&x) {
                Some(text) => text.chars().chain(fill.chars()).map(char::len_utf8).max(),
                None => Some(4),
            };
            if count * widest.unwrap_or(1) as i128 > BIGQUERY_OUTPUT_LIMIT {
                site.log.divergence(SIZE_RAISE_DIVERGENCE, name);
            }
            count.to_string()
        }
        None => {
            site.log.divergence(SIZE_RAISE_DIVERGENCE, name);
            format!("GREATEST({}, 0)", n.sql)
        }
    };
    Ok(computed(
        format!(
            "{}({}, {count}, {})",
            name.to_ascii_uppercase(),
            x.sql,
            pad.sql
        ),
        DuckdbType::Varchar,
        true,
    ))
}

/// Whether `text` is base64 DuckDB decodes: groups of four characters, with `=` only as the last one or two.
fn base64_text(text: &str) -> bool {
    let body = text.trim_end_matches('=');
    let padding = text.len() - body.len();
    text.len().is_multiple_of(BASE64_GROUP)
        && padding <= BASE64_MAX_PADDING
        && body
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
}

/// `hex` of text or a BLOB, its bytes in uppercase; of an integer, its 64-bit two's complement for a negative one.
fn hexadecimal(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    if is_null(x) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    if x.data_type.is_integer() {
        let x = integer(name, x, 64)?;
        if let Some(value) = known_integer(&x) {
            let digits = format!("{:X}", value as i64);
            return Ok(constant(Constant::Text(digits), DuckdbType::Varchar));
        }
        return Ok(computed(
            format!(
                "IF({0} < 0, FORMAT('%08X%08X', {0} >> 32, {0} & 0xFFFFFFFF), FORMAT('%X', {0}))",
                x.sql
            ),
            DuckdbType::Varchar,
            true,
        ));
    }
    let bytes = match x.data_type {
        DuckdbType::Blob => x.sql.clone(),
        _ => format!("CAST({} AS BYTES)", text(name, x, site)?.sql),
    };
    Ok(computed(
        format!("UPPER(TO_HEX({bytes}))"),
        DuckdbType::Varchar,
        true,
    ))
}

/// `md5`, `sha1` and `sha256` of text or a BLOB, as lowercase hexadecimal.
fn hashed(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let x = match x.data_type {
        DuckdbType::Blob => x.clone(),
        _ => text(name, x, site)?,
    };
    if is_null(&x) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    Ok(computed(
        format!("TO_HEX({}({}))", name.to_ascii_uppercase(), x.sql),
        DuckdbType::Varchar,
        true,
    ))
}

/// A function of one BLOB, as `sql` writes it; NULL of NULL.
fn blob_function(
    name: &str,
    args: &[Emitted],
    result: DuckdbType,
    sql: impl Fn(&str) -> String,
) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    match x.data_type {
        _ if is_null(x) => Ok(constant(Constant::Null, result)),
        DuckdbType::Blob => Ok(computed(sql(&x.sql), result, true)),
        other => Err(outside_function(
            name,
            format!("no rule converts {name} of a {}", other.name()),
        )),
    }
}

/// `chr`: the character of a code point; both engines raise on an invalid one.
fn character(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [n] = args else {
        return Err(arity(name, args.len()));
    };
    let _rule = site.log.rule(TEXT_RULE);
    let n = integer(name, n, 32)?;
    if is_null(&n) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let character = match known_integer(&n).map(u32::try_from) {
        Some(Ok(point)) => char::from_u32(point),
        Some(Err(_)) | None => None,
    };
    if let Some(character) = character {
        return Ok(constant(
            Constant::Text(character.to_string()),
            DuckdbType::Varchar,
        ));
    }
    Ok(computed(
        format!("CODE_POINTS_TO_STRING([{}])", n.sql),
        DuckdbType::Varchar,
        true,
    ))
}

/// `x[i]` and `array_extract` of text: the character at `i`, counted from the end when negative; `''` at 0 or past either end.
pub(crate) fn subscripted(
    name: &str,
    x: Emitted,
    index: Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, &x, site)?;
    let index = integer(name, &index, 64)?;
    if is_null(&x) || is_null(&index) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let outside = |low: i128, high: i128| low < SUBSTRING_LOW || high > SUBSTRING_HIGH;
    let sql = match known_integer(&index) {
        Some(index) if outside(index, index) => {
            format!("ERROR({})", string_literal(SUBSTRING_OFFSET_ERROR))
        }
        Some(0) => format!("LEFT({}, 0)", x.sql),
        Some(index) if index > 0 => format!("SUBSTR({}, {index}, 1)", x.sql),
        Some(index) => format!(
            "IF(LENGTH({0}) < {1}, '', SUBSTR({0}, {index}, 1))",
            x.sql, -index
        ),
        None => {
            let i = index.operand();
            let sql = format!(
                "IF({i} = 0 OR {i} < -LENGTH({0}), LEFT({0}, 0), SUBSTR({0}, {1}, 1))",
                x.sql, index.sql
            );
            match index.data_type.integer_range() {
                Some((low, high)) if !outside(low, high) => sql,
                _ => format!(
                    "IF({i} NOT BETWEEN {SUBSTRING_LOW} AND {SUBSTRING_HIGH}{}, ERROR({}), {sql})",
                    present_test(&x),
                    string_literal(SUBSTRING_OFFSET_ERROR)
                ),
            }
        }
    };
    Ok(computed(sql, DuckdbType::Varchar, true))
}

/// `x[start:end]`, `array_slice` and `list_slice` of text with known bounds: 1-based and inclusive, a negative bound counted from the end, 0 or an open start the first character, an open end the last, clipped to the string.
pub(crate) fn sliced(
    name: &str,
    x: Emitted,
    (start, end): (Option<Emitted>, Option<Emitted>),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEXT_RULE);
    let x = text(name, &x, site)?;
    let bound = |bound: Option<Emitted>| -> Result<Option<Option<i128>>, Refusal> {
        let Some(bound) = bound else {
            return Ok(Some(None));
        };
        let bound = integer(name, &bound, 64)?;
        match (is_null(&bound), known_integer(&bound)) {
            (true, _) => Ok(None),
            (false, Some(value)) => Ok(Some(Some(value))),
            (false, None) => Err(refused_function(
                name,
                "no rule converts a text slice whose bounds are known only when it runs".to_owned(),
            )),
        }
    };
    let (Some(start), Some(end)) = (bound(start)?, bound(end)?) else {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    };
    if is_null(&x) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let x = &x.sql;
    let empty = format!("LEFT({x}, 0)");
    let sql = match (start.unwrap_or(1).max(1), start.is_some_and(|a| a < 0), end) {
        (1, false, None) => x.clone(),
        (first, false, None) => format!("SUBSTR({x}, {first})"),
        (first, false, Some(last)) if last >= 0 && last < first => empty,
        (first, false, Some(last)) if last >= 0 => {
            format!("SUBSTR({x}, {first}, {})", last - first + 1)
        }
        (1, false, Some(-1)) => x.clone(),
        (first, false, Some(-1)) => format!("SUBSTR({x}, {first})"),
        (first, false, Some(last)) => format!(
            "SUBSTR(LEFT({x}, GREATEST(LENGTH({x}) - {}, 0)), {first})",
            -last - 1
        ),
        (_, true, None) => format!("SUBSTR({x}, {})", start.unwrap_or_default()),
        (_, true, Some(last)) if last < 0 && last < start.unwrap_or_default() => empty,
        (_, true, Some(-1)) => format!("RIGHT({x}, {})", -start.unwrap_or_default()),
        (_, true, Some(last)) if last < 0 => format!(
            "RIGHT(LEFT({x}, GREATEST(LENGTH({x}) - {}, 0)), {})",
            -last - 1,
            last - start.unwrap_or_default() + 1
        ),
        (_, true, Some(_)) => {
            return Err(refused_function(
                name,
                "no rule converts a text slice from a negative start to a positive end".to_owned(),
            ));
        }
    };
    Ok(computed(sql, DuckdbType::Varchar, true))
}

/// The argument as it is when it is NULL or an integer that fits the `bits`-bit parameter DuckDB casts it to; casts that may raise are left to a later rule.
pub(crate) fn integer(name: &str, x: &Emitted, bits: u32) -> Result<Emitted, Refusal> {
    let (low, high) = (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1);
    let fits = match (&x.constant, x.data_type.integer_range()) {
        (Some(Constant::Null), _) => true,
        (Some(Constant::Int(value)), _) => (low..=high).contains(value),
        (_, Some((min, max))) => low <= min && max <= high,
        (_, None) => x.data_type == DuckdbType::Null,
    };
    match fits {
        true => Ok(x.clone()),
        false => Err(outside_function(
            name,
            format!(
                "no rule converts {name} with a {} argument, which DuckDB casts to a {bits}-bit integer",
                x.data_type.name()
            ),
        )),
    }
}

/// `AND x IS NOT NULL` unless `x` is a known value, so a guard raises only where DuckDB does.
fn present_test(x: &Emitted) -> String {
    match x.constant {
        Some(_) => String::new(),
        None => format!(" AND {} IS NOT NULL", x.sql),
    }
}

/// `n`, or an ERROR with `message` where it exceeds `high` and `x` is not NULL.
fn raising_above(n: &str, x: &Emitted, high: i128, message: &str) -> String {
    format!(
        "IF({n} > {high}{}, ERROR({}), {n})",
        present_test(x),
        string_literal(message)
    )
}

pub(crate) fn is_null(x: &Emitted) -> bool {
    matches!(x.constant, Some(Constant::Null))
}

pub(crate) fn known_integer(x: &Emitted) -> Option<i128> {
    match x.constant {
        Some(Constant::Int(value)) => Some(value),
        _ => None,
    }
}

pub(crate) fn known_text(x: &Emitted) -> Option<&str> {
    match &x.constant {
        Some(Constant::Text(value)) => Some(value),
        _ => None,
    }
}

/// The byte length of a known text or BLOB.
fn known_bytes(x: &Emitted) -> Option<i128> {
    match &x.constant {
        Some(Constant::Text(value)) => Some(value.len() as i128),
        Some(Constant::Bytes(value)) => Some(value.len() as i128),
        _ => None,
    }
}

/// `overlay(x PLACING y FROM start [FOR count])` with a known start from 1 and a known count: the characters before `start`, then `y`, then those from `start + count`; a missing or negative count is `y`'s length, as DuckDB takes it.
fn overlaid(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (x, y, start, count) = match args {
        [x, y, start] => (x, y, start, None),
        [x, y, start, count] => (x, y, start, Some(count)),
        _ => return Err(arity(name, args.len())),
    };
    let _rule = site.log.rule(TEXT_RULE);
    let (x, y) = (text(name, x, site)?, text(name, y, site)?);
    let known = |n: Option<&Emitted>| n.map(|n| known_integer(n).ok_or(()));
    let (Some(Ok(start)), Ok(count)) = (known(Some(start)), known(count).transpose()) else {
        return Err(refused_function(
            name,
            "no rule converts overlay of a start or count known only when it runs".to_owned(),
        ));
    };
    if start < 1 {
        return Err(refused_function(
            name,
            "no rule converts overlay from a start below 1".to_owned(),
        ));
    }
    if is_null(&x) || is_null(&y) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let rest = match (count.filter(|count| *count >= 0), known_text(&y)) {
        (Some(count), _) => (start + count).to_string(),
        (None, Some(known)) => (start + known.chars().count() as i128).to_string(),
        (None, None) => format!("{start} + LENGTH({})", y.sql),
    };
    Ok(computed(
        format!(
            "CONCAT(LEFT({0}, {1}), {2}, SUBSTR({0}, {rest}))",
            x.sql,
            start - 1,
            y.sql
        ),
        DuckdbType::Varchar,
        true,
    ))
}

/// `parse_dirname`, `parse_dirpath` and `parse_filename` with known options: the path's first part, all before its last separator, or all after it, by DuckDB's rules for a path made of a separator alone or starting with one.
fn path_part(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEXT_RULE);
    let unknown = || {
        refused_function(
            name,
            "no rule converts a path option known only when it runs, or the system separator, which depends on the machine DuckDB runs on"
                .to_owned(),
        )
    };
    let (path, options) = args.split_first().ok_or_else(|| arity(name, 0))?;
    let filename = name == PARSE_FILENAME_FUNCTION;
    if options.len() > 1 + usize::from(filename) {
        return Err(arity(name, args.len()));
    }
    let mut trim = false;
    let mut separators = r"/\\";
    for (index, option) in options.iter().enumerate() {
        match (&option.constant, index == 0 && filename) {
            (Some(Constant::Bool(value)), true) => trim = *value,
            (Some(Constant::Null), _) => {}
            (Some(Constant::Text(separator)), _) if index + 1 == options.len() => {
                separators = match separator.to_ascii_lowercase().as_str() {
                    "system" => return Err(unknown()),
                    "forward_slash" => "/",
                    "backslash" => r"\\",
                    _ => r"/\\",
                }
            }
            _ => return Err(unknown()),
        }
    }
    let path = text(name, path, site)?;
    if is_null(&path) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let s = separators;
    let sql = match name {
        "parse_dirname" => format!(
            r"REGEXP_REPLACE({}, r'\A(?s:([{s}]).*|([^{s}]+)[{s}].*|[^{s}]*)\z', r'\1\2')",
            path.sql
        ),
        "parse_dirpath" => format!(
            r"REGEXP_REPLACE({}, r'\A(?s:([{s}])|(.*)[{s}][^{s}]*|[^{s}]*)\z', r'\1\2')",
            path.sql
        ),
        _ => {
            let file = format!(r"REGEXP_REPLACE({}, r'\A(?s:.*[{s}])', '')", path.sql);
            match trim {
                true => format!(r"REGEXP_REPLACE({file}, r'\.[^.]*\z', '')"),
                false => file,
            }
        }
    };
    Ok(computed(sql, DuckdbType::Varchar, true))
}
