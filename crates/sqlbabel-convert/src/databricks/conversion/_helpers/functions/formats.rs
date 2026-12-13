//! DATE_FORMAT and TO_CHAR of a date or timestamp with a constant pattern whose Java letters `strftime` writes alike, and TO_CHAR and TO_NUMBER with a constant number format.

use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::literals::{
    cast_value, quoted_text, typed,
};
use crate::databricks::conversion::_helpers::functions::arrays::captured;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::constants::{
    DATE_PATTERN_LETTERS, DEFAULT_DECIMAL, DOUBLE_SURE_DIGITS, FORMAT_NUMBER_DOUBLE_ERROR,
    FORMAT_NUMBER_PATTERN_LENGTH, FORMAT_NUMBER_PLACES_UNREAD, JAVA_ASCII_WHITESPACE,
    JAVA_FRACTION_DIGITS, JAVA_PLAIN_DOUBLE, JVM_ARRAY_ERROR, JVM_ARRAY_LIMIT, LAMBDA_ELEMENT,
    MAX_DECIMAL_PRECISION, NUMBER_FORMAT_MISMATCH_ERROR, NUMBER_FORMAT_OVERFLOW_ERROR,
    TIME_EPOCH_DATE, TIME_PATTERN_LETTERS, UNFORMATTED_YEAR_ERROR, UNREAD_NUMBER_TEXT_ERROR,
    ZERO_FORMAT_ERROR,
};
use crate::databricks::conversion::models::{
    DatabricksType, DigitRun, Emitted, Literal, NumberFormat,
};

/// A token of a pattern known only when the query runs that DATE_FORMAT writes: a four-digit year, two-digit month, day, hour, minute or second, or a space or one of `- / : . ,`.
const RUNTIME_PATTERN_TOKEN: &str = "yyyy|MM|dd|HH|mm|ss|[-/:., ]";
/// Runs of a token's letter longer than the token, which Java reads as one wider field.
const RUNTIME_PATTERN_RUNS: &str = "y{5}|M{3}|d{3}|H{3}|m{3}|s{3}";
/// The letters Spark rejects in a datetime pattern outside quotes.
const REJECTED_PATTERN_LETTERS: &str = "[AcnNp]";
/// Each token of [`RUNTIME_PATTERN_TOKEN`] that is a field, and the `strftime` format writing it.
const RUNTIME_PATTERN_FIELDS: [(&str, &str); 6] = [
    ("yyyy", "%Y"),
    ("MM", "%m"),
    ("dd", "%d"),
    ("HH", "%H"),
    ("mm", "%M"),
    ("ss", "%S"),
];

/// The rewrite of the formatting function `name`, `None` when none handles it.
pub(crate) fn format_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "DATE_FORMAT" => |values| date_format(values, true),
        "TO_CHAR" | "TO_VARCHAR" => to_char,
        _ => return None,
    };
    Some(rewrite)
}

/// The rewrite of the number-reading function `name`, `None` when none handles it.
pub(crate) fn number_format_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "TO_NUMBER" => |values| to_number(values, false),
        "TRY_TO_NUMBER" => |values| to_number(values, true),
        "FORMAT_NUMBER" => format_number,
        _ => return None,
    };
    Some(rewrite)
}

