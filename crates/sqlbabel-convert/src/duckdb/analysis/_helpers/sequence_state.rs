//! Represent one unconsumed sequence in a private Delta table. No NEXTVAL calls are allowed.

use crate::duckdb::analysis::_helpers::catalogue::fields;
use crate::duckdb::conversion::models::ConvertedEffect;

const CREATE: &str = "CREATE TABLE `_sequence_state_1` (label STRING, initial STRING, stride STRING, remark STRING) USING DELTA";
const DEFINITION: &str =
    r#"CREATE SEQUENCE "([A-Z_]+)" START ([1-9][0-9]{0,8}) INCREMENT ([1-9][0-9]{0,8})"#;

fn step<'a>(current: Option<&str>, sql: &'a str) -> Option<(Option<&'a str>, String)> {
    let Some(name) = current else {
        let [label, initial, stride] = fields(sql, DEFINITION)?;
        return Some((
            Some(label),
            format!(
                "INSERT INTO `_sequence_state_1` VALUES ('{label}', '{initial}', '{stride}', NULL)"
            ),
        ));
    };
    if sql == format!("DROP SEQUENCE \"{name}\"") {
        return Some((None, "DELETE FROM `_sequence_state_1`".to_owned()));
    }
    if let Some([label, text]) = fields(
        sql,
        r#"COMMENT ON SEQUENCE "([A-Z_]+)" IS (NULL|'[A-Za-z0-9_ .-]*')"#,
    ) {
        if label != name {
            return None;
        }
        return Some((
            Some(label),
            format!("UPDATE `_sequence_state_1` SET remark = {text}"),
        ));
    }
    let create = sql
        .strip_prefix(&format!("BEGIN TRANSACTION; DROP SEQUENCE \"{name}\"; "))?
        .strip_suffix("; COMMIT")?;
    let [label, initial, stride] = fields(create, DEFINITION)?;
    Some((
        Some(label),
        format!(
            "UPDATE `_sequence_state_1` SET label = '{label}', initial = '{initial}', stride = '{stride}', remark = NULL"
        ),
    ))
}

pub(super) fn sequence_state(
    mut setup: Vec<String>,
    definitions: &[String],
    statements: &[String],
    (names, table): (&str, &str),
) -> Option<ConvertedEffect> {
    let [first, second] = fields(names, "([a-z_]+),([a-z_]+)")?;
    let [statement] = statements else { return None };
    setup.push(CREATE.to_owned());
    let mut current = None;
    for definition in definitions {
        let (name, sql) = step(current, definition)?;
        current = name;
        setup.push(sql);
    }
    let (_, change) = step(current, statement)?;
    let probe = format!(
        "SELECT lower(label) AS `NAME`, initial AS `START_VALUE`, stride AS `INCREMENT`, initial AS `NEXT_VALUE`, 'YES' AS `ORDERED`, remark AS `COMMENT` FROM `_sequence_state_1` WHERE lower(label) IN ('{first}', '{second}') ORDER BY 1"
    );
    Some(ConvertedEffect {
        setup,
        statements: vec![change],
        probes: vec![probe, format!("SELECT * FROM `{table}`")],
        provenance: Default::default(),
    })
}
