//! PostgreSQL's geometric types held as DuckDB structs and lists of DOUBLE coordinates: text read as a shape, by geo_ops.c's input rules, and a shape written as PostgreSQL's text of it.

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::texts::{plain_float, special_float};
use crate::postgres::conversion::constants::{
    CLOSED_PATH_FLAG, DOUBLE_ZERO, FLOAT_OVERFLOW_ERROR, FLOAT_UNDERFLOW_ERROR, GEO_EPSILON,
    INPUT_SPACE, PLAIN_FLOAT_TEXT, SHORT_DECIMAL_DIGITS, SPECIAL_FLOAT_TEXT, UNWRITTEN_FLOAT_ERROR,
    WHOLE_DOUBLE_LIMIT,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType, Shape};

/// The smallest magnitude whose shortest text DuckDB may write where PostgreSQL writes another, 2^54: from there to 2^132 a double can sit midway between two shorter decimals, and only PostgreSQL's float8out refuses such a midpoint.
const TIE_LOW: f64 = 18_014_398_509_481_984.0;
/// The magnitude from which no double sits on such a midpoint, 2^132.
const TIE_HIGH: f64 = 5.444_517_870_735_016e39;

/// The string literal `value` read as `shape`, `None` where PostgreSQL rejects it or no rule reads it.
pub(crate) fn shape_literal(value: &str, shape: Shape) -> Option<Emitted> {
    let coordinates = parse(value, shape)?;
    Some(shape_constant(shape, &coordinates))
}

/// A shape folded at convert time from its coordinates: a point's x and y; an lseg's two points; a line's a, b and c; a box's upper right then lower left corner; a path's closed flag, 1 or 0, then its points; a polygon's points; a circle's center and radius.
pub(crate) fn shape_constant(shape: Shape, coordinates: &[f64]) -> Emitted {
    let point = |pair: &[f64], listed: bool| {
        format!(
            "{{'x': {}, 'y': {}}}",
            number_sql(pair[0], listed),
            number_sql(pair[1], listed)
        )
    };
    let points = |flat: &[f64]| {
        let items: Vec<String> = flat.chunks(2).map(|pair| point(pair, true)).collect();
        format!("[{}]", items.join(", "))
    };
    let value = match shape {
        Shape::Point => point(coordinates, false),
        Shape::Lseg | Shape::Polygon => points(coordinates),
        Shape::Line => format!(
            "{{'a': {}, 'b': {}, 'c': {}}}",
            number_sql(coordinates[0], false),
            number_sql(coordinates[1], false),
            number_sql(coordinates[2], false)
        ),
        Shape::Box => format!(
            "{{'high': {}, 'low': {}}}",
            point(&coordinates[..2], false),
            point(&coordinates[2..], false)
        ),
        Shape::Path => format!(
            "{{'closed': {}, 'points': {}}}",
            coordinates[0] == 1.0,
            points(&coordinates[1..])
        ),
        Shape::Circle => format!(
            "{{'center': {}, 'radius': {}}}",
            point(&coordinates[..2], false),
            number_sql(coordinates[2], false)
        ),
    };
    Emitted {
        sql: format!("CAST({value} AS {})", shape.duckdb_name()),
        data_type: PostgresType::Geometric(shape),
        literal: Some(Literal::Shape(
            coordinates.iter().map(|value| value.to_bits()).collect(),
        )),
    }
}

/// A coordinate as DuckDB SQL of the same DOUBLE: a whole number as its digits, a short decimal as written where no list widens it, any other number in exponent form, which DuckDB reads as a DOUBLE.
pub(crate) fn number_sql(value: f64, listed: bool) -> String {
    let shown = format!("{value:?}");
    let digits = shown.bytes().filter(u8::is_ascii_digit).count();
    match value {
        value if value.is_nan() => "CAST('NaN' AS DOUBLE)".to_owned(),
        value if value.is_infinite() && value.is_sign_positive() => {
            "CAST('Infinity' AS DOUBLE)".to_owned()
        }
        value if value.is_infinite() => "CAST('-Infinity' AS DOUBLE)".to_owned(),
        value if value == DOUBLE_ZERO && value.is_sign_negative() => {
            "CAST('-0' AS DOUBLE)".to_owned()
        }
        value if value.fract() == DOUBLE_ZERO && value.abs() < WHOLE_DOUBLE_LIMIT => {
            format!("{}", value as i64)
        }
        _ if !listed && !shown.contains('e') && digits <= SHORT_DECIMAL_DIGITS => shown,
        value => format!("{value:e}"),
    }
}

