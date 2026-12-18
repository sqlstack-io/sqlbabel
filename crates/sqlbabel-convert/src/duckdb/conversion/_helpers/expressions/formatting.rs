//! DuckDB's functions that write numbers and bytes as text and read bits back: printf, format, to_base, bin, unbin and the byte-size formatters, written as BigQuery computes them alike.

use std::collections::BTreeSet;
use std::iter::Peekable;
use std::num::FpCategory;
use std::str::Chars;

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::strings::{
    integer, is_null, known_integer, known_text,
};
use crate::duckdb::conversion::_helpers::expressions::text::{arity, text};
use crate::duckdb::conversion::_helpers::support::guards::{doubled, known_double};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::duckdb::conversion::constants::{
    BASE_DIGITS, BINARY_DIGIT_ERROR, BINARY_UNITS, DECIMAL_UNITS, DOUBLE_FORMAT_REASON,
    INT64_RAISE_DIVERGENCE, INTEGER_OVERFLOW_ERROR, MAX_FORMAT_WIDTH, NAN_SIGN_DIVERGENCE,
    NAN_SIGN_ERROR, TEXT_RULE, TO_BASE_LENGTH_ERROR, TO_BASE_LENGTHS, TO_BASE_NUMBER_ERROR,
    TO_BASE_RADIX_ERROR, TO_BASE_RADIXES,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

/// The partial blocks DuckDB's bar ends with, by eighths of a block.
const BAR_EIGHTHS: [&str; 8] = [
    "", "\u{258f}", "\u{258e}", "\u{258d}", "\u{258c}", "\u{258b}", "\u{258a}", "\u{2589}",
];
/// DuckDB's bar width when none is given.
pub(crate) const BAR_WIDTH: f64 = 80.0;
/// The widest bar DuckDB draws.
pub(crate) const BAR_MAX_WIDTH: f64 = 1000.0;
/// The units `parse_formatted_bytes` reads, lowercased, and the bytes each stands for.
pub(crate) const BYTE_UNITS: &[(&[&str], u64)] = &[
    (&["b", "byte", "bytes"], 1),
    (&["k", "kb", "kilobyte", "kilobytes"], 1_000),
    (&["m", "mb", "megabyte", "megabytes"], 1_000_000),
    (&["g", "gb", "gigabyte", "gigabytes"], 1_000_000_000),
    (&["t", "tb", "terabyte", "terabytes"], 1_000_000_000_000),
    (&["kib"], 1 << 10),
    (&["mib"], 1 << 20),
    (&["gib"], 1 << 30),
    (&["tib"], 1 << 40),
];

/// A function converting one call's arguments.
type Rule = fn(&str, &[Emitted], Site<'_>) -> Result<Emitted, Refusal>;

/// What a format field writes: text with `%s` or an integer with `%d`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Text,
    Integer,
    Fixed(u8),
}

/// A format string as BigQuery's FORMAT reads it, and the argument and kind each of its fields writes, in order.
pub(crate) struct Fields {
    pub(crate) spec: String,
    pub(crate) written: Vec<(usize, Kind)>,
}

/// The formatting function `name` of converted arguments; `None` when `name` is none of these.
pub(crate) fn formatting_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let rule: Rule = match name {
        "printf" => printed,
        "format" => formatted,
        "to_base" => based,
        "bin" | "to_binary" => binary,
        "unbin" | "from_binary" => unbinary,
        "format_bytes" | "formatreadablesize" | "pg_size_pretty" | "formatreadabledecimalsize" => {
            sized
        }
        "bar" => bar,
        "parse_formatted_bytes" => parsed_bytes,
        _ => return None,
    };
    let _rule = site.log.rule(TEXT_RULE);
    Some(rule(name, args, site))
}

/// `printf(format, ...)`: C's `%s` of text and `%d` of integers, with flags and widths, which BigQuery's FORMAT writes alike.
fn printed(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    written(name, args, site, |pattern, types| {
        printf_fields(pattern).filter(|fields| fields.written.len() == types.len())
    })
}

/// `format(format, ...)`: fmt's `{}` of text and integers, with alignment, signs and widths, written as BigQuery's FORMAT specifiers.
fn formatted(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    written(name, args, site, fmt_fields)
}

