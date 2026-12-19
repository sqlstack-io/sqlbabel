//! Row routing in the closed Snowflake integer script grammar.

use std::collections::BTreeMap;

use crate::analysis::models::LocalRelation;

/// The source grammar already fixes the operators, separators and number of destinations.
pub(crate) fn routed_write(
    sql: &str,
    objects: &BTreeMap<&str, LocalRelation<'_>>,
    prior: &[String],
) -> Option<String> {
    let table = |name: &str| {
        let quoted = format!("\"{name}\"");
        let relation = objects.get(quoted.as_str())?;
        (relation.view_source.is_none() && relation.columns.len() == 2).then_some(quoted)
    };
    let (branches, selection) = sql.split_once(" SELECT ")?;
    let (projection, source) = selection.split_once(" FROM ")?;
    let source = table(source)?;
    let (x, y) = projection.split_once(", ")?;
    let column = |name: &str| {
        let quoted = format!("\"{name}\"");
        objects
            .get(source.as_str())?
            .columns
            .contains(&quoted.as_str())
            .then_some(quoted)
    };
    column(x)?;
    column(y)?;
    if x == y {
        return None;
    }
    // The targets must still be empty, so their actual cardinalities after commit
    // measure the rows written by both branches, including duplicates.
    let [.., left, right] = prior else {
        return None;
    };
    let created = |sql: &String| {
        sql.strip_prefix("CREATE TABLE ")?
            .split_once(" (")
            .map(|(name, _)| name.to_owned())
    };
    let (left, right) = (created(left)?, created(right)?);
    let mut targets = [left.as_str(), right.as_str()]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    let mut insert = |branch: &str| {
        let (name, pair) = branch.split_once(" VALUES (")?;
        let name = table(name)?;
        let (a, b) = pair.strip_suffix(')')?.split_once(", ")?;
        (name != source && targets.remove(name.as_str())).then_some(format!(
            "INSERT INTO {name} SELECT {}, {} FROM {source}",
            column(a)?,
            column(b)?
        ))
    };
    let (first, second) = if let Some(all) = branches.strip_prefix("INSERT ALL INTO ") {
        let (a, b) = all.split_once(" INTO ")?;
        (insert(a)?, insert(b)?)
    } else {
        let (a, b) = branches
            .strip_prefix("INSERT FIRST WHEN ")?
            .split_once(" WHEN ")?;
        let (left, a) = a.split_once(" THEN INTO ")?;
        let (right, b) = b.split_once(" THEN INTO ")?;
        let (key, eq) = left.split_once(" = ")?;
        let (other, gt) = right.split_once(" > ")?;
        let first = format!("{} = {}", column(key)?, eq.parse::<i128>().ok()?);
        let second = format!("{} > {}", column(other)?, gt.parse::<i128>().ok()?);
        (
            format!("{} WHERE {first}", insert(a)?),
            format!("{} WHERE ({first}) IS NOT TRUE AND {second}", insert(b)?),
        )
    };
    Some(format!(
        "BEGIN TRANSACTION; {first}; {second}; COMMIT; SELECT (SELECT count(*) FROM {left}) + (SELECT count(*) FROM {right}) AS \"Count\""
    ))
}
