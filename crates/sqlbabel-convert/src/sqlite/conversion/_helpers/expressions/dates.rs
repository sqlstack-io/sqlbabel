//! SQLite's date and time functions to DuckDB: SQLite's `date.c` in Rust for the values conversion knows, folded when every argument is a constant, and DuckDB SQL over a timestamp for a fixture column whose every value it admits.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::support::numbers::number_text;
use crate::sqlite::conversion::_helpers::support::scope::Site;
use crate::sqlite::conversion::_helpers::support::tree::{outside_function, refused_function};
use crate::sqlite::conversion::_helpers::support::values::{
    literal_emitted, reads_alike, real_text, text_sql,
};
use crate::sqlite::conversion::constants::{
    DATE_UNITS, DAY_MS, DOUBLE_ZERO, END_PREFIX, FEBRUARY, JD_GUARD, MAX_JD_MS, MAX_JULIAN_DAY,
    MAX_SECOND_FRACTION, MIDNIGHT_HOUR, MILLISECOND_TOLERANCE, MIN_STAMP_JD_MS, MONTH_UNIT,
    MONTHS_IN_YEAR, NOON_HOUR, SAFE_DAY_OF_MONTH, SHIFT_DAYS, SHIFT_YEAR_LENGTHS, STAMP_PATTERN,
    START_PREFIX, STRFTIME_SPECIFIERS, TIMEDIFF_BASE_JD_MS, UNIX_EPOCH_JD_MS, UNIX_SECONDS_RANGE,
    WEEKDAY_PREFIX, YEAR_UNIT, YMD_MONTH_WRAP,
};
use crate::sqlite::conversion::models::{Emitted, Literal, StorageClass};

/// A refusal of the function `name` for arguments outside its rule.
fn outside(name: &str, reason: &str) -> Refusal {
    outside_function(name, reason.to_owned())
}

/// Whether `sqlite3Isspace` skips `byte`.
fn space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// The byte at `at`, 0 past the end as at C's terminating NUL.
fn byte(z: &[u8], at: usize) -> u8 {
    z.get(at).copied().unwrap_or(0)
}

/// The bytes from `at`, none past the end.
fn from(z: &[u8], at: usize) -> &[u8] {
    z.get(at..).unwrap_or_default()
}

/// One integer SQLite's `getDigits` reads: its digit count, least and greatest value, and the separator after it, 0 for none.
#[derive(Clone, Copy, Debug)]
struct Field {
    width: usize,
    least: i32,
    most: i32,
    then: u8,
}

/// A `Field` of `width` digits from `least` to `most`, then `then`.
fn field(width: usize, least: i32, most: i32, then: u8) -> Field {
    Field {
        width,
        least,
        most,
        then,
    }
}

/// SQLite's `getDigits`: the integers `fields` describe, `None` unless it reads them all.
fn digits<const N: usize>(z: &[u8], fields: [Field; N]) -> Option<[i32; N]> {
    let mut at = 0;
    let mut values = [0; N];
    for (slot, spec) in values.iter_mut().zip(fields) {
        let mut value = 0;
        for _ in 0..spec.width {
            let digit = byte(z, at);
            if !digit.is_ascii_digit() {
                return None;
            }
            value = value * 10 + i32::from(digit - b'0');
            at += 1;
        }
        if value < spec.least || value > spec.most || (spec.then != 0 && byte(z, at) != spec.then) {
            return None;
        }
        *slot = value;
        at += 1;
    }
    Some(values)
}

/// Text as `sqlite3AtoF` reads a whole number from it, `None` when it is not one; a refusal past the digits both engines read alike.
fn atof(z: &[u8], name: &str) -> Result<Option<f64>, Refusal> {
    let Ok(text) = std::str::from_utf8(z) else {
        return Ok(None);
    };
    let read = number_text(text);
    match (read.whole, reads_alike(text)) {
        (false, _) => Ok(None),
        (true, true) => Ok(Some(read.value)),
        (true, false) => Err(outside(
            name,
            "no rule reads a time as a number of more than 19 digits or beyond a double's normal range",
        )),
    }
}

/// The days of month `month` of `year`, SQLite's `daysOfMonth`.
fn days_of_month(year: i32, month: i32) -> i32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        FEBRUARY if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        FEBRUARY => 28,
        _ => 30,
    }
}

/// Whether `iJD` is a moment SQLite's `validJulianDay` accepts.
fn valid_julian_day(jd: i64) -> bool {
    (0..=MAX_JD_MS).contains(&jd)
}

/// SQLite's `DateTime`: a moment as `iJD`, milliseconds of the Julian day, and as calendar fields, each part valid while its flag is set.
#[derive(Clone, Copy, Debug, Default)]
struct DateTime {
    jd: i64,
    year: i32,
    month: i32,
    day: i32,
    hour: i32,
    minute: i32,
    second: f64,
    tz: i32,
    valid_jd: bool,
    raw_s: bool,
    valid_ymd: bool,
    valid_hms: bool,
    is_error: bool,
    use_subsec: bool,
    floor: i32,
}

impl DateTime {
    /// `datetimeError`: every field cleared and the error set.
    fn error(&mut self) {
        *self = Self {
            is_error: true,
            ..Self::default()
        };
    }

    /// `clearYMD_HMS_TZ`.
    fn clear(&mut self) {
        self.valid_ymd = false;
        self.valid_hms = false;
        self.tz = 0;
    }

    /// `parseTimezone`: a `±HH:MM` or `Z` suffix with space around it; whether it fails.
    fn parse_timezone(&mut self, z: &[u8]) -> bool {
        let mut at = 0;
        while space(byte(z, at)) {
            at += 1;
        }
        self.tz = 0;
        let sign = match byte(z, at) {
            b'-' => -1,
            b'+' => 1,
            b'Z' | b'z' => {
                at += 1;
                0
            }
            other => return other != 0,
        };
        if sign != 0 {
            at += 1;
            let Some([hours, minutes]) =
                digits(from(z, at), [field(2, 0, 14, b':'), field(2, 0, 59, 0)])
            else {
                return true;
            };
            at += 5;
            self.tz = sign * (minutes + hours * 60);
        }
        while space(byte(z, at)) {
            at += 1;
        }
        byte(z, at) != 0
    }

    /// `parseHhMmSs`: `HH:MM`, `HH:MM:SS` or `HH:MM:SS.F...`, then a time zone; whether it fails.
    fn parse_hh_mm_ss(&mut self, z: &[u8]) -> bool {
        let Some([hour, minute]) = digits(z, [field(2, 0, 24, b':'), field(2, 0, 59, 0)]) else {
            return true;
        };
        let mut at = 5;
        let mut second = 0;
        let mut fraction = 0.0;
        if byte(z, at) == b':' {
            at += 1;
            let Some([whole]) = digits(from(z, at), [field(2, 0, 59, 0)]) else {
                return true;
            };
            second = whole;
            at += 2;
            if byte(z, at) == b'.' && byte(z, at + 1).is_ascii_digit() {
                let mut scale = 1.0;
                at += 1;
                while byte(z, at).is_ascii_digit() {
                    fraction = fraction * 10.0 + f64::from(byte(z, at)) - f64::from(b'0');
                    scale *= 10.0;
                    at += 1;
                }
                fraction = (fraction / scale).min(MAX_SECOND_FRACTION);
            }
        }
        if hour == MIDNIGHT_HOUR && (minute != 0 || second != 0 || fraction != DOUBLE_ZERO) {
            return true;
        }
        self.valid_jd = false;
        self.raw_s = false;
        self.valid_hms = true;
        self.hour = hour;
        self.minute = minute;
        self.second = f64::from(second) + fraction;
        self.parse_timezone(from(z, at))
    }

    /// `computeJD`: `iJD` from the fields, 2000-01-01 without a date; an error outside the years -4713 to 9999 or for a raw number.
    fn compute_jd(&mut self) {
        if self.valid_jd {
            return;
        }
        let (mut year, mut month, day) = match self.valid_ymd {
            true => (self.year, self.month, self.day),
            false => {
                let mut day = 1;
                if self.valid_hms && self.hour == MIDNIGHT_HOUR {
                    self.hour = 0;
                    day = 2;
                }
                (2000, 1, day)
            }
        };
        if !(-4713..=9999).contains(&year) || self.raw_s {
            self.error();
            return;
        }
        if month <= FEBRUARY {
            year -= 1;
            month += MONTHS_IN_YEAR;
        }
        let a = (year + 4800) / 100;
        let b = 38 - a + (a / 4);
        let x1 = 36525 * (year + 4716) / 100;
        let x2 = 306_001 * (month + 1) / 10000;
        self.jd = ((f64::from(x1 + x2 + day + b) - 1524.5) * 86_400_000.0) as i64;
        self.valid_jd = true;
        if self.valid_hms {
            self.jd += i64::from(self.hour * 3_600_000 + self.minute * 60_000)
                + (self.second * 1000.0 + 0.5) as i64;
            if self.tz != 0 {
                self.jd -= i64::from(self.tz * 60_000);
                self.valid_ymd = false;
                self.valid_hms = false;
                self.tz = 0;
            }
        }
    }