/// A format function of a known format string, which `fields` reads given the values' types; NULL when any value is NULL.
fn written(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
    fields: impl Fn(&str, &[DuckdbType]) -> Option<Fields>,
) -> Result<Emitted, Refusal> {
    let Some((pattern, values)) = args.split_first() else {
        return Err(arity(name, args.len()));
    };
    let pattern = text(name, pattern, site)?;
    if is_null(&pattern) || values.iter().any(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let Some(pattern) = known_text(&pattern) else {
        return Err(refused_function(
            name,
            "no rule converts a format string known only when it runs".to_owned(),
        ));
    };
    let types: Vec<DuckdbType> = values.iter().map(|value| value.data_type).collect();
    let Fields { spec, written } = fields(pattern, &types).ok_or_else(|| {
        if types.contains(&DuckdbType::Double) {
            return outside_function(name, DOUBLE_FORMAT_REASON.to_owned());
        }
        outside_function(
            name,
            "no rule converts this format string: only fields of text and integers, with flags, alignment and widths, convert".to_owned(),
        )
    })?;
    let mut arguments = vec![string_literal(&spec)];
    for (index, kind) in written {
        let value = &values[index];
        let value = match (kind, value.data_type) {
            (Kind::Text, DuckdbType::Varchar) => value.clone(),
            (Kind::Fixed(places), DuckdbType::Double) => {
                site.log.divergence(NAN_SIGN_DIVERGENCE, name);
                computed(
                    format!(
                        "IF(IS_NAN({0}), ERROR({1}), sqlbabel_fixed({0}, {places}))",
                        value.sql,
                        string_literal(NAN_SIGN_ERROR)
                    ),
                    DuckdbType::Varchar,
                    true,
                )
            }
            (Kind::Integer, data_type) if data_type.is_integer() => integer(name, value, 64)?,
            (_, data_type) => {
                return Err(outside_function(
                    name,
                    format!(
                        "no rule converts a {} where this format string's field takes another type",
                        data_type.name()
                    ),
                ));
            }
        };
        arguments.push(value.sql);
    }
    Ok(computed(
        format!("FORMAT({})", arguments.join(", ")),
        DuckdbType::Varchar,
        true,
    ))
}

/// A printf format string as BigQuery's FORMAT reads it: `%%`, and `%s` or `%d` (or `%i`) with flags and a width; `None` for any other field, and for `-` with `0` or `+` with a space, which DuckDB writes as `00042` and ` 42` where C lets `-` and `+` win.
pub(crate) fn printf_fields(pattern: &str) -> Option<Fields> {
    let mut spec = String::with_capacity(pattern.len());
    let mut written: Vec<(usize, Kind)> = Vec::new();
    let mut characters = pattern.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '%' {
            spec.push(character);
            continue;
        }
        if characters.next_if_eq(&'%').is_some() {
            spec.push_str("%%");
            continue;
        }
        let mut flags = String::new();
        while let Some(flag) = characters.next_if(|c| matches!(c, '-' | '+' | ' ' | '0')) {
            flags.push(flag);
        }
        let has = |flag| flags.contains(flag);
        if (has('-') && has('0')) || (has('+') && has(' ')) {
            return None;
        }
        let width = self::width(&mut characters)?;
        let (kind, conversion) = match characters.next()? {
            '.' if flags.is_empty() && width.is_empty() => (
                fixed(self::width(&mut characters)?, characters.next()?)?,
                's',
            ),
            's' if flags.chars().all(|flag| flag == '-') => (Kind::Text, 's'),
            'd' | 'i' => (Kind::Integer, 'd'),
            _ => return None,
        };
        spec.push_str(&format!("%{flags}{width}{conversion}"));
        written.push((written.len(), kind));
    }
    Some(Fields { spec, written })
}

