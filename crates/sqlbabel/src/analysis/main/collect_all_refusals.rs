//! `collect_all_refusals`: every refusal in some SQL, converting past each refused node.

use crate::analysis::models::SourceDialect;
use sqlbabel_convert::snowflake::conversion::main::collect_refusals::collect_refusals;
use sqlbabel_convert::snowflake::conversion::main::quoted_exclusions::quoted_exclusions;
use sqlbabel_convert::snowflake::conversion::models::{CollectedRefusals, ConversionOptions};
use sqlbabel_diagnostics::classification::main::classify::classify;
use sqlbabel_diagnostics::refusals::main::refuse_constructs::refuse_constructs;
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::RefusalCategory;
use sqlbabel_diagnostics::refusals::types::ConstructPolicy;
use sqlbabel_diagnostics::snowflake::refusals::main::snowflake_rejections::snowflake_rejections;
use sqlbabel_parse::parsing::main::parse_source_within::parse_source_within;
use sqlbabel_semantics::snowflake::typing::types::Schema;
use sqlbabel_syntax::tokens::models::SourceLines;

use sqlbabel_convert::analysis::main::placed::placed;

/// The refusals of every statement; the conversions found on the way are discarded.
pub fn collect_all_refusals(
    sql: &str,
    dialect: SourceDialect,
    policy: &dyn ConstructPolicy,
    (schema, options): (&Schema, &ConversionOptions),
) -> CollectedRefusals {
    let lines = SourceLines::new(sql);
    let options = &ConversionOptions {
        quoted_exclusions: quoted_exclusions(sql),
        ..options.clone()
    };
    let statements = match parse_source_within(sql, dialect.syntax(), options.max_call_depth) {
        Ok(statements) => statements,
        Err(failure) => {
            return CollectedRefusals {
                refusals: vec![refuse_unparsed(&failure, &lines)],
                possibly_incomplete: false,
                columns: None,
            };
        }
    };
    let mut all = CollectedRefusals::default();
    for statement in &statements {
        let occurrences = classify(statement, &lines, dialect.type_name());
        all.refusals.extend(
            refuse_constructs(&occurrences, policy)
                .into_iter()
                .filter(|refusal| refusal.category == RefusalCategory::NotExpressible),
        );
        let rejected = snowflake_rejections(statement, (sql, &lines));
        if !rejected.is_empty() {
            all.refusals.extend(rejected);
            continue;
        }
        let collected = collect_refusals(statement, (schema, options, &lines));
        all.refusals.extend(
            collected
                .refusals
                .into_iter()
                .map(|refusal| placed(refusal, statement, &lines)),
        );
        all.possibly_incomplete |= collected.possibly_incomplete;
        all.columns = match statements.len() {
            1 => collected.columns,
            _ => None,
        };
    }
    all
}