    /// `computeFloor`: the days the day of month runs past the month's end.
    fn compute_floor(&mut self) {
        let most = days_of_month(self.year, self.month);
        self.floor = if self.day > most { self.day - most } else { 0 };
    }

    /// The month brought back into 1 to 12, carrying into the year, as the month modifiers do.
    fn normalize_month(&mut self) {
        let carry = match self.month > 0 {
            true => (self.month - 1) / 12,
            false => (self.month - 12) / 12,
        };
        self.year += carry;
        self.month -= carry * 12;
    }

    /// `parseYyyyMmDd`: `[-]YYYY-MM-DD`, then optionally space or `T` and a time; whether it fails.
    fn parse_yyyy_mm_dd(&mut self, z: &[u8]) -> bool {
        let negative = byte(z, 0) == b'-';
        let z = if negative { from(z, 1) } else { z };
        let Some([mut year, mut month, mut day]) = digits(
            z,
            [
                field(4, 0, 14712, b'-'),
                field(2, 1, 12, b'-'),
                field(2, 1, 31, 0),
            ],
        ) else {
            return true;
        };
        let mut at = 10;
        while space(byte(z, at)) || byte(z, at) == b'T' {
            at += 1;
        }
        if !self.parse_hh_mm_ss(from(z, at)) {
            if self.hour == MIDNIGHT_HOUR {
                let most = days_of_month(year, month);
                self.hour = 0;
                day += 1;
                if day > most {
                    day -= most;
                    month += 1;
                    if month > MONTHS_IN_YEAR {
                        month = 1;
                        year += 1;
                    }
                }
            }
        } else if byte(z, at) == 0 {
            self.valid_hms = false;
        } else {
            return true;
        }
        self.valid_jd = false;
        self.valid_ymd = true;
        self.year = if negative { -year } else { year };
        self.month = month;
        self.day = day;
        self.compute_floor();
        if self.tz != 0 {
            self.compute_jd();
        }
        false
    }

    /// `setRawDateNumber`: a number, a Julian day when in range.
    fn set_raw(&mut self, r: f64) {
        self.second = r;
        self.raw_s = true;
        if (0.0..MAX_JULIAN_DAY).contains(&r) {
            self.jd = (r * 86_400_000.0 + 0.5) as i64;
            self.valid_jd = true;
        }
    }

    /// `parseDateOrTime`: a date and time, a time, or a number; whether it fails. `now` and `subsec` read the clock, which no rule converts.
    fn parse_date_or_time(&mut self, text: &str, name: &str) -> Result<bool, Refusal> {
        let z = text.as_bytes();
        if !self.parse_yyyy_mm_dd(z) || !self.parse_hh_mm_ss(z) {
            return Ok(false);
        }
        if ["now", "subsec", "subsecond"]
            .iter()
            .any(|clock| text.eq_ignore_ascii_case(clock))
        {
            return Err(outside(
                name,
                "the time string reads the clock, which changes from run to run",
            ));
        }
        match atof(z, name)? {
            Some(r) => {
                self.set_raw(r);
                Ok(false)
            }
            None => Ok(true),
        }
    }

    /// `computeYMD`: the date from `iJD`, 2000-01-01 without one; an error past SQLite's range.
    fn compute_ymd(&mut self) {
        if self.valid_ymd {
            return;
        }
        if !self.valid_jd {
            self.year = 2000;
            self.month = 1;
            self.day = 1;
        } else if !valid_julian_day(self.jd) {
            self.error();
            return;
        } else {
            let z = ((self.jd + 43_200_000) / DAY_MS) as i32;
            let alpha = ((f64::from(z) + 32044.75) / 36524.25) as i32 - 52;
            let a = z + 1 + alpha - ((alpha + 100) / 4) + 25;
            let b = a + 1524;
            let c = ((f64::from(b) - 122.1) / 365.25) as i32;
            let d = (36525 * (c & 32767)) / 100;
            let e = (f64::from(b - d) / 30.6001) as i32;
            let x1 = (30.6001 * f64::from(e)) as i32;
            self.day = b - d - x1;
            self.month = if e < YMD_MONTH_WRAP { e - 1 } else { e - 13 };
            self.year = if self.month > FEBRUARY {
                c - 4716
            } else {
                c - 4715
            };
        }
        self.valid_ymd = true;
    }

    /// `computeHMS`: the time of day from `iJD`.
    fn compute_hms(&mut self) {
        if self.valid_hms {
            return;
        }
        self.compute_jd();
        let day_ms = ((self.jd + 43_200_000) % DAY_MS) as i32;
        self.second = f64::from(day_ms % 60_000) / 1000.0;
        let day_min = day_ms / 60_000;
        self.minute = day_min % 60;
        self.hour = day_min / 60;
        self.raw_s = false;
        self.valid_hms = true;
    }

    /// `computeYMD_HMS`.
    fn compute_ymd_hms(&mut self) {
        self.compute_ymd();
        self.compute_hms();
    }

    /// `autoAdjustDate`: a raw number as a Julian day when in range, else as Unix seconds when in range.
    fn auto_adjust(&mut self) {
        if !self.raw_s || self.valid_jd {
            self.raw_s = false;
        } else if self.second >= UNIX_SECONDS_RANGE.0 && self.second <= UNIX_SECONDS_RANGE.1 {
            let r = self.second * 1000.0 + UNIX_EPOCH_JD_MS as f64;
            self.clear();
            self.jd = (r + 0.5) as i64;
            self.valid_jd = true;
            self.raw_s = false;
        }
    }

    /// The days since the moment's 1 January, `daysAfterJan01`.
    fn days_after_jan01(&self) -> i64 {
        let mut jan01 = *self;
        jan01.valid_jd = false;
        jan01.month = 1;
        jan01.day = 1;
        jan01.compute_jd();
        (self.jd - jan01.jd + 43_200_000) / DAY_MS
    }

    /// The day of the week from Monday, `daysAfterMonday`.
    fn days_after_monday(&self) -> i64 {
        ((self.jd + 43_200_000) / DAY_MS) % 7
    }

    /// The day of the week from Sunday, `daysAfterSunday`.
    fn days_after_sunday(&self) -> i64 {
        ((self.jd + 129_600_000) / DAY_MS) % 7
    }

    /// The Thursday of the moment's ISO week, by which `%G`, `%g` and `%V` count.
    fn thursday(&self) -> Self {
        let mut thursday = *self;
        thursday.jd += (3 - self.days_after_monday()) * DAY_MS;
        thursday.valid_ymd = false;
        thursday.compute_ymd();
        thursday
    }
}

/// The calendar unit `start of` and `end of` move to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Unit {
    Day,
    Month,
    Year,
}

impl Unit {
    /// The unit a modifier names after `start of ` or `end of `.
    fn named(text: &str) -> Option<Self> {
        match text {
            "day" => Some(Self::Day),
            "month" => Some(Self::Month),
            "year" => Some(Self::Year),
            _ => None,
        }
    }

    /// The unit as DuckDB's `date_trunc` names it.
    fn part(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Month => "month",
            Self::Year => "year",
        }
    }
}

/// A modifier as `parseModifier` reads its text; whether it applies may depend on the moment.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Auto,
    Ceiling,
    Floor,
    JulianDay,
    UnixEpoch,
    Subsec,
    Local,
    EndOf(Unit),
    StartOf(Unit),
    Weekday(i64, bool),
    Time(i64),
    Ymd {
        negative: bool,
        years: i32,
        months: i32,
        days: i32,
        time: Option<i64>,
    },
    Count(usize, f64),
}

