//! `PARSE_DATE`, `PARSE_DATETIME`, `PARSE_TIME` and `PARSE_TIMESTAMP`: a known format read as BigQuery's parser reads it, one regular expression over the text and the fields its elements set.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::{expression, is_null};
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::expressions::temporal::{temporal, utc_micros};
use crate::bigquery::conversion::_helpers::functions::dates::{Zone, instant, rejected, zone};
use crate::bigquery::conversion::_helpers::support::guards::{guarded, quoted_text};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::bigquery::conversion::_helpers::support::zones::{checked_instant, checked_zone};
use crate::bigquery::conversion::constants::{
    DATE_RANGE_ERROR, MAX_DATETIME_SQL, MAX_TIMESTAMP_SQL, MIN_DATETIME_SQL, MIN_TIMESTAMP_SQL,
    TEMPORAL_RULE,
};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// Each function, the type it reads, and the elements BigQuery rejects in its format.
const PARSE_FUNCTIONS: [(&str, BigqueryType, &str); 4] = [
    ("PARSE_DATE", BigqueryType::Date, "cHIklMPpRrSsTXZz"),
    ("PARSE_DATETIME", BigqueryType::Datetime, "Zz"),
    (
        "PARSE_TIME",
        BigqueryType::Time,
        "AaBbhCcDdeFGgjmsUuVWwxYyZz",
    ),
    ("PARSE_TIMESTAMP", BigqueryType::Timestamp, ""),
];
/// The elements of more than one letter, longest first where one begins another.
const LONG_ELEMENTS: [&str; 13] = [
    "E*S", "E4Y", "E0S", "E1S", "E2S", "E3S", "E4S", "E5S", "E6S", "EY", "Ey", "EC", "Ez",
];
const PARSE_ERROR: &str = "argument rejected: Failed to parse input string";
const FIELD_ERROR: &str = "argument rejected: Out-of-range datetime field in parsing function";
const OFFSET_ERROR: &str = "argument rejected: Timezone offset out of valid range -14:00 to +14:00";
/// One ASCII whitespace character as absl and glibc skip it, vertical tab included.
const WHITESPACE: &str = r"[\t\n\x0B\f\r ]";
/// Month and weekday names in glibc's C locale, each full and abbreviated, months in their order.
const MONTH_NAMES: [(&str, &str); 12] = [
    ("january", "jan"),
    ("february", "feb"),
    ("march", "mar"),
    ("april", "apr"),
    ("may", "may"),
    ("june", "jun"),
    ("july", "jul"),
    ("august", "aug"),
    ("september", "sep"),
    ("october", "oct"),
    ("november", "nov"),
    ("december", "dec"),
];
const WEEKDAY_NAMES: [(&str, &str); 7] = [
    ("sunday", "sun"),
    ("monday", "mon"),
    ("tuesday", "tue"),
    ("wednesday", "wed"),
    ("thursday", "thu"),
    ("friday", "fri"),
    ("saturday", "sat"),
];
const MONTH_ABBREVIATIONS: &str = "janfebmaraprmayjunjulaugsepoctnovdec";
/// The letter RE2 reads as `s` without case, which glibc's names never match.
const LONG_S: &str = "ſ";
const REGEX_SPECIAL: &str = r"\.+*?()|[]{}^$";
/// glibc's `%c`, `%T`, `%R`, `%D` and `%F` in the C locale.
const GLIBC_DATE_TIME: &str = "%a %b %e %H:%M:%S %Y";
const GLIBC_TIME: &str = "%H:%M:%S";
const GLIBC_HOUR_MINUTE: &str = "%H:%M";
const GLIBC_DATE: &str = "%m/%d/%y";
const GLIBC_ISO_DATE: &str = "%Y-%m-%d";
const UNIX_SECONDS_RANGE: &str = "-62135596800 AND 253402300799";
const DEFAULT_YEAR: &str = "1970";
const DEFAULT_YEAR_VALUE: i64 = 1970;
const MOST_OFFSET_MINUTES: i64 = 840;
const MICROS_PER_SECOND: i128 = 1_000_000;
const MICROS_PER_MINUTE: i128 = 60_000_000;
const MICROS_PER_DAY: i128 = 86_400_000_000;
const SECONDS_PER_MINUTE: i64 = 60;
const LAST_SECOND: i64 = 59;
const LEAP_SECOND: i64 = 60;
const LAST_GLIBC_SECOND: i64 = 60;
const LAST_HOUR: i64 = 23;
const HOURS_PER_HALF_DAY: i64 = 12;
const PM: &str = "pm";
const AM: &str = "am";
/// BigQuery's first and last instants, in microseconds since 1970, and its first and last years.
const MIN_MICROS: i128 = -62_135_596_800_000_000;
const MAX_MICROS: i128 = 253_402_300_799_999_999;
const MIN_UNIX_SECONDS: i64 = -62_135_596_800;
const MAX_UNIX_SECONDS: i64 = 253_402_300_799;
const FIRST_YEAR: i64 = 1;
const LAST_YEAR: i64 = 9999;
/// The years `%y` reads in the 2000s, below the first it reads in the 1900s.
const FIRST_1900S_YEAR: i64 = 69;
const MONTHS_PER_QUARTER: i64 = 3;
const NAME_LETTERS: usize = 3;
/// January in months counted from March, as the civil calendar arithmetic counts them, and February.
const SHIFTED_JANUARY: i128 = 10;
const FEBRUARY: i128 = 2;
const ZERO: &str = "0";
const EPOCH_WIDTH: usize = 12;
const MICRO_DIGITS: usize = 6;
const DECIMAL_BASE: i64 = 10;
const LARGEST_DIGIT: i64 = 9;

/// How BigQuery reads a number: absl's greedy ParseInt up to a width, exactly that many digits, or glibc's strptime, which skips whitespace and stops once another digit would pass `most`.
#[derive(Clone, Copy, PartialEq)]
enum Reader {
    Greedy,
    Exact,
    Glibc,
}

/// A number element: how many digits it reads, how, and the values it accepts.
#[derive(Clone, Copy)]
struct Number {
    width: usize,
    least: i64,
    most: i64,
    reader: Reader,
}

