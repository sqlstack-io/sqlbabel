//! `placed`: a refusal pointing into the source, so that every diagnostic has a span.

use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::tokens::main::node_location::node_location;
use sqlbabel_syntax::tokens::models::SourceLines;

/// The refusal at its own place, else at its statement, else over the whole source.
pub fn placed(mut refusal: Refusal, statement: &Expression, lines: &SourceLines) -> Refusal {
    refusal.location = refusal
        .location
        .or_else(|| node_location(statement, lines))
        .or_else(|| Some(lines.whole()));
    refusal
}
