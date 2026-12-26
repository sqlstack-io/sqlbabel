//! Keep one private file of non-null decimal pairs as rows, and named CSV file formats as rows of a private table. No file bytes escape the script.

use std::collections::BTreeMap;

use crate::duckdb::analysis::_helpers::catalogue::{STAGE_GUARD, fields};
use crate::duckdb::conversion::models::ConvertedEffect;

/// Uppercase keys are tables and lowercase keys are stages. A true value means nonempty.
type Contents = BTreeMap<String, bool>;
/// What the script has written: its tables and stages, the field delimiter of each stage's file, and of each file format by name.
#[derive(Default)]
struct State {
    contents: Contents,
    written: BTreeMap<String, String>,
    formats: BTreeMap<String, String>,
}
const PAIR: &str = "(`ID` DECIMAL(38,0), `UNITS` DECIMAL(38,0)) USING DELTA";
const FORMATS: &str = "CREATE TABLE _sqlbabel.file_formats (file_format_name VARCHAR PRIMARY KEY, file_format_type VARCHAR, field_delimiter VARCHAR, skip_header DECIMAL(38,0), comment VARCHAR)";
const FORMAT_TABLE: &str = "CREATE TABLE `_file_formats_1` (name STRING, kind STRING, delimiter STRING, skip DECIMAL(38,0), remark STRING) USING DELTA";
/// A field delimiter no decimal text contains.
const DELIMITER: &str = "([,|])";
const COMMA: &str = "','";
const FILE_FORMATS: &str = "file_formats";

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

fn format(mut state: State, sql: &str) -> Option<(State, String)> {
    if let Some([name, delimiter]) = fields(
        sql,
        &format!(
            r"INSERT INTO _sqlbabel\.file_formats VALUES \('([A-Z][A-Z_]*)', 'CSV', '{DELIMITER}', 0, NULL\)"
        ),
    ) {
        if state
            .formats
            .insert(name.to_owned(), delimiter.to_owned())
            .is_some()
        {
            return None;
        }
        return Some((
            state,
            format!(
                "INSERT INTO `_file_formats_1` VALUES ('{name}', 'CSV', '{delimiter}', 0, NULL)"
            ),
        ));
    }
    if let Some([next, name]) = fields(
        sql,
        r"UPDATE _sqlbabel\.file_formats SET file_format_name = '([A-Z][A-Z_]*)' WHERE file_format_name = '([A-Z][A-Z_]*)'",
    ) {
        let delimiter = state.formats.remove(name)?;
        if next == name || state.formats.insert(next.to_owned(), delimiter).is_some() {
            return None;
        }
        return Some((
            state,
            format!("UPDATE `_file_formats_1` SET name = '{next}' WHERE name = '{name}'"),
        ));
    }
    if let Some([delimiter, name]) = fields(
        sql,
        &format!(
            r"UPDATE _sqlbabel\.file_formats SET field_delimiter = '{DELIMITER}' WHERE file_format_name = '([A-Z][A-Z_]*)'"
        ),
    ) {
        *state.formats.get_mut(name)? = delimiter.to_owned();
        return Some((
            state,
            format!("UPDATE `_file_formats_1` SET delimiter = '{delimiter}' WHERE name = '{name}'"),
        ));
    }
    let [name] = fields(
        sql,
        r"DELETE FROM _sqlbabel\.file_formats WHERE file_format_name = '([A-Z][A-Z_]*)'",
    )?;
    state.formats.remove(name)?;
    Some((
        state,
        format!("DELETE FROM `_file_formats_1` WHERE name = '{name}'"),
    ))
}

/// The delimiter a load splits on: a literal, or one named file format's current delimiter, the same at both fields.
fn split_on<'a>(state: &'a State, first: &'a str, second: &str) -> Option<&'a str> {
    if first != second {
        return None;
    }
    if let Some(name) = first
        .strip_prefix(
            "(SELECT field_delimiter FROM _sqlbabel.file_formats WHERE file_format_name = '",
        )
        .and_then(|rest| rest.strip_suffix("')"))
    {
        return state.formats.get(name).map(String::as_str);
    }
    (first == COMMA).then_some(",")
}