/// One run of the expression BigQuery's parser matches.
enum Kind {
    Space,
    Literal(char),
    Number(Number),
    Fraction(Option<usize>),
    Epoch,
    Name(&'static [(&'static str, &'static str)]),
    Meridian,
    Offset { colon: bool, minutes: String },
}

/// A run and the name of the group that captures it.
struct Token {
    kind: Kind,
    group: Option<String>,
}

/// A field's value: known, or read from the groups captured by name.
#[derive(Clone, PartialEq)]
enum Field {
    Known(i64),
    Int(String),
    Big(String),
    Quarter(String),
    MonthName(String),
    TwelveHour(String),
    ShortCentury(String),
    GlibcYear(String),
    Micros(String),
    MicrosOr(String, Box<Field>),
    Offset(String, String),
}

/// The text each group captured, by name.
type Groups = Vec<(String, String)>;

/// The year as GoogleSQL holds it: a full year, `%y`'s two digits, or zero after `%C`.
enum Year {
    Full(Field),
    Small(Field),
    Zero,
}

/// What the elements set, after the last of them.
struct Fields {
    year: Year,
    century: Field,
    use_century: bool,
    explicit_century: bool,
    month: Field,
    day: Field,
    hour: Field,
    hour_twelve: bool,
    twelve_hour: bool,
    meridian: Option<String>,
    minute: Field,
    second: Option<Field>,
    second_glibc: bool,
    fraction: Field,
    epoch: Option<Field>,
    offset: Option<Field>,
}

/// A format being read: its runs, the conditions under which BigQuery fails to parse, and the fields set.
struct Reading {
    tokens: Vec<Token>,
    failures: Vec<String>,
    offsets: Vec<String>,
    fields: Fields,
    rejected: &'static str,
}

/// `name(arguments)` for the PARSE_ functions over dates and times; `None` for any other function.
pub(crate) fn parse_call(
    name: &str,
    arguments: &[Value],
    safe: bool,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let function = PARSE_FUNCTIONS
        .iter()
        .find(|(function, ..)| *function == name)?;
    let _rule = site.log.rule(TEMPORAL_RULE);
    Some(parsed_call(function, arguments, safe, site))
}

fn parsed_call(
    function: &(&str, BigqueryType, &'static str),
    arguments: &[Value],
    safe: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let &(name, kind, rejected_letters) = function;
    let values = arguments
        .iter()
        .map(|argument| expression(argument, site))
        .collect::<Result<Vec<_>, _>>()?;
    let zoned = kind == BigqueryType::Timestamp;
    let (format, text, zone_value) = match &values[..] {
        [format, text] => (format, text, None),
        [format, text, zone_value] if zoned => (format, text, Some(zone_value)),
        _ => {
            return Err(outside_function(
                name,
                format!("{name} takes {} arguments here", 2 + usize::from(zoned)),
            ));
        }
    };
    let strings = std::iter::once(format)
        .chain([text])
        .chain(zone_value)
        .all(|value| matches!(value.data_type, BigqueryType::String | BigqueryType::Null));
    if !strings {
        return Err(outside_function(
            name,
            format!("{name} takes a format, a STRING and a zone name"),
        ));
    }
    if is_null(format) || is_null(text) || zone_value.is_some_and(is_null) {
        return Ok(null_of(kind));
    }
    let Some(Constant::Text(format_text)) = &format.constant else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} with a format read from the data"),
        ));
    };
    let construct = format!("fn:{name}");
    let zone = zone_value.map(|value| zone(value, (site.log, &construct)));
    if safe && matches!(zone, Some(Zone::Rejected(_) | Zone::Read(_))) {
        return Err(refused_function(
            name,
            format!("no rule converts SAFE.{name} whose zone BigQuery may reject"),
        ));
    }
    let mut reading = Reading::new(rejected_letters);
    reading
        .read(format_text)
        .and_then(|()| reading.settle())
        .map_err(|reason| refused_function(name, format!("{reason} in {name}")))?;
    let converted = match &text.constant {
        Some(Constant::Text(literal)) => reading.folded(kind, literal, zone.as_ref(), safe),
        _ => None,
    }
    .unwrap_or_else(|| reading.converted(kind, &text.sql, zone.as_ref(), safe));
    Ok(match &zone {
        Some(Zone::Rejected(message)) if text.constant.is_some() => Emitted {
            sql: format!("CAST(error({message}) AS {})", kind.duckdb_name()),
            ..converted
        },
        Some(Zone::Rejected(message)) => Emitted {
            sql: rejected(message, &text.sql, kind.duckdb_name()),
            ..converted
        },
        Some(Zone::Read(read)) => Emitted {
            sql: checked_zone(read, &text.sql, converted.sql),
            ..converted
        },
        _ => converted,
    })
}

impl Reading {
    fn new(rejected: &'static str) -> Self {
        Self {
            tokens: Vec::new(),
            failures: Vec::new(),
            offsets: Vec::new(),
            fields: Fields {
                year: Year::Full(Field::Known(DEFAULT_YEAR_VALUE)),
                century: Field::Known(0),
                use_century: false,
                explicit_century: false,
                month: Field::Known(1),
                day: Field::Known(1),
                hour: Field::Known(0),
                hour_twelve: false,
                twelve_hour: false,
                meridian: None,
                minute: Field::Known(0),
                second: None,
                second_glibc: false,
                fraction: Field::Known(0),
                epoch: None,
                offset: None,
            },
            rejected,
        }
    }

    /// The format's runs and fields, element by element; an element with no rule is refused by name.
    fn read(&mut self, format: &str) -> Result<(), String> {
        let chars: Vec<char> = format.chars().collect();
        let mut at = 0;
        while let Some(&next) = chars.get(at) {
            at += 1;
            match next {
                '%' => at += self.element(&chars[at..])?,
                '\0' => return Err("no rule converts a NUL character".to_owned()),
                digit if digit.is_ascii_digit() => {
                    return Err(format!("no rule converts the format digit {digit}"));
                }
                space if space.is_ascii_whitespace() || space == '\u{b}' => {
                    self.push(Kind::Space, None)
                }
                other => self.push(Kind::Literal(other), None),
            }
        }
        Ok(())
    }

