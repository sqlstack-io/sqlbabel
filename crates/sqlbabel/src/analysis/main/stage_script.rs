//! Internal named stages in closed scripts. Each stage owns its files, keyed by relative path.

use crate::analysis::_helpers::snowflake::conversion::{
    create_stage, stage_head, stage_name, stage_preflight, stage_statements, stage_table,
};
use crate::analysis::_helpers::snowflake::objects::{directory_copy, file_step, stage_tags};
use crate::analysis::constants::STAGE_SCHEMA;
use crate::analysis::models::{StageCatalog, StageFile, StageTable};

/// Resolve every stage mutation against a store created in this script, never an existing object.
pub(crate) fn stage_script(sql: &str, count: usize) -> Option<Vec<String>> {
    let mut catalog = StageCatalog::default();
    let mut converted: Vec<String> = Vec::new();
    let mut created = false;
    let mut steps = stage_statements(sql, count)?.into_iter();
    if sql.to_ascii_uppercase().contains("SYSTEM$GET_TAG") {
        return stage_tags(sql);
    }
    while let Some(statement) = steps.next() {
        let upper = statement.to_ascii_uppercase();
        if let ["DROP", "STAGE", raw] = upper
            .split_ascii_whitespace()
            .collect::<Vec<_>>()
            .as_slice()
            && let Some(name) = stage_name(raw)
            && catalog.retained.contains(&name)
        {
            if !steps
                .next()?
                .eq_ignore_ascii_case(&format!("UNDROP STAGE {raw}"))
            {
                return None;
            }
            converted.extend([
                format!("ALTER TABLE {STAGE_SCHEMA}.{name} RENAME TO retained_{name}"),
                format!("ALTER TABLE {STAGE_SCHEMA}.retained_{name} RENAME TO {name}"),
            ]);
            continue;
        }
        let (next, target, added) = stage_step(statement, catalog)?;
        created |= added;
        catalog = next;
        converted.push(target);
    }
    if !created {
        return None;
    }
    let first = converted.first_mut()?;
    *first = format!("{}; {first}", stage_preflight(&catalog));
    Some(converted)
}

fn stage_step(statement: &str, mut catalog: StageCatalog) -> Option<(StageCatalog, String, bool)> {
    let mut created = false;
    if let Some((head, rest)) = statement.split_once('\'')
        && head.to_ascii_uppercase().starts_with("COPY FILES ")
    {
        let (next, target) = directory_copy(head, rest, catalog)?;
        return Some((next, target, false));
    }
    let (head, literal) = stage_head(statement)?;
    let words = head.split_ascii_whitespace().collect::<Vec<_>>();
    let target = match (words.as_slice(), literal) {
        (["CREATE", "TABLE", ..], None) => {
            let (name, table) = stage_table(statement)?;
            if catalog.tables.insert(name, StageTable::Empty).is_some() {
                return None;
            }
            table
        }
        (["CREATE", "STAGE", name], None)
        | (
            [
                "CREATE",
                "STAGE",
                name,
                "DIRECTORY",
                "=",
                "(ENABLE",
                "=",
                "TRUE)",
            ],
            None,
        )
        | (
            [
                "CREATE",
                "STAGE",
                name,
                "DIRECTORY",
                "=",
                "(ENABLE",
                "=",
                "TRUE)",
                "COMMENT",
                "=",
            ],
            Some(_),
        )
        | (["CREATE", "OR", "ALTER", "STAGE", name, "COMMENT", "="], Some(_)) => {
            let name = stage_name(name)?;
            if catalog
                .stages
                .insert(name.clone(), StageFile::Empty)
                .is_some()
            {
                return None;
            }
            created = true;
            let directory = words.get(3) == Some(&"DIRECTORY");
            if directory {
                catalog.directories.insert(name.clone());
            }
            create_stage(&name, directory, literal)
        }
        (["ALTER", "STAGE", name, "SET", "COMMENT", "="], Some(value)) => {
            let name = stage_name(name)?;
            catalog.stages.get(&name)?;
            format!("COMMENT ON TABLE {STAGE_SCHEMA}.{name} IS '{value}'")
        }
        (["ALTER", "STAGE", name, "RENAME", "TO", new], None) => {
            let (next, target) = rename_stage(catalog, name, new)?;
            catalog = next;
            target
        }
        (["DROP", "STAGE", name], None) => {
            let name = stage_name(name)?;
            catalog.stages.remove(&name)?;
            catalog.directories.remove(&name);
            catalog.refreshed.remove(&name);
            format!("DROP TABLE {STAGE_SCHEMA}.{name}")
        }
        (_, None) => {
            let (next, sql) = file_step(statement, &words, catalog)?;
            catalog = next;
            sql
        }
        _ => return None,
    };
    Some((catalog, target, created))
}

fn rename_stage(
    mut catalog: StageCatalog,
    name: &str,
    new: &str,
) -> Option<(StageCatalog, String)> {
    let name = stage_name(name)?;
    let new = stage_name(new)?;
    let file = catalog.stages.remove(&name)?;
    if catalog.retained.contains(&name) {
        return None;
    }
    if catalog.refreshed.remove(&name) {
        catalog.refreshed.insert(new.clone());
    }
    if catalog.directories.remove(&name) {
        catalog.directories.insert(new.clone());
    }
    if name == new || catalog.stages.insert(new.clone(), file).is_some() {
        return None;
    }
    Some((
        catalog,
        format!("ALTER TABLE {STAGE_SCHEMA}.{name} RENAME TO {new}"),
    ))
}
