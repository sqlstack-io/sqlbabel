//! Track private relations through a closed script and read the final catalogue.

use std::collections::BTreeMap;

use crate::duckdb::analysis::_helpers::catalogue::{STAGE_GUARD, fields};
use crate::duckdb::analysis::_helpers::declared_keys::{KEYS, declared_keys};
use crate::duckdb::analysis::_helpers::local_functions::local_functions;
use crate::duckdb::analysis::_helpers::sequence_state::sequence_state;
use crate::duckdb::analysis::_helpers::stage_pairs::stage_pairs;
use crate::duckdb::conversion::models::ConvertedEffect;

const TABLE: &str = "table";

type Relations = BTreeMap<String, (String, String, Option<String>)>;

pub(super) const INVENTORY: &str = "SELECT LOWER(table_name) AS `NAME`, CASE table_type WHEN 'MANAGED' THEN 'base table' ELSE LOWER(table_type) END AS `KIND` FROM information_schema.tables WHERE table_catalog = current_catalog() AND table_schema = current_schema() ORDER BY 1, 2";

fn create(mut relations: Relations, sql: &str) -> Option<(Relations, String)> {
    if let Some([table, first, second]) = fields(
        sql,
        r#"CREATE TABLE "([A-Z_]+)" \("([A-Z_]+)" DECIMAL\(38,0\), "([A-Z_]+)" DECIMAL\(38,0\)\)"#,
    ) {
        if first == second
            || relations
                .insert(
                    table.to_owned(),
                    (first.to_owned(), second.to_owned(), None),
                )
                .is_some()
        {
            return None;
        }
        return Some((
            relations,
            format!(
                "CREATE TABLE `{table}` (`{first}` DECIMAL(38,0), `{second}` DECIMAL(38,0)) USING DELTA"
            ),
        ));
    }
    let [kind, table, source, limit] = fields(
        sql,
        r#"CREATE (TABLE|VIEW) "([A-Z_]+)" AS SELECT \* FROM "([A-Z_]+)"( LIMIT 0|)"#,
    )?;
    let (first, second, _) = relations.get(source)?.clone();
    let dependency = matches!(kind, "VIEW").then(|| source.to_owned());
    if relations
        .insert(table.to_owned(), (first, second, dependency))
        .is_some()
    {
        return None;
    }
    Some((
        relations,
        format!("CREATE {kind} `{table}` AS SELECT * FROM `{source}`{limit}"),
    ))
}