fn write(mut state: State, sql: &str) -> Option<(State, String)> {
    let sql = sql
        .strip_prefix("BEGIN TRANSACTION; ")?
        .strip_suffix("; COMMIT")?;
    if sql.contains("_sqlbabel.file_formats") && !sql.starts_with("INSERT INTO \"") {
        return format(state, sql);
    }
    if let Some([stage, delimiter, table]) = fields(
        sql,
        &format!(
            r#"INSERT INTO _sqlbabel\.stage_([a-z][a-z_]*) \(path, content\) SELECT 'rows', encode\(string_agg\(a::VARCHAR \|\| '{DELIMITER}' \|\| b::VARCHAR \|\| chr\(10\), ''\)\) FROM "([A-Z][A-Z_]*)" AS source\(a, b\)"#
        ),
    ) {
        if !*state.contents.get(table)?
            || state.contents.insert(stage.to_owned(), true) != Some(false)
        {
            return None;
        }
        state.written.insert(stage.to_owned(), delimiter.to_owned());
        return Some((
            state,
            format!("INSERT INTO `stage_1_{stage}` SELECT * FROM `{table}`"),
        ));
    }
    if let Some([stage, a, delimiter, b]) = fields(
        sql,
        &format!(
            r"INSERT INTO _sqlbabel\.stage_([a-z][a-z_]*) \(path, content\) VALUES \('[a-z_]+\.csv', encode\('(-?[0-9]{{1,10}}){DELIMITER}(-?[0-9]{{1,10}})' \|\| chr\(10\)\)\)"
        ),
    ) {
        if state.contents.insert(stage.to_owned(), true) != Some(false) {
            return None;
        }
        state.written.insert(stage.to_owned(), delimiter.to_owned());
        return Some((
            state,
            format!("INSERT INTO `stage_1_{stage}` VALUES ({a}, {b})"),
        ));
    }
    if let Some([stage, again]) = fields(
        sql,
        r"ALTER TABLE _sqlbabel\.stage_([a-z][a-z_]*) ADD COLUMN relative_path VARCHAR; UPDATE _sqlbabel\.stage_([a-z][a-z_]*) SET relative_path = path",
    ) {
        state.contents.get(stage)?;
        if stage != again {
            return None;
        }
        return Some((state, property(stage, "SET", "'sqb.refreshed' = 'true'")));
    }
    if let Some([to, from]) = fields(
        sql,
        r"INSERT INTO _sqlbabel\.stage_([a-z][a-z_]*) \(path, content\) SELECT (?:path|'[a-z_]+\.csv'), content FROM _sqlbabel\.stage_([a-z][a-z_]*)",
    ) {
        if !*state.contents.get(from)? || state.contents.insert(to.to_owned(), true) != Some(false)
        {
            return None;
        }
        let delimiter = state.written.get(from)?.clone();
        state.written.insert(to.to_owned(), delimiter);
        return Some((
            state,
            format!("INSERT INTO `stage_1_{to}` SELECT * FROM `stage_1_{from}`"),
        ));
    }
    if let Some([stage]) = fields(
        sql,
        r"DELETE FROM _sqlbabel\.stage_([a-z][a-z_]*) WHERE path = 'rows'",
    ) {
        *state.contents.get_mut(stage)? = false;
        state.written.remove(stage);
        return Some((state, format!("DELETE FROM `stage_1_{stage}`")));
    }
    let [table, first, a, second, b, stage] = fields(
        sql,
        r#"INSERT INTO "([A-Z][A-Z_]*)" SELECT split_part\(line, ('[,|]'|\(SELECT field_delimiter FROM _sqlbabel\.file_formats WHERE file_format_name = '[A-Z][A-Z_]*'\)), ([12])\)::DECIMAL\(38,0\) AS id, split_part\(line, ('[,|]'|\(SELECT field_delimiter FROM _sqlbabel\.file_formats WHERE file_format_name = '[A-Z][A-Z_]*'\)), ([12])\)::DECIMAL\(38,0\) AS units FROM \(SELECT unnest\(string_split\(rtrim\(decode\(content\), chr\(10\)\), chr\(10\)\)\) AS line FROM _sqlbabel\.stage_([a-z][a-z_]*)\)"#,
    )?;
    if !*state.contents.get(stage)?
        || split_on(&state, first, second)? != state.written.get(stage)?
        || state.contents.insert(table.to_owned(), true) != Some(false)
    {
        return None;
    }
    let pair = match (a, b) {
        ("1", "2") => "`ID`, `UNITS`",
        ("2", "1") => "`UNITS`, `ID`",
        _ => return None,
    };
    Some((
        state,
        format!("INSERT INTO `{table}` SELECT {pair} FROM `stage_1_{stage}`"),
    ))
}