/// The modifier `text` at argument `index`, as `parseModifier` reads it; `None` when it applies to no moment.
fn parse_step(text: &str, index: usize, name: &str) -> Result<Option<Step>, Refusal> {
    let lower = text.to_ascii_lowercase();
    let first = index == 1;
    Ok(match lower.as_str() {
        "auto" => first.then_some(Step::Auto),
        "ceiling" => Some(Step::Ceiling),
        "floor" => Some(Step::Floor),
        "julianday" => first.then_some(Step::JulianDay),
        "unixepoch" => first.then_some(Step::UnixEpoch),
        "localtime" | "utc" => Some(Step::Local),
        "subsec" | "subsecond" => Some(Step::Subsec),
        _ => match lower.as_bytes().first().copied().unwrap_or(0) {
            b'e' => lower
                .strip_prefix(END_PREFIX)
                .and_then(Unit::named)
                .map(Step::EndOf),
            b's' => lower
                .strip_prefix(START_PREFIX)
                .and_then(Unit::named)
                .map(Step::StartOf),
            b'w' => weekday(text, name)?,
            b'+' | b'-' | b'0'..=b'9' => shift(text.as_bytes(), name)?,
            _ => None,
        },
    })
}

/// `weekday N`: the next day `N` of the week from Sunday, or with a minus the last.
fn weekday(text: &str, name: &str) -> Result<Option<Step>, Refusal> {
    let start = WEEKDAY_PREFIX.len();
    let named = text
        .get(..start)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(WEEKDAY_PREFIX));
    let rest = text.as_bytes().get(start..).unwrap_or_default();
    let Some(r) = atof(rest, name)?.filter(|_| named) else {
        return Ok(None);
    };
    let day = r as i32;
    let whole = r == DOUBLE_ZERO || r.to_bits() == f64::from(day).to_bits();
    Ok(((-6.0..=6.0).contains(&r) && whole)
        .then(|| Step::Weekday(i64::from(day.abs()), rest.contains(&b'-'))))
}

/// The time a `±HH:MM[:SS[.F...]]` modifier adds, as `parseModifier` computes it.
fn time_of(z: &[u8], negative: bool) -> Option<i64> {
    let z = match byte(z, 0).is_ascii_digit() {
        true => z,
        false => from(z, 1),
    };
    let mut time = DateTime::default();
    if time.parse_hh_mm_ss(z) {
        return None;
    }
    time.compute_jd();
    time.jd -= 43_200_000;
    let day = time.jd / DAY_MS;
    time.jd -= day * DAY_MS;
    Some(if negative { -time.jd } else { time.jd })
}