/// `FORMAT_NUMBER(x, d)` of an integer or DECIMAL and an INT count of places: grouped by commas with `d` places rounded half to even, NULL for a negative `d`; an integer writes at most 340 places, as Java's DecimalFormat does for a `long`, and places whose pattern is longer than the JVM allocates raise. A DOUBLE is written as `double_number_text` says.
fn format_number(values: &[Emitted]) -> Option<Emitted> {
    let [value, places] = values else {
        return None;
    };
    if places.data_type != DatabricksType::Int {
        return None;
    }
    let (x, d) = (&value.sql, &places.sql);
    let text = match value.data_type {
        data_type if data_type.is_integral() => format!(
            "format('{{:,}}', {x}) || CASE WHEN {d} > 0 THEN '.' || repeat('0', least({d}, {JAVA_FRACTION_DIGITS})) ELSE '' END"
        ),
        DatabricksType::Decimal { scale, .. } => {
            let ten = |k: &str| format!("CAST('1' || repeat('0', {k}) AS HUGEINT)");
            let digits = format!("abs(CAST(replace(CAST({x} AS VARCHAR), '.', '') AS HUGEINT))");
            let cut = ten(&format!("greatest({scale} - {d}, 0)"));
            let quotient = format!("({digits} // {cut})");
            let rest = format!("({digits} % {cut})");
            let rounded = format!(
                "({quotient} + CASE WHEN 2 * {rest} > {cut} OR (2 * {rest} = {cut} AND {quotient} % 2 = 1) THEN 1 ELSE 0 END)"
            );
            let kept = format!("least({d}, {scale})");
            let unit = ten(&kept);
            let fraction = format!(
                "CASE WHEN {kept} > 0 THEN '.' || lpad(CAST({rounded} % {unit} AS VARCHAR), {kept}, '0') ELSE '' END"
            );
            let padding = match scale {
                0 => format!("CASE WHEN {d} > 0 THEN '.' || repeat('0', {d}) ELSE '' END"),
                _ => format!("CASE WHEN {d} > {scale} THEN repeat('0', {d} - {scale}) ELSE '' END"),
            };
            format!(
                "CASE WHEN {d} > {JAVA_FRACTION_DIGITS} THEN CAST(error('{FORMAT_NUMBER_PLACES_UNREAD}') AS VARCHAR) \
                 ELSE (CASE WHEN {x} < 0 THEN '-' ELSE '' END) || format('{{:,}}', {rounded} // {unit}) || {fraction} || {padding} END"
            )
        }
        DatabricksType::Double => double_number_text(x, d),
        _ => return None,
    };
    Some(typed(
        format!(
            "(CASE WHEN {x} IS NULL OR {d} IS NULL OR {d} < 0 THEN NULL \
             WHEN {d} > {} THEN CAST(error('{ARGUMENT_REJECTED}: {JVM_ARRAY_ERROR}') AS VARCHAR) \
             ELSE {text} END)",
            JVM_ARRAY_LIMIT - FORMAT_NUMBER_PATTERN_LENGTH
        ),
        DatabricksType::String,
    ))
}

/// FORMAT_NUMBER's text of the DOUBLE `x` to `d` places as Java rounds its digits half to even: the exact value to DOUBLE_SURE_DIGITS digits or a short decimal's own digits, a lone 5 below 10^-3 down as Java's `5.0E-n` reads, else raising under JAVA_DOUBLE_DIGITS.
fn double_number_text(x: &str, d: &str) -> String {
    let places = format!("least({d}, {JAVA_FRACTION_DIGITS})");
    let exact = format!("printf('%.40e', abs({x}))");
    let exponent = format!("CAST(split_part({exact}, 'e', 2) AS INTEGER)");
    let exact_digits = format!("rtrim(replace(split_part({exact}, 'e', 1), '.', ''), '0')");
    let shortest_digits = format!(
        "rtrim(ltrim(regexp_replace(split_part(CAST(abs({x}) AS VARCHAR), 'e', 1), '[^0-9]', '', 'g'), '0'), '0')"
    );
    let halved = format!(
        "({shortest_digits} = '5' AND {exponent} = -{places} - 1 AND abs({x}) < {})",
        JAVA_PLAIN_DOUBLE.0
    );
    let whole = format!(
        "(CASE WHEN {exponent} >= 0 THEN rpad(substr({exact_digits}, 1, {exponent} + 1), {exponent} + 1, '0') ELSE '0' END)"
    );
    let fraction = format!(
        "rpad(CASE WHEN {exponent} >= 0 THEN substr({exact_digits}, {exponent} + 2) \
         ELSE repeat('0', -{exponent} - 1) || {exact_digits} END, {places}, '0')"
    );
    let fixed = format!(
        "(CASE WHEN {x} <> 0 AND {exponent} + 1 + {places} >= length({exact_digits}) THEN {whole} || '.' || {fraction} \
         ELSE printf('%.' || {places} || 'f', CASE WHEN {halved} THEN 0 ELSE abs({x}) END) END)"
    );
    let grouped = format!(
        "reverse(rtrim(regexp_replace(reverse(split_part({fixed}, '.', 1)), '([0-9]{{3}})', '\\1,', 'g'), ','))"
    );
    format!(
        "CASE WHEN isnan({x}) THEN 'NaN' WHEN isinf({x}) THEN (CASE WHEN {x} > 0 THEN '\u{221e}' ELSE '-\u{221e}' END) \
         WHEN {x} <> 0 AND {exponent} + 1 + {places} > {DOUBLE_SURE_DIGITS} AND {exact_digits} <> {shortest_digits} THEN {} \
         ELSE (CASE WHEN signbit({x}) THEN '-' ELSE '' END) || {grouped} \
         || (CASE WHEN {places} > 0 THEN '.' || split_part({fixed}, '.', 2) ELSE '' END) END",
        raised(FORMAT_NUMBER_DOUBLE_ERROR)
    )
}