    /// The element after a percent sign: how many characters it spans.
    fn element(&mut self, rest: &[char]) -> Result<usize, String> {
        let text: String = rest.iter().collect();
        let element = LONG_ELEMENTS
            .iter()
            .find(|element| text.starts_with(*element))
            .map(|element| element.to_string())
            .or_else(|| rest.first().map(char::to_string))
            .ok_or_else(|| "no rule converts a format ending with a single %".to_owned())?;
        let used = element.chars().count();
        let unsupported = || format!("no rule converts the format element %{element}");
        let letter = element.chars().last().unwrap_or_default();
        if self.rejected.contains(letter) {
            return Err(format!("BigQuery rejects the format element %{element}"));
        }
        let before_percent = rest.get(used) == Some(&'%');
        match element.as_str() {
            "Y" | "EY" => {
                let width = if before_percent { 4 } else { 5 };
                let year = self.number("year", greedy(width, 0, 10_000));
                self.fields.year = Year::Full(Field::Int(year));
                self.fields.use_century = false;
                self.fields.explicit_century = false;
            }
            "E4Y" => {
                let year = self.number(
                    "year",
                    Number {
                        width: 4,
                        least: 0,
                        most: 9999,
                        reader: Reader::Exact,
                    },
                );
                self.fields.year = Year::Full(Field::Int(year));
                self.fields.use_century = false;
            }
            "C" | "EC" => {
                let width = if before_percent { 2 } else { 3 };
                let century = self.number("century", greedy(width, 0, 100));
                if !self.fields.use_century {
                    self.fields.year = Year::Zero;
                }
                self.fields.use_century = true;
                self.fields.explicit_century = true;
                self.fields.century = Field::Int(century);
            }
            "y" | "Ey" => {
                let short = self.number("short_year", greedy(2, 0, 99));
                if !self.fields.explicit_century {
                    self.fields.century = Field::ShortCentury(short.clone());
                }
                self.fields.year = Year::Small(Field::Int(short));
                self.fields.use_century = true;
            }
            "m" => self.fields.month = Field::Int(self.number("month", greedy(2, 1, 12))),
            "d" => self.fields.day = Field::Int(self.number("day", greedy(2, 1, 31))),
            "H" => {
                self.fields.hour = Field::Int(self.number("hour", greedy(2, 0, 23)));
                self.fields.hour_twelve = false;
                self.fields.twelve_hour = false;
            }
            "I" | "l" => self.twelve_hour(),
            "M" => self.fields.minute = Field::Int(self.number("minute", greedy(2, 0, 59))),
            "S" => self.seconds(None),
            "E*S" => self.seconds(Some(None)),
            "E0S" => self.seconds(None),
            "Q" => {
                let quarter = self.number("quarter", greedy(1, 1, 4));
                self.fields.month = Field::Quarter(quarter);
                self.fields.day = Field::Known(1);
            }
            "p" | "P" => self.meridian(),
            "r" => {
                self.twelve_hour();
                self.push(Kind::Literal(':'), None);
                self.fields.minute = Field::Int(self.number("minute", greedy(2, 0, 59)));
                self.push(Kind::Literal(':'), None);
                self.seconds(None);
                self.push(Kind::Space, None);
                self.meridian();
            }
            "c" => {
                self.fields.twelve_hour = false;
                self.glibc(GLIBC_DATE_TIME);
            }
            "R" => {
                self.fields.twelve_hour = false;
                self.glibc(GLIBC_HOUR_MINUTE);
            }
            "T" | "X" => {
                self.fields.twelve_hour = false;
                self.glibc(GLIBC_TIME);
            }
            "D" | "x" => self.glibc(GLIBC_DATE),
            "F" => self.glibc(GLIBC_ISO_DATE),
            "e" | "k" | "b" | "B" | "h" | "a" | "A" => self.glibc(&format!("%{element}")),
            "n" | "t" => self.push(Kind::Space, None),
            "s" => {
                let group = self.group("epoch");
                self.failures
                    .push(format!("regexp_full_match(parsed['{group}'], '-0+')"));
                self.fields.epoch = Some(Field::Big(group.clone()));
                self.push(Kind::Epoch, Some(group));
            }
            "z" => self.offset(false),
            "Ez" => self.offset(true),
            "%" => self.push(Kind::Literal('%'), None),
            places if places.starts_with('E') && places.ends_with('S') => {
                let count = places
                    .chars()
                    .nth(1)
                    .and_then(|digit| digit.to_digit(10))
                    .ok_or_else(unsupported)?;
                self.seconds(Some(Some(count as usize)));
            }
            _ => return Err(unsupported()),
        }
        Ok(used)
    }

    /// A glibc strptime format as its elements read in the C locale.
    fn glibc(&mut self, format: &str) {
        let chars: Vec<char> = format.chars().collect();
        let mut at = 0;
        while let Some(&next) = chars.get(at) {
            at += 1;
            if next != '%' {
                let kind = match next {
                    ' ' => Kind::Space,
                    other => Kind::Literal(other),
                };
                self.push(kind, None);
                continue;
            }
            let letter = chars.get(at).copied().unwrap_or_default();
            at += 1;
            match letter {
                'Y' => {
                    let year = self.number("year", glibc(4, 0, 9999));
                    self.fields.year = Year::Full(Field::Int(year));
                }
                'y' => {
                    let short = self.number("short_year", glibc(2, 0, 99));
                    self.fields.year = Year::Full(Field::GlibcYear(short));
                }
                'm' => self.fields.month = Field::Int(self.number("month", glibc(2, 1, 12))),
                'd' | 'e' => self.fields.day = Field::Int(self.number("day", glibc(2, 1, 31))),
                'H' | 'k' => {
                    self.fields.hour = Field::Int(self.number("hour", glibc(2, 0, 23)));
                    self.fields.hour_twelve = false;
                }
                'M' => self.fields.minute = Field::Int(self.number("minute", glibc(2, 0, 59))),
                'S' => {
                    self.fields.second = Some(Field::Int(self.number("second", glibc(2, 0, 61))));
                    self.fields.second_glibc = true;
                }
                'b' | 'B' | 'h' => {
                    let group = self.name("month_name", &MONTH_NAMES);
                    self.fields.month = Field::MonthName(group);
                }
                _ => {
                    self.name("weekday", &WEEKDAY_NAMES);
                }
            }
        }
    }

    /// `%I` or `%l`: whitespace, then an hour of a 12-hour clock.
    fn twelve_hour(&mut self) {
        self.push(Kind::Space, None);
        let hour = self.number("hour", greedy(2, 1, 12));
        self.fields.hour = Field::TwelveHour(hour);
        self.fields.hour_twelve = true;
        self.fields.twelve_hour = true;
    }

    /// `%S`, with a fraction of at most `places` digits after it when `fraction` is given.
    fn seconds(&mut self, fraction: Option<Option<usize>>) {
        self.fields.second = Some(Field::Int(self.number("second", greedy(2, 0, 60))));
        self.fields.second_glibc = false;
        let Some(places) = fraction.filter(|places| *places != Some(0)) else {
            return;
        };
        let group = self.group("fraction");
        self.fields.fraction = match &self.fields.fraction {
            Field::Known(0) => Field::Micros(group.clone()),
            before => Field::MicrosOr(group.clone(), Box::new(before.clone())),
        };
        self.push(Kind::Fraction(places), Some(group));
    }

    /// `%p`: AM or PM in any case.
    fn meridian(&mut self) {
        let group = self.group("meridian");
        self.fields.meridian = Some(group.clone());
        self.push(Kind::Meridian, Some(group));
    }

    /// `%z` or `%Ez`: a sign, two digits of hours, and two of minutes BigQuery takes when they are at most 59.
    fn offset(&mut self, colon: bool) {
        let hours = self.group("offset");
        let minutes = self.group("offset_minutes");
        self.failures.push(format!(
            "TRY_CAST(substr(parsed['{hours}'], 2) AS INTEGER) > 23 OR TRY_CAST(parsed['{minutes}'] AS INTEGER) > 59"
        ));
        let offset = Field::Offset(hours.clone(), minutes.clone());
        self.offsets
            .push(format!("abs({offset}) > {MOST_OFFSET_MINUTES}"));
        self.fields.offset = Some(offset);
        self.push(Kind::Offset { colon, minutes }, Some(hours));
    }

