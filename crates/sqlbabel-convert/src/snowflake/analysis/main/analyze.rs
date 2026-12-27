//! `analyze`: parse, classify, convert or refuse.

use sqlbabel_diagnostics::classification::main::classify::classify;
use sqlbabel_parse::parsing::main::parse_source_within::parse_source_within;
use sqlbabel_syntax::Expression;
use std::time::Instant;

use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::types::ConstructPolicy;
use sqlbabel_diagnostics::snowflake::classification::main::cast_type_name::cast_type_name;
use sqlbabel_syntax::Dialect;
use sqlbabel_syntax::tokens::models::SourceLines;

use crate::snowflake::conversion::main::convert_statement::convert_statement;
use crate::snowflake::conversion::main::quoted_exclusions::quoted_exclusions;
use crate::snowflake::conversion::main::within_budget::within_budget;
use crate::snowflake::conversion::models::{ConversionOptions, Converted};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::types::Schema;

use crate::analysis::main::placed::placed;
use crate::snowflake::analysis::_helpers::declared_refusals::declared_refusals;
use crate::snowflake::analysis::_helpers::override_calls::overrides_applied;
use crate::snowflake::analysis::_helpers::volatile_calls::volatile_calls_kept;
use crate::snowflake::analysis::models::Analysis;

/// Parses, classifies, and converts each statement or refuses it.
pub fn analyze(
    sql: &str,
    policy: &dyn ConstructPolicy,
    (schema, options): (&Schema, &ConversionOptions),
) -> Analysis {
    let lines = SourceLines::new(sql);
    let options = &ConversionOptions {
        quoted_exclusions: quoted_exclusions(sql),
        ..options.clone()
    };
    let statements = match parse_source_within(sql, Dialect::Snowflake, options.max_call_depth) {
        Ok(statements) => statements,
        Err(failure) => {
            let refusal = refuse_unparsed(&failure, &lines);
            return Analysis {
                parsed: false,
                statements: 0,
                occurrences: Vec::new(),
                refusals: vec![refusal],
                conversions: Vec::new(),
            };
        }
    };
    let mut analysis = Analysis {
        parsed: true,
        statements: statements.len(),
        occurrences: Vec::new(),
        refusals: Vec::new(),
        conversions: Vec::new(),
    };
    for statement in &statements {
        let occurrences = classify(statement, &lines, cast_type_name);
        let declared: Vec<Refusal> =
            declared_refusals(statement, &occurrences, policy, (sql, &lines));
        let refused = !declared.is_empty();
        analysis.refusals.extend(declared);
        analysis.occurrences.extend(occurrences);
        if !refused {
            match convert_within_budget(statement, sql, (schema, options, &lines))
                .and_then(|converted| volatile_calls_kept(converted, statement, (schema, options)))
                .and_then(|converted| {
                    overrides_applied(&converted.sql, statement, options).map(|()| converted)
                }) {
                Ok(converted) => analysis.conversions.push(converted),
                Err(refusal) => analysis.refusals.push(placed(refusal, statement, &lines)),
            }
        }
    }
    analysis
}

/// The statement converted within the budget, or the refusal that stopped it.
fn convert_within_budget(
    statement: &Expression,
    sql: &str,
    (schema, options, lines): (&Schema, &ConversionOptions, &SourceLines),
) -> Result<Converted, Refusal> {
    let started = Instant::now();
    let converted = convert_statement(
        statement,
        (schema, options, lines),
        ProvenanceLog::default(),
    );
    let elapsed = started.elapsed();
    converted.and_then(|converted| within_budget(converted, (sql, elapsed), options))
}
