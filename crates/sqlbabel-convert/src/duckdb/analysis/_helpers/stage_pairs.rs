//! Keep one private file of non-null decimal pairs as rows. No file bytes escape the script.

use std::collections::BTreeMap;

use crate::duckdb::analysis::_helpers::catalogue::{STAGE_GUARD, fields};
use crate::duckdb::conversion::models::ConvertedEffect;

/// Uppercase keys are tables and lowercase keys are stages. A true value means nonempty.
type Contents = BTreeMap<String, bool>;
const PAIR: &str = "(`ID` DECIMAL(38,0), `UNITS` DECIMAL(38,0)) USING DELTA";

fn stage_create(sql: &str) -> Option<(&str, String)> {
    let (sql, note) = if let Some(body) = sql.strip_prefix("BEGIN TRANSACTION; ") {
        let (create, comment) = body.strip_suffix("; COMMIT")?.split_once("; ")?;
        (create, Some(comment))
    } else {
        (sql, None)
    };
    let [name] = fields(
        sql,
        r"CREATE TABLE _sqlbabel\.stage_([a-z][a-z_]*) \(path VARCHAR PRIMARY KEY, content BLOB NOT NULL, written_at TIMESTAMPTZ DEFAULT current_timestamp(?:, size_bytes BIGINT GENERATED ALWAYS AS \(octet_length\(content\)\))?\)",
    )?;
    let mut output = format!("CREATE TABLE `stage_1_{name}` {PAIR}");
    if let Some(note) = note {
        let [key, value] = fields(
            note,
            r"COMMENT ON TABLE _sqlbabel\.stage_([a-z][a-z_]*) IS ('[a-zA-Z0-9_ ]+')",
        )?;
        if key != name {
            return None;
        }
        output.push_str(&format!(" COMMENT {value}"));
    }
    Some((name, output))
}

fn write(mut contents: Contents, sql: &str) -> Option<(Contents, String)> {
    let sql = sql
        .strip_prefix("BEGIN TRANSACTION; ")?
        .strip_suffix("; COMMIT")?;
    if let Some([stage, table]) = fields(
        sql,
        r#"INSERT INTO _sqlbabel\.stage_([a-z][a-z_]*) \(path, content\) SELECT 'rows', encode\(string_agg\(a::VARCHAR \|\| ',' \|\| b::VARCHAR \|\| chr\(10\), ''\)\) FROM "([A-Z][A-Z_]*)" AS source\(a, b\)"#,
    ) {
        if !*contents.get(table)? || contents.insert(stage.to_owned(), true) != Some(false) {
            return None;
        }
        return Some((
            contents,
            format!("INSERT INTO `stage_1_{stage}` SELECT * FROM `{table}`"),
        ));
    }
    if let Some([to, from]) = fields(
        sql,
        r"INSERT INTO _sqlbabel\.stage_([a-z][a-z_]*) \(path, content\) SELECT path, content FROM _sqlbabel\.stage_([a-z][a-z_]*)",
    ) {
        if !*contents.get(from)? || contents.insert(to.to_owned(), true) != Some(false) {
            return None;
        }
        return Some((
            contents,
            format!("INSERT INTO `stage_1_{to}` SELECT * FROM `stage_1_{from}`"),
        ));
    }
    if let Some([stage]) = fields(
        sql,
        r"DELETE FROM _sqlbabel\.stage_([a-z][a-z_]*) WHERE path = 'rows'",
    ) {
        *contents.get_mut(stage)? = false;
        return Some((contents, format!("DELETE FROM `stage_1_{stage}`")));
    }
    let [table, a, b, stage] = fields(
        sql,
        r#"INSERT INTO "([A-Z][A-Z_]*)" SELECT split_part\(line, ',', ([12])\)::DECIMAL\(38,0\) AS id, split_part\(line, ',', ([12])\)::DECIMAL\(38,0\) AS units FROM \(SELECT unnest\(string_split\(rtrim\(decode\(content\), chr\(10\)\), chr\(10\)\)\) AS line FROM _sqlbabel\.stage_([a-z][a-z_]*)\)"#,
    )?;
    if !*contents.get(stage)? || contents.insert(table.to_owned(), true) != Some(false) {
        return None;
    }
    let pair = match (a, b) {
        ("1", "2") => "`ID`, `UNITS`",
        ("2", "1") => "`UNITS`, `ID`",
        _ => return None,
    };
    Some((
        contents,
        format!("INSERT INTO `{table}` SELECT {pair} FROM `stage_1_{stage}`"),
    ))
}