    /// A number element's group, its range checked where its digits allow more; the group's name.
    fn number(&mut self, base: &str, number: Number) -> String {
        if number.reader == Reader::Glibc {
            self.push(Kind::Space, None);
        }
        let group = self.group(base);
        let value = format!("TRY_CAST(parsed['{group}'] AS INTEGER)");
        let widest = match (number.reader, number.width) {
            (Reader::Glibc, 2) => leading_digit(number) * DECIMAL_BASE + LARGEST_DIGIT,
            (_, width) => DECIMAL_BASE.pow(width as u32) - 1,
        };
        match (number.least > 0, number.most < widest) {
            (true, true) => self.failures.push(format!(
                "{value} NOT BETWEEN {} AND {}",
                number.least, number.most
            )),
            (true, false) => self.failures.push(format!("{value} < {}", number.least)),
            (false, true) => self.failures.push(format!("{value} > {}", number.most)),
            (false, false) => {}
        }
        self.push(Kind::Number(number), Some(group.clone()));
        group
    }

    /// A month or weekday name in any case, full or abbreviated; the name of its group.
    fn name(&mut self, base: &str, names: &'static [(&'static str, &'static str)]) -> String {
        let group = self.group(base);
        self.failures
            .push(format!("contains(parsed['{group}'], '{LONG_S}')"));
        self.push(Kind::Name(names), Some(group.clone()));
        group
    }

    fn push(&mut self, kind: Kind, group: Option<String>) {
        self.tokens.push(Token { kind, group });
    }

    /// A group name not yet used: `base`, or `base` and a count.
    fn group(&self, base: &str) -> String {
        let used = self.groups();
        let mut count = 1;
        let mut name = base.to_owned();
        while used.contains(&name) {
            count += 1;
            name = format!("{base}_{count}");
        }
        name
    }

    /// Whitespace runs merged, adjacent runs the regular expression could split otherwise than BigQuery refused, and each number BigQuery reads further than the expression did turned into a failure.
    fn settle(&mut self) -> Result<(), String> {
        let tokens = std::mem::take(&mut self.tokens);
        for token in tokens {
            let repeated = matches!(token.kind, Kind::Space)
                && matches!(self.tokens.last().map(|last| &last.kind), Some(Kind::Space));
            if !repeated {
                self.tokens.push(token);
            }
        }
        for index in 0..self.tokens.len() {
            let after = index + 1;
            let refusal = match &self.tokens[index].kind {
                Kind::Name(_) if self.may_start(after, |c| c.is_ascii_alphabetic()) => {
                    Some("a month or weekday name followed by a literal letter")
                }
                Kind::Offset { .. }
                    if self.may_start(after, |c| c.is_ascii_digit() || c == ':') =>
                {
                    Some("a zone offset followed by a digit or colon")
                }
                Kind::Fraction(_) if self.may_start(after, |c| c == '.') => {
                    Some("a fraction of a second followed by a period")
                }
                _ => None,
            };
            if let Some(refusal) = refusal {
                return Err(format!("no rule converts {refusal}"));
            }
        }
        for index in 0..self.tokens.len() {
            let Some(further) = self.further(index) else {
                continue;
            };
            if let Some(digit) = self.digit_after(index + 1) {
                self.failures.push(match digit.is_empty() {
                    true => further,
                    false => format!("{further} AND {}", digit.join(" AND ")),
                });
            }
        }
        Ok(())
    }

    /// SQL that holds where BigQuery would read more digits into the run at `index` than its group holds, given another digit follows; `None` where it never would.
    fn further(&self, index: usize) -> Option<String> {
        let token = &self.tokens[index];
        let group = token.group.as_deref()?;
        match &token.kind {
            Kind::Number(number) => match (number.reader, number.width) {
                (Reader::Exact, _) | (_, 1) => None,
                (Reader::Glibc, 2) if leading_digit(*number) < LARGEST_DIGIT => Some(format!(
                    "length(parsed['{group}']) = 1 AND parsed['{group}'] <= '{}'",
                    leading_digit(*number)
                )),
                (_, width) => Some(format!("length(parsed['{group}']) < {width}")),
            },
            Kind::Fraction(None) => Some(format!("parsed['{group}'] <> ''")),
            Kind::Fraction(Some(1)) => None,
            Kind::Fraction(Some(places)) => Some(format!(
                "length(parsed['{group}']) BETWEEN 1 AND {}",
                places - 1
            )),
            Kind::Epoch => Some(format!("length(parsed['{group}']) < {EPOCH_WIDTH}")),
            _ => None,
        }
    }

    /// The conditions under which the text at run `index` starts with a digit: `None` where it never does, empty where it always does; whitespace runs the answer depends on get groups.
    fn digit_after(&mut self, index: usize) -> Option<Vec<String>> {
        let mut conditions: Vec<String> = Vec::new();
        for at in index..self.tokens.len() {
            match &self.tokens[at].kind {
                Kind::Number(_) => return Some(conditions),
                Kind::Epoch => {
                    let group = self.tokens[at].group.clone().unwrap_or_default();
                    conditions.push(format!("parsed['{group}'] NOT LIKE '-%'"));
                    return Some(conditions);
                }
                Kind::Space | Kind::Fraction(_) => {
                    let group = match self.tokens[at].group.clone() {
                        Some(group) => group,
                        None => {
                            let group = self.group("space");
                            self.tokens[at].group = Some(group.clone());
                            group
                        }
                    };
                    conditions.push(format!("parsed['{group}'] = ''"));
                }
                _ => return None,
            }
        }
        None
    }

    /// Whether the text at run `index` may start with a character `holds` accepts; a name or AM/PM, which no name's ending begins, never does.
    fn may_start(&self, index: usize, holds: impl Fn(char) -> bool) -> bool {
        for token in &self.tokens[index.min(self.tokens.len())..] {
            let (first, optional): (&[char], bool) = match &token.kind {
                Kind::Space => (&[], true),
                Kind::Fraction(_) => (&['.'], true),
                Kind::Literal(character) => (std::slice::from_ref(character), false),
                Kind::Number(_) => (&['0'], false),
                Kind::Epoch => (&['0', '-'], false),
                Kind::Name(_) | Kind::Meridian => (&[], false),
                Kind::Offset { .. } => (&['+', '-', 'Z'], false),
            };
            if first.iter().any(|character| holds(*character)) {
                return true;
            }
            if !optional {
                return false;
            }
        }
        false
    }

    /// The regular expression BigQuery's parser matches, whitespace skipped at both ends and one NUL at the end ignored.
    fn pattern(&self) -> String {
        let inner = |token: &Token| !matches!(token.kind, Kind::Space) || token.group.is_some();
        let start = self
            .tokens
            .iter()
            .position(inner)
            .unwrap_or(self.tokens.len());
        let end = self
            .tokens
            .iter()
            .rposition(inner)
            .map_or(start, |last| last + 1);
        let body: String = self.tokens[start..end].iter().map(token_pattern).collect();
        format!("^{WHITESPACE}*{body}{WHITESPACE}*\\x00?$")
    }