/// An fmt format string as BigQuery's FORMAT reads it, given the values' types: `{{`, `}}`, and `{[index][:[<|>][sign][0][width][s|d]]}` of text or an integer; `None` for any other field.
pub(crate) fn fmt_fields(pattern: &str, types: &[DuckdbType]) -> Option<Fields> {
    let mut spec = String::with_capacity(pattern.len());
    let mut written: Vec<(usize, Kind)> = Vec::new();
    let mut numbered: Option<bool> = None;
    let mut characters = pattern.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '{' if characters.next_if_eq(&'{').is_some() => spec.push('{'),
            '}' => {
                characters.next_if_eq(&'}')?;
                spec.push('}');
            }
            '%' => spec.push_str("%%"),
            '{' => {
                let mut field = String::new();
                loop {
                    match characters.next()? {
                        '}' => break,
                        c => field.push(c),
                    }
                }
                let (index, format) = field.split_once(':').unwrap_or((&field, ""));
                let manual = !index.is_empty();
                if *numbered.get_or_insert(manual) != manual {
                    return None;
                }
                let argument = match (manual, index.parse::<usize>()) {
                    (false, _) => written.len(),
                    (true, Ok(argument)) => argument,
                    (true, Err(_)) => return None,
                };
                let (specifier, kind) = fmt_specifier(format, *types.get(argument)?)?;
                spec.push_str(&specifier);
                written.push((argument, kind));
            }
            _ => spec.push(character),
        }
    }
    let used: BTreeSet<usize> = written.iter().map(|(argument, _)| *argument).collect();
    (used.len() == types.len()).then_some(Fields { spec, written })
}

/// The BigQuery specifier of one fmt field's format of a value of `data_type`: text aligns left and integers right unless told otherwise.
fn fmt_specifier(format: &str, data_type: DuckdbType) -> Option<(String, Kind)> {
    let mut characters = format.chars().peekable();
    if data_type == DuckdbType::Double && characters.next_if_eq(&'.').is_some() {
        let kind = fixed(self::width(&mut characters)?, characters.next()?)?;
        return characters
            .next()
            .is_none()
            .then_some(("%s".to_owned(), kind));
    }
    let align = characters.next_if(|c| matches!(c, '<' | '>'));
    let sign = characters.next_if(|c| matches!(c, '+' | '-' | ' '));
    let zero = characters.next_if_eq(&'0').is_some();
    let width = self::width(&mut characters)?;
    let conversion = characters.next();
    if characters.next().is_some() {
        return None;
    }
    match (data_type, conversion) {
        (DuckdbType::Varchar, None | Some('s')) if sign.is_none() && !zero => {
            let left = align != Some('>') && !width.is_empty();
            let flag = if left { "-" } else { "" };
            Some((format!("%{flag}{width}s"), Kind::Text))
        }
        (data_type, None | Some('d')) if data_type.is_integer() && !(zero && align.is_some()) => {
            let mut flags = String::new();
            if align == Some('<') {
                flags.push('-');
            }
            if let Some(sign @ ('+' | ' ')) = sign {
                flags.push(sign);
            }
            if zero {
                flags.push('0');
            }
            Some((format!("%{flags}{width}d"), Kind::Integer))
        }
        _ => None,
    }
}

/// The precision and trailing `f` of an unpadded fixed-point field.
fn fixed(digits: String, suffix: char) -> Option<Kind> {
    let Ok(places) = digits.parse::<u8>() else {
        return None;
    };
    (suffix == 'f').then_some(Kind::Fixed(places))
}

/// The digits of a field's width, empty when it has none; `None` past [`MAX_FORMAT_WIDTH`].
fn width(characters: &mut Peekable<Chars<'_>>) -> Option<String> {
    let mut digits = String::new();
    while let Some(digit) = characters.next_if(char::is_ascii_digit) {
        digits.push(digit);
    }
    match digits.is_empty() || digits.parse::<usize>().is_ok_and(|w| w <= MAX_FORMAT_WIDTH) {
        true => Some(digits),
        false => None,
    }
}