fn step(mut contents: Contents, sql: &str) -> Option<(Contents, String)> {
    if let Some((name, create)) = stage_create(sql) {
        if contents.insert(name.to_owned(), false).is_some() {
            return None;
        }
        return Some((contents, create));
    }
    if let Some([table]) = fields(
        sql,
        r#"CREATE TABLE "([A-Z][A-Z_]*)" \("ID" DECIMAL\(38,0\), "UNITS" DECIMAL\(38,0\)\)"#,
    ) {
        if contents.insert(table.to_owned(), false).is_some() {
            return None;
        }
        return Some((contents, format!("CREATE TABLE `{table}` {PAIR}")));
    }
    if let Some([table, x, y]) = fields(
        sql,
        r#"INSERT INTO "([A-Z][A-Z_]*)" VALUES \((-?[0-9]{1,10}), (-?[0-9]{1,10})\)"#,
    ) {
        *contents.get_mut(table)? = true;
        return Some((contents, format!("INSERT INTO `{table}` VALUES ({x}, {y})")));
    }
    if let Some([table]) = fields(sql, r#"TRUNCATE TABLE "([A-Z][A-Z_]*)""#) {
        *contents.get_mut(table)? = false;
        return Some((contents, format!("TRUNCATE TABLE `{table}`")));
    }
    if let Some([stage]) = fields(sql, r"DROP TABLE _sqlbabel\.stage_([a-z][a-z_]*)") {
        contents.remove(stage)?;
        return Some((contents, format!("DROP TABLE `stage_1_{stage}`")));
    }
    if let Some([old, new]) = fields(
        sql,
        r"ALTER TABLE _sqlbabel\.stage_([a-z][a-z_]*) RENAME TO stage_([a-z][a-z_]*)",
    ) {
        let full = contents.remove(old)?;
        if old == new || contents.insert(new.to_owned(), full).is_some() {
            return None;
        }
        return Some((
            contents,
            format!("ALTER TABLE `stage_1_{old}` RENAME TO `stage_1_{new}`"),
        ));
    }
    if let Some([stage, text]) = fields(
        sql,
        r"COMMENT ON TABLE _sqlbabel\.stage_([a-z][a-z_]*) IS ('[a-zA-Z0-9_ ]+')",
    ) {
        contents.get(stage)?;
        return Some((
            contents,
            format!("COMMENT ON TABLE `stage_1_{stage}` IS {text}"),
        ));
    }
    write(contents, sql)
}

fn read(contents: &Contents, kind: &str, name: &str) -> Option<String> {
    match kind {
        "table" => {
            let table = name.to_ascii_uppercase();
            contents.get(&table)?;
            Some(format!("SELECT * FROM `{table}`"))
        }
        "stage_rows" => {
            let [stage] = fields(name, "([a-z][a-z_]*)")?;
            contents.get(stage)?;
            Some(format!("SELECT * FROM `stage_1_{stage}`"))
        }
        "stages" => {
            let [a, b] = fields(name, "([a-z][a-z_]*),([a-z][a-z_]*)")?;
            Some(format!(
                "SELECT substring(table_name, 9) AS `NAME`, 'Internal Named' AS `STAGE_TYPE`, nullif(comment, '') AS `COMMENT` FROM information_schema.tables WHERE table_catalog = current_catalog() AND table_schema = current_schema() AND table_name IN ('stage_1_{a}', 'stage_1_{b}') ORDER BY 1"
            ))
        }
        _ => None,
    }
}

pub(super) fn stage_pairs(
    setup: &[String],
    statements: &[String],
    probes: &[(&str, &str)],
) -> Option<ConvertedEffect> {
    let [first, rest @ ..] = setup else {
        return None;
    };
    let guarded = first.strip_prefix(STAGE_GUARD)?;
    let (guard, create) = guarded.split_once("; CREATE SCHEMA _sqlbabel; ")?;
    fields::<0>(
        guard,
        r" OR EXISTS \(SELECT 1 FROM information_schema.tables WHERE upper\(table_name\) IN \('[A-Z][A-Z_]*'(?:, '[A-Z][A-Z_]*')*\)\)",
    )?;
    if statements.is_empty() || probes.is_empty() {
        return None;
    }
    let (mut contents, initial) = step(Contents::new(), create)?;
    let mut setup = vec![initial];
    for sql in rest {
        let (next, target) = step(contents, sql)?;
        contents = next;
        setup.push(target);
    }
    let mut reads: Vec<String> = Vec::new();
    for &(kind, name) in probes {
        reads.push(read(&contents, kind, name)?);
    }
    let mut output: Vec<String> = Vec::new();
    for sql in statements {
        let (next, target) = step(contents, sql)?;
        contents = next;
        output.push(target);
    }
    for &(kind, name) in probes {
        read(&contents, kind, name)?;
    }
    Some(ConvertedEffect {
        setup,
        statements: output,
        probes: reads,
        provenance: Default::default(),
    })
}