/// The modifiers starting with a sign or a digit: `±YYYY-MM-DD[ HH:MM[:SS]]`, `±HH:MM[:SS[.F...]]` and `N units`.
fn shift(z: &[u8], name: &str) -> Result<Option<Step>, Refusal> {
    let negative = z[0] == b'-';
    let mut n = 1;
    while n < z.len() {
        let c = z[n];
        if c == b':' || space(c) {
            break;
        }
        if c == b'-'
            && SHIFT_YEAR_LENGTHS.contains(&n)
            && digits(&z[1..], [field(n - 1, 0, 14712, 0)]).is_some()
        {
            break;
        }
        n += 1;
    }
    let Some(r) = atof(&z[..n], name)? else {
        return Ok(None);
    };
    if byte(z, n) == b'-' {
        if !matches!(z[0], b'+' | b'-') {
            return Ok(None);
        }
        let fields = digits(
            &z[1..],
            [
                field(n - 1, 0, 14712, b'-'),
                field(2, 0, 12, b'-'),
                field(2, 0, 31, 0),
            ],
        );
        let z = match n == SHIFT_YEAR_LENGTHS[0] {
            true => z,
            false => &z[1..],
        };
        let Some([years, months, days]) = fields else {
            return Ok(None);
        };
        if months >= MONTHS_IN_YEAR || days >= SHIFT_DAYS {
            return Ok(None);
        }
        let time = match byte(z, 11) {
            0 => None,
            c if space(c)
                && digits(from(z, 12), [field(2, 0, 24, b':'), field(2, 0, 59, 0)]).is_some() =>
            {
                match time_of(from(z, 12), negative) {
                    Some(time) => Some(time),
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        return Ok(Some(Step::Ymd {
            negative,
            years,
            months,
            days,
            time,
        }));
    }
    if byte(z, n) == b':' {
        return Ok(time_of(z, negative).map(Step::Time));
    }
    let mut rest = from(z, n);
    while space(byte(rest, 0)) {
        rest = &rest[1..];
    }
    if !(3..=10).contains(&rest.len()) {
        return Ok(None);
    }
    let mut length = rest.len();
    if rest[length - 1].eq_ignore_ascii_case(&b's') {
        length -= 1;
    }
    let unit = DATE_UNITS.iter().position(|(unit, limit, _)| {
        unit.len() == length
            && rest[..length].eq_ignore_ascii_case(unit.as_bytes())
            && r > -f64::from(*limit)
            && r < f64::from(*limit)
    });
    Ok(unit.map(|unit| Step::Count(unit, r)))
}

/// What a count modifier adds: the whole months the month and year units move, and the milliseconds of the rest, as `parseModifier` rounds them.
fn count_parts(unit: usize, r: f64) -> (i32, i64) {
    let rounder = if r < DOUBLE_ZERO { -0.5 } else { 0.5 };
    let whole = r as i32;
    let (months, rest) = match unit {
        MONTH_UNIT => (whole, r - f64::from(whole)),
        YEAR_UNIT => (whole * MONTHS_IN_YEAR, r - f64::from(whole)),
        _ => (0, r),
    };
    let millis = (rest * 1000.0 * f64::from(DATE_UNITS[unit].2) + rounder) as i64;
    (months, millis)
}

impl DateTime {
    /// `step` applied to the moment as `parseModifier` applies it; whether it succeeds.
    fn apply(&mut self, step: Step) -> bool {
        let p = self;
        match step {
            Step::Auto => p.auto_adjust(),
            Step::Ceiling => {
                p.compute_jd();
                p.clear();
                p.floor = 0;
            }
            Step::Floor => {
                p.compute_jd();
                p.jd -= i64::from(p.floor) * DAY_MS;
                p.clear();
            }
            Step::JulianDay => {
                if !(p.valid_jd && p.raw_s) {
                    return false;
                }
                p.raw_s = false;
            }
            Step::UnixEpoch => {
                let r = p.second * 1000.0 + UNIX_EPOCH_JD_MS as f64;
                if !p.raw_s || !(0.0..(MAX_JD_MS + 1) as f64).contains(&r) {
                    return false;
                }
                p.clear();
                p.jd = (r + 0.5) as i64;
                p.valid_jd = true;
                p.raw_s = false;
            }
            Step::Subsec => p.use_subsec = true,
            Step::Local => return false,
            Step::EndOf(unit) | Step::StartOf(unit) => {
                if !p.valid_jd && !p.valid_ymd && !p.valid_hms {
                    return false;
                }
                p.boundary(unit, matches!(step, Step::EndOf(_)));
            }
            Step::Weekday(day, back) => {
                p.compute_ymd_hms();
                p.tz = 0;
                p.valid_jd = false;
                p.compute_jd();
                let mut z = p.days_after_sunday();
                if z != day {
                    if z > day {
                        z -= 7;
                    }
                    p.jd += (day - z) * DAY_MS;
                    if back {
                        p.jd -= 7 * DAY_MS;
                    }
                }
                p.clear();
            }
            Step::Time(millis) => {
                p.compute_jd();
                p.clear();
                p.jd += millis;
            }
            Step::Ymd {
                negative,
                years,
                months,
                days,
                time,
            } => {
                p.compute_ymd_hms();
                p.valid_jd = false;
                let (sign, days) = if negative { (-1, -days) } else { (1, days) };
                p.year += sign * years;
                p.month += sign * months;
                p.normalize_month();
                p.compute_floor();
                p.compute_jd();
                p.valid_hms = false;
                p.valid_ymd = false;
                p.jd += i64::from(days) * DAY_MS;
                if let Some(time) = time {
                    p.compute_jd();
                    p.clear();
                    p.jd += time;
                }
            }
            Step::Count(unit, r) => {
                p.compute_jd();
                p.floor = 0;
                let (months, millis) = count_parts(unit, r);
                if matches!(unit, MONTH_UNIT | YEAR_UNIT) {
                    p.compute_ymd_hms();
                    match unit {
                        MONTH_UNIT => {
                            p.month += months;
                            p.normalize_month();
                        }
                        _ => p.year += months / 12,
                    }
                    p.compute_floor();
                    p.valid_jd = false;
                }
                p.compute_jd();
                p.jd += millis;
                p.clear();
            }
        }
        true
    }

    /// `start of` and `end of` a day, month or year.
    fn boundary(&mut self, unit: Unit, end: bool) {
        let p = self;
        p.compute_ymd();
        p.valid_hms = true;
        (p.hour, p.minute, p.second) = match end {
            true => (23, 59, 59.999),
            false => (0, 0, 0.0),
        };
        p.raw_s = false;
        p.tz = 0;
        p.valid_jd = false;
        match (unit, end) {
            (Unit::Day, _) => {}
            (Unit::Month, false) => p.day = 1,
            (Unit::Year, false) => (p.month, p.day) = (1, 1),
            (Unit::Year, true) => (p.month, p.day) = (12, 31),
            (Unit::Month, true) => {
                p.day = 1;
                p.month += 1;
                if p.month > MONTHS_IN_YEAR {
                    p.year += 1;
                    p.month = 1;
                }
                p.compute_floor();
                p.compute_jd();
                p.jd -= i64::from(p.floor + 1) * DAY_MS;
                p.clear();
            }
        }
    }
}

/// `isDate`: the moment a time string and its modifiers name, `None` where SQLite's function returns NULL; `observe` sees the moment before and after each modifier.
fn date_of(
    input: Option<&Literal>,
    steps: &[Step],
    name: &str,
    observe: &mut dyn FnMut(usize, &DateTime, &DateTime) -> Result<(), Refusal>,
) -> Result<Option<DateTime>, Refusal> {
    let mut p = DateTime::default();
    match input {
        None => return Ok(None),
        Some(Literal::Integer(integer)) => p.set_raw(*integer as f64),
        Some(Literal::Real(real)) => p.set_raw(*real),
        Some(Literal::Text(text)) => {
            if p.parse_date_or_time(text, name)? {
                return Ok(None);
            }
        }
        Some(Literal::Blob(_)) => return Err(outside(name, "no rule reads a blob as a time")),
    }
    for (index, step) in steps.iter().enumerate() {
        let before = p;
        if !p.apply(*step) {
            return Ok(None);
        }
        if p.jd.unsigned_abs() > JD_GUARD {
            return Err(outside(name, "the modifiers move the time past 64 bits"));
        }
        observe(index, &before, &p)?;
    }
    p.compute_jd();
    if p.is_error || !valid_julian_day(p.jd) {
        return Ok(None);
    }
    if steps.is_empty() && p.valid_ymd && p.day > SAFE_DAY_OF_MONTH {
        p.valid_ymd = false;
    }
    Ok(Some(p))
}

/// The date as `dateFunc` writes it: `YYYY-MM-DD`, a minus before a year below 0.
fn date_text(p: &mut DateTime) -> String {
    p.compute_ymd();
    let sign = if p.year < 0 { "-" } else { "" };
    format!(
        "{sign}{:04}-{:02}-{:02}",
        p.year.unsigned_abs() % 10000,
        p.month % 100,
        p.day % 100
    )
}

/// The time of day as `timeFunc` writes it: `HH:MM:SS`, with milliseconds after `subsec`.
fn time_text(p: &mut DateTime) -> String {
    p.compute_hms();
    let seconds = match p.use_subsec {
        true => {
            let millis = (1000.0 * p.second + 0.5) as i32;
            format!("{:02}.{:03}", millis / 1000 % 100, millis % 1000)
        }
        false => format!("{:02}", (p.second as i32) % 100),
    };
    format!("{:02}:{:02}:{seconds}", p.hour % 100, p.minute % 100)
}

/// Seconds as C's `%06.3f` writes them, where the double is a whole number of milliseconds, so SQLite's rounding cannot differ from Rust's.
fn seconds_text(seconds: f64, name: &str) -> Result<String, Refusal> {
    let millis = seconds * 1000.0;
    match (millis - millis.round()).abs() < MILLISECOND_TOLERANCE {
        true => Ok(format!("{seconds:06.3}")),
        false => Err(outside(
            name,
            "no rule writes fractional seconds of more than three digits as SQLite's printf rounds them",
        )),
    }
}

/// `strftimeFunc`'s text for `format`, `None` for a conversion it does not know, which makes it NULL.
fn strftime_text(format: &str, p: &mut DateTime, name: &str) -> Result<Option<String>, Refusal> {
    p.compute_jd();
    p.compute_ymd_hms();
    let mut out = String::with_capacity(format.len());
    let mut characters = format.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            out.push(character);
            continue;
        }
        let Some(conversion) = characters.next().filter(char::is_ascii) else {
            return Ok(None);
        };
        let conversion = conversion as u8;
        let hour12 = match p.hour {
            0 => NOON_HOUR,
            hour if hour > NOON_HOUR => hour - NOON_HOUR,
            hour => hour,
        };
        let piece = match conversion {
            b'd' => format!("{:02}", p.day),
            b'e' => format!("{:2}", p.day),
            b'f' => seconds_text(p.second.min(59.999), name)?,
            b'F' => format!("{:04}-{:02}-{:02}", p.year, p.month, p.day),
            b'G' => format!("{:04}", p.thursday().year),
            b'g' => format!("{:02}", p.thursday().year % 100),
            b'H' => format!("{:02}", p.hour),
            b'k' => format!("{:2}", p.hour),
            b'I' => format!("{hour12:02}"),
            b'l' => format!("{hour12:2}"),
            b'j' => format!("{:03}", p.days_after_jan01() + 1),
            b'J' => {
                return Err(outside(
                    name,
                    "no rule writes %J as SQLite's printf writes 16 digits",
                ));
            }
            b'm' => format!("{:02}", p.month),
            b'M' => format!("{:02}", p.minute),
            b'p' => (if p.hour >= NOON_HOUR { "PM" } else { "AM" }).to_owned(),
            b'P' => (if p.hour >= NOON_HOUR { "pm" } else { "am" }).to_owned(),
            b'R' => format!("{:02}:{:02}", p.hour, p.minute),
            b's' if p.use_subsec => format!("{:.3}", (p.jd - UNIX_EPOCH_JD_MS) as f64 / 1000.0),
            b's' => (p.jd / 1000 - UNIX_EPOCH_JD_MS / 1000).to_string(),
            b'S' => format!("{:02}", p.second as i32),
            b'T' => format!("{:02}:{:02}:{:02}", p.hour, p.minute, p.second as i32),
            b'u' | b'w' => match (p.days_after_sunday(), conversion) {
                (0, b'u') => "7".to_owned(),
                (day, _) => day.to_string(),
            },
            b'U' => format!(
                "{:02}",
                (p.days_after_jan01() - p.days_after_sunday() + 7) / 7
            ),
            b'V' => format!("{:02}", p.thursday().days_after_jan01() / 7 + 1),
            b'W' => format!(
                "{:02}",
                (p.days_after_jan01() - p.days_after_monday() + 7) / 7
            ),
            b'Y' => format!("{:04}", p.year),
            b'%' => "%".to_owned(),
            _ => return Ok(None),
        };
        out.push_str(&piece);
    }
    Ok(Some(out))
}

/// `timediffFunc`: the years, months, days and time to add to `d2` to reach `d1`, as `+YYYY-MM-DD HH:MM:SS.SSS`.
fn timediff_text(mut d1: DateTime, mut d2: DateTime, name: &str) -> Result<String, Refusal> {
    d1.compute_ymd_hms();
    d2.compute_ymd_hms();
    let forward = d1.jd >= d2.jd;
    let (mut years, mut months) = match forward {
        true => (d1.year - d2.year, d1.month - d2.month),
        false => (d2.year - d1.year, d2.month - d1.month),
    };
    if years != 0 {
        d2.year = d1.year;
        d2.valid_jd = false;
        d2.compute_jd();
    }
    if months < 0 {
        years -= 1;
        months += 12;
    }
    if months != 0 {
        d2.month = d1.month;
        d2.valid_jd = false;
        d2.compute_jd();
    }
    while (forward && d1.jd < d2.jd) || (!forward && d1.jd > d2.jd) {
        months -= 1;
        if months < 0 {
            months = 11;
            years -= 1;
        }
        d2.month += if forward { -1 } else { 1 };
        if d2.month < 1 {
            d2.month = 12;
            d2.year -= 1;
        } else if d2.month > MONTHS_IN_YEAR {
            d2.month = 1;
            d2.year += 1;
        }
        d2.valid_jd = false;
        d2.compute_jd();
    }
    d1.jd = match forward {
        true => d1.jd - d2.jd,
        false => d2.jd - d1.jd,
    } + TIMEDIFF_BASE_JD_MS;
    d1.clear();
    d1.compute_ymd_hms();
    let sign = if forward { '+' } else { '-' };
    Ok(format!(
        "{sign}{years:04}-{months:02}-{:02} {:02}:{:02}:{}",
        d1.day - 1,
        d1.hour,
        d1.minute,
        seconds_text(d1.second, name)?
    ))
}

/// What a date and time function returns of its moment.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Output<'a> {
    Date,
    Time,
    DateTime,
    JulianDay,
    UnixEpoch,
    Format(&'a str),
}

impl Output<'_> {
    /// The function's value for the moment, as SQLite computes it.
    fn value(self, mut p: DateTime, name: &str) -> Result<Option<Literal>, Refusal> {
        Ok(Some(match self {
            Self::Date => Literal::Text(date_text(&mut p)),
            Self::Time => Literal::Text(time_text(&mut p)),
            Self::DateTime => Literal::Text(format!("{} {}", date_text(&mut p), time_text(&mut p))),
            Self::JulianDay => Literal::Real(p.jd as f64 / DAY_MS as f64),
            Self::UnixEpoch if p.use_subsec => {
                Literal::Real((p.jd - UNIX_EPOCH_JD_MS) as f64 / 1000.0)
            }
            Self::UnixEpoch => Literal::Integer(p.jd / 1000 - UNIX_EPOCH_JD_MS / 1000),
            Self::Format(format) => match strftime_text(format, &mut p, name)? {
                Some(text) => Literal::Text(text),
                None => return Ok(None),
            },
        }))
    }
}