fn change(mut relations: Relations, sql: &str) -> Option<(Relations, String)> {
    if sql.starts_with("CREATE ") {
        return create(relations, sql);
    }
    if let Some([table, a, b]) = fields(
        sql,
        r#"INSERT INTO "([A-Z_]+)" VALUES \((-?[0-9]{1,10}|NULL), (-?[0-9]{1,10}|NULL)\)"#,
    ) {
        if relations.get(table)?.2.is_some() {
            return None;
        }
        return Some((
            relations,
            format!("INSERT INTO `{table}` VALUES ({a}, {b})"),
        ));
    }
    if let Some([table, column, value, key, id]) = fields(
        sql,
        r#"UPDATE "([A-Z_]+)" SET "([A-Z_]+)" = (-?[0-9]{1,10}) WHERE "([A-Z_]+)" = (-?[0-9]{1,10})"#,
    ) {
        let (first, second, view) = relations.get(table)?;
        if view.is_some() || key != first || column != second {
            return None;
        }
        return Some((
            relations,
            format!("UPDATE `{table}` SET `{column}` = {value} WHERE `{key}` = {id}"),
        ));
    }
    if let Some([target, source]) = fields(sql, r#"MERGE INTO "([A-Z_]+)" USING "([A-Z_]+)" .+"#) {
        let (key, column, view) = relations.get(target)?;
        if target == source || view.is_some() || relations.get(source)? != relations.get(target)? {
            return None;
        }
        let upsert = format!(
            r#"MERGE INTO "{target}" USING "{source}" ON "{target}"."{key}" = "{source}"."{key}" WHEN MATCHED THEN UPDATE SET "{column}" = "{source}"."{column}" WHEN NOT MATCHED THEN INSERT ("{key}", "{column}") VALUES ("{source}"."{key}", "{source}"."{column}")"#
        );
        if sql != upsert {
            return None;
        }
        let merge = upsert.replace('"', "`");
        return Some((relations, merge));
    }
    let [operation, kind, name, suffix] =
        fields(sql, r#"(DROP|ALTER) (TABLE|VIEW) "([A-Z_]+)"(.*)"#)?;
    let entry = relations.remove(name)?;
    if entry.2.is_some() != matches!(kind, "VIEW")
        || relations.values().any(|v| v.2.as_deref() == Some(name))
    {
        return None;
    }
    if matches!(operation, "DROP") && suffix.is_empty() {
        return Some((relations, format!("DROP {kind} `{name}`")));
    }
    let [next] = fields(suffix, r#" RENAME TO "([A-Z_]+)""#)?;
    if !matches!(operation, "ALTER")
        || next == name
        || relations.insert(next.to_owned(), entry).is_some()
    {
        return None;
    }
    Some((
        relations,
        format!("ALTER {kind} `{name}` RENAME TO `{next}`"),
    ))
}

fn translate(mut relations: Relations, steps: &[String]) -> Option<(Relations, Vec<String>)> {
    let mut output: Vec<String> = Vec::new();
    for step in steps {
        if let Some([first, second, renamed, back]) = fields(
            step,
            r#"BEGIN TRANSACTION; ALTER TABLE "([A-Z_]+)" RENAME TO __sqlbabel_swap; ALTER TABLE "([A-Z_]+)" RENAME TO "([A-Z_]+)"; ALTER TABLE __sqlbabel_swap RENAME TO "([A-Z_]+)"; COMMIT"#,
        ) {
            let (a, b) = (relations.remove(first)?, relations.remove(second)?);
            if first == second
                || relations.contains_key("SQB_SWAP")
                || (renamed, back) != (first, second)
                || a.2.is_some()
                || b.2.is_some()
                || relations
                    .values()
                    .any(|v| v.2.as_deref().is_some_and(|d| [first, second].contains(&d)))
            {
                return None;
            }
            relations.insert(first.to_owned(), b);
            relations.insert(second.to_owned(), a);
            output.extend([
                format!("ALTER TABLE `{first}` RENAME TO `sqb_swap`"),
                format!("ALTER TABLE `{second}` RENAME TO `{first}`"),
                format!("ALTER TABLE `sqb_swap` RENAME TO `{second}`"),
            ]);
            continue;
        }
        let sql = if let Some(single) = step.strip_prefix("BEGIN TRANSACTION; ") {
            let create = single.strip_suffix("; COMMIT")?;
            if !create.starts_with("CREATE TABLE ") || create.contains(';') {
                return None;
            }
            create
        } else {
            step.as_str()
        };
        let (next, statement) = change(relations, sql)?;
        relations = next;
        output.push(statement);
    }
    Some((relations, output))
}

pub(crate) fn inventory(
    setup: &[String],
    statements: &[String],
    probes: &[(&str, &str)],
) -> Option<ConvertedEffect> {
    if setup.first()?.starts_with(KEYS) {
        return declared_keys(setup, statements, probes);
    }
    if setup.first()?.starts_with(STAGE_GUARD) {
        return stage_pairs(setup, statements, probes);
    }
    if let &[("table", rows)] = probes {
        let [first, initial @ ..] = setup else {
            return None;
        };
        let (relations, sql) = create(Relations::new(), first)?;
        let table = rows.to_ascii_uppercase();
        relations.get(&table)?;
        return local_functions(&table, sql, initial, statements);
    }
    if let &[("sequences", names), ("table", rows)] = probes {
        let boundary = setup
            .iter()
            .position(|sql| sql.starts_with("CREATE SEQUENCE "))
            .unwrap_or(setup.len());
        let (relations, initial) = translate(Relations::new(), &setup[..boundary])?;
        let table = rows.to_ascii_uppercase();
        relations.get(&table)?;
        return sequence_state(initial, &setup[boundary..], statements, (names, &table));
    }
    let tables = probes.iter().all(|&(kind, _)| kind == TABLE) && probes.len() > 1;
    if !(tables || probes.contains(&("tables", ""))) || statements.is_empty() {
        return None;
    }
    let (before, setup) = translate(Relations::new(), setup)?;
    let (relations, statements) = translate(before.clone(), statements)?;
    let mut reads: Vec<String> = Vec::new();
    for &(kind, name) in probes {
        let query = match kind {
            "tables" if name.is_empty() => INVENTORY.to_owned(),
            "table" => {
                let key = name.to_ascii_uppercase();
                before.get(&key)?;
                relations.get(&key)?;
                format!("SELECT * FROM `{key}`")
            }
            _ => return None,
        };
        reads.push(query);
    }
    Some(ConvertedEffect {
        setup,
        statements,
        probes: reads,
        provenance: Default::default(),
    })
}
