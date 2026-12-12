//! The volumes an effect case creates, drops and lists, held in the catalog alone: DuckDB holds no volume, and no rule reads or writes a volume's files, so `SHOW VOLUMES` lists what the script created.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{Catalog, object_name, plain_name};
use crate::databricks::conversion::_helpers::effects::listings::table_pattern;
use crate::databricks::conversion::_helpers::effects::namespaces::option_word;
use crate::databricks::conversion::_helpers::effects::rejected::{exists_raise, missing_raise};
use crate::databricks::conversion::_helpers::support::tree::{
    node_kind, quoted, refused, string_literal,
};
use crate::databricks::conversion::constants::{
    COMMENT_OPTION, DDL_RULE, IF_EXISTS_OPTION, IF_NOT_EXISTS_OPTION, INERT_STATEMENT, LIKE_OPTION,
    SCRIPT_ONLY_METADATA, UTILITY_NODE,
};
use crate::databricks::statement_keys::constants::CREATE_VOLUME_KEY;

/// `CREATE VOLUME [IF NOT EXISTS] name [COMMENT 'text']` of a plain name in the case's schema; one the case holds already raises as Databricks raises, unless IF NOT EXISTS. DuckDB holds no volume, so the volume and its comment rely on script_only_metadata. A location or any other option is refused.
pub(crate) fn create_volume(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction(UTILITY_NODE)?;
    let (if_not_exists, rest) = match operands {
        [option, rest @ ..] if option_word(option) == Some(IF_NOT_EXISTS_OPTION) => (true, rest),
        rest => (false, rest),
    };
    let name = match rest {
        [name] => name,
        [name, comment]
            if option_word(comment) == Some(COMMENT_OPTION)
                && string_literal(comment.pointer("/property/value").unwrap_or(&Value::Null))
                    .is_some() =>
        {
            name
        }
        _ => {
            return Err(refused(
                UTILITY_NODE,
                "no rule converts this CREATE VOLUME option, such as a location".to_owned(),
            ));
        }
    };
    let name = volume_name(name)?;
    if catalog.defines(&name) {
        return Err(refused(
            UTILITY_NODE,
            format!(
                "`{name}` names a table or view, and no recording shows whether Databricks lets a volume share its name"
            ),
        ));
    }
    if catalog.volumes.contains(&name) {
        return Ok(match if_not_exists {
            true => INERT_STATEMENT.to_owned(),
            false => exists_raise(&format!("the volume `{name}`"), log),
        });
    }
    log.divergence(SCRIPT_ONLY_METADATA, &format!("syntax:{CREATE_VOLUME_KEY}"));
    catalog.volumes.push(name);
    Ok(INERT_STATEMENT.to_owned())
}

/// `DROP VOLUME [IF EXISTS] name`; a volume the case does not hold raises as Databricks raises, unless IF EXISTS.
pub(crate) fn drop_volume(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction(UTILITY_NODE)?;
    let (if_exists, name) = match operands {
        [name] => (false, name),
        [option, name] if option_word(option) == Some(IF_EXISTS_OPTION) => (true, name),
        _ => {
            return Err(refused(
                UTILITY_NODE,
                "no rule converts this DROP VOLUME option".to_owned(),
            ));
        }
    };
    let name = volume_name(name)?;
    if !catalog.volumes.contains(&name) {
        return Ok(match if_exists {
            true => INERT_STATEMENT.to_owned(),
            false => missing_raise(&format!("the volume `{name}`"), log),
        });
    }
    catalog.volumes.retain(|volume| *volume != name);
    Ok(INERT_STATEMENT.to_owned())
}

/// `SHOW VOLUMES [LIKE 'pattern']` of the case's schema: the volumes the case holds, by name, each beside the schema's name, as Databricks lists them.
pub(crate) fn show_volumes(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let _rule = log.rule(DDL_RULE);
    catalog.outside_transaction(UTILITY_NODE)?;
    let like = match operands {
        [] => String::new(),
        [option] if option_word(option) == Some(LIKE_OPTION) => format!(
            " WHERE regexp_full_match(volume_name, '({})')",
            table_pattern(option.pointer("/property/value").unwrap_or(&Value::Null))?
        ),
        _ => {
            return Err(refused(
                UTILITY_NODE,
                "no rule converts SHOW VOLUMES of another schema".to_owned(),
            ));
        }
    };
    let names: Vec<String> = catalog
        .volumes
        .iter()
        .map(|volume| format!("'{volume}'"))
        .collect();
    Ok(format!(
        "SELECT current_schema() AS {}, volume_name AS {} FROM unnest(CAST([{}] AS VARCHAR[])) AS shown(volume_name){like} ORDER BY 2",
        quoted("database"),
        quoted("volume_name"),
        names.join(", ")
    ))
}

/// The plain name a volume statement's table node gives, of the case's own schema.
fn volume_name(node: &Value) -> Result<String, Refusal> {
    match node_kind(node) {
        Some(("table", _)) => plain_name(&object_name(node)?, UTILITY_NODE),
        _ => Err(refused(
            UTILITY_NODE,
            "the volume statement names no volume".to_owned(),
        )),
    }
}
