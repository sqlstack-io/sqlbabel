//! Observe both rows and comments around a catalogue change.

use crate::analysis::main::check_effect_clauses::check_effect_clauses;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::alterations::{
    column_comment, comment_view, relation_comment,
};
use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, mutation_table, seed_rows, tree, unsupported,
};
use crate::duckdb::conversion::models::ConvertedEffect;
use sqlbabel_syntax::Expression;

/// Observe both the original rows and the non-null comments on one relation.
pub(in crate::duckdb) fn convert_table_comments(
    (setup, statements): (&[Expression], &[Expression]),
    (rows, comments): (&str, &str),
) -> Result<ConvertedEffect, Refusal> {
    check_effect_clauses(setup, statements)?;
    let ([create, seed @ ..], [comment @ Expression::Comment(_)]) = (setup, statements) else {
        return Err(unsupported("expected a setup table and one comment"));
    };
    let (seed, initial) = match seed {
        [rest @ .., item @ Expression::Comment(_)] => (rest, Some(item)),
        _ => (seed, None),
    };
    let (seed, view) = match seed {
        [rest @ .., item @ Expression::CreateView(_)] => (rest, Some(item)),
        _ => (seed, None),
    };
    let (table, input, create) = mutation_table(create, seed, statements)?;
    let log = ProvenanceLog::default();
    let mut setup = seed_rows(seed, (&table, &input), vec![create], &log)?;
    let relation = if let Some(item) = view {
        let name = comment_view(&tree(item)?["create_view"], &table)?;
        setup.push(checked(format!(
            "CREATE VIEW `{name}` AS SELECT * FROM `{table}`"
        ))?);
        name
    } else {
        table.clone()
    };
    if !rows.eq_ignore_ascii_case(&table) || !comments.eq_ignore_ascii_case(&relation) {
        return Err(unsupported(
            "the probes must read the table and commented relation",
        ));
    }
    let write = |item: &Expression| {
        let node = tree(item)?;
        let payload = &node["comment"];
        if view.is_none() && matches!(payload["kind"].as_str(), Some("COLUMN")) {
            column_comment(payload, &table, &input)
        } else {
            relation_comment(payload, &relation, view.is_some())
        }
    };
    if let Some(item) = initial {
        setup.push(write(item)?);
    }
    let cleared = |item: &Expression| -> Result<bool, Refusal> {
        Ok(tree(item)?["comment"]["expression"].get("null").is_some())
    };
    let nonempty = if cleared(comment)? || initial.map(cleared).transpose()?.unwrap_or(false) {
        " AND `comment` <> ''"
    } else {
        ""
    };
    let filter = format!(
        "table_catalog = current_catalog() AND table_schema = current_schema() AND table_name = '{}' AND `comment` IS NOT NULL",
        relation.to_ascii_lowercase()
    );
    let read = checked(format!(
        "SELECT '' AS `NAME`, `comment` AS `DESCRIPTION` FROM information_schema.tables WHERE {filter}{nonempty} UNION ALL SELECT LOWER(column_name), `comment` FROM information_schema.columns WHERE {filter} ORDER BY 1, 2"
    ))?;
    Ok(ConvertedEffect {
        setup,
        statements: vec![write(comment)?],
        probes: vec![checked(format!("SELECT * FROM `{table}`"))?, read],
        provenance: log.finish(),
    })
}