/// `TO_CHAR(x, format)`: a date or timestamp by its pattern, an integer or decimal by its number format, NULL for a NULL format.
fn to_char(values: &[Emitted]) -> Option<Emitted> {
    let [value, format] = values else {
        return None;
    };
    if matches!(
        value.data_type,
        DatabricksType::Date | DatabricksType::Timestamp | DatabricksType::TimestampNtz
    ) {
        return date_format(values, false);
    }
    if !value.data_type.is_integral() && !matches!(value.data_type, DatabricksType::Decimal { .. })
    {
        return None;
    }
    if null_constant(format) {
        return Some(typed(
            "CAST(NULL AS VARCHAR)".to_owned(),
            DatabricksType::String,
        ));
    }
    let Some(Literal::Text(pattern)) = &format.literal else {
        return None;
    };
    Some(number_text(value, &number_format(pattern)?))
}

/// `TO_NUMBER` or, with `try_`, `TRY_TO_NUMBER(s, format)`: the text read by the format as DECIMAL, NULL for a NULL format.
fn to_number(values: &[Emitted], try_: bool) -> Option<Emitted> {
    let [text, format] = values else {
        return None;
    };
    if text.data_type != DatabricksType::String {
        return None;
    }
    if null_constant(format) {
        return Some(typed(
            format!("CAST(NULL AS {})", DEFAULT_DECIMAL.duckdb_name()),
            DEFAULT_DECIMAL,
        ));
    }
    let Some(Literal::Text(pattern)) = &format.literal else {
        return None;
    };
    number_read(text, &number_format(pattern)?, try_)
}

/// Whether `value` is a NULL cast to an integer or STRING, the types a recording shows as a NULL format, as `CAST(NULL AS INT)` converts.
fn null_constant(value: &Emitted) -> bool {
    (value.data_type.is_integral() || value.data_type == DatabricksType::String)
        && value.literal.is_none()
        && value.sql == format!("CAST(NULL AS {})", value.data_type.duckdb_name())
}

/// The number format `pattern` as Spark's ToNumberParser reads it, `None` for a token outside `$`, `0`, `9`, `,`, `G`, `.` and `D` or an order it rejects.
fn number_format(pattern: &str) -> Option<NumberFormat> {
    let mut characters = pattern.chars().peekable();
    let leading_dollar = characters.next_if_eq(&'$').is_some();
    let mut whole: Vec<DigitRun> = Vec::new();
    loop {
        let first = *characters.peek()?;
        if !matches!(first, '0' | '9') {
            return None;
        }
        let mut digits = 0;
        while characters
            .next_if(|next| matches!(next, '0' | '9'))
            .is_some()
        {
            digits += 1;
        }
        whole.push(DigitRun {
            digits,
            exact: first == '0',
        });
        if characters
            .next_if(|next| matches!(next, ',' | 'G'))
            .is_none()
        {
            break;
        }
    }
    let point = characters
        .next_if(|next| matches!(next, '.' | 'D'))
        .is_some();
    let mut fraction = 0;
    while point
        && characters
            .next_if(|next| matches!(next, '0' | '9'))
            .is_some()
    {
        fraction += 1;
    }
    characters.next().is_none().then_some(NumberFormat {
        leading_dollar,
        whole,
        point,
        fraction,
    })
}