/// geo_ops.c's input of `text` as `shape`: its coordinates, `None` where PostgreSQL raises or a number is no plain or special float.
fn parse(text: &str, shape: Shape) -> Option<Vec<f64>> {
    let mut reader = Reader {
        text: text.as_bytes(),
        at: 0,
    };
    let coordinates = match shape {
        Shape::Point => {
            let (x, y) = reader.pair(false)?;
            vec![x, y]
        }
        Shape::Lseg => reader.path(true, 2, false)?.1,
        Shape::Box => {
            let mut corners = reader.path(false, 2, false)?.1;
            if lower(corners[0], corners[2]) {
                corners.swap(0, 2);
            }
            if lower(corners[1], corners[3]) {
                corners.swap(1, 3);
            }
            corners
        }
        Shape::Line => reader.line()?,
        Shape::Path => {
            let count = pair_count(text)?;
            reader.spaces();
            let wrapped = reader.peek() == Some(b'(') && !text[reader.at + 1..].contains('(');
            if wrapped {
                reader.at += 1;
            }
            let (open, points) = reader.path(true, count, true)?;
            if wrapped {
                reader.take(b')')?;
                reader.spaces();
            }
            reader.end()?;
            let mut coordinates = vec![if open { 0.0 } else { 1.0 }];
            coordinates.extend(points);
            coordinates
        }
        Shape::Polygon => reader.path(false, pair_count(text)?, false)?.1,
        Shape::Circle => reader.circle()?,
    };
    Some(coordinates)
}

/// `pair_count`: the points a path or polygon text holds, one per two commas, `None` for an even number of commas.
fn pair_count(text: &str) -> Option<usize> {
    let commas = text.bytes().filter(|byte| *byte == b',').count();
    (commas % 2 == 1).then_some(commas.div_ceil(2))
}

/// `float8_lt`: `a` sorts before `b`, NaN after every number.
fn lower(a: f64, b: f64) -> bool {
    !a.is_nan() && (b.is_nan() || a < b)
}

/// `FPeq`: equal, or within PostgreSQL's epsilon.
fn near(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= GEO_EPSILON
}

/// A cursor over geometric input text, following geo_ops.c's decoders.
struct Reader<'a> {
    /// The text's bytes.
    text: &'a [u8],
    /// The next byte to read.
    at: usize,
}