/// `to_base(number, radix[, min_length])`: the number's digits in the radix, upper case, left-padded with zeros; DuckDB returns NULL for a NULL argument before it raises on a negative number, a radix outside 2 to 36 or a length outside 0 to 64.
fn based(name: &str, args: &[Emitted], _site: Site<'_>) -> Result<Emitted, Refusal> {
    let (x, radix, length) = match args {
        [x, radix] => (x, radix, None),
        [x, radix, length] => (x, radix, Some(length)),
        _ => return Err(arity(name, args.len())),
    };
    let x = integer(name, x, 64)?;
    let radix = integer(name, radix, 32)?;
    let length = length.map(|length| integer(name, length, 32)).transpose()?;
    if is_null(&x) || is_null(&radix) || length.as_ref().is_some_and(is_null) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let unknown: Vec<String> = [Some(&x), Some(&radix), length.as_ref()]
        .into_iter()
        .flatten()
        .filter(|value| value.constant.is_none())
        .map(Emitted::operand)
        .collect();
    let mut checks: Vec<String> = Vec::new();
    let mut checked: Vec<String> = Vec::new();
    let ranged = [
        (Some(&x), (0, i128::from(i64::MAX)), TO_BASE_NUMBER_ERROR),
        (Some(&radix), TO_BASE_RADIXES, TO_BASE_RADIX_ERROR),
        (length.as_ref(), TO_BASE_LENGTHS, TO_BASE_LENGTH_ERROR),
    ];
    for (value, (low, high), error) in ranged {
        let Some(value) = value else { continue };
        match known_integer(value) {
            Some(known)
                if !(low..=high).contains(&known) && checks.is_empty() && unknown.is_empty() =>
            {
                return Ok(computed(
                    format!("ERROR({})", string_literal(error)),
                    DuckdbType::Varchar,
                    true,
                ));
            }
            Some(known) if !(low..=high).contains(&known) => {
                checks.push(format!("ELSE ERROR({})", string_literal(error)));
                break;
            }
            Some(_) => {}
            None if error == TO_BASE_NUMBER_ERROR => {
                checked.push(value.operand());
                checks.push(format!(
                    "WHEN {} < 0 THEN ERROR({})",
                    value.operand(),
                    string_literal(error)
                ));
            }
            None => {
                checked.push(value.operand());
                checks.push(format!(
                    "WHEN {} NOT BETWEEN {low} AND {high} THEN ERROR({})",
                    value.operand(),
                    string_literal(error)
                ));
            }
        }
    }
    let minimum = length.as_ref().map_or(Some(0), known_integer);
    if let (Some(value), Some(base), Some(minimum)) =
        (known_integer(&x), known_integer(&radix), minimum)
    {
        let digits = in_base(value, base);
        let padded = format!(
            "{digits:0>width$}",
            width = usize::try_from(minimum).unwrap_or(0)
        );
        return Ok(constant(Constant::Text(padded), DuckdbType::Varchar));
    }
    let conversion = match known_integer(&radix) {
        Some(8) => Some('o'),
        Some(10) => Some('d'),
        Some(16) => Some('X'),
        _ => None,
    };
    let digits = match (conversion, minimum) {
        (Some(conversion), Some(0)) => format!("FORMAT('%{conversion}', {})", x.sql),
        (Some(conversion), Some(minimum)) => {
            format!("FORMAT('%0{minimum}{conversion}', {})", x.sql)
        }
        _ => {
            let digits = match known_integer(&radix) {
                Some(2) => bits(&x.operand()),
                _ => radix_digits(&x.operand(), &radix.operand()),
            };
            match &length {
                None => digits,
                Some(_) if minimum == Some(0) => digits,
                Some(length) => format!(
                    "(SELECT LPAD(a.d, GREATEST(a.n, LENGTH(a.d)), '0') FROM UNNEST([STRUCT({digits} AS d, {} AS n)]) AS a)",
                    length.sql
                ),
            }
        }
    };
    let raises_always = checks.last().is_some_and(|last| last.starts_with("ELSE"));
    let raises_elsewhere =
        |operand: &String| raises_always || checked.iter().any(|other| other != operand);
    let nulls: Vec<String> = unknown
        .iter()
        .filter(|operand| raises_elsewhere(operand))
        .map(|operand| format!("{operand} IS NULL"))
        .collect();
    if !nulls.is_empty() {
        let null = match raises_always {
            true => "CAST(NULL AS STRING)",
            false => "NULL",
        };
        checks.insert(0, format!("WHEN {} THEN {null}", nulls.join(" OR ")));
    }
    let sql = match checks.last() {
        None => digits,
        Some(last) if last.starts_with("ELSE") => format!("CASE {} END", checks.join(" ")),
        Some(_) => format!("CASE {} ELSE {digits} END", checks.join(" ")),
    };
    Ok(computed(sql, DuckdbType::Varchar, true))
}

/// The digits of a non-negative integer `x` in the radix `radix`, as BigQuery computes them from exact powers of the radix.
fn radix_digits(x: &str, radix: &str) -> String {
    format!(
        "(SELECT STRING_AGG(SUBSTR('{BASE_DIGITS}', CAST(MOD(DIV(a.x, p), a.r) AS INT64) + 1, 1), '' ORDER BY e DESC) \
         FROM UNNEST([STRUCT({x} AS x, {radix} AS r)]) AS a, UNNEST(GENERATE_ARRAY(0, 63)) AS e, \
         UNNEST([SAFE.POW(CAST(a.r AS BIGNUMERIC), e)]) AS p WHERE e = 0 OR p <= a.x)"
    )
}