    /// Each group's name, in the order the expression captures them.
    fn groups(&self) -> Vec<String> {
        let mut groups: Vec<String> = Vec::new();
        for token in &self.tokens {
            groups.extend(token.group.clone());
            if let Kind::Offset { minutes, .. } = &token.kind {
                groups.push(minutes.clone());
            }
        }
        groups
    }

    /// The converted call: the text matched, BigQuery's failures checked in its order, and the value its fields name.
    fn converted(
        &self,
        kind: BigqueryType,
        text: &str,
        zone: Option<&Zone>,
        safe: bool,
    ) -> Emitted {
        let pattern = quoted_text(&self.pattern());
        let groups = self.groups();
        let mandatory = self.tokens.iter().find_map(|token| match token.kind {
            Kind::Number(_) | Kind::Epoch | Kind::Name(_) | Kind::Meridian => token.group.clone(),
            _ => None,
        });
        let unmatched = match &mandatory {
            Some(group) => format!("parsed['{group}'] = ''"),
            None => format!("NOT regexp_full_match({text}, {pattern})"),
        };
        let failures: Vec<String> = std::iter::once(unmatched)
            .chain(self.failures.iter().cloned())
            .collect();
        let value = self.value(kind, zone);
        let any = |conditions: &[String]| match conditions.is_empty() {
            true => None,
            false => Some(vec![conditions.join(" OR ")]),
        };
        let checks = vec![
            (any(&failures), PARSE_ERROR),
            (any(&self.offsets), OFFSET_ERROR),
            (any(&value.fields), FIELD_ERROR),
            (
                value.overflow.map(|condition| vec![condition]),
                DATE_RANGE_ERROR,
            ),
        ];
        let checked = guarded(checks, value.sql, kind, safe);
        match groups.is_empty() {
            true => checked,
            false => Emitted {
                sql: format!(
                    "list_transform([regexp_extract({text}, {pattern}, [{}])], lambda parsed: {})[1]",
                    groups
                        .iter()
                        .map(|group| quoted_text(group))
                        .collect::<Vec<_>>()
                        .join(", "),
                    checked.sql
                ),
                ..checked
            },
        }
    }

    /// The value of `kind` the fields name, with the conditions on fields BigQuery finds out of range and on a result outside its range.
    fn value(&self, kind: BigqueryType, zone: Option<&Zone>) -> Assembled {
        let fields = &self.fields;
        let year = self.year();
        let varies = year != DEFAULT_YEAR;
        let second = fields
            .second
            .as_ref()
            .map_or_else(|| ZERO.to_owned(), |second| format!("least({second}, 59)"));
        let plus = |base: String| match &fields.second {
            None => base,
            Some(second) => format!(
                "{base} + to_microseconds(CASE WHEN {second} = 60 THEN 1000000 ELSE {} END)",
                fields.fraction
            ),
        };
        let hour = self.hour();
        let wall = format!(
            "make_timestamp({year}, {}, {}, {hour}, {}, {second})",
            fields.month, fields.day, fields.minute
        );
        let mut checks: Vec<String> = Vec::new();
        if fields.day != Field::Known(1) && kind != BigqueryType::Time {
            checks.push(format!(
                "{} > day(last_day(make_date({year}, {}, 1)))",
                fields.day, fields.month
            ));
        }
        if fields.twelve_hour && fields.meridian.is_some() && !fields.hour_twelve {
            checks.push(format!("{hour} > 23"));
        }
        if let (Some(second), true) = (&fields.second, fields.second_glibc) {
            checks.push(format!("{second} > 60"));
        }
        let ranged = |sql: String, low: &str, high: &str| {
            varies.then(|| format!("NOT ({sql} BETWEEN {low} AND {high})"))
        };
        let epoch_range = |epoch: &Field| Some(format!("{epoch} NOT BETWEEN {UNIX_SECONDS_RANGE}"));
        let (sql, overflow) = match (kind, &fields.epoch, &fields.offset) {
            (BigqueryType::Date, ..) => (
                format!("make_date({year}, {}, {})", fields.month, fields.day),
                varies.then(|| format!("{year} NOT BETWEEN 1 AND 9999")),
            ),
            (BigqueryType::Time, ..) => (
                plus(format!("make_time({hour}, {}, {second})", fields.minute)),
                None,
            ),
            (BigqueryType::Datetime, Some(epoch), _) => {
                checks.clear();
                (
                    format!("make_timestamp({epoch} * 1000000)"),
                    epoch_range(epoch),
                )
            }
            (BigqueryType::Datetime, None, _) => {
                let local = plus(wall);
                let overflow = ranged(local.clone(), MIN_DATETIME_SQL, MAX_DATETIME_SQL);
                (local, overflow)
            }
            (_, Some(epoch), _) => {
                checks.clear();
                (format!("to_timestamp({epoch})"), epoch_range(epoch))
            }
            (_, None, Some(offset)) => {
                let instant_sql = plus(format!("timezone('UTC', {wall} - to_minutes({offset}))"));
                let overflow = ranged(instant_sql.clone(), MIN_TIMESTAMP_SQL, MAX_TIMESTAMP_SQL);
                (instant_sql, overflow)
            }
            (_, None, None) => {
                let instant_sql = plus(match zone {
                    Some(Zone::Read(read)) => checked_instant(read, &wall),
                    _ => instant(&wall, zone),
                });
                let overflow = ranged(instant_sql.clone(), MIN_TIMESTAMP_SQL, MAX_TIMESTAMP_SQL);
                (instant_sql, overflow)
            }
        };
        Assembled {
            sql,
            fields: checks,
            overflow,
        }
    }

    /// The year the fields name, as GoogleSQL adds a century to it.
    fn year(&self) -> String {
        let fields = &self.fields;
        let century = &fields.century;
        match (fields.use_century, &fields.year) {
            (false, Year::Full(year)) => year.to_string(),
            (false, Year::Small(year)) => format!("({year} + 1900)"),
            (false, Year::Zero) => "1900".to_owned(),
            (true, Year::Full(year)) => format!("({year} - 1900 + ({century}) * 100)"),
            (true, Year::Small(year)) => format!("({year} + ({century}) * 100)"),
            (true, Year::Zero) => format!("({century}) * 100"),
        }
    }

    /// The hour the fields name, twelve added after noon on a 12-hour clock.
    fn hour(&self) -> String {
        let fields = &self.fields;
        match (&fields.meridian, fields.twelve_hour) {
            (Some(meridian), true) => format!(
                "({} + CASE WHEN lower(parsed['{meridian}']) = 'pm' THEN 12 ELSE 0 END)",
                fields.hour
            ),
            _ => fields.hour.to_string(),
        }
    }
}

/// A converted value, the conditions on fields BigQuery finds out of range, and the condition on a result outside its range.
struct Assembled {
    sql: String,
    fields: Vec<String>,
    overflow: Option<String>,
}