/// An integer or decimal written by `format` as Spark's ToNumberParser writes it: no sign, spaces for missing digits, raising where it would write `#`.
fn number_text(value: &Emitted, format: &NumberFormat) -> Emitted {
    let e = LAMBDA_ELEMENT;
    let whole_digits: usize = format.whole.iter().map(|run| run.digits).sum();
    let before = match format.point {
        true => format!("(CASE WHEN {e}['b'] = '' THEN '0' ELSE {e}['b'] END)"),
        false => format!("{e}['b']"),
    };
    let written = format!("lpad({before}, {whole_digits}, ' ')");
    let mut pieces: Vec<String> = Vec::new();
    if format.leading_dollar {
        pieces.push("'$'".to_owned());
    }
    let mut start = 0;
    for (index, run) in format.whole.iter().enumerate() {
        if let Some(previous) = index.checked_sub(1).map(|previous| format.whole[previous]) {
            pieces.push(match previous.exact {
                true => "','".to_owned(),
                false => format!(
                    "(CASE WHEN length({before}) > {} THEN ',' ELSE ' ' END)",
                    whole_digits - start
                ),
            });
        }
        let part = format!("substring({written}, {}, {})", start + 1, run.digits);
        pieces.push(match run.exact {
            true => format!("replace({part}, ' ', '0')"),
            false => part,
        });
        start += run.digits;
    }
    match (format.point, format.fraction) {
        (false, _) => {}
        (true, 0) => pieces.push("' '".to_owned()),
        (true, fraction) => pieces.push(format!("'.' || rpad({e}['a'], {fraction}, '0')")),
    }
    let zero = match format.point || format.whole.last().is_some_and(|run| run.exact) {
        true => String::new(),
        false => format!(
            "WHEN {e}['b'] = '' AND {e}['a'] = '' THEN CAST(error({}) AS VARCHAR) ",
            quoted_text(ZERO_FORMAT_ERROR)
        ),
    };
    let digits = format!("ltrim(CAST({} AS VARCHAR), '-')", value.sql);
    typed(
        format!(
            "(CASE WHEN {x} IS NULL THEN NULL ELSE list_transform([{{'b': ltrim(split_part({digits}, '.', 1), '0'), \
             'a': rtrim(split_part({digits}, '.', 2), '0')}}], lambda {e}: CASE \
             WHEN length({e}['b']) > {whole_digits} OR length({e}['a']) > {fraction} THEN CAST(error({overflow}) AS VARCHAR) \
             {zero}ELSE {} END)[1] END)",
            pieces.join(" || "),
            x = value.sql,
            fraction = format.fraction,
            overflow = quoted_text(NUMBER_FORMAT_OVERFLOW_ERROR),
        ),
        DatabricksType::String,
    )
}