/// A constant argument's text as `sqlite3_value_text` gives it, `None` for NULL; a refusal for a value conversion does not know.
fn constant_text(arg: &Emitted, name: &str, what: &str) -> Result<Option<String>, Refusal> {
    let values = match (arg.constant, arg.values.as_deref()) {
        (true, Some([value])) => value.as_ref(),
        _ => {
            return Err(outside(
                name,
                &format!("no rule converts a {what} that is not a constant"),
            ));
        }
    };
    match values {
        None => Ok(None),
        Some(Literal::Text(text)) if !text.contains('\0') => Ok(Some(text.clone())),
        Some(Literal::Integer(integer)) => Ok(Some(integer.to_string())),
        Some(Literal::Real(real)) => real_text(*real).map(Some).ok_or_else(|| {
            outside(
                name,
                &format!("no rule shows the {what}'s real is written as SQLite writes it"),
            )
        }),
        Some(_) => Err(outside(
            name,
            &format!("no rule reads a blob or text holding NUL as a {what}"),
        )),
    }
}

/// The function's value at every row of a fixture column, or of a constant once.
fn folded(value: Option<Literal>) -> Emitted {
    literal_emitted(value)
}

/// A date and time function call: folded when every argument is a constant, written over a DuckDB timestamp for a fixture column of times.
pub(crate) fn date_call(name: &str, args: &[Emitted], _site: Site<'_>) -> Result<Emitted, Refusal> {
    let (format, args) = match (name, args.split_first()) {
        ("timediff", _) => return timediff(args),
        ("strftime", Some((format, rest))) => (Some(format), rest),
        ("strftime", None) => {
            return Err(refused_function(name, "strftime takes a format".to_owned()));
        }
        _ => (None, args),
    };
    let Some((input, modifiers)) = args.split_first() else {
        return Err(outside(
            name,
            "with no time string the function reads the clock, which changes from run to run",
        ));
    };
    let mut steps = Vec::with_capacity(modifiers.len());
    for (index, modifier) in modifiers.iter().enumerate() {
        let Some(text) = constant_text(modifier, name, "modifier")? else {
            return Ok(folded(None));
        };
        match parse_step(&text, index + 1, name)? {
            None => return Ok(folded(None)),
            Some(Step::Local) => {
                return Err(outside(
                    name,
                    "the localtime and utc modifiers read the session's time zone",
                ));
            }
            Some(step) => steps.push(step),
        }
    }
    let format_text = match format {
        Some(format) if format.constant => match constant_text(format, name, "format")? {
            Some(text) => Some(text),
            None => return Ok(folded(None)),
        },
        Some(format) => return column_format(name, format, input, &steps),
        None => None,
    };
    let output = match (name, format_text.as_deref()) {
        ("date", _) => Output::Date,
        ("time", _) => Output::Time,
        ("datetime", _) => Output::DateTime,
        ("julianday", _) => Output::JulianDay,
        ("unixepoch", _) => Output::UnixEpoch,
        (_, Some(format)) => Output::Format(format),
        _ => {
            return Err(refused_function(
                name,
                format!("no rule converts the function {name}"),
            ));
        }
    };
    match input.constant {
        true => {
            let value = input.values.as_deref().and_then(|values| match values {
                [value] => Some(value.as_ref()),
                _ => None,
            });
            let Some(value) = value else {
                return Err(outside(name, "no rule knows the constant time string"));
            };
            let moment = date_of(value, &steps, name, &mut |_, _, _| Ok(()))?;
            Ok(folded(match moment {
                Some(p) => output.value(p, name)?,
                None => None,
            }))
        }
        false => column(name, output, input, &steps),
    }
}

/// `timediff(a, b)`: folded when both are constants.
fn timediff(args: &[Emitted]) -> Result<Emitted, Refusal> {
    let name = "timediff";
    let [first, second] = args else {
        return Err(refused_function(
            name,
            "timediff takes two arguments".to_owned(),
        ));
    };
    let constant = |arg: &Emitted| match (arg.constant, arg.values.as_deref()) {
        (true, Some([value])) => Some(value.clone()),
        _ => None,
    };
    if first.class == StorageClass::Null || second.class == StorageClass::Null {
        return Ok(folded(None));
    }
    let (Some(first), Some(second)) = (constant(first), constant(second)) else {
        return timediff_column(first, second);
    };
    let mut none = |_: usize, _: &DateTime, _: &DateTime| Ok(());
    let d1 = date_of(first.as_ref(), &[], name, &mut none)?;
    let d2 = date_of(second.as_ref(), &[], name, &mut none)?;
    Ok(folded(match (d1, d2) {
        (Some(d1), Some(d2)) => Some(Literal::Text(timediff_text(d1, d2, name)?)),
        _ => None,
    }))
}

/// A moment as DuckDB SQL: a `TIMESTAMP`, a `BIGINT` of SQLite's `iJD`, or a `BIGINT` of Unix milliseconds.
#[derive(Clone, Debug)]
enum Moment {
    Stamp(String),
    Millis(String),
    Unix(String),
}

impl Moment {
    /// The moment as a DuckDB `TIMESTAMP`.
    fn stamp(&self) -> String {
        match self {
            Self::Stamp(stamp) => stamp.clone(),
            Self::Millis(millis) => format!("epoch_ms({millis} - {UNIX_EPOCH_JD_MS})"),
            Self::Unix(unix) => format!("epoch_ms({unix})"),
        }
    }

    /// The moment as Unix milliseconds.
    fn unix(&self) -> String {
        match self {
            Self::Stamp(stamp) => format!("epoch_ms({stamp})"),
            Self::Millis(millis) => format!("({millis} - {UNIX_EPOCH_JD_MS})"),
            Self::Unix(unix) => unix.clone(),
        }
    }

    /// The moment as SQLite's `iJD`.
    fn millis(&self) -> String {
        match self {
            Self::Millis(millis) => millis.clone(),
            other => format!("({} + {UNIX_EPOCH_JD_MS})", other.unix()),
        }
    }

    /// The moment `millis` milliseconds later.
    fn plus(self, millis: i64) -> Self {
        if millis == 0 {
            return self;
        }
        let (sign, magnitude) = match millis < 0 {
            true => ('-', millis.unsigned_abs()),
            false => ('+', millis.unsigned_abs()),
        };
        match self {
            Self::Millis(sql) => Self::Millis(format!("({sql} {sign} {magnitude})")),
            Self::Unix(sql) => Self::Unix(format!("({sql} {sign} {magnitude})")),
            Self::Stamp(sql) => Self::Stamp(format!("({sql} {sign} {})", interval(magnitude))),
        }
    }
}

