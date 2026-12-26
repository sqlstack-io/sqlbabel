//! DuckDB functions between text and lists: joining a list into text, and splitting or matching text into a list.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::constant;
use crate::duckdb::conversion::_helpers::expressions::list_functions::as_texts;
use crate::duckdb::conversion::_helpers::expressions::lists::{
    Rows, following, list_element, never, never_null, unless_null,
};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::patterns::{
    capturing_only, flagged, matches_empty, options_of, regex_literal,
};
use crate::duckdb::conversion::_helpers::expressions::strings::{
    is_null, known_integer, known_text,
};
use crate::duckdb::conversion::_helpers::expressions::text::{arity, text};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::refused_function;
use crate::duckdb::conversion::constants::{LIST_RULE, NUL_TEXT_DIVERGENCE, NUL_TEXT_ERROR};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};
use crate::patterns::main::regex_groups::regex_groups;

/// The character a regex split writes in place of each match, which text to split must not hold.
const NUL: &str = "\0";

/// The separators of `parse_path`'s separator names, as an RE2 class body.
const PATH_SEPARATORS: &[(&str, &str)] = &[
    ("default", r"/\\"),
    ("both_slash", r"/\\"),
    ("forward_slash", "/"),
    ("backslash", r"\\"),
];

/// The list-and-text function `name` of converted arguments; `None` where it is no such function.
pub(crate) fn list_text_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let converted = match (name, args) {
        ("array_to_string" | "list_to_string", [list, separator]) => {
            joined_text(name, list, separator, site)
        }
        ("array_to_string_comma_default", [list]) => joined_text(
            name,
            list,
            &constant(Constant::Text(",".to_owned()), DuckdbType::Varchar),
            site,
        ),
        ("list_string_agg" | "array_string_agg", [list]) => aggregated_text(name, list, ",", site),
        ("string_split" | "str_split" | "string_to_array" | "split", [x, separator]) => {
            split(name, x, separator, site)
        }
        (
            "string_split_regex" | "str_split_regex" | "regexp_split_to_array",
            [x, pattern, rest @ ..],
        ) => split_regex(name, (x, pattern), rest, site),
        ("regexp_extract_all", [x, pattern, rest @ ..]) => {
            extracted_all(name, (x, pattern), rest, site)
        }
        ("parse_path", [x, rest @ ..]) => parsed_path(name, x, rest, site),
        (
            "array_to_string"
            | "list_to_string"
            | "array_to_string_comma_default"
            | "list_string_agg"
            | "string_split"
            | "str_split"
            | "string_to_array",
            args,
        ) => Err(arity(name, args.len())),
        _ => return None,
    };
    Some(converted)
}

/// `array_to_string(list, separator)`: the elements as text joined by a known separator, NULL elements left out.
fn joined_text(
    name: &str,
    list: &Emitted,
    separator: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    list_element(name, list)?;
    let Some(separator) = known_text(separator) else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} with a separator other than known text"),
        ));
    };
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let texts = as_texts(name, list, site)?;
    Ok(unless_null(
        &[list],
        computed(
            format!(
                "ARRAY_TO_STRING({}, {})",
                texts.sql,
                string_literal(separator)
            ),
            DuckdbType::Varchar,
            true,
        ),
        site,
    ))
}

/// `list_string_agg(list)`: the elements as text joined by commas, NULL elements left out; NULL where none is left.
pub(crate) fn aggregated_text(
    name: &str,
    list: &Emitted,
    separator: &str,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    list_element(name, list)?;
    let _rule = site.log.rule(LIST_RULE);
    if is_null(list) {
        return Ok(constant(Constant::Null, DuckdbType::Varchar));
    }
    let texts = as_texts(name, list, site)?;
    let rows = Rows::at(site);
    Ok(computed(
        format!(
            "(SELECT STRING_AGG({e}, {} ORDER BY {o}) {})",
            string_literal(separator),
            rows.from(&texts),
            e = rows.element,
            o = rows.position
        ),
        DuckdbType::Varchar,
        true,
    ))
}

/// `string_split(text, separator)`: BigQuery's SPLIT, which splits alike on a known separator, an empty one into characters. Empty text split by an empty separator is no part in DuckDB 2.0.1, where BigQuery returns one empty part.
fn split(name: &str, x: &Emitted, separator: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let x = text(name, x, site)?;
    let separator = text(name, separator, site)?;
    let Some(known) = known_text(&separator) else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} with a separator other than known text"),
        ));
    };
    let _rule = site.log.rule(LIST_RULE);
    let data_type = DuckdbType::list_of(DuckdbType::Varchar);
    if is_null(&x) {
        return Ok(constant(Constant::Null, data_type));
    }
    let sql = match known.is_empty() {
        true => format!("IF({0} = '', ARRAY<STRING>[], SPLIT({0}, ''))", x.sql),
        false => format!("SPLIT({}, {})", x.sql, string_literal(known)),
    };
    let split = computed(sql, data_type, true);
    Ok(match never_null(&x, site) {
        true => never(split),
        false => split,
    })
}