/// Text read by `format` as Spark's ToNumberParser reads it, as DECIMAL: ASCII spaces ignored among the digits, each digit group no longer than its run and a run starting with `0` filled exactly; text it does not match raises, or with `try_` is NULL.
fn number_read(text: &Emitted, format: &NumberFormat, try_: bool) -> Option<Emitted> {
    let whole_digits: usize = format.whole.iter().map(|run| run.digits).sum();
    let result = match (
        u8::try_from(whole_digits + format.fraction),
        u8::try_from(format.fraction),
    ) {
        (Ok(precision), Ok(scale)) if precision <= MAX_DECIMAL_PRECISION => {
            DatabricksType::Decimal { precision, scale }
        }
        _ => return None,
    };
    let name = result.duckdb_name();
    let failed = match try_ {
        true => format!("CAST(NULL AS {name})"),
        false => format!(
            "CAST(error({}) AS {name})",
            quoted_text(&format!(
                "{ARGUMENT_REJECTED}: {NUMBER_FORMAT_MISMATCH_ERROR}"
            ))
        ),
    };
    let (e, w, t) = (LAMBDA_ELEMENT, JAVA_ASCII_WHITESPACE, &text.sql);
    let pattern = format!(
        "^{}[0-9,{w}]*{}$",
        if format.leading_dollar { "\\$" } else { "" },
        match (format.point, format.fraction) {
            (false, _) => String::new(),
            (true, 0) => "\\.?".to_owned(),
            (true, _) => format!("(\\.[0-9{w}]*)?"),
        }
    );
    let groups = "^\\$?([0-9,]*)(?:\\.([0-9]*))?$";
    let spaceless = format!("regexp_replace({t}, '[{w}]', '', 'g')");
    let runs = format.whole.len();
    let mut checks = vec![
        format!("len({e}['g']) <= {runs}"),
        format!("length({e}['f']) <= {}", format.fraction),
        format!("length(array_to_string({e}['g'], '') || {e}['f']) > 0"),
    ];
    for (index, run) in format.whole.iter().enumerate() {
        let from_end = runs - 1 - index;
        let read = format!(
            "(CASE WHEN len({e}['g']) > {from_end} THEN length({e}['g'][len({e}['g']) - {from_end}]) ELSE 0 END)"
        );
        checks.push(match run.exact {
            true => format!("{read} = {}", run.digits),
            false => format!("{read} <= {}", run.digits),
        });
    }
    Some(typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN CAST(NULL AS {name}) \
             WHEN regexp_matches({t}, '[^\\x00-\\x7F]') THEN CAST(error({unread}) AS {name}) \
             WHEN NOT regexp_matches({t}, {pattern}) THEN {failed} \
             ELSE list_transform([{{'g': string_split(regexp_extract({spaceless}, {groups}, 1), ','), \
             'f': regexp_extract({spaceless}, {groups}, 2)}}], lambda {e}: CASE WHEN {} \
             THEN CAST('0' || array_to_string({e}['g'], '') || '.' || {e}['f'] || '0' AS {name}) ELSE {failed} END)[1] END)",
            checks.join(" AND "),
            unread = quoted_text(UNREAD_NUMBER_TEXT_ERROR),
            pattern = quoted_text(&pattern),
            groups = quoted_text(groups),
        ),
        result,
    ))
}

/// `DATE_FORMAT(x, pattern)` of a date, timestamp, TIME under a pattern of the time of day or, with `text`, text: `x` written by the pattern, raising past year 9999.
fn date_format(values: &[Emitted], text: bool) -> Option<Emitted> {
    let [value, pattern] = values else {
        return None;
    };
    let time = value.data_type == DatabricksType::Time;
    let value = match value.data_type {
        DatabricksType::Date | DatabricksType::Timestamp | DatabricksType::TimestampNtz => {
            value.clone()
        }
        DatabricksType::String if text => cast_value(value, DatabricksType::Timestamp)?,
        DatabricksType::Time if text => typed(
            format!("({TIME_EPOCH_DATE} + {})", value.sql),
            DatabricksType::TimestampNtz,
        ),
        _ => return None,
    };
    let Some(Literal::Text(pattern)) = &pattern.literal else {
        let runs = pattern.data_type == DatabricksType::String && !time;
        return (runs && !captured(&value.sql) && !captured(&pattern.sql))
            .then(|| runtime_date_format(&value.sql, &pattern.sql));
    };
    let format = strftime_format(pattern, time)?;
    Some(typed(
        format!(
            "(CASE WHEN {x} IS NULL THEN NULL WHEN year({x}) BETWEEN 1 AND 9999 THEN strftime({x}, {}) \
             ELSE CAST(error({}) AS VARCHAR) END)",
            quoted_text(&format),
            quoted_text(UNFORMATTED_YEAR_ERROR),
            x = value.sql
        ),
        DatabricksType::String,
    ))
}