impl Reader<'_> {
    /// The next byte, if any.
    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    /// Skips C's `isspace` bytes.
    fn spaces(&mut self) {
        while matches!(
            self.peek(),
            Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
        ) {
            self.at += 1;
        }
    }

    /// Takes `byte`, `None` when the text has another.
    fn take(&mut self, byte: u8) -> Option<()> {
        (self.peek() == Some(byte)).then(|| self.at += 1)
    }

    /// `None` unless the text is read to its end.
    fn end(&self) -> Option<()> {
        (self.at == self.text.len()).then_some(())
    }

    /// `single_decode`: a float between spaces, `None` for anything but a plain or special float, and where PostgreSQL's float input overflows or underflows.
    fn number(&mut self) -> Option<f64> {
        let start = self.at;
        while self
            .peek()
            .is_some_and(|byte| !b",()[]<>{}".contains(&byte))
        {
            self.at += 1;
        }
        let Ok(token) = std::str::from_utf8(&self.text[start..self.at]) else {
            return None;
        };
        let token = token.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0B' | '\x0C'));
        if let Some(special) = special_float(token) {
            return Some(special);
        }
        let Ok(value) = plain_float(token)?.parse::<f64>() else {
            return None;
        };
        let nonzero = token
            .split(['e', 'E'])
            .next()
            .is_some_and(|mantissa| mantissa.bytes().any(|byte| (b'1'..=b'9').contains(&byte)));
        (!value.is_infinite() && !(value == DOUBLE_ZERO && nonzero)).then_some(value)
    }

    /// `pair_decode`: `x,y` or `(x,y)`; unless `more` follows, the text must end there.
    fn pair(&mut self, more: bool) -> Option<(f64, f64)> {
        self.spaces();
        let delimited = self.take(b'(').is_some();
        let x = self.number()?;
        self.take(b',')?;
        let y = self.number()?;
        if delimited {
            self.take(b')')?;
            self.spaces();
        }
        if !more {
            self.end()?;
        }
        Some((x, y))
    }

    /// `path_decode`: `count` points, in `[...]` where `open` allows it, in `(...)`, or bare; whether `[` opened it, and the points' coordinates.
    fn path(&mut self, open: bool, count: usize, more: bool) -> Option<(bool, Vec<f64>)> {
        self.spaces();
        let mut depth = 0;
        let opened = self.peek() == Some(b'[');
        if opened {
            if !open {
                return None;
            }
            depth += 1;
            self.at += 1;
        } else if self.peek() == Some(b'(') {
            let mut inner = self.at + 1;
            while matches!(
                self.text.get(inner),
                Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
            ) {
                inner += 1;
            }
            let last_paren = self.text[self.at + 1..].iter().all(|byte| *byte != b'(');
            if self.text.get(inner) == Some(&b'(') || last_paren {
                depth += 1;
                self.at = inner;
            }
        }
        let mut coordinates = Vec::with_capacity(count * 2);
        for _ in 0..count {
            let (x, y) = self.pair(true)?;
            coordinates.extend([x, y]);
            if self.peek() == Some(b',') {
                self.at += 1;
            }
        }
        while depth > 0 {
            match self.peek() {
                Some(b')') => {}
                Some(b']') if opened && depth == 1 => {}
                _ => return None,
            }
            depth -= 1;
            self.at += 1;
            self.spaces();
        }
        if !more {
            self.end()?;
        }
        Some((opened, coordinates))
    }

    /// `line_in`: `{A,B,C}` with A and B not both zero, or two distinct points, as the line through them.
    fn line(&mut self) -> Option<Vec<f64>> {
        self.spaces();
        if self.take(b'{').is_some() {
            let a = self.number()?;
            self.take(b',')?;
            let b = self.number()?;
            self.take(b',')?;
            let c = self.number()?;
            self.take(b'}')?;
            self.spaces();
            self.end()?;
            let zero = |value: f64| value.abs() <= GEO_EPSILON;
            return (!(zero(a) && zero(b))).then(|| vec![a, b, c]);
        }
        let points = self.path(true, 2, false)?.1;
        let (x1, y1, x2, y2) = (points[0], points[1], points[2], points[3]);
        let any_nan = points.iter().any(|value| value.is_nan());
        let same = match any_nan {
            true => same_float(x1, x2) && same_float(y1, y2),
            false => near(x1, x2) && near(y1, y2),
        };
        if same {
            return None;
        }
        let slope = match () {
            _ if near(x1, x2) => f64::INFINITY,
            _ if near(y1, y2) => DOUBLE_ZERO,
            _ => checked_div(checked(y1 - y2, y1, y2)?, checked(x1 - x2, x1, x2)?)?,
        };
        Some(match slope {
            slope if slope.is_infinite() => vec![-1.0, 0.0, x1],
            0.0 => vec![0.0, -1.0, y1],
            slope => {
                let product = checked_mul(slope, x1)?;
                let c = checked(y1 - product, y1, product)?;
                vec![slope, -1.0, if c == DOUBLE_ZERO { 0.0 } else { c }]
            }
        })
    }

    /// `circle_in`: `<(x,y),r>`, `((x,y),r)`, `(x,y),r` or `x,y,r`, the radius not negative.
    fn circle(&mut self) -> Option<Vec<f64>> {
        self.spaces();
        let mut depth = 0;
        let angled = self.peek() == Some(b'<');
        if angled {
            depth += 1;
            self.at += 1;
        } else if self.peek() == Some(b'(') {
            let mut inner = self.at + 1;
            while matches!(
                self.text.get(inner),
                Some(b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C)
            ) {
                inner += 1;
            }
            if self.text.get(inner) == Some(&b'(') {
                depth += 1;
                self.at = inner;
            }
        }
        let (x, y) = self.pair(true)?;
        if self.peek() == Some(b',') {
            self.at += 1;
        }
        let radius = self.number()?;
        if radius < DOUBLE_ZERO {
            return None;
        }
        while depth > 0 {
            match self.peek() {
                Some(b')') => {}
                Some(b'>') if depth == 1 => {}
                _ => return None,
            }
            depth -= 1;
            self.at += 1;
            self.spaces();
        }
        self.end()?;
        Some(vec![x, y, radius])
    }
}

