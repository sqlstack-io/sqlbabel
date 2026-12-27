//! `formatted_text_to_date`: TO_DATE and TRY_TO_DATE of text in one literal format, read exactly.

use sqlbabel_diagnostics::failures::constants::DATE_FORMAT_MISMATCH;
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::{
    DATE_TEXT_SPELLING, FORMATTED_TEXT_TO_DATE, TWO_DIGIT_CENTURY_START, UNPARSED_DATE_MESSAGE,
};
use crate::raises::main::raised::raised;
use crate::steps::main::sites::sites;
use crate::steps::main::unmarked_len::unmarked_len;
use crate::temporal::_helpers::operands::{inline, once};
use crate::temporal::_helpers::text::{bound, digitless};
use crate::temporal::models::DateFormat;

/// The date `sql` spells exactly in `format`; impossible dates are NULL when `trying`, else raise.
pub fn formatted_text_to_date(
    value: &str,
    (format, trying): (&DateFormat, bool),
    log: &ProvenanceLog,
) -> String {
    log.building_block(FORMATTED_TEXT_TO_DATE);
    let mut format = *format;
    let compact;
    let value = match (trying, format.snowflake) {
        (true, "YYYYMMDD") => {
            compact = format!(r"regexp_replace({value}, '^(\d{{4}})(\d)(\d)$', '\10\20\3')");
            &compact
        }
        _ => value,
    };
    if trying {
        format.pattern = match format.snowflake {
            "DD.MM.YY" => r"^ ?(\d{1,2})\.(\d{1,2})\.(\d{2}) ?$",
            "DD-MM-YY" => r"^ ?(\d{1,2})-(\d{1,2})-(\d{2}) ?$",
            "DD/MM/YYYY" | "MM/DD/YYYY" => r"^ ?(\d{1,2})/(\d{1,2})/(\d{4}) ?$",
            "YY-MM-DD" => r"^ ?(\d{1,2})-(\d{1,2})-(\d{1,2}) ?$",
            _ => format.pattern,
        };
    }
    let format = &format;
    let parse = |sql: &str| {
        let pattern = format.pattern;
        let plain = converted(sql, (format, trying), &|group| {
            format!("regexp_extract({sql}, '{pattern}', {group})")
        });
        let (year, month, day) = format.groups;
        let names: Vec<String> = (1..=year.max(month).max(day))
            .map(|group| format!("'g{group}'"))
            .collect();
        let grouped = bound(
            &format!("regexp_extract({sql}, '{pattern}', [{}])", names.join(", ")),
            "parts",
            &converted(sql, (format, trying), &|group| format!("parts['g{group}']")),
        );
        match unmarked_len(&grouped) < unmarked_len(&plain) {
            true => grouped,
            false => plain,
        }
    };
    if sites(value, log).is_ok_and(|(sql, _)| inline(&sql)) {
        return parse(value);
    }
    once(value, "date_in", parse)
}

/// Convert `sql` using anchored extraction, which leaves the year NULL for a separator mismatch.
fn converted(
    sql: &str,
    (format, trying): (&DateFormat, bool),
    extract: &dyn Fn(u8) -> String,
) -> String {
    let field = |group: u8| format!("TRY_CAST({} AS INTEGER)", extract(group));
    let (year_group, month_group, day_group) = format.groups;
    let year = match format.two_digit_year {
        true => {
            let short = field(year_group);
            let century = TWO_DIGIT_CENTURY_START / 100 * 100;
            let pivot = TWO_DIGIT_CENTURY_START % 100;
            format!(
                "(CASE WHEN {short} < {pivot} THEN {} + {short} ELSE {century} + {short} END)",
                century + 100
            )
        }
        false => field(year_group),
    };
    let spelling = raised(&format!("{DATE_TEXT_SPELLING}: unrecorded date spelling"));
    let month = match format.named_month {
        true => format!(
            "list_position(['jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', \
             'nov', 'dec'], left(lower({}), 3))",
            extract(month_group)
        ),
        false => field(month_group),
    };
    let padded = match format.snowflake {
        "YYYY-MM-DD" => r"| \d{4}-\d\d-\d\d ",
        _ => "",
    };
    let date = format!("try(make_date({year}, {month}, {}))", field(day_group));
    let (empty, date) = match trying {
        true => (format!(" OR {}", digitless(sql)), date),
        false => {
            let failure = raised(&tagged_message(DATE_FORMAT_MISMATCH, UNPARSED_DATE_MESSAGE));
            (String::new(), format!("coalesce({date}, {failure})"))
        }
    };
    let mismatch = match (trying, format.snowflake) {
        (false, "YYYY-MM-DD") => format!(r" OR regexp_full_match({sql}, '\d{{4}}/\d\d/\d\d')"),
        _ => String::new(),
    };
    let rejected = match (trying, format.snowflake, format.null_pattern) {
        (true, "YYYY/MM/DD", Some(rejected)) => {
            format!("WHEN regexp_full_match({sql}, '{rejected}') THEN NULL ")
        }
        (true, _, Some(rejected)) => format!(
            "WHEN {} = '' AND regexp_full_match({sql}, '{rejected}{padded}') THEN NULL ",
            extract(year_group)
        ),
        _ => String::new(),
    };
    let foreign = match format.named_month {
        true => {
            format!("WHEN regexp_matches({sql}, '[^\\x00-\\x7F]') THEN {spelling} ")
        }
        false => String::new(),
    };
    format!(
        "(CASE WHEN {sql} IS NULL{empty} THEN NULL {foreign}\
         WHEN {year} > 0{mismatch} THEN {date} {rejected}ELSE {spelling} END)"
    )
}