fn greedy(width: usize, least: i64, most: i64) -> Number {
    Number {
        width,
        least,
        most,
        reader: Reader::Greedy,
    }
}

fn glibc(width: usize, least: i64, most: i64) -> Number {
    Number {
        width,
        least,
        most,
        reader: Reader::Glibc,
    }
}

/// The largest first digit after which glibc reads a second.
fn leading_digit(number: Number) -> i64 {
    (number.most / DECIMAL_BASE).min(LARGEST_DIGIT)
}

/// The regular expression of one run.
fn token_pattern(token: &Token) -> String {
    let capture = |pattern: String| match &token.group {
        Some(_) => format!("({pattern})"),
        None => pattern,
    };
    match &token.kind {
        Kind::Space => capture(format!("{WHITESPACE}*")),
        Kind::Literal(character) if REGEX_SPECIAL.contains(*character) => format!("\\{character}"),
        Kind::Literal(character) => character.to_string(),
        Kind::Number(number) => capture(match (number.reader, number.width) {
            (Reader::Exact, width) => format!("[0-9]{{{width}}}"),
            (_, 1) => "[0-9]".to_owned(),
            (Reader::Glibc, 2) if leading_digit(*number) < LARGEST_DIGIT => {
                format!("[0-{}][0-9]|[0-9]", leading_digit(*number))
            }
            (_, width) => format!("[0-9]{{1,{width}}}"),
        }),
        Kind::Fraction(None) => "(?:\\.([0-9]+))?".to_owned(),
        Kind::Fraction(Some(places)) => format!("(?:\\.([0-9]{{1,{places}}}))?"),
        Kind::Epoch => format!("(-[0-9]{{1,{}}}|[0-9]{{1,{EPOCH_WIDTH}}})", EPOCH_WIDTH - 1),
        Kind::Name(names) => format!(
            "((?i:{}))",
            names
                .iter()
                .map(|(full, short)| match full.strip_prefix(short) {
                    Some("") | None => (*short).to_owned(),
                    Some(rest) => format!("{short}(?:{rest})?"),
                })
                .collect::<Vec<_>>()
                .join("|")
        ),
        Kind::Meridian => "([AaPp][Mm])".to_owned(),
        Kind::Offset { colon: true, .. } => "(?:Z|([+-][0-9]{2})(?::?([0-9]{2}))?)".to_owned(),
        Kind::Offset { colon: false, .. } => "([+-][0-9]{2})([0-9]{2})?".to_owned(),
    }
}

impl std::fmt::Display for Field {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let int = |group: &str| format!("CAST(parsed['{group}'] AS INTEGER)");
        match self {
            Self::Known(value) => write!(out, "{value}"),
            Self::Int(group) => write!(out, "{}", int(group)),
            Self::Big(group) => write!(out, "CAST(parsed['{group}'] AS BIGINT)"),
            Self::Quarter(group) => write!(out, "(({} - 1) * 3 + 1)", int(group)),
            Self::MonthName(group) => write!(
                out,
                "((instr('{MONTH_ABBREVIATIONS}', lower(left(parsed['{group}'], 3))) + 2) // 3)"
            ),
            Self::TwelveHour(group) => write!(out, "({} % 12)", int(group)),
            Self::ShortCentury(group) => {
                write!(out, "CASE WHEN {} < 69 THEN 20 ELSE 19 END", int(group))
            }
            Self::GlibcYear(group) => write!(
                out,
                "({0} + CASE WHEN {0} < 69 THEN 2000 ELSE 1900 END)",
                int(group)
            ),
            Self::Micros(group) => write!(
                out,
                "CAST(rpad(left(parsed['{group}'], {MICRO_DIGITS}), {MICRO_DIGITS}, '0') AS INTEGER)"
            ),
            Self::MicrosOr(group, before) => write!(
                out,
                "CASE WHEN parsed['{group}'] = '' THEN {before} ELSE {} END",
                Self::Micros(group.clone())
            ),
            Self::Offset(hours, minutes) => write!(
                out,
                "(CASE WHEN parsed['{hours}'] LIKE '-%' THEN -1 ELSE 1 END * (coalesce(TRY_CAST(substr(parsed['{hours}'], 2) AS INTEGER), 0) * 60 + coalesce(TRY_CAST(parsed['{minutes}'] AS INTEGER), 0)))"
            ),
        }
    }
}

/// A literal text read at convert time: BigQuery's error, or DuckDB SQL of the value and the condition on which it leaves BigQuery's range at run time.
enum Folded {
    Error(&'static str),
    Value(String, Option<String>),
}

impl Reading {
    /// The call over literal text, read as BigQuery reads it; `None` where a field has no known value.
    fn folded(
        &self,
        kind: BigqueryType,
        text: &str,
        zone: Option<&Zone>,
        safe: bool,
    ) -> Option<Emitted> {
        let (checks, sql) = match self.fold(kind, text, zone)? {
            Folded::Error(message) => (vec![(Some(Vec::new()), message)], String::new()),
            Folded::Value(sql, overflow) => (
                vec![(overflow.map(|condition| vec![condition]), DATE_RANGE_ERROR)],
                sql,
            ),
        };
        Some(guarded(checks, sql, kind, safe))
    }