/// The state key and Databricks table of a stage, or of a dropped stage kept for undrop under a key no stage name can take.
fn stage_key(name: &str) -> Option<(String, String)> {
    if let Some(stage) = name.strip_prefix("retained_stage_") {
        return Some((format!("~{stage}"), format!("retained_1_{stage}")));
    }
    let stage = name.strip_prefix("stage_")?;
    Some((stage.to_owned(), format!("stage_1_{stage}")))
}

/// A stage setting no probe reads, kept as a table property so the step still runs.
fn property(stage: &str, action: &str, setting: &str) -> String {
    format!("ALTER TABLE `stage_1_{stage}` {action} TBLPROPERTIES ({setting})")
}

fn step(mut state: State, sql: &str) -> Option<(State, String)> {
    if let Some((name, create)) = stage_create(sql) {
        if state.contents.insert(name.to_owned(), false).is_some() {
            return None;
        }
        return Some((state, create));
    }
    if let Some([table]) = fields(
        sql,
        r#"CREATE TABLE "([A-Z][A-Z_]*)" \("ID" DECIMAL\(38,0\), "UNITS" DECIMAL\(38,0\)\)"#,
    ) {
        if state.contents.insert(table.to_owned(), false).is_some() {
            return None;
        }
        return Some((state, format!("CREATE TABLE `{table}` {PAIR}")));
    }
    if let Some([table, x, y]) = fields(
        sql,
        r#"INSERT INTO "([A-Z][A-Z_]*)" VALUES \((-?[0-9]{1,10}), (-?[0-9]{1,10})\)"#,
    ) {
        *state.contents.get_mut(table)? = true;
        return Some((state, format!("INSERT INTO `{table}` VALUES ({x}, {y})")));
    }
    if let Some([table]) = fields(sql, r#"TRUNCATE TABLE "([A-Z][A-Z_]*)""#) {
        *state.contents.get_mut(table)? = false;
        return Some((state, format!("TRUNCATE TABLE `{table}`")));
    }
    if let Some([stage]) = fields(sql, r"DROP TABLE _sqlbabel\.stage_([a-z][a-z_]*)") {
        state.contents.remove(stage)?;
        state.written.remove(stage);
        return Some((state, format!("DROP TABLE `stage_1_{stage}`")));
    }
    if let Some([stage, setting]) = fields(
        sql,
        r"ALTER TABLE _sqlbabel\.stage_([a-z][a-z_]*) ADD COLUMN (directory_enabled BOOLEAN DEFAULT TRUE|retention_days INTEGER DEFAULT [0-9]{1,5})",
    ) {
        state.contents.get(stage)?;
        let [key, _, value] = fields(setting, r"([a-z_]+) ([A-Z]+) DEFAULT ([0-9]+|TRUE)")?;
        let value = value.to_ascii_lowercase();
        return Some((
            state,
            property(stage, "SET", &format!("'sqb.{key}' = '{value}'")),
        ));
    }
    if let Some([stage]) = fields(
        sql,
        r"ALTER TABLE _sqlbabel\.stage_([a-z][a-z_]*) DROP COLUMN retention_days",
    ) {
        state.contents.get(stage)?;
        return Some((state, property(stage, "UNSET", "'sqb.retention_days'")));
    }
    if let Some([old, new]) = fields(
        sql,
        r"ALTER TABLE _sqlbabel\.((?:retained_)?stage_[a-z][a-z_]*) RENAME TO ((?:retained_)?stage_[a-z][a-z_]*)",
    ) {
        let ((old, from), (new, to)) = (stage_key(old)?, stage_key(new)?);
        let full = state.contents.remove(&old)?;
        if old == new || state.contents.insert(new.clone(), full).is_some() {
            return None;
        }
        if let Some(delimiter) = state.written.remove(&old) {
            state.written.insert(new, delimiter);
        }
        return Some((state, format!("ALTER TABLE `{from}` RENAME TO `{to}`")));
    }
    if let Some([stage, text]) = fields(
        sql,
        r"COMMENT ON TABLE _sqlbabel\.stage_([a-z][a-z_]*) IS ('[a-zA-Z0-9_ ]+')",
    ) {
        state.contents.get(stage)?;
        return Some((
            state,
            format!("COMMENT ON TABLE `stage_1_{stage}` IS {text}"),
        ));
    }
    write(state, sql)
}

