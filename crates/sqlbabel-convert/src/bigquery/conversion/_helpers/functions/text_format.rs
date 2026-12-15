//! `FORMAT` of a pattern known when converting: one DuckDB `printf`, whose `%d`, `%i` and `%s` write as BigQuery's do once their flags read as C's, and into which `%x`, `%X`, `%o`, `%t` and `%T` pass text written as BigQuery writes it.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::support::bigquery_options;
use crate::bigquery::conversion::_helpers::support::guards::{guarded, quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::outside_function;
use crate::bigquery::conversion::constants::{
    FLOAT_FORMAT, FORMAT_CHARACTER_PARAMETER, FORMAT_FLOAT_REASON, FORMAT_INTEGER_CONVERSION,
    FORMAT_NEGATIVE_ERROR, FORMAT_PATTERN_ERROR, FORMAT_STRING_CONVERSION, FORMAT_TEXT_PARAMETER,
    FORMAT_TEXT_RUN, FORMAT_TOO_FEW_ERROR, FORMAT_TOO_MANY_ERROR, POSITION_PARAMETER, ZERO_FLAG,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

use BigqueryType::{Bool, Int64, Null, String as Text};

/// The function this module converts.
const FORMAT: &str = "FORMAT";

/// One conversion of a pattern: `%`, its flags, width and precision, and its character.
struct Conversion {
    flags: String,
    width: Option<usize>,
    precision: Option<usize>,
    character: char,
}

/// A pattern's parts in order: text written as it stands, or a conversion of the next argument.
enum Part {
    Text(String),
    Conversion(Conversion),
}

/// What one conversion writes: text known when converting, or a `printf` conversion and its argument.
enum Written {
    Text(String),
    Passed(String, String),
}

/// `FORMAT(pattern, values...)` where the pattern is known when converting; NULL where a value other than one `%t` or `%T` writes is NULL.
pub(crate) fn text_format(values: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some((pattern, arguments)) = values.split_first() else {
        return Err(refused("FORMAT without a pattern, which BigQuery rejects"));
    };
    let pattern = match &pattern.constant {
        Some(Constant::Null) => return Ok(null_of(Text)),
        Some(Constant::Text(pattern)) => pattern,
        _ => return run_time_format(&pattern.sql, arguments),
    };
    let parts = parsed(pattern)?;
    let conversions = parts
        .iter()
        .filter(|part| matches!(part, Part::Conversion(_)))
        .count();
    if conversions != arguments.len() {
        return Err(refused(&format!(
            "a pattern of {conversions} conversions with {} arguments, which BigQuery rejects",
            arguments.len()
        )));
    }
    let mut written = String::new();
    let mut passed: Vec<String> = Vec::new();
    let conversions = parts.iter().filter_map(|part| match part {
        Part::Conversion(conversion) => Some(conversion),
        Part::Text(_) => None,
    });
    let mut values = conversions.zip(arguments);
    for part in &parts {
        match part {
            Part::Text(text) => written.push_str(&text.replace('%', "%%")),
            Part::Conversion(_) => {
                let Some((conversion, value)) = values.next() else {
                    break;
                };
                match converted(conversion, value, site)? {
                    Some(Written::Text(text)) => written.push_str(&text.replace('%', "%%")),
                    Some(Written::Passed(spec, sql)) => {
                        written.push_str(&spec);
                        passed.push(sql);
                    }
                    None => return Ok(null_of(Text)),
                }
            }
        }
    }
    match passed.is_empty() {
        true => Ok(typed(quoted_text(&written.replace("%%", "%")), Text)),
        false => Ok(typed(
            format!("printf({}, {})", quoted_text(&written), passed.join(", ")),
            Text,
        )),
    }
}

/// `FORMAT` of a pattern known only as the query runs: BigQuery's count of conversions checked against the arguments, then DuckDB's `printf` where every conversion is one it writes as BigQuery does, a short signed `%d` or `%i`, a non-negative `%x`, `%X` or `%o`, or a `%s` with width and precision; any other pattern raises.
fn run_time_format(pattern: &str, arguments: &[Emitted]) -> Result<Emitted, Refusal> {
    let mut regex = String::from(FORMAT_TEXT_RUN);
    for argument in arguments {
        let conversion = match argument.data_type {
            Int64 => FORMAT_INTEGER_CONVERSION,
            Text => FORMAT_STRING_CONVERSION,
            other => {
                return Err(refused(&format!(
                    "{} in a pattern known only as the query runs",
                    other.name()
                )));
            }
        };
        regex.push_str(conversion);
        regex.push_str(FORMAT_TEXT_RUN);
    }
    let regex = quoted_text(&format!("^{regex}$"));
    let count = format!(
        "len(regexp_extract_all(regexp_replace({pattern}, '%[-+ #0-9.]*%', '', 'g'), '%'))"
    );
    let counted = |comparison: &str| {
        Some(vec![format!(
            "NOT contains({pattern}, '*') AND {count} {comparison} {}",
            arguments.len()
        )])
    };
    let mut checks = vec![
        (counted(">"), FORMAT_TOO_FEW_ERROR),
        (counted("<"), FORMAT_TOO_MANY_ERROR),
        (
            Some(vec![format!("NOT regexp_full_match({pattern}, {regex})")]),
            FORMAT_PATTERN_ERROR,
        ),
    ];
    for (index, argument) in arguments.iter().enumerate() {
        let non_negative = matches!(argument.constant, Some(Constant::Int(value)) if value >= 0);
        if argument.data_type == Int64 && !non_negative {
            checks.push((
                Some(vec![format!(
                    "{} < 0 AND regexp_matches(regexp_extract({pattern}, {regex}, {}), '[xXo]$')",
                    argument.sql,
                    index + 1
                )]),
                FORMAT_NEGATIVE_ERROR,
            ));
        }
    }
    let mut passed = vec![pattern.to_owned()];
    passed.extend(arguments.iter().map(|argument| argument.sql.clone()));
    Ok(guarded(
        checks,
        format!("printf({})", passed.join(", ")),
        Text,
        false,
    ))
}

/// The refusal of a FORMAT call for `reason`.
fn refused(reason: &str) -> Refusal {
    outside_function(FORMAT, format!("no rule converts FORMAT of {reason}"))
}

/// The parts of `pattern`, refused where it holds a conversion this module does not write.
fn parsed(pattern: &str) -> Result<Vec<Part>, Refusal> {
    let mut parts: Vec<Part> = Vec::new();
    let mut text = String::new();
    let mut characters = pattern.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '%' {
            text.push(character);
            continue;
        }
        if characters.peek() == Some(&'%') {
            characters.next();
            text.push('%');
            continue;
        }
        let mut flags = String::new();
        while let Some(flag) = characters.next_if(|flag| "-+ #0'".contains(*flag)) {
            flags.push(flag);
        }
        let width = digits(&mut characters);
        let precision = characters
            .next_if_eq(&'.')
            .map(|_| digits(&mut characters).unwrap_or(0));
        let Some(character) = characters.next() else {
            return Err(refused("a pattern ending in %"));
        };
        if !text.is_empty() {
            parts.push(Part::Text(std::mem::take(&mut text)));
        }
        parts.push(Part::Conversion(Conversion {
            flags,
            width,
            precision,
            character,
        }));
    }
    if !text.is_empty() {
        parts.push(Part::Text(text));
    }
    Ok(parts)
}

/// The decimal number at the front of `characters`, if any.
fn digits(characters: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<usize> {
    let mut number: Option<usize> = None;
    while let Some(digit) = characters.next_if(char::is_ascii_digit) {
        let value = digit.to_digit(10).map_or(0, |value| value as usize);
        number = Some(number.unwrap_or(0).saturating_mul(10).saturating_add(value));
    }
    number
}

/// What `conversion` writes of `value`; `None` where BigQuery's result is NULL.
fn converted(
    conversion: &Conversion,
    value: &Emitted,
    site: Site<'_>,
) -> Result<Option<Written>, Refusal> {
    let Conversion {
        flags,
        width,
        precision,
        character,
    } = conversion;
    if flags.contains('\'') {
        return Err(refused("the ' flag, which groups digits"));
    }
    let null = value.constant == Some(Constant::Null);
    let width_text = width.map(|width| width.to_string()).unwrap_or_default();
    let left = if flags.contains('-') { "-" } else { "" };
    match (character, value.data_type) {
        ('f' | 'F' | 'e' | 'E' | 'g' | 'G', BigqueryType::Float64)
            if bigquery_options::current().float_format =>
        {
            site.log.divergence(FLOAT_FORMAT, "fn:FORMAT");
            Ok(Some(Written::Passed(
                format!(
                    "%{flags}{width_text}{}{character}",
                    precision_text(*precision)
                ),
                value.sql.clone(),
            )))
        }
        ('f' | 'F' | 'e' | 'E' | 'g' | 'G', _) => Err(refused(FORMAT_FLOAT_REASON)),
        ('d' | 'i' | 'x' | 'X' | 'o' | 's', Null) => Ok(None),
        ('d' | 'i' | 'x' | 'X' | 'o' | 's', _) if null => Ok(None),
        ('d' | 'i', Int64) if !flags.contains('#') => Ok(Some(Written::Passed(
            format!(
                "%{}{width_text}{}d",
                c_flags(flags, *precision, "-+ 0"),
                precision_text(*precision)
            ),
            value.sql.clone(),
        ))),
        ('x' | 'X' | 'o', Int64) => Ok(Some(Written::Passed(
            "%s".to_owned(),
            unsigned(conversion, value),
        ))),
        ('s', Text)
            if width.is_none()
                && precision.is_none()
                && let Some(constant) = &value.constant =>
        {
            Ok(Some(Written::Text(constant_text(constant, 't')?)))
        }
        ('s', Text) if !flags.contains('#') => Ok(Some(Written::Passed(
            format!("%{left}{width_text}{}s", precision_text(*precision)),
            value.sql.clone(),
        ))),
        ('t' | 'T', Text | Int64 | Bool | Null)
            if precision.is_none() && flags.chars().all(|flag| flag == '-') =>
        {
            let text = match &value.constant {
                Some(constant) if width.is_none() => {
                    return Ok(Some(Written::Text(constant_text(constant, *character)?)));
                }
                Some(constant) => quoted_text(&constant_text(constant, *character)?),
                None => format!(
                    "coalesce({}, 'NULL')",
                    match (character, value.data_type) {
                        ('T', Text) => literal_sql(&value.sql),
                        (_, Text) => value.sql.clone(),
                        _ => format!("CAST({} AS VARCHAR)", value.sql),
                    }
                ),
            };
            Ok(Some(Written::Passed(format!("%{left}{width_text}s"), text)))
        }
        _ => Err(refused(&format!(
            "%{character} of {} with flags '{flags}'{}",
            value.data_type.name(),
            precision.map_or(String::new(), |precision| format!(
                " and precision {precision}"
            ))
        ))),
    }
}

/// The flags of `flags` among `kept`, as C reads them: `-` overrides `0`, as does a precision, and `+` overrides a space.
fn c_flags(flags: &str, precision: Option<usize>, kept: &str) -> String {
    kept.chars()
        .filter(|flag| flags.contains(*flag))
        .filter(|flag| match flag {
            '0' => !flags.contains('-') && precision.is_none(),
            ' ' => !flags.contains('+'),
            _ => true,
        })
        .collect()
}

/// `.precision`, or nothing.
fn precision_text(precision: Option<usize>) -> String {
    precision.map_or(String::new(), |precision| format!(".{precision}"))
}

/// `%x`, `%X` or `%o` of an INT64 as BigQuery writes it: a sign, from `+` or a space for a non-negative value, then the magnitude's digits, padded as C pads a signed number.
fn unsigned(conversion: &Conversion, value: &Emitted) -> String {
    let positive_sign = match (
        conversion.flags.contains('+'),
        conversion.flags.contains(' '),
    ) {
        (true, _) => "+",
        (false, true) => " ",
        _ => "",
    };
    match &value.constant {
        Some(Constant::Int(number)) if *number < 0 => {
            signed_digits(conversion, "-", &i128::from(*number).abs().to_string())
        }
        Some(_) => signed_digits(conversion, positive_sign, &value.sql),
        None => format!(
            "(CASE WHEN {0} < 0 THEN {1} ELSE {2} END)",
            value.sql,
            signed_digits(conversion, "-", &format!("-CAST({} AS HUGEINT)", value.sql)),
            signed_digits(conversion, positive_sign, &value.sql)
        ),
    }
}

/// `sign` and the digits of the non-negative `magnitude` under `conversion`'s width, precision and flags.
fn signed_digits(conversion: &Conversion, sign: &str, magnitude: &str) -> String {
    let Conversion {
        flags,
        width,
        precision,
        character,
    } = conversion;
    let alternate = if flags.contains('#') { "#" } else { "" };
    let digits = |spec: String| format!("printf('%{spec}{character}', {magnitude})");
    if sign.is_empty() {
        return digits(format!(
            "{}{}{}",
            c_flags(flags, *precision, "-#0"),
            width.map(|width| width.to_string()).unwrap_or_default(),
            precision_text(*precision)
        ));
    }
    let signed = |digits: String| format!("{} || {digits}", quoted_text(sign));
    let zeros = c_flags(flags, *precision, ZERO_FLAG) == ZERO_FLAG;
    match width {
        Some(width) if zeros && *width > sign.len() => {
            signed(digits(format!("{alternate}0{}", width - sign.len())))
        }
        Some(width) if *width > sign.len() => format!(
            "printf('%{}{width}s', {})",
            if flags.contains('-') { "-" } else { "" },
            signed(digits(format!("{alternate}{}", precision_text(*precision))))
        ),
        _ => signed(digits(format!("{alternate}{}", precision_text(*precision)))),
    }
}

/// The text `%t` or `%T` writes of a STRING, INT64, BOOL or NULL known when converting.
fn constant_text(constant: &Constant, character: char) -> Result<String, Refusal> {
    match constant {
        Constant::Null => Ok("NULL".to_owned()),
        Constant::Bool(value) => Ok(value.to_string()),
        Constant::Int(value) => Ok(value.to_string()),
        Constant::Text(text) if character == 'T' => Ok(literal_text(text)),
        Constant::Text(text) => Ok(text.clone()),
        _ => Err(refused("no rule writes this value with %t or %T")),
    }
}

/// Whether BigQuery writes `character` of a STRING literal as `\xHH`: a control character other than tab, newline and carriage return.
fn hex_escaped(character: char) -> bool {
    (character.is_ascii_control()) && !matches!(character, '\t' | '\n' | '\r')
}

/// A STRING as BigQuery writes it as a literal: in single quotes where it holds a double quote and no single quote, else in double quotes, with `\` and the quote escaped, tab, newline and carriage return as `\t`, `\n` and `\r`, other control characters as `\xHH`, and the hex digits right after such an escape as `\xHH` too.
fn literal_text(text: &str) -> String {
    let quote = match text.contains('"') && !text.contains('\'') {
        true => '\'',
        false => '"',
    };
    let mut written = String::from(quote);
    let mut after_hex = false;
    for character in text.chars() {
        let hex = hex_escaped(character) || (after_hex && character.is_ascii_hexdigit());
        match character {
            _ if hex => written.push_str(&format!("\\x{:02x}", u32::from(character))),
            '\\' => written.push_str("\\\\"),
            '\t' => written.push_str("\\t"),
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            _ if character == quote => {
                written.push('\\');
                written.push(character);
            }
            _ => written.push(character),
        }
        after_hex = hex;
    }
    written.push(quote);
    written
}

/// The SQL of [`literal_text`] of the STRING `x`.
fn literal_sql(x: &str) -> String {
    let fresh = |name: &str| {
        let mut name = name.to_owned();
        while x.contains(&name) {
            name.push('_');
        }
        name
    };
    let (c, i, e) = (
        fresh(FORMAT_CHARACTER_PARAMETER),
        fresh(POSITION_PARAMETER),
        fresh(FORMAT_TEXT_PARAMETER),
    );
    let escaped = format!(
        "array_to_string(list_transform(string_split({x}, ''), lambda {c}, {i}: CASE WHEN regexp_matches({c}, '[\\x00-\\x08\\x0b\\x0c\\x0e-\\x1f\\x7f]') OR (regexp_matches({c}, '[0-9A-Fa-f]') AND regexp_matches({x}[:{i} - 1], '[\\x00-\\x08\\x0b\\x0c\\x0e-\\x1f\\x7f][0-9A-Fa-f]*$')) THEN printf('\\x%02x', ord({c})) WHEN {c} = '\\' THEN '\\\\' WHEN {c} = chr(9) THEN '\\t' WHEN {c} = chr(10) THEN '\\n' WHEN {c} = chr(13) THEN '\\r' ELSE {c} END), '')"
    );
    format!(
        "list_transform([{escaped}], lambda {e}: CASE WHEN contains({e}, '\"') AND NOT contains({e}, '''') THEN '''' || {e} || '''' ELSE '\"' || replace({e}, '\"', '\\\"') || '\"' END)[1]"
    )
}