    fn fold(&self, kind: BigqueryType, text: &str, zone: Option<&Zone>) -> Option<Folded> {
        let Some(groups) = self.scan(text) else {
            return Some(Folded::Error(PARSE_ERROR));
        };
        if !self.in_range(&groups) {
            return Some(Folded::Error(PARSE_ERROR));
        }
        let fields = &self.fields;
        let value = |field: &Field| field.value(&groups);
        if let Some(offset) = &fields.offset
            && value(offset)?.abs() > MOST_OFFSET_MINUTES
        {
            return Some(Folded::Error(OFFSET_ERROR));
        }
        if let Some(epoch) = &fields.epoch {
            let seconds = value(epoch)?;
            if !(MIN_UNIX_SECONDS..=MAX_UNIX_SECONDS).contains(&seconds) {
                return Some(Folded::Error(DATE_RANGE_ERROR));
            }
            return instant_literal(kind, i128::from(seconds) * MICROS_PER_SECOND);
        }
        let year = self.year_value(&groups)?;
        let (month, day, minute) = (
            value(&fields.month)?,
            value(&fields.day)?,
            value(&fields.minute)?,
        );
        let hour = self.hour_value(&groups)?;
        let second = fields.second.as_ref().map(value).unwrap_or(Some(0))?;
        let out_of_range = (kind != BigqueryType::Time && day > days_in_month(year, month))
            || (fields.twelve_hour
                && fields.meridian.is_some()
                && !fields.hour_twelve
                && hour > LAST_HOUR)
            || (fields.second_glibc && second > LAST_GLIBC_SECOND);
        if out_of_range {
            return Some(Folded::Error(FIELD_ERROR));
        }
        let extra = match second {
            LEAP_SECOND => MICROS_PER_SECOND,
            _ => i128::from(value(&fields.fraction)?),
        };
        let whole = second.min(LAST_SECOND);
        let wall = utc_micros(&format!(
            "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{whole:02}+00:00"
        ))?;
        match (kind, &fields.offset, zone) {
            (BigqueryType::Date, ..) => Some(match (FIRST_YEAR..=LAST_YEAR).contains(&year) {
                true => Folded::Value(
                    temporal(BigqueryType::Date, format!("{year:04}-{month:02}-{day:02}")).sql,
                    None,
                ),
                false => Folded::Error(DATE_RANGE_ERROR),
            }),
            (BigqueryType::Time, ..) => {
                let micros = (wall + extra).rem_euclid(MICROS_PER_DAY);
                let text = civil_text(micros);
                let clock = text
                    .split_once(' ')
                    .map_or(text.as_str(), |(_, clock)| clock);
                Some(Folded::Value(
                    temporal(BigqueryType::Time, clock.to_owned()).sql,
                    None,
                ))
            }
            (BigqueryType::Datetime, ..) => instant_literal(kind, wall + extra),
            (_, Some(offset), _) => instant_literal(
                kind,
                wall - i128::from(value(offset)?) * MICROS_PER_MINUTE + extra,
            ),
            (_, None, None) => instant_literal(kind, wall + extra),
            (_, None, Some(Zone::Offset(minutes))) => instant_literal(
                kind,
                wall - i128::from(*minutes) * MICROS_PER_MINUTE + extra,
            ),
            (_, None, Some(zone)) => {
                let local = format!("TIMESTAMP {}", quoted_text(&civil_text(wall)));
                let at = match zone {
                    Zone::Read(read) => checked_instant(read, &local),
                    _ => instant(&local, Some(zone)),
                };
                let sql = match extra {
                    0 => at,
                    _ => format!("{at} + to_microseconds({extra})"),
                };
                let near_edge = !(FIRST_YEAR < year && year < LAST_YEAR);
                let overflow = near_edge.then(|| {
                    format!("NOT ({sql} BETWEEN {MIN_TIMESTAMP_SQL} AND {MAX_TIMESTAMP_SQL})")
                });
                Some(Folded::Value(sql, overflow))
            }
        }
    }

    /// Whether each number the scan read is in its element's range, and `%s` is no negative zero.
    fn in_range(&self, groups: &Groups) -> bool {
        self.tokens.iter().all(|token| {
            let text = token
                .group
                .as_deref()
                .and_then(|group| captured(groups, group));
            match (&token.kind, text) {
                (Kind::Number(number), Some(text)) => {
                    decimal(text).is_some_and(|value| (number.least..=number.most).contains(&value))
                }
                (Kind::Epoch, Some(text)) => !(text.starts_with('-') && decimal(text) == Some(0)),
                _ => true,
            }
        })
    }

    /// The text BigQuery's parser reads, run by run and without going back, as the groups each run captures; `None` where it fails.
    fn scan(&self, text: &str) -> Option<Groups> {
        let text = text.strip_suffix('\0').unwrap_or(text);
        let chars: Vec<char> = text.chars().collect();
        let mut at = spaces(&chars, 0);
        let mut groups = Groups::new();
        for token in &self.tokens {
            let rest = &chars[at..];
            let (skipped, used) = match &token.kind {
                Kind::Space => (0, spaces(rest, 0)),
                Kind::Literal(character) => (0, (rest.first() == Some(character)).then_some(1)?),
                Kind::Number(number) => (0, number_length(rest, *number)?),
                Kind::Fraction(places) => match rest.first() {
                    Some('.') => {
                        let digits = digit_run(rest.get(1..)?, places.unwrap_or(usize::MAX));
                        (1, (digits > 0).then_some(digits)?)
                    }
                    _ => (0, 0),
                },
                Kind::Epoch => {
                    let sign = usize::from(rest.first() == Some(&'-'));
                    let digits = digit_run(rest.get(sign..)?, EPOCH_WIDTH - sign);
                    (0, (digits > 0).then_some(sign + digits)?)
                }
                Kind::Name(names) => (0, name_length(rest, names)?),
                Kind::Meridian => {
                    let pair: String = rest
                        .get(..2)?
                        .iter()
                        .collect::<String>()
                        .to_ascii_lowercase();
                    (0, [AM, PM].contains(&pair.as_str()).then_some(2)?)
                }
                Kind::Offset { colon, minutes } => {
                    let (hours, minutes_text, used) = offset_parts(rest, *colon)?;
                    groups.push((minutes.clone(), minutes_text));
                    if let Some(group) = &token.group {
                        groups.push((group.clone(), hours));
                    }
                    at += used;
                    continue;
                }
            };
            if let Some(group) = &token.group {
                groups.push((
                    group.clone(),
                    rest[skipped..skipped + used].iter().collect(),
                ));
            }
            at += skipped + used;
        }
        (spaces(&chars, at) == chars.len()).then_some(groups)
    }

    /// The year the fields name from the groups, as `year` writes it.
    fn year_value(&self, groups: &Groups) -> Option<i64> {
        let fields = &self.fields;
        let century = fields.century.value(groups)?;
        let base = |year: &Field| year.value(groups);
        Some(match (fields.use_century, &fields.year) {
            (false, Year::Full(year)) => base(year)?,
            (false, Year::Small(year)) => base(year)? + 1900,
            (false, Year::Zero) => 1900,
            (true, Year::Full(year)) => base(year)? - 1900 + century * 100,
            (true, Year::Small(year)) => base(year)? + century * 100,
            (true, Year::Zero) => century * 100,
        })
    }