/// A DuckDB interval of `millis` milliseconds, in the largest unit dividing it.
fn interval(millis: u64) -> String {
    let units = [
        (86_400_000, "DAY"),
        (3_600_000, "HOUR"),
        (60_000, "MINUTE"),
        (1000, "SECOND"),
    ];
    let (size, unit) = units
        .into_iter()
        .find(|(size, _)| millis.is_multiple_of(*size))
        .unwrap_or((1, "MILLISECOND"));
    format!("INTERVAL {} {unit}", millis / size)
}

/// What the rows of a fixture column show the DuckDB SQL may rely on.
#[derive(Default)]
struct Rows {
    /// Whether some row's text is no time SQLite reads, which the guard makes NULL.
    guarded: bool,
    /// The modifiers after which some row's day runs past its month's end.
    overflows: Vec<usize>,
    /// Whether some row's moment is before the Unix epoch and not a whole second, where DuckDB's `//` truncates toward zero.
    split_second: bool,
    /// Whether the numbers are Unix seconds rather than Julian days.
    unix: bool,
}

/// Whether text matches `STAMP_PATTERN`, the guard's pattern.
fn stamp_shape(text: &str) -> bool {
    let z = text.as_bytes();
    let shape = |at: usize, pattern: &[u8]| {
        pattern.iter().enumerate().all(|(offset, want)| {
            let have = byte(z, at + offset);
            match want {
                b'9' => have.is_ascii_digit(),
                b'T' => have == b' ' || have == b'T',
                want => have == *want,
            }
        })
    };
    shape(0, b"9999-99-99")
        && match z.len() {
            10 => true,
            16 => shape(10, b"T99:99"),
            19 => shape(10, b"T99:99:99"),
            21..=23 => shape(10, b"T99:99:99.") && z[20..].iter().all(u8::is_ascii_digit),
            _ => false,
        }
}

/// Whether text is a time DuckDB's `CAST(... AS TIMESTAMP)` reads as SQLite reads it: `STAMP_PATTERN`, a year from 1, a day within its month and an hour below 24.
fn stamp_text(text: &str) -> bool {
    let z = text.as_bytes();
    let year = digits(z, [field(4, 0, 9999, 0)]).map_or(0, |[year]| year);
    let pair = |at: usize| digits(from(z, at), [field(2, 0, 99, 0)]).map(|[value]| value);
    let (month, day) = (pair(5).unwrap_or(0), pair(8).unwrap_or(0));
    stamp_shape(text)
        && year >= 1
        && (1..=MONTHS_IN_YEAR).contains(&month)
        && (1..=days_of_month(year, month)).contains(&day)
        && pair(11).is_none_or(|hour| hour < MIDNIGHT_HOUR)
}

/// Whether a moment lies where DuckDB's timestamps write the calendar as SQLite does, the years 1 to 9999.
fn stamp_range(p: &DateTime) -> bool {
    let mut p = *p;
    p.compute_jd();
    !p.is_error && (MIN_STAMP_JD_MS..=MAX_JD_MS).contains(&p.jd)
}

/// Whether a moment is a raw number no modifier has read yet as a Julian day or Unix seconds.
fn pending(p: &DateTime) -> bool {
    p.raw_s && !p.valid_jd
}

/// The refusal of a value whose moment leaves the years DuckDB's timestamps write as SQLite does.
fn left_range(name: &str) -> Refusal {
    outside(
        name,
        "a value's moment leaves the years 1 to 9999, where DuckDB writes dates as SQLite does",
    )
}

/// Whether a moment is before the Unix epoch and not a whole second.
fn split_second(p: &DateTime) -> bool {
    p.jd < UNIX_EPOCH_JD_MS && p.jd % 1000 != 0
}

/// What every row of the fixture column `input` shows, each run through SQLite's date code with `steps`; `stamped` when the DuckDB SQL reads timestamps, so each moment must lie in their range.
fn read_rows(name: &str, input: &Emitted, steps: &[Step], stamped: bool) -> Result<Rows, Refusal> {
    let Some(values) = input.values.as_deref() else {
        return Err(outside(
            name,
            "no rule shows the time string's values read alike in both engines",
        ));
    };
    let mut rows = Rows::default();
    let mut readings: Vec<bool> = Vec::new();
    for value in values.iter().flatten() {
        let mut check = |index: usize, before: &DateTime, after: &DateTime| {
            let read = !matches!(steps[0], Step::UnixEpoch | Step::Auto | Step::JulianDay);
            let leaves = (index == 0 && read && !stamp_range(before))
                || (!pending(after) && !stamp_range(after));
            if stamped && leaves {
                return Err(left_range(name));
            }
            match steps[index] {
                Step::Floor if before.floor != 0 => Err(outside(
                    name,
                    "no rule converts floor after a month that runs past its end",
                )),
                Step::Count(MONTH_UNIT | YEAR_UNIT, _) | Step::Ymd { .. } if after.floor != 0 => {
                    rows.overflows.push(index);
                    Ok(())
                }
                _ => Ok(()),
            }
        };
        let moment = date_of(Some(value), steps, name, &mut check)?;
        if stamped && moment.as_ref().is_some_and(|p| !stamp_range(p)) {
            return Err(left_range(name));
        }
        match (value, moment) {
            (Literal::Text(text), None) if !stamp_shape(text) => rows.guarded = true,
            (Literal::Text(text), Some(p)) if stamp_text(text) => {
                rows.split_second |= split_second(&p);
            }
            (Literal::Integer(_) | Literal::Real(_), Some(p)) => {
                let number = match value {
                    Literal::Integer(integer) => *integer as f64,
                    Literal::Real(real) => *real,
                    _ => 0.0,
                };
                readings.push(match steps.first() {
                    Some(Step::UnixEpoch) => true,
                    Some(Step::Auto) => !(0.0..MAX_JULIAN_DAY).contains(&number),
                    _ => false,
                });
                rows.split_second |= split_second(&p);
            }
            _ => {
                return Err(outside(
                    name,
                    "a value is a time no rule shows DuckDB reads as SQLite does, or one SQLite reads as NULL",
                ));
            }
        }
    }
    rows.unix = readings.first().copied().unwrap_or(false);
    if readings.iter().any(|unix| *unix != rows.unix) {
        return Err(outside(
            name,
            "auto reads some values as Julian days and others as Unix seconds",
        ));
    }
    Ok(rows)
}

/// The moment `months` calendar months later, a day past the month's end running into the next as SQLite's does where `overflow`, which DuckDB's interval would clamp.
fn months_plus(moment: Moment, months: i32, overflow: bool) -> Moment {
    if months == 0 {
        return moment;
    }
    let stamp = moment.stamp();
    let sign = if months < 0 { '-' } else { '+' };
    let months = months.unsigned_abs();
    Moment::Stamp(match overflow {
        false => format!("({stamp} {sign} INTERVAL {months} MONTH)"),
        true => format!(
            "(date_trunc('month', {stamp}) {sign} INTERVAL {months} MONTH + ({stamp} - date_trunc('month', {stamp})))"
        ),
    })
}

/// The moment after a modifier, as DuckDB SQL.
fn stepped(moment: Moment, step: Step, overflow: bool) -> Moment {
    match step {
        Step::StartOf(unit) => {
            Moment::Stamp(format!("date_trunc('{}', {})", unit.part(), moment.stamp()))
        }
        Step::EndOf(Unit::Day) => Moment::Stamp(format!(
            "(date_trunc('day', {}) + INTERVAL 86399999 MILLISECOND)",
            moment.stamp()
        )),
        Step::EndOf(unit) => Moment::Stamp(format!(
            "(date_trunc('{part}', {}) + INTERVAL 1 {part} - INTERVAL 1 MILLISECOND)",
            moment.stamp(),
            part = unit.part()
        )),
        Step::Weekday(day, back) => {
            let stamp = moment.stamp();
            Moment::Stamp(match back {
                false => format!("({stamp} + INTERVAL (({day} - dayofweek({stamp}) + 7) % 7) DAY)"),
                true => format!("({stamp} - INTERVAL ((dayofweek({stamp}) - {day} + 7) % 7) DAY)"),
            })
        }
        Step::Time(millis) => moment.plus(millis),
        Step::Ymd {
            negative,
            years,
            months,
            days,
            time,
        } => {
            let sign = if negative { -1 } else { 1 };
            months_plus(moment, sign * (12 * years + months), overflow)
                .plus(i64::from(sign * days) * DAY_MS + time.unwrap_or(0))
        }
        Step::Count(unit, r) => {
            let (months, millis) = count_parts(unit, r);
            months_plus(moment, months, overflow).plus(millis)
        }
        _ => moment,
    }
}