fn read(state: &State, kind: &str, name: &str) -> Option<String> {
    match kind {
        "table" => {
            let table = name.to_ascii_uppercase();
            state.contents.get(&table)?;
            Some(format!("SELECT * FROM `{table}`"))
        }
        "stage_rows" => {
            let [stage] = fields(name, "([a-z][a-z_]*)")?;
            state.contents.get(stage)?;
            Some(format!("SELECT * FROM `stage_1_{stage}`"))
        }
        "stages" => {
            let [names] = fields(name, "([a-z][a-z_]*(?:,[a-z][a-z_]*)?)")?;
            let tables = names
                .split(',')
                .map(|stage| format!("'stage_1_{stage}'"))
                .collect::<Vec<_>>()
                .join(", ");
            Some(format!(
                "SELECT substring(table_name, 9) AS `NAME`, 'Internal Named' AS `STAGE_TYPE`, nullif(comment, '') AS `COMMENT` FROM information_schema.tables WHERE table_catalog = current_catalog() AND table_schema = current_schema() AND table_name IN ({tables}) ORDER BY 1"
            ))
        }
        "file_formats" => {
            let [a, b] = fields(name, "([a-z][a-z_]*),([a-z][a-z_]*)")?;
            Some(format!(
                "SELECT lower(name) AS `NAME`, kind AS `FILE_FORMAT_TYPE`, delimiter AS `FIELD_DELIMITER`, skip AS `SKIP_HEADER`, remark AS `COMMENT` FROM `_file_formats_1` WHERE lower(name) IN ('{a}', '{b}') ORDER BY 1"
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
        r"(?: OR EXISTS \(SELECT 1 FROM information_schema.tables WHERE upper\(table_name\) IN \('[A-Z][A-Z_]*'(?:, '[A-Z][A-Z_]*')*\)\))?",
    )?;
    if statements.is_empty() || probes.is_empty() {
        return None;
    }
    let mut setup: Vec<String> = Vec::new();
    let create = match create.strip_prefix(FORMATS) {
        Some(tail) => {
            setup.push(FORMAT_TABLE.to_owned());
            tail.strip_prefix("; ")?
        }
        None => create,
    };
    let formats = !setup.is_empty();
    if formats != probes.iter().any(|&(kind, _)| kind == FILE_FORMATS) {
        return None;
    }
    let (mut state, initial) = step(State::default(), create)?;
    setup.push(initial);
    for sql in rest {
        let (next, target) = step(state, sql)?;
        state = next;
        setup.push(target);
    }
    let mut reads: Vec<String> = Vec::new();
    for &(kind, name) in probes {
        reads.push(read(&state, kind, name)?);
    }
    let mut output: Vec<String> = Vec::new();
    for sql in statements {
        let (next, target) = step(state, sql)?;
        state = next;
        output.push(target);
    }
    for &(kind, name) in probes {
        read(&state, kind, name)?;
    }
    Some(ConvertedEffect {
        setup,
        statements: output,
        probes: reads,
        provenance: Default::default(),
    })
}
