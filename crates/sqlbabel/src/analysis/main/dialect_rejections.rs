//! `dialect_rejections`: what PostgreSQL or SQLite rejects in some SQL by its own rules, before any schema or conversion.

use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::diagnostics::constants::{CODES, DIALECT_RULE_CODES};
use sqlbabel_diagnostics::refusals::main::refuse_unparsed::refuse_unparsed;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_parse::postgres::parse::main::parse::parse as parse_postgres;
use sqlbabel_parse::sqlite::parse::main::parse::parse as parse_sqlite;
use sqlbabel_semantics::dialects::constants::{POSTGRES, SQLITE};
use sqlbabel_semantics::dialects::types::DialectProfile;
use sqlbabel_semantics::lineage::models::{LineageContext, NameFinding};
use sqlbabel_semantics::statement_name_findings;
use sqlbabel_syntax::Parsed;
use sqlbabel_syntax::tokens::errors::ParseFailure;
use sqlbabel_syntax::tokens::models::SourceLines;

use crate::analysis::models::{NoSchema, RuleDialect};

/// A refusal for each registered rule of `dialect` that a statement of `sql` breaks, in statement order; the parse refusal when `sql` does not parse, and none when it holds no statement.
pub fn dialect_rejections(
    sql: &str,
    dialect: RuleDialect,
) -> Result<Vec<Refusal>, Option<Refusal>> {
    let lines = SourceLines::new(sql);
    let (parsed, profile, name): (Result<Parsed, String>, &dyn DialectProfile, &str) = match dialect
    {
        RuleDialect::Postgres => (
            parse_postgres(sql).map_err(|error| error.message),
            &POSTGRES,
            "postgres",
        ),
        RuleDialect::Sqlite => (
            parse_sqlite(sql).map_err(|error| error.message),
            &SQLITE,
            "sqlite",
        ),
    };
    let parsed = parsed.map_err(|message| {
        Some(refuse_unparsed(
            &ParseFailure {
                message,
                location: None,
            },
            &lines,
        ))
    })?;
    if parsed.statements.is_empty() {
        return Err(None);
    }
    let context = LineageContext {
        profile,
        schema: &NoSchema,
        sql: Some(sql),
    };
    Ok(parsed
        .statements
        .iter()
        .flat_map(|statement| statement_name_findings(statement, context))
        .filter_map(|finding| registered_refusal(finding, name, &lines))
        .collect())
}

/// The refusal of `finding` under the code `dialect` registers it as, `None` for a finding it registers no code for.
fn registered_refusal(finding: NameFinding, dialect: &str, lines: &SourceLines) -> Option<Refusal> {
    let registered = DIALECT_RULE_CODES.iter().find(|registered| {
        registered.dialect == dialect
            && registered.rule == finding.code
            && holds_one(registered.messages, &finding.message)
    })?;
    let entry = CODES.iter().find(|entry| entry.code == registered.code)?;
    let location = finding
        .span
        .map(|span| lines.source_location(span.start, span.end));
    Some(Refusal {
        construct: Some(Construct::new(ConstructFamily::Syntax, entry.name)),
        location,
        category: RefusalCategory::SourceRejects,
        reason: finding.message,
    })
}

/// Whether `message` holds one of `messages`, or `messages` is empty and so takes any message.
fn holds_one(messages: &[&str], message: &str) -> bool {
    messages.is_empty() || messages.iter().any(|text| message.contains(text))
}