/// Unix seconds of the moment as DuckDB SQL, as `unixepoch` and `%s` count them: whole seconds, rounded down.
fn unix_seconds(moment: &Moment, split: bool) -> String {
    match (moment, split) {
        (Moment::Millis(millis), _) => format!("{millis} // 1000 - {}", UNIX_EPOCH_JD_MS / 1000),
        (other, false) => format!("{} // 1000", other.unix()),
        (other, true) => format!("CAST(floor({} / 1000) AS BIGINT)", other.unix()),
    }
}

/// A `strftime` format over the moment as DuckDB SQL, `None` where SQLite's returns NULL for every time; runs of conversions DuckDB's `strftime` writes alike share one call.
fn format_sql(
    format: &str,
    moment: &Moment,
    (subsec, split): (bool, bool),
    name: &str,
) -> Result<Option<String>, Refusal> {
    let stamp = moment.stamp();
    let mut parts: Vec<String> = Vec::new();
    let mut spec = String::new();
    let mut characters = format.chars();
    while let Some(character) = characters.next() {
        if character != '%' {
            spec.push(character);
            continue;
        }
        let Some(conversion) = characters.next().filter(char::is_ascii) else {
            return Ok(None);
        };
        if let Some((_, specifier)) = STRFTIME_SPECIFIERS
            .iter()
            .find(|(letter, _)| char::from(*letter) == conversion)
        {
            spec.push_str(specifier);
            continue;
        }
        let part = match conversion {
            'e' => format!("lpad(strftime({stamp}, '%-d'), 2, ' ')"),
            'k' => format!("lpad(strftime({stamp}, '%-H'), 2, ' ')"),
            'l' => format!("lpad(strftime({stamp}, '%-I'), 2, ' ')"),
            'P' => format!("lower(strftime({stamp}, '%p'))"),
            'g' => format!("right(strftime({stamp}, '%G'), 2)"),
            's' if !subsec => format!("CAST({} AS VARCHAR)", unix_seconds(moment, split)),
            's' | 'J' => {
                return Err(outside(
                    name,
                    "no rule writes %J, or %s after subsec, as SQLite's printf writes them",
                ));
            }
            _ => return Ok(None),
        };
        if !spec.is_empty() {
            parts.push(format!("strftime({stamp}, {})", text_sql(&spec)));
            spec.clear();
        }
        parts.push(part);
    }
    match (spec.is_empty(), parts.is_empty()) {
        (true, true) => parts.push(format!("(CASE WHEN {stamp} IS NOT NULL THEN '' END)")),
        (false, _) => parts.push(format!("strftime({stamp}, {})", text_sql(&spec))),
        (true, false) => {}
    }
    Ok(Some(parts.join(" || ")))
}

/// A fixture column of times read and its modifiers applied, as DuckDB SQL, and whether it reads timestamps on the way.
fn moment_of(
    name: &str,
    input: &Emitted,
    steps: &[Step],
    rows: &Rows,
) -> Result<(Moment, bool), Refusal> {
    let x = &input.sql;
    let integer = match input.narrow {
        true => format!("CAST({x} AS BIGINT)"),
        false => x.clone(),
    };
    let mut moment = match (input.class, rows.unix) {
        (StorageClass::Text, _) => Moment::Stamp(format!("CAST({x} AS TIMESTAMP)")),
        (StorageClass::Integer, false) => Moment::Millis(format!("{integer} * {DAY_MS}")),
        (StorageClass::Integer, true) => Moment::Unix(format!("{integer} * 1000")),
        (StorageClass::Real, false) => {
            Moment::Millis(format!("CAST(trunc({x} * {DAY_MS} + 0.5) AS BIGINT)"))
        }
        (StorageClass::Real, true) => Moment::Millis(format!(
            "CAST(trunc({x} * 1000 + {UNIX_EPOCH_JD_MS} + 0.5) AS BIGINT)"
        )),
        _ => return Err(outside(name, "no rule reads a blob as a time")),
    };
    let mut stamped = matches!(moment, Moment::Stamp(_));
    for (index, step) in steps.iter().enumerate() {
        moment = stepped(moment, *step, rows.overflows.contains(&index));
        stamped |= matches!(moment, Moment::Stamp(_));
    }
    Ok((moment, stamped))
}

/// A date function's time string, a fixture column, and its modifiers.
#[derive(Clone, Copy)]
struct Times<'a> {
    name: &'a str,
    input: &'a Emitted,
    steps: &'a [Step],
}

/// The function over a fixture column of times, as DuckDB SQL, its storage class and whether it reads timestamps; `None` where SQLite's returns NULL for every time.
fn written(
    times: Times<'_>,
    output: Output<'_>,
    rows: &Rows,
) -> Result<Option<(String, StorageClass, bool)>, Refusal> {
    let Times { name, input, steps } = times;
    let (moment, mut stamped) = moment_of(name, input, steps, rows)?;
    let subsec = steps.contains(&Step::Subsec);
    let seconds = if subsec { ".%g" } else { "" };
    let (sql, class) = match output {
        Output::Date => (
            format!("strftime({}, '%Y-%m-%d')", moment.stamp()),
            StorageClass::Text,
        ),
        Output::Time => (
            format!("strftime({}, '%H:%M:%S{seconds}')", moment.stamp()),
            StorageClass::Text,
        ),
        Output::DateTime => (
            format!("strftime({}, '%Y-%m-%d %H:%M:%S{seconds}')", moment.stamp()),
            StorageClass::Text,
        ),
        Output::JulianDay => (
            format!("{} / {DAY_MS}", moment.millis()),
            StorageClass::Real,
        ),
        Output::UnixEpoch if subsec => (format!("{} / 1000", moment.unix()), StorageClass::Real),
        Output::UnixEpoch => (
            unix_seconds(&moment, rows.split_second),
            StorageClass::Integer,
        ),
        Output::Format(format) => {
            match format_sql(format, &moment, (subsec, rows.split_second), name)? {
                Some(sql) => (sql, StorageClass::Text),
                None => return Ok(None),
            }
        }
    };
    stamped |= matches!(
        output,
        Output::Date | Output::Time | Output::DateTime | Output::Format(_)
    );
    Ok(Some((sql, class, stamped)))
}

/// The function over a fixture column of times: DuckDB SQL computing each row's value as SQLite does, every known value checked against SQLite's date code; text SQLite reads as no time is guarded to NULL.
fn column(
    name: &str,
    output: Output<'_>,
    input: &Emitted,
    steps: &[Step],
) -> Result<Emitted, Refusal> {
    match input.class {
        StorageClass::Null => return Ok(folded(None)),
        _ if input.boolean => {
            return Err(outside(name, "no rule reads a comparison as a time"));
        }
        StorageClass::Blob => return Err(outside(name, "no rule reads a blob as a time")),
        _ => {}
    }
    let times = Times { name, input, steps };
    let Some((_, _, stamped)) = written(times, output, &Rows::default())? else {
        return Ok(folded(None));
    };
    let rows = read_rows(name, input, steps, stamped)?;
    let Some((sql, class, _)) = written(times, output, &rows)? else {
        return Ok(folded(None));
    };
    Ok(Emitted::of(guarded(input, &rows, sql), class))
}

/// `sql` NULL where the fixture column's text is no time SQLite reads, when some row's is not.
fn guarded(input: &Emitted, rows: &Rows, sql: String) -> String {
    match rows.guarded {
        true => format!(
            "(CASE WHEN regexp_full_match({}, '{STAMP_PATTERN}') THEN {sql} END)",
            input.sql
        ),
        false => sql,
    }
}

/// The value of a known argument at `row`, a constant's one value beside every row; `None` when the rows do not line up.
fn at_row(values: &[Option<Literal>], row: usize) -> Option<Option<&Literal>> {
    match values {
        [value] => Some(value.as_ref()),
        values => values.get(row).map(Option::as_ref),
    }
}

/// The conversions a format's `%` pairs name, in their order, `%%` last.
fn conversions(formats: &[&str]) -> Vec<char> {
    let mut found: Vec<char> = Vec::new();
    for format in formats {
        let mut characters = format.chars();
        while let Some(character) = characters.next() {
            if character != '%' {
                continue;
            }
            if let Some(conversion) = characters.next()
                && !found.contains(&conversion)
            {
                found.push(conversion);
            }
        }
    }
    found.sort_by_key(|conversion| *conversion == '%');
    found
}

