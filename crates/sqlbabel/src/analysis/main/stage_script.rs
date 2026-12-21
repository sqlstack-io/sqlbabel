//! Internal named stages in closed scripts. Each stage owns its files, keyed by relative path.

use crate::analysis::_helpers::snowflake::conversion::{
    stage_name, stage_preflight, stage_statements,
};
use crate::analysis::_helpers::snowflake::objects::stage_tags;
use crate::analysis::_helpers::snowflake::stages::stage_step;
use crate::analysis::constants::STAGE_SCHEMA;
use crate::analysis::models::StageCatalog;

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