/// The bits of the 64-bit integer `x` without leading zeros, a negative one in two's complement, as BigQuery's logical shift reads them.
fn bits(x: &str) -> String {
    format!(
        "(SELECT STRING_AGG(CAST((a >> e) & 1 AS STRING), '' ORDER BY e DESC) FROM UNNEST([{x}]) AS a, UNNEST(GENERATE_ARRAY(0, 63)) AS e WHERE e = 0 OR a >> e != 0)"
    )
}

/// The digits of a non-negative `value` in `radix`, upper case.
fn in_base(value: i128, radix: i128) -> String {
    let digits = BASE_DIGITS.as_bytes();
    let (mut value, mut written) = (value, Vec::new());
    loop {
        written.push(digits[usize::try_from(value % radix).unwrap_or(0)]);
        value /= radix;
        if value == 0 {
            break;
        }
    }
    written
        .iter()
        .rev()
        .map(|digit| char::from(*digit))
        .collect()
}

/// `bin(x)`: an integer's bits, a negative one's in 64-bit two's complement, or the bits of a text's UTF-8 bytes.
fn binary(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    if is_null(x) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    if x.data_type == DuckdbType::Hugeint {
        return Err(outside_function(
            name,
            "no rule converts bin of a HUGEINT, whose bits DuckDB writes in 128-bit two's complement".to_owned(),
        ));
    }
    if x.data_type.is_integer() {
        let x = integer(name, x, 64)?;
        if let Some(value) = known_integer(&x) {
            let bits = format!(
                "{:b}",
                i64::try_from(value).unwrap_or_default().cast_unsigned()
            );
            return Ok(constant(Constant::Text(bits), DuckdbType::Varchar));
        }
        return Ok(computed(bits(&x.operand()), DuckdbType::Varchar, true));
    }
    let x = text(name, x, site)?;
    if let Some(value) = known_text(&x) {
        let bits: String = value.bytes().map(|byte| format!("{byte:08b}")).collect();
        return Ok(constant(Constant::Text(bits), DuckdbType::Varchar));
    }
    Ok(computed(
        format!(
            "IFNULL((SELECT STRING_AGG(CAST((b >> k) & 1 AS STRING), '' ORDER BY o, k DESC) \
             FROM UNNEST(TO_CODE_POINTS(CAST({0} AS BYTES))) AS b WITH OFFSET AS o, UNNEST(GENERATE_ARRAY(0, 7)) AS k), LEFT({0}, 0))",
            x.sql
        ),
        DuckdbType::Varchar,
        true,
    ))
}

/// `unbin(text)`: the bytes a text of 0s and 1s writes, left-padded to whole bytes; DuckDB raises on any other character.
fn unbinary(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let x = text(name, x, site)?;
    if is_null(&x) {
        return Ok(constant(Constant::Null, DuckdbType::Blob));
    }
    let raise = format!("ERROR({})", string_literal(BINARY_DIGIT_ERROR));
    if let Some(value) = known_text(&x) {
        return Ok(match unbinned(value) {
            Some(bytes) => constant(Constant::Bytes(bytes), DuckdbType::Blob),
            None => computed(raise, DuckdbType::Blob, true),
        });
    }
    Ok(computed(
        format!(
            "(SELECT CASE WHEN REGEXP_CONTAINS(s, r'\\A[01]*\\z') THEN CODE_POINTS_TO_BYTES(ARRAY(\
             SELECT SUM(IF(c = '1', 1, 0) << MOD(LENGTH(s) - 1 - o, 8)) FROM UNNEST(SPLIT(s, '')) AS c WITH OFFSET AS o \
             WHERE c != '' GROUP BY DIV(LENGTH(s) - 1 - o, 8) ORDER BY DIV(LENGTH(s) - 1 - o, 8) DESC)) \
             WHEN s IS NOT NULL THEN {raise} END FROM UNNEST([{}]) AS s)",
            x.sql
        ),
        DuckdbType::Blob,
        true,
    ))
}

