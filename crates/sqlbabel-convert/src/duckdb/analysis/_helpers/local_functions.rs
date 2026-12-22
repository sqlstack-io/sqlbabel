//! Bind a private numeric macro to every insert that consumes it.

use crate::duckdb::analysis::_helpers::catalogue::fields;
use crate::duckdb::conversion::models::ConvertedEffect;

fn declaration(sql: &str) -> Option<(&str, Option<&str>, String)> {
    let [name, ty, body] = fields(
        sql,
        r#"CREATE MACRO "([A-Z_]+)"\(x (DECIMAL\(38,0\)|DOUBLE)\) AS (.+)"#,
    )?;
    let prefix = format!("CREATE FUNCTION `sqb_{name}`(x {ty}) RETURNS");
    if let Some([column, offset]) = fields(
        body,
        r#"TABLE SELECT x AS "([A-Z_]+)" UNION ALL SELECT x \+ ([1-9][0-9]{0,8})"#,
    ) {
        return Some((
            name,
            Some(column),
            format!(
                "{prefix} TABLE (`{column}` {ty}) RETURN SELECT x AS `{column}` UNION ALL SELECT x + {offset}"
            ),
        ));
    }
    let [select, offset, cast, alias] = fields(
        body,
        r#"(TABLE SELECT |)\(x \+ ([1-9][0-9]{0,8})\)::(DECIMAL\(38,0\)|DOUBLE)(.*)"#,
    )?;
    if cast != ty {
        return None;
    }
    let value = format!("CAST(x + {offset} AS {ty})");
    if select.is_empty() && alias.is_empty() {
        return Some((name, None, format!("{prefix} {ty} RETURN {value}")));
    }
    if select.is_empty() {
        return None;
    }
    let [column] = fields(alias, r#" AS "([A-Z_]+)""#)?;
    Some((
        name,
        Some(column),
        format!("{prefix} TABLE (`{column}` {ty}) RETURN SELECT {value} AS `{column}`"),
    ))
}

fn insert(sql: &str, table: &str, name: &str, column: Option<&str>) -> Option<String> {
    let select = sql.strip_prefix(&format!("INSERT INTO \"{table}\" SELECT "))?;
    let [first, projection, called, argument] = fields(
        select,
        r#"(-?[0-9]{1,9}|"[A-Z_]+"), (.*)"([A-Z_]+)"\((-?[0-9]{1,9})\)"#,
    )?;
    if called != name {
        return None;
    }
    let call = format!("`sqb_{name}`({argument})");
    let prefix = format!("INSERT INTO `{table}` SELECT");
    match column {
        None if projection.is_empty() && !first.starts_with('"') => {
            Some(format!("{prefix} {first}, {call}"))
        }
        Some(key) if projection == format!("\"{key}\" FROM ") => {
            let id = if first == format!("\"{key}\"") {
                format!("`{key}`")
            } else if !first.starts_with('"') {
                first.to_owned()
            } else {
                return None;
            };
            Some(format!("{prefix} {id}, `{key}` FROM {call}"))
        }
        _ => None,
    }
}

pub(super) fn local_functions(
    table: &str,
    create: String,
    initial: &[String],
    steps: &[String],
) -> Option<ConvertedEffect> {
    let mut setup = vec![create];
    let mut statements: Vec<String> = Vec::new();
    let steps = match (initial, steps) {
        ([], rest) => rest,
        ([prior], [drop, rest @ ..]) => {
            let (old, None, definition) = declaration(prior)? else {
                return None;
            };
            if *drop != format!("DROP MACRO \"{old}\"") {
                return None;
            }
            setup.push(definition);
            statements.push(format!("DROP FUNCTION `sqb_{old}`"));
            rest
        }
        _ => return None,
    };
    let [function, calls @ ..] = steps else {
        return None;
    };
    if calls.is_empty() {
        return None;
    }
    let (name, column, definition) = declaration(function)?;
    statements.push(definition);
    for call in calls {
        statements.push(insert(call, table, name, column)?);
    }
    Some(ConvertedEffect {
        setup,
        statements,
        probes: vec![format!("SELECT * FROM `{table}`")],
        provenance: Default::default(),
    })
}