/// `float8_eq`: equal, NaN equal only to NaN.
fn same_float(a: f64, b: f64) -> bool {
    match a.is_nan() {
        true => b.is_nan(),
        false => !b.is_nan() && a == b,
    }
}

/// `result` of adding or subtracting `a` and `b`, `None` where PostgreSQL's `float8_pl` or `float8_mi` raises an overflow.
fn checked(result: f64, a: f64, b: f64) -> Option<f64> {
    (!(result.is_infinite() && a.is_finite() && b.is_finite())).then_some(result)
}

/// `a * b`, `None` where `float8_mul` raises.
fn checked_mul(a: f64, b: f64) -> Option<f64> {
    let result = a * b;
    let overflow = result.is_infinite() && a.is_finite() && b.is_finite();
    let underflow = result == DOUBLE_ZERO && a != DOUBLE_ZERO && b != DOUBLE_ZERO;
    (!overflow && !underflow).then_some(result)
}

/// `a / b`, `None` where `float8_div` raises.
fn checked_div(a: f64, b: f64) -> Option<f64> {
    if b == DOUBLE_ZERO && !a.is_nan() {
        return None;
    }
    let result = a / b;
    let overflow = result.is_infinite() && a.is_finite();
    let underflow = result == DOUBLE_ZERO && a != DOUBLE_ZERO && b.is_finite();
    (!overflow && !underflow).then_some(result)
}

