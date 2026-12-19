//! Row routing in the closed Snowflake integer script grammar.

use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::models::LocalRelation;

/// A second source row matching the same target can make MERGE nondeterministic.
/// Prove uniqueness from the literal first column, before any other kind of write.
fn unique_source(prior: &[String], source: &str, key: &str) -> Option<()> {
    let mut keys = BTreeSet::new();
    let mut declared = false;
    for statement in prior {
        if let Some(columns) = statement.strip_prefix(&format!("CREATE TABLE {source} (")) {
            declared = columns.split_once(' ')?.0 == key;
        } else if let Some(row) = statement.strip_prefix(&format!("INSERT INTO {source} VALUES ("))
        {
            if !keys.insert(row.split_once(',')?.0.trim().parse::<i128>().ok()?) {
                return None;
            }
        } else if statement.starts_with(&format!("INSERT INTO {source} "))
            || (!statement.starts_with("CREATE TABLE ") && !statement.starts_with("INSERT INTO "))
        {
            return None;
        }
    }
    declared.then_some(())
}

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
    if let Some(merge) = sql.strip_prefix("MERGE INTO ") {
        let (target, rest) = merge.split_once(" USING ")?;
        let (source, _) = rest.split_once(" ON ")?;
        let (key, value) = merge
            .split_once(" INSERT (")?
            .1
            .split_once(") VALUES ")?
            .0
            .split_once(", ")?;
        let render = |target: &str, source: &str, key: &str, value: &str| {
            format!(
                "MERGE INTO {target} USING {source} ON {target}.{key} = {source}.{key} WHEN MATCHED THEN UPDATE SET {value} = {source}.{value} WHEN NOT MATCHED THEN INSERT ({key}, {value}) VALUES ({source}.{key}, {source}.{value})"
            )
        };
        if target == source || key == value || sql != render(target, source, key, value) {
            return None;
        }
        let (source, target) = (table(source)?, table(target)?);
        let (key, value) = (format!("\"{key}\""), format!("\"{value}\""));
        for name in [&source, &target] {
            let columns = &objects.get(name.as_str())?.columns;
            if !columns.contains(&key.as_str()) || !columns.contains(&value.as_str()) {
                return None;
            }
        }
        unique_source(prior, &source, &key)?;
        return Some(render(&target, &source, &key, &value));
    }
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
