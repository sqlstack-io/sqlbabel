use crate::classification::main::classify::classify;
use crate::classification::models::Occurrence;
use crate::diagnostics::main::diagnose::diagnose;
use crate::refusals::main::refuse_constructs::refuse_constructs;
use crate::refusals::main::refuse_unparsed::refuse_unparsed;
use crate::refusals::models::{Refusal, RefusalCategory};
use crate::snowflake::classification::main::cast_type_name::cast_type_name;
use crate::snowflake::refusals::main::snowflake_rejections::snowflake_rejections;
use crate::snowflake::refusals::tests::test_types::DeclaringPolicy;
use sqlbabel_parse::parsing::main::parse_source::parse_source;
use sqlbabel_syntax::Dialect;
use sqlbabel_syntax::tokens::models::SourceLines;

fn occurrences(sql: &str) -> Vec<Occurrence> {
    parse_source(sql, Dialect::Snowflake)
        .expect("test SQL parses")
        .iter()
        .flat_map(|statement| classify(statement, &SourceLines::new(sql), cast_type_name))
        .collect()
}

fn refusal_matches(refusal: &Refusal, occurrence: &Occurrence) -> bool {
    refusal.construct.as_ref() == Some(&occurrence.construct)
        && refusal.location == occurrence.location
        && refusal.reason.contains(&occurrence.construct.key())
}

pub(crate) fn unmatched_refusals(sql: &str, inexpressible: &'static [&'static str]) -> usize {
    let found = occurrences(sql);
    let refusals = refuse_constructs(&found, &DeclaringPolicy { inexpressible });
    let matched = refusals
        .iter()
        .zip(&found)
        .filter(|(refusal, occurrence)| refusal_matches(refusal, occurrence))
        .count();
    refusals.len().max(found.len()) - matched
}

pub(crate) fn not_expressible_reasons(
    sql: &str,
    inexpressible: &'static [&'static str],
) -> Vec<String> {
    refuse_constructs(&occurrences(sql), &DeclaringPolicy { inexpressible })
        .into_iter()
        .filter(|refusal| refusal.category == RefusalCategory::NotExpressible)
        .map(|refusal| refusal.reason)
        .collect()
}

pub(crate) fn unparsed_refusal(sql: &str) -> Refusal {
    refuse_unparsed(
        &parse_source(sql, Dialect::Snowflake).expect_err("test SQL does not parse"),
        &SourceLines::new(sql),
    )
}

/// Every Snowflake rejection in `sql`, in order.
fn rejections(sql: &str) -> Vec<Refusal> {
    let lines = SourceLines::new(sql);
    parse_source(sql, Dialect::Snowflake)
        .expect("test SQL parses")
        .iter()
        .flat_map(|statement| snowflake_rejections(statement, (sql, &lines)))
        .collect()
}

/// The construct names of every Snowflake rejection in `sql`, in order.
pub(crate) fn rejection_names(sql: &str) -> Vec<String> {
    rejections(sql)
        .into_iter()
        .filter_map(|refusal| refusal.construct.map(|construct| construct.name))
        .collect()
}

/// The diagnostic code of every Snowflake rejection in `sql`, in order.
pub(crate) fn rejection_codes(sql: &str) -> Vec<&'static str> {
    diagnose(&rejections(sql), sql)
        .into_iter()
        .map(|diagnostic| diagnostic.code)
        .collect()
}