/// The text column `x` read as `shape` where it is written as PostgreSQL writes it, or in one of its plainest input forms; text with no number raises as PostgreSQL rejects it, and any other text raises that no rule reads it.
pub(crate) fn read_shape(x: &str, shape: Shape) -> Emitted {
    let space = INPUT_SPACE;
    let number = format!("{space}(?:{SPECIAL_FLOAT_TEXT}|{PLAIN_FLOAT_TEXT}){space}");
    let delimited = format!(r"{space}\({number},{number}\){space}");
    let bare = format!("{number},{number}");
    let points = |count: Option<usize>, open: bool| {
        let repeated = |unit: &str| match count {
            Some(count) => format!("{unit}(?:,{unit}){{{}}}", count - 1),
            None => format!("{unit}(?:,{unit})*"),
        };
        let (delimited, bare) = (repeated(&delimited), repeated(&bare));
        let mut forms = vec![
            format!(r"{space}\({delimited}\){space}"),
            format!(r"{space}\({bare}\){space}"),
            delimited.clone(),
            bare.clone(),
        ];
        if open {
            forms.push(format!(r"{space}\[{delimited}\]{space}"));
            forms.push(format!(r"{space}\[{bare}\]{space}"));
        }
        forms.join("|")
    };
    let grammar = match shape {
        Shape::Point => format!("{delimited}|{bare}"),
        Shape::Lseg => points(Some(2), true),
        Shape::Box => points(Some(2), false),
        Shape::Path => points(None, true),
        Shape::Polygon => points(None, false),
        Shape::Line => format!(r"{space}\{{{number},{number},{number}\}}{space}"),
        Shape::Circle => [
            format!("{space}<{delimited},{number}>{space}"),
            format!("{space}<{bare},{number}>{space}"),
            format!(r"{space}\({delimited},{number}\){space}"),
            format!("{delimited},{number}"),
            format!("{bare},{number}"),
        ]
        .join("|"),
    };
    let name = shape.duckdb_name();
    let point = |at: usize| {
        format!(
            "{{'x': shape_numbers[{at}], 'y': shape_numbers[{}]}}",
            at + 1
        )
    };
    let listed = "list_transform(range(1, len(shape_numbers), 2), lambda shape_index: {'x': shape_numbers[shape_index], 'y': shape_numbers[shape_index + 1]})";
    let invalid = |condition: String| {
        format!(
            "WHEN {condition} THEN CAST(error({}) AS {name}) ",
            rejected(&format!(
                "invalid input syntax for type {}",
                shape.sql_name()
            ))
        )
    };
    let (checks, built) = match shape {
        Shape::Point => (String::new(), point(1)),
        Shape::Lseg | Shape::Polygon => (String::new(), listed.to_owned()),
        Shape::Line => (
            invalid(format!(
                "abs(shape_numbers[1]) <= {GEO_EPSILON:e} AND abs(shape_numbers[2]) <= {GEO_EPSILON:e}"
            )),
            "{'a': shape_numbers[1], 'b': shape_numbers[2], 'c': shape_numbers[3]}".to_owned(),
        ),
        Shape::Box => (
            String::new(),
            "{'high': {'x': if(shape_numbers[1] < shape_numbers[3], shape_numbers[3], shape_numbers[1]), 'y': if(shape_numbers[2] < shape_numbers[4], shape_numbers[4], shape_numbers[2])}, \
             'low': {'x': if(shape_numbers[1] < shape_numbers[3], shape_numbers[1], shape_numbers[3]), 'y': if(shape_numbers[2] < shape_numbers[4], shape_numbers[2], shape_numbers[4])}}"
                .to_owned(),
        ),
        Shape::Path => (
            String::new(),
            format!("{{'closed': NOT regexp_matches(shape_text, '^{space}\\['), 'points': {listed}}}"),
        ),
        Shape::Circle => (
            invalid("shape_numbers[3] < 0".to_owned()),
            format!("{{'center': {}, 'radius': shape_numbers[3]}}", point(1)),
        ),
    };
    let read = format!(
        "CASE WHEN isinf(CAST(shape_number AS DOUBLE)) AND NOT regexp_matches(shape_number, 'Infinity') \
         THEN error('{FLOAT_OVERFLOW_ERROR}') \
         WHEN CAST(shape_number AS DOUBLE) = 0 AND regexp_matches(shape_number, '^[^eE]*[1-9]') THEN error('{FLOAT_UNDERFLOW_ERROR}') \
         ELSE CAST(shape_number AS DOUBLE) END"
    );
    let numbers = format!(
        "list_transform(regexp_extract_all(shape_text, '{SPECIAL_FLOAT_TEXT}|{PLAIN_FLOAT_TEXT}'), lambda shape_number: {read})"
    );
    let unread = format!(
        "no rule reads this text as PostgreSQL reads a {}",
        shape.sql_name()
    );
    let value = match checks.is_empty() {
        true => format!("CAST({built} AS {name})"),
        false => format!("CASE {checks}ELSE CAST({built} AS {name}) END"),
    };
    typed(
        format!(
            "list_transform([{x}], lambda shape_text: CASE WHEN regexp_full_match(shape_text, {}) \
             THEN list_transform([{numbers}], lambda shape_numbers: {value})[1] \
             {}WHEN shape_text IS NOT NULL THEN CAST(error({}) AS {name}) END)[1]",
            quoted_text(&grammar),
            invalid("NOT regexp_matches(lower(shape_text), '[0-9]|inf|nan')".to_owned()),
            quoted_text(&unread),
        ),
        PostgresType::Geometric(shape),
    )
}

/// `value` of `shape` as the text PostgreSQL writes for it: folded for a constant, else written from its coordinates.
pub(crate) fn shape_text(value: &Emitted, shape: Shape) -> String {
    if let Some(Literal::Shape(bits)) = &value.literal {
        let coordinates: Vec<f64> = bits.iter().map(|bits| f64::from_bits(*bits)).collect();
        if let Some(text) = written(shape, &coordinates) {
            return quoted_text(&text);
        }
    }
    let point = |p: &str| {
        format!(
            "'(' || array_to_string(list_transform([{p}['x'], {p}['y']], lambda shape_float: {}), ',') || ')'",
            float_sql("shape_float")
        )
    };
    let points = |list: &str| {
        format!(
            "array_to_string(list_transform({list}, lambda shape_point: {}), ',')",
            point("shape_point")
        )
    };
    let body = match shape {
        Shape::Point => point("shape_value"),
        Shape::Lseg => format!("'[' || {} || ']'", points("shape_value")),
        Shape::Box => points("[shape_value['high'], shape_value['low']]"),
        Shape::Path => format!(
            "if(shape_value['closed'], '(', '[') || {} || if(shape_value['closed'], ')', ']')",
            points("shape_value['points']")
        ),
        Shape::Polygon => format!("'(' || {} || ')'", points("shape_value")),
        Shape::Line => format!(
            "'{{' || array_to_string(list_transform([shape_value['a'], shape_value['b'], shape_value['c']], lambda shape_float: {}), ',') || '}}'",
            float_sql("shape_float")
        ),
        Shape::Circle => format!(
            "'<' || {} || ',' || list_transform([shape_value['radius']], lambda shape_float: {})[1] || '>'",
            point("shape_value['center']"),
            float_sql("shape_float")
        ),
    };
    format!(
        "list_transform(list_filter([{}], lambda shape_value: shape_value IS NOT NULL), lambda shape_value: {body})[1]",
        value.sql
    )
}