/// `string_split_regex(text, pattern[, options])`: the text split at each match of a known pattern that never matches empty text, written as SPLIT of the text with each match replaced by a NUL; text holding a NUL raises.
fn split_regex(
    name: &str,
    (x, pattern): (&Emitted, &Emitted),
    rest: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let options = match rest {
        [] => None,
        [options] => Some(options),
        _ => return Err(arity(name, rest.len() + 2)),
    };
    let x = text(name, x, site)?;
    let insensitive = options_of(name, options, site, false)?;
    let Some(known) = known_text(pattern) else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} of a pattern known only when it runs"),
        ));
    };
    if regex_groups(known).is_none() {
        return Err(refused_function(
            name,
            format!("no rule reads the pattern '{known}' as DuckDB and BigQuery both read it"),
        ));
    }
    if matches_empty(known) {
        return Err(refused_function(
            name,
            "the pattern may match empty text, which BigQuery's REGEXP_REPLACE and DuckDB's split treat differently"
                .to_owned(),
        ));
    }
    let _rule = site.log.rule(LIST_RULE);
    let data_type = DuckdbType::list_of(DuckdbType::Varchar);
    if is_null(&x) {
        return Ok(constant(Constant::Null, data_type));
    }
    let nul = string_literal(NUL);
    let raise = format!("ERROR({})", string_literal(NUL_TEXT_ERROR));
    let split = format!(
        "SPLIT(REGEXP_REPLACE({}, {}, {nul}), {nul})",
        x.sql,
        regex_literal(&flagged(known, insensitive))
    );
    let sql = match known_text(&x) {
        Some(text) if !text.contains(NUL) => split,
        Some(_) => {
            site.log.divergence(NUL_TEXT_DIVERGENCE, name);
            raise
        }
        None => {
            site.log.divergence(NUL_TEXT_DIVERGENCE, name);
            format!("IF(STRPOS({}, {nul}) > 0, {raise}, {split})", x.sql)
        }
    };
    Ok(following(computed(sql, data_type, true), &[&x], site))
}

/// `regexp_extract_all(text, pattern[, group[, options]])`: every match of a known pattern that never matches empty text, or the one group asked for where the pattern takes it every time.
fn extracted_all(
    name: &str,
    (x, pattern): (&Emitted, &Emitted),
    rest: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (group, options) = match rest {
        [] => (None, None),
        [group] => (Some(group), None),
        [group, options] => (Some(group), Some(options)),
        _ => return Err(arity(name, rest.len() + 2)),
    };
    let x = text(name, x, site)?;
    let insensitive = options_of(name, options, site, false)?;
    let data_type = DuckdbType::list_of(DuckdbType::Varchar);
    let Some(known) = known_text(pattern) else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} of a pattern known only when it runs"),
        ));
    };
    let unknown = || {
        refused_function(
            name,
            format!("no rule converts {name} of a group other than a known number"),
        )
    };
    let group = match group.map(known_integer) {
        None => 0,
        Some(Some(group)) => usize::try_from(group).map_err(|_| unknown())?,
        Some(None) => return Err(unknown()),
    };
    let groups = regex_groups(known).ok_or_else(|| {
        refused_function(
            name,
            format!("no rule reads the pattern '{known}' as DuckDB and BigQuery both read it"),
        )
    })?;
    if group > groups {
        return Err(refused_function(
            name,
            format!("DuckDB raises on group {group} of a pattern with {groups}"),
        ));
    }
    if matches_empty(known) {
        return Err(refused_function(
            name,
            "the pattern may match empty text, after which DuckDB finds one more empty match than BigQuery"
                .to_owned(),
        ));
    }
    let Some(kept) = capturing_only(known, group) else {
        return Err(refused_function(
            name,
            "no rule converts a group that may take no part in a match, where DuckDB gives NULL and BigQuery ''"
                .to_owned(),
        ));
    };
    let _rule = site.log.rule(LIST_RULE);
    if is_null(&x) {
        return Ok(constant(Constant::Null, data_type));
    }
    let sql = computed(
        format!(
            "REGEXP_EXTRACT_ALL({}, {})",
            x.sql,
            regex_literal(&flagged(&kept, insensitive))
        ),
        data_type,
        true,
    );
    Ok(match never_null(&x, site) {
        true => never(sql),
        false => sql,
    })
}

/// `parse_path(path[, separator])`: the path's non-empty parts, after its leading separator when it has one.
fn parsed_path(
    name: &str,
    x: &Emitted,
    rest: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let separator = match rest {
        [] => None,
        [separator] => Some(separator),
        _ => return Err(arity(name, rest.len() + 1)),
    };
    let x = text(name, x, site)?;
    let named = match separator {
        None => "default".to_owned(),
        Some(separator) => known_text(separator)
            .map(str::to_ascii_lowercase)
            .ok_or_else(|| {
                refused_function(
                    name,
                    format!("no rule converts {name} with a separator other than a known name"),
                )
            })?,
    };
    let Some((_, class)) = PATH_SEPARATORS.iter().find(|(known, _)| *known == named) else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} with the separator '{named}'"),
        ));
    };
    let _rule = site.log.rule(LIST_RULE);
    let data_type = DuckdbType::list_of(DuckdbType::Varchar);
    if is_null(&x) {
        return Ok(constant(Constant::Null, data_type));
    }
    let sql = format!(
        "IF(REGEXP_CONTAINS({x}, r'^[{class}]'), [LEFT({x}, 1)], []) || REGEXP_EXTRACT_ALL({x}, r'[^{class}]+')",
        x = x.sql
    );
    Ok(computed(sql, data_type, false))
}
