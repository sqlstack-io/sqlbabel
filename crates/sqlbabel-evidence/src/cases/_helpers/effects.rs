//! The effect a case runs: its statements under test and the state probes read before and after them.

use crate::cases::_helpers::loading::is_identifier;
use crate::cases::models::{CaseDefinition, CatalogueKind, StateProbe};
use crate::constants::{EFFECT_TAG, MAX_TABLE_PARTS};

/// Problems with an effect case: the fields it may not have, its statements, its tag and its probes; a statement holding `;` passes only where `one_statement` reads it as one.
pub(crate) fn effect_problems(
    label: &str,
    case: &CaseDefinition,
    one_statement: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let Some(effect) = &case.effect else {
        return Vec::new();
    };
    let mut problems: Vec<String> = Vec::new();
    if case.expression.is_some()
        || case.query.is_some()
        || case.canonical.is_some()
        || !case.functions.is_empty()
    {
        problems.push(format!(
            "{label}: an effect case has no `expression`, `query`, `canonical` or functions"
        ));
    }
    if case.order.is_some() && !effect.returning {
        problems.push(format!(
            "{label}: only an effect case recording the rows its statements return gives their `order`"
        ));
    }
    if effect.statements.is_empty() {
        problems.push(format!(
            "{label}: an effect case needs at least one statement"
        ));
    }
    for statement in &effect.statements {
        if statement.trim().is_empty() || (statement.contains(';') && !one_statement(statement)) {
            problems.push(format!(
                "{label}: effect statement `{statement}` must be one statement, without `;`"
            ));
        }
    }
    if !case.tags.iter().any(|tag| tag == EFFECT_TAG) {
        problems.push(format!("{label}: an effect case is tagged `{EFFECT_TAG}`"));
    }
    if effect.state.is_empty() {
        problems.push(format!("{label}: an effect case reads at least one probe"));
    }
    problems.extend(
        effect
            .state
            .iter()
            .filter_map(|probe| probe_problem(label, probe)),
    );
    problems
}

/// Why a probe does not name what its kind reads, a table as `name` or `schema.name`: a table for rows, columns, comments, constraints and indexes, and names for constraints, indexes, sequences, types and settings.
fn probe_problem(label: &str, probe: &StateProbe) -> Option<String> {
    let (table, names) = match probe.catalogue {
        None
        | Some(CatalogueKind::Columns | CatalogueKind::Comments | CatalogueKind::StageRows) => {
            (true, false)
        }
        Some(CatalogueKind::Tables) => (false, false),
        Some(CatalogueKind::Constraints | CatalogueKind::Indexes) => (true, true),
        Some(
            CatalogueKind::Stages
            | CatalogueKind::FileFormats
            | CatalogueKind::Sequences
            | CatalogueKind::Types
            | CatalogueKind::Session,
        ) => (false, true),
    };
    let table_parts = probe
        .table
        .as_deref()
        .map_or(1, |table| table.split('.').count());
    let identifiers = table_parts <= MAX_TABLE_PARTS
        && probe
            .table
            .iter()
            .flat_map(|table| table.split('.'))
            .chain(probe.names.iter().map(String::as_str))
            .all(is_identifier);
    match probe.table.is_some() == table && probe.names.is_empty() != names && identifiers {
        true => None,
        false => Some(format!(
            "{label}: the probe {probe:?} needs {}{}, each a lower-case identifier, a table optionally after its schema",
            ["no table", "its table"][usize::from(table)],
            [" and no names", " and the names it reads"][usize::from(names)],
        )),
    }
}