/// The bytes a known text of 0s and 1s writes, its first byte taking the bits left over; `None` for any other character.
fn unbinned(text: &str) -> Option<Vec<u8>> {
    let bits: Vec<u8> = text
        .chars()
        .map(|bit| match bit {
            '0' => Some(0),
            '1' => Some(1),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let first = bits.len() % 8;
    let (head, rest) = bits.split_at(first);
    let byte = |bits: &[u8]| bits.iter().fold(0u8, |byte, bit| (byte << 1) | bit);
    let mut bytes: Vec<u8> = Vec::with_capacity(bits.len() / 8 + 1);
    if !head.is_empty() {
        bytes.push(byte(head));
    }
    bytes.extend(rest.chunks(8).map(byte));
    Some(bytes)
}

/// `format_bytes(n)` and its aliases in units of 1024, and `formatReadableDecimalSize(n)` in units of 1000: whole bytes below one unit, else the largest unit with one truncated decimal.
fn sized(name: &str, args: &[Emitted], _site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let (base, units) = match name {
        "formatreadabledecimalsize" => DECIMAL_UNITS,
        _ => BINARY_UNITS,
    };
    let x = integer(name, x, 64)?;
    if is_null(&x) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    if let Some(value) = known_integer(&x) {
        return Ok(constant(
            Constant::Text(byte_size(value, (base, units))),
            DuckdbType::Varchar,
        ));
    }
    let rows: Vec<String> = (1u32..)
        .zip(units)
        .map(|(power, unit)| match power {
            1 => format!("STRUCT({} AS p, '{unit}' AS u)", base.pow(power)),
            _ => format!("({}, '{unit}')", base.pow(power)),
        })
        .collect();
    Ok(computed(
        format!(
            "(SELECT CONCAT(IF(a < 0, '-', ''), IFNULL((SELECT FORMAT('%d.%d %s', CAST(DIV(ABS(a), p) AS INT64), \
             CAST(DIV(MOD(DIV(ABS(a), DIV(p, {base})), {base}) * 10, {base}) AS INT64), u) FROM UNNEST([{}]) \
             WHERE ABS(a) >= p ORDER BY p DESC LIMIT 1), CONCAT(CAST(ABS(a) AS STRING), IF(ABS(a) = 1, ' byte', ' bytes')))) \
             FROM UNNEST([CAST({} AS NUMERIC)]) AS a)",
            rows.join(", "),
            x.sql
        ),
        DuckdbType::Varchar,
        true,
    ))
}

/// A known byte count as DuckDB writes it in `units`, each `base` times the one before.
fn byte_size(value: i128, (base, units): (i128, &[&str])) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let magnitude = value.unsigned_abs();
    let base = base.unsigned_abs();
    for (power, unit) in (1u32..).zip(units).collect::<Vec<_>>().into_iter().rev() {
        let unit_size = base.pow(power);
        if magnitude >= unit_size {
            let tenths = magnitude / (unit_size / base) % base * 10 / base;
            return format!("{sign}{}.{tenths} {unit}", magnitude / unit_size);
        }
    }
    let noun = if magnitude == 1 { "byte" } else { "bytes" };
    format!("{sign}{magnitude} {noun}")
}

/// Render a known value with a validated width and finite span.
pub(crate) fn bar_text(value: f64, min: f64, max: f64, width: f64) -> String {
    let drawn = match value.is_nan() || value <= min {
        true => 0.0,
        false if value >= max => width,
        false => width * (value - min) / (max - min),
    };
    let eighths = (drawn * 8.0) as i64;
    let used = eighths / 8 + i64::from(eighths % 8 > 0);
    format!(
        "{}{}{}",
        "\u{2588}".repeat((eighths / 8) as usize),
        BAR_EIGHTHS[(eighths % 8) as usize],
        " ".repeat((width as i64 - used).max(0) as usize)
    )
}

/// `bar(x, min, max [, width])` with known bounds and width: full blocks for each whole unit of `width * (x - min) / (max - min)`, a partial block for its eighths, and spaces to `width`; none for NaN or at most `min`, all at least `max`.
fn bar(name: &str, args: &[Emitted], _site: Site<'_>) -> Result<Emitted, Refusal> {
    let (x, min, max, width) = match args {
        [x, min, max] => (x, min, max, None),
        [x, min, max, width] => (x, min, max, Some(width)),
        _ => return Err(arity(name, args.len())),
    };
    let known = |value: &Emitted| -> Result<Option<f64>, Refusal> {
        Ok(known_double(&doubled(name, value)?))
    };
    let width = match width {
        Some(width) => known(width)?,
        None => Some(BAR_WIDTH),
    };
    let (Some(min), Some(max), Some(width)) = (known(min)?, known(max)?, width) else {
        return Err(refused_function(
            name,
            "no rule converts bar of bounds or a width known only when it runs".to_owned(),
        ));
    };
    let range = max - min;
    if !(1.0..=BAR_MAX_WIDTH).contains(&width) || !range.is_finite() || !(width * range).is_finite()
    {
        return Err(refused_function(
            name,
            "no rule converts bar of a width outside 1 to 1000 or bounds whose span or scaled span overflows".to_owned(),
        ));
    }
    let whole = width as i64;
    if is_null(x) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    if let Some(value) = known(x)? {
        let text = bar_text(value, min, max, width);
        return Ok(constant(Constant::Text(text), DuckdbType::Varchar));
    }
    let x = doubled(name, x)?;
    let above = match min.classify() == FpCategory::Zero {
        true => x.sql.clone(),
        false => format!("({} - {min:?})", x.sql),
    };
    let eighths: Vec<String> = BAR_EIGHTHS
        .iter()
        .map(|block| string_literal(block))
        .collect();
    Ok(computed(
        format!(
            "WITH(n AS CAST(TRUNC(8 * IF(IS_NAN({0}) OR {0} <= {min:?}, 0, IF({0} >= {max:?}, {width:?}, {width:?} * {3} / {range:?}))) AS INT64), CONCAT(REPEAT({1}, DIV(n, 8)), [{2}][OFFSET(MOD(n, 8))], REPEAT(' ', GREATEST({whole} - DIV(n, 8) - SIGN(MOD(n, 8)), 0))))",
            x.sql,
            string_literal("\u{2588}"),
            eighths.join(", "),
            above
        ),
        DuckdbType::Varchar,
        true,
    ))
}

/// `parse_formatted_bytes(text)`: DuckDB's memory-size reading, a number of digits, points, `e` and `-` then a unit, the product truncated; raising as DuckDB raises, and where the bytes pass INT64.
fn parsed_bytes(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [x] = args else {
        return Err(arity(name, args.len()));
    };
    let x = text(name, x, site)?;
    if is_null(&x) {
        return Ok(constant(Constant::Null, DuckdbType::Unsigned { bits: 64 }));
    }
    site.log.divergence(INT64_RAISE_DIVERGENCE, name);
    let space = r"[ \t\n\v\f\r]";
    let units: Vec<String> = BYTE_UNITS
        .iter()
        .map(|(names, bytes)| format!("WHEN u IN ({}) THEN {bytes}", quoted_units(names)))
        .collect();
    Ok(computed(
        format!(
            "WITH(n AS REGEXP_EXTRACT({0}, r'\\A{space}*([0-9.eE-]*)'), u AS LOWER(REGEXP_EXTRACT({0}, r'\\A{space}*[0-9.eE-]*{space}*([^ \\t\\n\\v\\f\\r]*)')), v AS SAFE_CAST(n AS FLOAT64), m AS CASE {1} END, CASE WHEN n IS NULL THEN NULL WHEN n = '' THEN ERROR({2}) WHEN v IS NULL THEN ERROR({3} || n || '\\'') WHEN v < 0 THEN ERROR({4}) WHEN m IS NULL THEN ERROR({5} || u || {6}) WHEN m * v >= 9.223372036854775808e18 THEN ERROR({7}) ELSE CAST(TRUNC(m * v) AS INT64) END)",
            x.sql,
            units.join(" "),
            string_literal("Invalid Input Error: Memory must have a number (e.g. 1GB)"),
            string_literal("Invalid Input Error: Invalid memory limit: '"),
            string_literal("Invalid Input Error: Memory cannot be negative"),
            string_literal("Invalid Input Error: Unknown unit for memory: '"),
            string_literal(
                "' (expected: KB, MB, GB, TB for 1000^i units or KiB, MiB, GiB, TiB for 1024^i units)"
            ),
            string_literal(&format!(
                "{INTEGER_OVERFLOW_ERROR}: parse_formatted_bytes returns more bytes than BigQuery's INT64 holds"
            )),
        ),
        DuckdbType::Unsigned { bits: 64 },
        true,
    ))
}

/// Byte unit names as BigQuery string literals, separated by commas.
fn quoted_units(names: &[&str]) -> String {
    let quoted: Vec<String> = names.iter().map(|unit| string_literal(unit)).collect();
    quoted.join(", ")
}