    /// The hour the fields name from the groups, as `hour` writes it.
    fn hour_value(&self, groups: &Groups) -> Option<i64> {
        let fields = &self.fields;
        let hour = fields.hour.value(groups)?;
        let afternoon = fields
            .meridian
            .as_deref()
            .and_then(|group| captured(groups, group))
            .is_some_and(|meridian| meridian.eq_ignore_ascii_case(PM));
        Some(match afternoon && fields.twelve_hour {
            true => hour + HOURS_PER_HALF_DAY,
            false => hour,
        })
    }
}

impl Field {
    /// The value the groups give the field; `None` where a group it reads holds no number.
    fn value(&self, groups: &Groups) -> Option<i64> {
        let int = |group: &str| captured(groups, group).and_then(decimal);
        match self {
            Self::Known(value) => Some(*value),
            Self::Int(group) | Self::Big(group) => int(group),
            Self::Quarter(group) => Some((int(group)? - 1) * MONTHS_PER_QUARTER + 1),
            Self::MonthName(group) => {
                let name = captured(groups, group)?
                    .get(..NAME_LETTERS)?
                    .to_ascii_lowercase();
                MONTH_NAMES
                    .iter()
                    .zip(1_i64..)
                    .find(|((_, short), _)| *short == name)
                    .map(|(_, number)| number)
            }
            Self::TwelveHour(group) => Some(int(group)? % HOURS_PER_HALF_DAY),
            Self::ShortCentury(group) => Some(match int(group)? < FIRST_1900S_YEAR {
                true => 20,
                false => 19,
            }),
            Self::GlibcYear(group) => {
                let short = int(group)?;
                Some(short + if short < FIRST_1900S_YEAR { 2000 } else { 1900 })
            }
            Self::Micros(group) => {
                let digits: String = captured(groups, group)?
                    .chars()
                    .take(MICRO_DIGITS)
                    .collect();
                decimal(&format!("{digits:0<MICRO_DIGITS$}"))
            }
            Self::MicrosOr(group, before) => match captured(groups, group)? {
                "" => before.value(groups),
                _ => Self::Micros(group.clone()).value(groups),
            },
            Self::Offset(hours, minutes) => {
                let hours = captured(groups, hours)?;
                let Some(digits) = hours.get(1..).filter(|digits| !digits.is_empty()) else {
                    return Some(0);
                };
                let minutes = match captured(groups, minutes)? {
                    "" => 0,
                    minutes => decimal(minutes)?,
                };
                let sign = if hours.starts_with('-') { -1 } else { 1 };
                Some(sign * (decimal(digits)? * SECONDS_PER_MINUTE + minutes))
            }
        }
    }
}

/// The text a group captured.
fn captured<'a>(groups: &'a Groups, group: &str) -> Option<&'a str> {
    groups
        .iter()
        .find(|(name, _)| name == group)
        .map(|(_, text)| text.as_str())
}

/// Decimal digits, a minus sign before them or not, as a number; `None` for any other text.
fn decimal(text: &str) -> Option<i64> {
    let (sign, digits) = match text.strip_prefix('-') {
        Some(digits) => (-1, digits),
        None => (1, text),
    };
    match digits.is_empty() {
        true => None,
        false => digits.bytes().try_fold(0_i64, |total, byte| {
            byte.is_ascii_digit()
                .then(|| {
                    total
                        .checked_mul(DECIMAL_BASE)?
                        .checked_add(i64::from(byte - b'0'))
                })
                .flatten()
        }),
    }
    .map(|value| sign * value)
}

/// The index after the ASCII whitespace from `at`, vertical tab included.
fn spaces(chars: &[char], at: usize) -> usize {
    at + chars
        .get(at..)
        .unwrap_or_default()
        .iter()
        .take_while(|character| character.is_ascii_whitespace() || **character == '\u{b}')
        .count()
}

/// How many decimal digits start `chars`, at most `most`.
fn digit_run(chars: &[char], most: usize) -> usize {
    chars
        .iter()
        .take(most)
        .take_while(|character| character.is_ascii_digit())
        .count()
}

/// How many characters a number element reads from `chars`, as its reader reads them.
fn number_length(chars: &[char], number: Number) -> Option<usize> {
    let digits = digit_run(chars, number.width);
    match number.reader {
        Reader::Greedy => (digits > 0).then_some(digits),
        Reader::Exact => (digits == number.width).then_some(digits),
        Reader::Glibc => {
            let mut value = i64::from(chars.first()?.to_digit(10)?);
            let mut used = 1;
            while used < number.width && value * DECIMAL_BASE <= number.most {
                let Some(digit) = chars.get(used).and_then(|character| character.to_digit(10))
                else {
                    break;
                };
                value = value * DECIMAL_BASE + i64::from(digit);
                used += 1;
            }
            Some(used)
        }
    }
}

/// How many characters a month or weekday name at the start of `chars` spans, its full name before its abbreviation, in any case.
fn name_length(chars: &[char], names: &[(&str, &str)]) -> Option<usize> {
    let starts = |name: &str| {
        name.len() <= chars.len()
            && name
                .chars()
                .zip(chars)
                .all(|(letter, character)| character.to_ascii_lowercase() == letter)
    };
    names.iter().find_map(|(full, short)| {
        starts(full)
            .then_some(full.len())
            .or_else(|| starts(short).then_some(short.len()))
    })
}

/// A zone offset at the start of `chars` as BigQuery reads one: its sign and hours, its minutes when two digits of at most 59 follow, and how many characters it spans.
fn offset_parts(chars: &[char], colon: bool) -> Option<(String, String, usize)> {
    if colon && chars.first() == Some(&'Z') {
        return Some((String::new(), String::new(), 1));
    }
    let sign = *chars.first().filter(|sign| ['+', '-'].contains(sign))?;
    let two = |at: usize| {
        let pair = chars.get(at..at + 2)?;
        pair.iter()
            .all(char::is_ascii_digit)
            .then(|| pair.iter().collect::<String>())
    };
    let hours = two(1).filter(|hours| decimal(hours).is_some_and(|hours| hours <= LAST_HOUR))?;
    let start = match colon && chars.get(3) == Some(&':') {
        true => 4,
        false => 3,
    };
    let minutes =
        two(start).filter(|minutes| decimal(minutes).is_some_and(|minutes| minutes <= LAST_SECOND));
    Some(match minutes {
        Some(minutes) => (format!("{sign}{hours}"), minutes, start + 2),
        None => (format!("{sign}{hours}"), String::new(), 3),
    })
}

/// The days in a month of a year in the proleptic Gregorian calendar, year 0 a leap year.
fn days_in_month(year: i64, month: i64) -> i64 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A DATETIME or TIMESTAMP literal of microseconds since 1970 in UTC, or BigQuery's error outside its range.
fn instant_literal(kind: BigqueryType, micros: i128) -> Option<Folded> {
    if !(MIN_MICROS..=MAX_MICROS).contains(&micros) {
        return Some(Folded::Error(DATE_RANGE_ERROR));
    }
    let text = civil_text(micros);
    Some(Folded::Value(
        match kind {
            BigqueryType::Datetime => temporal(kind, text).sql,
            _ => temporal(BigqueryType::Timestamp, format!("{text}+00:00")).sql,
        },
        None,
    ))
}

/// Microseconds since 1970 as `YYYY-MM-DD HH:MM:SS[.f]`, the fraction without trailing zeros.
fn civil_text(micros: i128) -> String {
    let days = micros.div_euclid(MICROS_PER_DAY) + 719_468;
    let rest = micros.rem_euclid(MICROS_PER_DAY);
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < SHIFTED_JANUARY {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i128::from(month <= FEBRUARY);
    let seconds = rest / MICROS_PER_SECOND;
    let fraction = rest % MICROS_PER_SECOND;
    let clock = format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    );
    match fraction {
        0 => format!("{year:04}-{month:02}-{day:02} {clock}"),
        _ => {
            let digits = format!("{fraction:06}");
            format!(
                "{year:04}-{month:02}-{day:02} {clock}.{}",
                digits.trim_end_matches('0')
            )
        }
    }
}