/// DATE_FORMAT of the date or timestamp `x` under `pattern`, a STRING known only when the query runs: NULL where either is NULL, `x` first, so text that is no timestamp raises as Databricks's cast does; Databricks's rejection of a letter it refuses outside quotes; and `x` written field by field for a pattern of [`RUNTIME_PATTERN_TOKEN`]s, raising past year 9999. Any other pattern raises, as no rule writes it.
fn runtime_date_format(x: &str, pattern: &str) -> Emitted {
    let e = LAMBDA_ELEMENT;
    let fields: String = RUNTIME_PATTERN_FIELDS
        .iter()
        .map(|(token, written)| format!("WHEN '{token}' THEN strftime({x}, '{written}') "))
        .collect();
    let written = format!(
        "array_to_string(list_transform(regexp_extract_all({pattern}, '{RUNTIME_PATTERN_TOKEN}'), \
         lambda {e}: CASE {e} {fields}ELSE {e} END), '')"
    );
    let rejected = format!(
        "{ARGUMENT_REJECTED}: Databricks rejects a datetime pattern holding A, c, n, N or p outside quotes"
    );
    typed(
        format!(
            "(CASE WHEN {x} IS NULL OR {pattern} IS NULL THEN NULL \
             WHEN NOT contains({pattern}, '''') AND regexp_matches({pattern}, '{REJECTED_PATTERN_LETTERS}') \
             THEN CAST(error({}) AS VARCHAR) \
             WHEN NOT regexp_full_match({pattern}, '({RUNTIME_PATTERN_TOKEN})+') OR regexp_matches({pattern}, '{RUNTIME_PATTERN_RUNS}') \
             THEN CAST({} AS VARCHAR) \
             WHEN year({x}) BETWEEN 1 AND 9999 THEN {written} \
             ELSE CAST(error({}) AS VARCHAR) END)",
            quoted_text(&rejected),
            raised(
                "DATE_FORMAT under a pattern known only when the query runs holding other than yyyy, MM, dd, HH, mm, ss, spaces and - / : . , which no rule writes"
            ),
            quoted_text(UNFORMATTED_YEAR_ERROR),
        ),
        DatabricksType::String,
    )
}

/// The Java pattern `pattern` as a `strftime` format, `None` for a letter, count or symbol outside those it writes alike, or with `time` for a letter outside the time of day.
fn strftime_format(pattern: &str, time: bool) -> Option<String> {
    let characters: Vec<char> = pattern.chars().collect();
    let mut format = String::new();
    let mut at = 0;
    while let Some(&character) = characters.get(at) {
        if character == '\'' {
            at += 1;
            if characters.get(at) == Some(&'\'') {
                format.push('\'');
                at += 1;
                continue;
            }
            loop {
                match characters.get(at)? {
                    '\'' if characters.get(at + 1) == Some(&'\'') => {
                        format.push('\'');
                        at += 2;
                    }
                    '\'' => break,
                    '%' => {
                        format.push_str("%%");
                        at += 1;
                    }
                    &quoted => {
                        format.push(quoted);
                        at += 1;
                    }
                }
            }
            at += 1;
            continue;
        }
        let run = characters[at..]
            .iter()
            .take_while(|&&next| next == character)
            .count();
        at += run;
        if character.is_ascii_alphabetic() {
            let letters = character.to_string().repeat(run);
            let (_, written) = DATE_PATTERN_LETTERS
                .iter()
                .find(|(java, _)| *java == letters)?;
            if time && !TIME_PATTERN_LETTERS.contains(&letters.as_str()) {
                return None;
            }
            format.push_str(written);
            continue;
        }
        if matches!(character, '[' | ']' | '{' | '}' | '#') {
            return None;
        }
        for _ in 0..run {
            match character {
                '%' => format.push_str("%%"),
                character => format.push(character),
            }
        }
    }
    Some(format)
}