/// The coordinates of a `shape` constant as PostgreSQL writes them, `None` where a coordinate's text is not known.
fn written(shape: Shape, coordinates: &[f64]) -> Option<String> {
    let texts: Vec<String> = coordinates
        .iter()
        .map(|value| float_text(*value))
        .collect::<Option<_>>()?;
    let pairs = |texts: &[String]| -> String {
        let items: Vec<String> = texts
            .chunks(2)
            .map(|pair| format!("({},{})", pair[0], pair[1]))
            .collect();
        items.join(",")
    };
    Some(match shape {
        Shape::Point | Shape::Box => pairs(&texts),
        Shape::Lseg => format!("[{}]", pairs(&texts)),
        Shape::Line => format!("{{{},{},{}}}", texts[0], texts[1], texts[2]),
        Shape::Path => match coordinates[0] == CLOSED_PATH_FLAG {
            true => format!("({})", pairs(&texts[1..])),
            false => format!("[{}]", pairs(&texts[1..])),
        },
        Shape::Polygon => format!("({})", pairs(&texts)),
        Shape::Circle => format!("<{},{}>", pairs(&texts[..2]), texts[2]),
    })
}

/// A double as float8out writes it with `extra_float_digits` 1: its shortest round-trip digits, in exponent form below 10^-4 and from 10^15; `None` from 2^54 to 2^132, where the shortest digits may differ.
pub(crate) fn float_text(value: f64) -> Option<String> {
    if value.is_nan() {
        return Some("NaN".to_owned());
    }
    if value.is_infinite() {
        return Some(
            match value.is_sign_positive() {
                true => "Infinity",
                false => "-Infinity",
            }
            .to_owned(),
        );
    }
    if (TIE_LOW..TIE_HIGH).contains(&value.abs()) {
        return None;
    }
    let shown = format!("{value:e}");
    let (mantissa, exponent) = shown.split_once('e')?;
    let Ok(exponent) = exponent.parse::<i32>() else {
        return None;
    };
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", mantissa),
    };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    if !(-4..15).contains(&exponent) {
        let (first, rest) = digits.split_at(1);
        let point = if rest.is_empty() { "" } else { "." };
        let exponent_sign = if exponent < 0 { '-' } else { '+' };
        return Some(format!(
            "{sign}{first}{point}{rest}e{exponent_sign}{:02}",
            exponent.abs()
        ));
    }
    let text = match usize::try_from(exponent) {
        Ok(whole) if digits.len() > whole + 1 => {
            format!("{}.{}", &digits[..=whole], &digits[whole + 1..])
        }
        Ok(whole) => format!("{digits}{}", "0".repeat(whole + 1 - digits.len())),
        Err(_) => format!(
            "0.{}{digits}",
            "0".repeat(usize::try_from(-exponent - 1).ok()?)
        ),
    };
    Some(format!("{sign}{text}"))
}

/// DuckDB SQL writing the double `v` as float8out does; from 2^54 to 2^132 it raises that no rule writes it.
pub(crate) fn float_sql(v: &str) -> String {
    format!(
        "CASE WHEN isnan({v}) THEN 'NaN' WHEN isinf({v}) THEN if({v} > 0, 'Infinity', '-Infinity') \
         WHEN abs({v}) >= {TIE_LOW:e} AND abs({v}) < {TIE_HIGH:e} THEN error('{UNWRITTEN_FLOAT_ERROR}') \
         WHEN abs({v}) >= 1e15 AND abs({v}) < 1e16 \
         THEN regexp_replace(rtrim(replace(CAST({v} AS VARCHAR), '.', ''), '0'), '^(-?[0-9])([0-9])', '\\1.\\2') || 'e+15' \
         ELSE regexp_replace(CAST({v} AS VARCHAR), '\\.0$', '') END"
    )
}