/// `strftime` over a fixture column of formats: each conversion the formats hold replaced in turn by its text, which every row shows gives SQLite's text.
fn column_format(
    name: &str,
    format: &Emitted,
    input: &Emitted,
    steps: &[Step],
) -> Result<Emitted, Refusal> {
    if format.class == StorageClass::Null || input.class == StorageClass::Null {
        return Ok(folded(None));
    }
    let unknown = || {
        outside(
            name,
            "no rule shows each format row by row writes as SQLite's",
        )
    };
    let (Some(format_values), Some(input_values)) =
        (format.values.as_deref(), input.values.as_deref())
    else {
        return Err(unknown());
    };
    let texts: Option<Vec<&str>> = format_values
        .iter()
        .flatten()
        .map(|value| match value {
            Literal::Text(text) if !text.contains('\0') && !format.boolean => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let chain = conversions(&texts.ok_or_else(unknown)?);
    let moment = match input.constant {
        true => None,
        false => {
            let rows = read_rows(name, input, steps, true)?;
            Some((moment_of(name, input, steps, &rows)?.0, rows))
        }
    };
    let subsec = steps.contains(&Step::Subsec);
    let rows = format_values.len().max(input_values.len());
    let mut replacements: Vec<(String, String)> = Vec::with_capacity(chain.len());
    for conversion in &chain {
        let directive = format!("%{conversion}");
        let replacement = match &moment {
            Some((moment, rows)) => {
                format_sql(&directive, moment, (subsec, rows.split_second), name)?
            }
            None => {
                let value = at_row(input_values, 0).ok_or_else(unknown)?;
                let Some(mut p) = date_of(value, steps, name, &mut |_, _, _| Ok(()))? else {
                    return Ok(folded(None));
                };
                strftime_text(&directive, &mut p, name)?.map(|text| text_sql(&text))
            }
        };
        if let Some(replacement) = replacement {
            replacements.push((directive, replacement));
        }
    }
    for row in 0..rows {
        let (Some(text), Some(value)) = (at_row(format_values, row), at_row(input_values, row))
        else {
            return Err(unknown());
        };
        let (Some(Literal::Text(text)), Some(mut p)) =
            (text, date_of(value, steps, name, &mut |_, _, _| Ok(()))?)
        else {
            if text.is_some() && replacements.is_empty() {
                return Err(unknown());
            }
            continue;
        };
        let mut replaced = text.clone();
        for (directive, _) in &replacements {
            let piece = strftime_text(directive, &mut p, name)?.ok_or_else(unknown)?;
            replaced = replaced.replace(directive.as_str(), &piece);
        }
        if strftime_text(text, &mut p, name)? != Some(replaced) {
            return Err(unknown());
        }
    }
    let sql = replacements
        .iter()
        .fold(format.sql.clone(), |sql, (directive, replacement)| {
            format!("replace({sql}, {}, {replacement})", text_sql(directive))
        });
    Ok(Emitted::of(
        match &moment {
            Some((_, rows)) => guarded(input, rows, sql),
            None => sql,
        },
        StorageClass::Text,
    ))
}

/// One side of `timediff` over fixture columns as a DuckDB timestamp, and the guard its text needs, if any.
fn timediff_side(input: &Emitted) -> Result<Option<(String, Option<String>)>, Refusal> {
    let name = "timediff";
    if input.constant {
        let value = input.values.as_deref().and_then(|values| values.first());
        let moment = date_of(value.and_then(Option::as_ref), &[], name, &mut |_, _, _| {
            Ok(())
        })?;
        return match moment {
            Some(p) if stamp_range(&p) => Ok(Some((
                Moment::Unix((p.jd - UNIX_EPOCH_JD_MS).to_string()).stamp(),
                None,
            ))),
            Some(_) => Err(left_range(name)),
            None => Ok(None),
        };
    }
    if input.boolean || input.class == StorageClass::Blob {
        return Err(outside(
            name,
            "no rule reads a comparison or a blob as a time",
        ));
    }
    let rows = read_rows(name, input, &[], true)?;
    let (moment, _) = moment_of(name, input, &[], &rows)?;
    let guard = rows
        .guarded
        .then(|| format!("regexp_full_match({}, '{STAMP_PATTERN}')", input.sql));
    Ok(Some((moment.stamp(), guard)))
}

/// What `timediff` gives where the earlier time moved by whole months lands on or before the later one's month without running past a month's end: the months, and the milliseconds left; `None` where SQLite's loop would step back a month.
fn timediff_months(d1: &DateTime, d2: &DateTime) -> Option<(bool, i32, i64)> {
    let (mut later, mut earlier) = (*d1, *d2);
    later.compute_ymd_hms();
    earlier.compute_ymd_hms();
    let forward = later.jd >= earlier.jd;
    let months = match forward {
        true => 12 * (later.year - earlier.year) + later.month - earlier.month,
        false => 12 * (earlier.year - later.year) + earlier.month - later.month,
    };
    let mut shifted = earlier;
    shifted.month += if forward { months } else { -months };
    shifted.normalize_month();
    if shifted.day > days_of_month(shifted.year, shifted.month) {
        return None;
    }
    shifted.valid_jd = false;
    shifted.compute_jd();
    let millis = match forward {
        true => later.jd - shifted.jd,
        false => shifted.jd - later.jd,
    };
    (millis >= 0 && !shifted.is_error).then_some((forward, months, millis))
}

/// `timediff(a, b)` over fixture columns: the whole months DuckDB's `date_diff` counts, then the time left, where every row shows SQLite's loop takes no step back, no day runs past its month's end and all rows run one way.
fn timediff_column(first: &Emitted, second: &Emitted) -> Result<Emitted, Refusal> {
    let name = "timediff";
    let unproven = || {
        outside(
            name,
            "no rule shows each row's difference counts its months as DuckDB's date_diff does",
        )
    };
    let (Some((a, first_guard)), Some((b, second_guard))) =
        (timediff_side(first)?, timediff_side(second)?)
    else {
        return Ok(folded(None));
    };
    let (Some(firsts), Some(seconds)) = (first.values.as_deref(), second.values.as_deref()) else {
        return Err(unproven());
    };
    let rows = firsts.len().max(seconds.len());
    let mut forward: Option<bool> = None;
    for row in 0..rows {
        let (Some(one), Some(other)) = (at_row(firsts, row), at_row(seconds, row)) else {
            return Err(unproven());
        };
        let mut none = |_: usize, _: &DateTime, _: &DateTime| Ok(());
        let (Some(d1), Some(d2)) = (
            date_of(one, &[], name, &mut none)?,
            date_of(other, &[], name, &mut none)?,
        ) else {
            continue;
        };
        let Some((way, months, millis)) = timediff_months(&d1, &d2) else {
            return Err(unproven());
        };
        let mut rest = DateTime {
            jd: millis + UNIX_EPOCH_JD_MS,
            valid_jd: true,
            ..DateTime::default()
        };
        rest.compute_hms();
        let sign = if way { '+' } else { '-' };
        let written = format!(
            "{sign}{:04}-{:02}-{:02} {:02}:{:02}:{}",
            months / 12,
            months % 12,
            millis / DAY_MS,
            rest.hour,
            rest.minute,
            seconds_text(rest.second, name)?
        );
        if forward.is_some_and(|forward| forward != way) || written != timediff_text(d1, d2, name)?
        {
            return Err(unproven());
        }
        forward = Some(way);
    }
    let (sign, months, left) = match forward.unwrap_or(true) {
        true => {
            let months = format!("date_diff('month', {b}, {a})");
            let left = format!("(epoch_ms({a}) - epoch_ms({b} + INTERVAL ({months}) MONTH))");
            ('+', months, left)
        }
        false => {
            let months = format!("date_diff('month', {a}, {b})");
            let left = format!("(epoch_ms({b} - INTERVAL ({months}) MONTH) - epoch_ms({a}))");
            ('-', months, left)
        }
    };
    let sql = format!(
        "('{sign}' || lpad(CAST({months} // 12 AS VARCHAR), 4, '0') || '-' || lpad(CAST({months} % 12 AS VARCHAR), 2, '0') || '-' || lpad(CAST({left} // {DAY_MS} AS VARCHAR), 2, '0') || strftime(epoch_ms({left}), ' %H:%M:%S.%g'))"
    );
    let guards: Vec<String> = [first_guard, second_guard].into_iter().flatten().collect();
    let sql = match guards.is_empty() {
        true => sql,
        false => format!("(CASE WHEN {} THEN {sql} END)", guards.join(" AND ")),
    };
    Ok(Emitted::of(sql, StorageClass::Text))
}
