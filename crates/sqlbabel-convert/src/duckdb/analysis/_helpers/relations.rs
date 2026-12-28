//! Bind two-column literal tables, their views and materialized projections.

use std::collections::{BTreeMap, BTreeSet};

use crate::duckdb::analysis::_helpers::catalogue::{LOCAL, comment, constant, fields, tag};
use crate::duckdb::analysis::models::RelationRead;
use crate::duckdb::conversion::models::{Converted, DuckdbType};
use sqlbabel_syntax::tokens::models::Dialect;

type Rows = Vec<(i32, i32)>;

fn insert(step: &str, table: &str) -> Option<Rows> {
    let values = step
        .strip_prefix(&format!("INSERT INTO \"{table}\" VALUES ("))?
        .strip_suffix(')')?;
    let mut rows: Rows = Vec::new();
    for row in values.split("), (") {
        let [a, b] = fields(row, "(-?[0-9]{1,8}), (-?[0-9]{1,8})")?;
        let (Ok(x), Ok(y)) = (a.parse(), b.parse()) else {
            return None;
        };
        rows.push((x, y));
    }
    Some(rows)
}

/// BigQuery needs the table's dataset in the stored view, even when creation uses a default dataset.
fn create_view(target: Dialect, name: &str, columns: &str, table: &str) -> String {
    let create = format!("CREATE VIEW `{name}` AS SELECT {columns} FROM");
    if target == Dialect::BigQuery {
        return format!(
            "EXECUTE IMMEDIATE (SELECT FORMAT('{create} `%s.%s.{table}`', table_catalog, table_schema) FROM INFORMATION_SCHEMA.TABLES WHERE table_name = '{table}' AND table_type = 'BASE TABLE')"
        );
    }
    format!("{create} `{table}`")
}

impl RelationRead {
    /// Bind the complete local relation program once, retaining its DDL and writes on the target.
    pub fn write(setup: &str, read: &str, target: Dialect) -> Option<Converted> {
        if !setup.starts_with("CREATE TABLE \"") || !read.starts_with("SELECT ") {
            return None;
        }
        let steps = setup.split(';').map(str::trim_ascii).collect::<Vec<_>>();
        let [create, note, write, view] = steps.as_slice() else {
            return Self::schedule(&steps, read, target);
        };
        let [table, key, value] = fields(
            create,
            r#"CREATE TABLE "([A-Z_]+)" \("([A-Z_]+)" DECIMAL\(38,0\) NOT NULL, "([A-Z_]+)" DECIMAL\(38,0\)\)"#,
        )?;
        let text = comment(&[*note], &format!("COLUMN \"{table}\".\"{value}\""))??;
        let [name] = fields(view, r#"CREATE VIEW "([A-Z_]+)" AS .+"#)?;
        if table == name
            || key == value
            || *view
                != format!(
                    "CREATE VIEW \"{name}\" AS SELECT \"{key}\", \"{value}\" FROM \"{table}\""
                )
        {
            return None;
        }
        let kind = [
            Self::Objects,
            Self::Views,
            Self::ViewFlags,
            Self::Columns,
            Self::Tables,
            Self::TableKind,
        ]
        .into_iter()
        .find(|kind| kind.duckdb(table, name) == read)?;
        let values = insert(write, table)?
            .into_iter()
            .map(|(x, y)| format!("({x}, {y})"))
            .collect::<Vec<_>>()
            .join(", ");
        let kind_column = if matches!(kind, Self::TableKind) {
            ", 'TABLE' AS kind"
        } else {
            ""
        };
        let (types, engine, sql) = match target {
            Dialect::BigQuery => {
                let sql = match kind {
                    Self::Objects => format!(
                        "SELECT table_name AS `name`, IF(table_type = 'BASE TABLE', 'TABLE', table_type) AS kind FROM INFORMATION_SCHEMA.TABLES WHERE table_name IN ('{table}', '{name}') ORDER BY `name`"
                    ),
                    Self::Views => format!(
                        "SELECT table_name AS `name` FROM INFORMATION_SCHEMA.VIEWS WHERE table_name = '{name}'"
                    ),
                    Self::ViewFlags => format!(
                        "SELECT table_name AS `name`, 'false' AS is_secure, IF(table_type = 'MATERIALIZED VIEW', 'true', 'false') AS is_materialized FROM INFORMATION_SCHEMA.TABLES WHERE table_name = '{name}' AND table_type IN ('VIEW', 'MATERIALIZED VIEW')"
                    ),
                    Self::Columns => format!(
                        "SELECT table_name, column_name, COALESCE(description, '') AS `comment` FROM INFORMATION_SCHEMA.COLUMN_FIELD_PATHS WHERE table_name = '{table}' AND field_path = column_name ORDER BY column_name"
                    ),
                    Self::Tables | Self::TableKind => format!(
                        "SELECT table_name AS `name`{kind_column}, CAST((SELECT count(*) FROM `{table}`) AS BIGNUMERIC) AS `rows` FROM INFORMATION_SCHEMA.TABLES WHERE table_name = '{table}' AND table_type = 'BASE TABLE'"
                    ),
                };
                (
                    format!(
                        "`{key}` BIGNUMERIC(38,0) NOT NULL, `{value}` BIGNUMERIC(38,0) OPTIONS(description={text})"
                    ),
                    "",
                    sql,
                )
            }
            #[cfg(feature = "databricks")]
            Dialect::Databricks => {
                let scope = "table_catalog = current_catalog() AND table_schema = current_schema()";
                let sql = match kind {
                    Self::Objects => format!(
                        "SELECT upper(table_name) AS `name`, CASE table_type WHEN 'VIEW' THEN 'VIEW' WHEN 'MANAGED' THEN 'TABLE' ELSE table_type END AS `kind` FROM information_schema.tables WHERE {scope} AND upper(table_name) IN ('{table}', '{name}') ORDER BY `name`"
                    ),
                    Self::Views => format!(
                        "SELECT upper(table_name) AS `name` FROM information_schema.views WHERE {scope} AND upper(table_name) = '{name}'"
                    ),
                    Self::ViewFlags => format!(
                        "SELECT upper(table_name) AS `name`, 'false' AS is_secure, IF(table_type = 'MATERIALIZED_VIEW', 'true', 'false') AS is_materialized FROM information_schema.tables WHERE {scope} AND upper(table_name) = '{name}' AND table_type IN ('VIEW', 'MATERIALIZED_VIEW')"
                    ),
                    Self::Columns => format!(
                        "SELECT upper(table_name) AS table_name, column_name, coalesce(comment, '') AS `comment` FROM information_schema.columns WHERE {scope} AND upper(table_name) = '{table}' ORDER BY column_name"
                    ),
                    Self::Tables | Self::TableKind => format!(
                        "SELECT upper(table_name) AS `name`{kind_column}, CAST((SELECT count(*) FROM `{table}`) AS DECIMAL(38,0)) AS `rows` FROM information_schema.tables WHERE {scope} AND upper(table_name) = '{table}' AND table_type = 'MANAGED'"
                    ),
                };
                (
                    format!(
                        "`{key}` DECIMAL(38,0) NOT NULL, `{value}` DECIMAL(38,0) COMMENT {text}"
                    ),
                    " USING DELTA",
                    sql,
                )
            }
            #[cfg(feature = "clickhouse")]
            Dialect::ClickHouse => {
                let sql = match kind {
                    Self::Objects => format!(
                        "SELECT name, if(engine = 'View', 'VIEW', 'TABLE') AS kind FROM system.tables WHERE database = currentDatabase() AND name IN ('{table}', '{name}') ORDER BY name"
                    ),
                    Self::Views => format!(
                        "SELECT name FROM system.tables WHERE database = currentDatabase() AND name = '{name}' AND engine = 'View'"
                    ),
                    Self::ViewFlags => format!(
                        "SELECT name, 'false' AS is_secure, if(engine = 'MaterializedView', 'true', 'false') AS is_materialized FROM system.tables WHERE database = currentDatabase() AND name = '{name}' AND engine IN ('View', 'MaterializedView')"
                    ),
                    Self::Columns => format!(
                        "SELECT `table` AS table_name, name AS column_name, comment FROM system.columns WHERE database = currentDatabase() AND `table` = '{table}' ORDER BY column_name"
                    ),
                    Self::Tables | Self::TableKind => format!(
                        "SELECT name{kind_column}, CAST((SELECT count() FROM `{table}`) AS Decimal(38,0)) AS `rows` FROM system.tables WHERE database = currentDatabase() AND name = '{table}' AND engine = 'MergeTree'"
                    ),
                };
                (
                    format!(
                        "`{key}` Decimal(38,0), `{value}` Nullable(Decimal(38,0)) COMMENT {text}"
                    ),
                    " ENGINE = MergeTree ORDER BY tuple()",
                    sql,
                )
            }
            _ => return None,
        };
        let text = |name: &str| (name.to_owned(), DuckdbType::Varchar);
        let mut columns = match kind {
            Self::Objects => vec![text("name"), text("kind")],
            Self::Views => vec![text("name")],
            Self::ViewFlags => vec![text("name"), text("is_secure"), text("is_materialized")],
            Self::Columns => vec![text("table_name"), text("column_name"), text("comment")],
            Self::Tables | Self::TableKind => vec![
                text("name"),
                (
                    "rows".to_owned(),
                    DuckdbType::Decimal {
                        precision: 38,
                        scale: 0,
                    },
                ),
            ],
        };
        if matches!(kind, Self::TableKind) {
            columns.insert(1, text("kind"));
        }
        Some(Converted {
            setup: vec![
                format!("CREATE TABLE `{table}` ({types}){engine}"),
                format!("INSERT INTO `{table}` VALUES {values}"),
                create_view(target, name, &format!("`{key}`, `{value}`"), table),
            ],
            sql,
            columns,
            warning: None,
            provenance: Default::default(),
        })
    }

    fn schedule(steps: &[&str], read: &str, target: Dialect) -> Option<Converted> {
        let [create, rest @ ..] = steps else {
            return None;
        };
        let [table] = fields(create, r#"CREATE TABLE "([A-Z_]+)" \(ID DECIMAL\(38,0\)\)"#)?;
        let (name, object) = match rest {
            [] => (table, "table"),
            [view] => {
                let [name, from] = fields(
                    view,
                    r#"CREATE VIEW "([A-Z_]+)" AS SELECT ID FROM "([A-Z_]+)""#,
                )?;
                if from != table || name == table {
                    return None;
                }
                (name, "view")
            }
            _ => return None,
        };
        if read
            != format!(
                r#"SELECT 'DATA_METRIC_SCHEDULE' AS "key", FALSE AS HAS_OVERRIDE FROM duckdb_{object}s() WHERE {LOCAL} AND {object}_name = '{name}'"#
            )
        {
            return None;
        }
        let view = !rest.is_empty();
        let (definition, catalogue) = match target {
            Dialect::BigQuery => {
                let kind = if view { "VIEW" } else { "BASE TABLE" };
                (
                    "(ID BIGNUMERIC(38,0))",
                    format!(
                        "INFORMATION_SCHEMA.TABLES WHERE table_name = '{name}' AND table_type = '{kind}'"
                    ),
                )
            }
            #[cfg(feature = "databricks")]
            Dialect::Databricks => {
                let kind = if view { "VIEW" } else { "MANAGED" };
                (
                    "(ID DECIMAL(38,0)) USING DELTA",
                    format!(
                        "information_schema.tables WHERE table_catalog = current_catalog() AND table_schema = current_schema() AND upper(table_name) = '{name}' AND table_type = '{kind}'"
                    ),
                )
            }
            #[cfg(feature = "clickhouse")]
            Dialect::ClickHouse => {
                let kind = if view { "View" } else { "MergeTree" };
                (
                    "(ID Nullable(Decimal(38,0))) ENGINE = MergeTree ORDER BY tuple()",
                    format!(
                        "system.tables WHERE database = currentDatabase() AND name = '{name}' AND engine = '{kind}'"
                    ),
                )
            }
            _ => return None,
        };
        let mut setup = vec![format!("CREATE TABLE `{table}` {definition}")];
        if view {
            setup.push(create_view(target, name, "ID", table));
        }
        Some(Converted {
            setup,
            sql: format!(
                "SELECT 'DATA_METRIC_SCHEDULE' AS `key`, false AS HAS_OVERRIDE FROM {catalogue}"
            ),
            columns: vec![
                ("key".to_owned(), DuckdbType::Varchar),
                ("HAS_OVERRIDE".to_owned(), DuckdbType::Boolean),
            ],
            warning: None,
            provenance: Default::default(),
        })
    }
}

fn ordered(sql: &str, name: &str, (key, value): (&str, &str), rows: &Rows) -> Option<String> {
    const MAX_ROWS: usize = 32;
    if rows.len() > MAX_ROWS {
        return None;
    }
    let order = sql.strip_prefix(&format!(
        "SELECT \"{key}\", \"{value}\" FROM \"{name}\" ORDER BY "
    ))?;
    let order = if order == format!("\"{key}\"")
        && rows.iter().map(|r| r.0).collect::<BTreeSet<_>>().len() == rows.len()
    {
        format!("\"{key}\"")
    } else if matches!(order, "1, 2") {
        format!("\"{key}\", \"{value}\"")
    } else {
        return None;
    };
    let input = rows
        .iter()
        .map(|(x, y)| {
            format!("SELECT {x}::DECIMAL(38,0) AS \"{key}\", {y}::DECIMAL(38,0) AS \"{value}\"")
        })
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    Some(format!(
        "WITH snapshot_rows AS ({input}) SELECT \"{key}\", \"{value}\" FROM snapshot_rows ORDER BY {order}"
    ))
}

fn columns(
    sql: &str,
    name: &str,
    (key, value): (&str, &str),
    note: Option<&str>,
) -> Option<String> {
    let filter = format!(
        "FROM duckdb_columns() WHERE {LOCAL} AND table_name = '{name}' ORDER BY column_name"
    );
    if sql
        == format!(
            "SELECT column_name AS \"name\", 'NUMBER(38,0)' AS \"type\", comment AS \"comment\" {filter}"
        )
    {
        let text = note.unwrap_or("NULL");
        return Some(format!(
            "SELECT * FROM (VALUES ('{key}', 'NUMBER(38,0)', NULL::VARCHAR), ('{value}', 'NUMBER(38,0)', {text}::VARCHAR)) AS details(\"name\", \"type\", \"comment\") ORDER BY 1"
        ));
    }
    if sql
        == format!("SELECT table_name, column_name, coalesce(comment, '') AS \"comment\" {filter}")
    {
        let text = note.unwrap_or("''");
        return Some(format!(
            "SELECT * FROM (VALUES ('{name}', '{key}', ''), ('{name}', '{value}', {text})) AS details(table_name, column_name, \"comment\") ORDER BY 2"
        ));
    }
    None
}

fn view(steps: &[&str], table: &str, pair: (&str, &str), sql: &str) -> Option<String> {
    let (key, value) = pair;
    let [first, write, create, tail @ ..] = steps else {
        return None;
    };
    let note = comment(&[*first], &format!("COLUMN \"{table}\".\"{value}\""))?;
    let rows = insert(write, table)?;
    let [name] = fields(create, r#"CREATE VIEW "([A-Z_]+)" AS .+"#)?;
    if name == table
        || *create
            != format!("CREATE VIEW \"{name}\" AS SELECT \"{key}\", \"{value}\" FROM \"{table}\"")
    {
        return None;
    }
    if let Some(step) = tail.first() {
        let [path] = fields(step, r"CREATE TEMP TABLE (_sqlbabel_tag_[A-Z_]+) .+")?;
        return tag(tail, path, sql);
    }
    if sql
        == format!(
            "SELECT '{table}' AS \"name\", count(*)::DECIMAL(38,0) AS \"rows\" FROM \"{table}\""
        )
    {
        return Some(format!(
            "SELECT '{table}' AS \"name\", {}::DECIMAL(38,0) AS \"rows\"",
            rows.len()
        ));
    }
    columns(sql, table, pair, note)
        .or_else(|| columns(sql, name, pair, None))
        .or_else(|| constant(sql))
}

fn materialized(
    steps: &[&str],
    (table, mut rows): (&str, Rows),
    pair: (&str, &str),
    sql: &str,
) -> Option<String> {
    let (key, value) = pair;
    let (create, mut tail) = steps.split_first()?;
    let [kind, name, offset] = fields(
        create,
        r#"CREATE (TABLE|VIEW) "([A-Z_]+)" AS SELECT "[A-Z_]+", "[A-Z_]+" \+ ([0-9]{1,8}) AS "[A-Z_]+" FROM "[A-Z_]+""#,
    )?;
    let projection =
        format!("SELECT \"{key}\", \"{value}\" + {offset} AS \"{value}\" FROM \"{table}\"");
    if name == table || *create != format!("CREATE {kind} \"{name}\" AS {projection}") {
        return None;
    }
    let Ok(add) = offset.parse::<i32>() else {
        return None;
    };
    let project = |rows: &Rows| rows.iter().map(|(x, y)| (*x, *y + add)).collect::<Rows>();
    if matches!(kind, "VIEW") {
        return if tail.is_empty() {
            ordered(sql, name, pair, &project(&rows))
        } else {
            None
        };
    }
    let mut copies = BTreeMap::from([(name, project(&rows))]);
    while let [step, rest @ ..] = tail {
        let remaining = tail;
        tail = rest;
        if step.starts_with("INSERT INTO ") {
            rows.extend(insert(step, table)?);
        } else if step.starts_with("CREATE TABLE ") {
            let [dest, src] = fields(
                step,
                r#"CREATE TABLE "([A-Z_]+)" AS SELECT \* FROM "([A-Z_]+)""#,
            )?;
            if dest == table || copies.insert(dest, copies.get(src)?.clone()).is_some() {
                return None;
            }
        } else if step.starts_with("ALTER TABLE ") {
            let [src, dest] = fields(step, r#"ALTER TABLE "([A-Z_]+)" RENAME TO "([A-Z_]+)""#)?;
            let old = copies.remove(src)?;
            if src == dest || dest == table || copies.insert(dest, old).is_some() {
                return None;
            }
        } else if matches!(*step, "BEGIN TRANSACTION") {
            let [a, b, rest @ ..] = rest else { return None };
            if *a == format!("DELETE FROM \"{name}\"")
                && *b == format!("INSERT INTO \"{name}\" {projection}")
            {
                let ["COMMIT", after @ ..] = rest else {
                    return None;
                };
                *copies.get_mut(name)? = project(&rows);
                tail = after;
            } else {
                let [c, "COMMIT", after @ ..] = rest else {
                    return None;
                };
                let [left] = fields(a, r#"ALTER TABLE "([A-Z_]+)" RENAME TO _sqlbabel_swap"#)?;
                let [right] = fields(b, r#"ALTER TABLE "([A-Z_]+)" RENAME TO "[A-Z_]+""#)?;
                if *b != format!("ALTER TABLE \"{right}\" RENAME TO \"{left}\"")
                    || *c != format!("ALTER TABLE _sqlbabel_swap RENAME TO \"{right}\"")
                    || left == right
                    || table.eq_ignore_ascii_case("_sqlbabel_swap")
                    || copies
                        .keys()
                        .any(|key| key.eq_ignore_ascii_case("_sqlbabel_swap"))
                {
                    return None;
                }
                let x = copies.remove(left)?;
                let y = copies.remove(right)?;
                copies.insert(left, y);
                copies.insert(right, x);
                tail = after;
            }
        } else {
            if !copies.contains_key(name) {
                return None;
            }
            return metadata(remaining, name, pair, sql);
        }
    }
    copies
        .iter()
        .find_map(|(key, rows)| ordered(sql, key, pair, rows))
        .or_else(|| metadata(&[], name, pair, sql).filter(|_| copies.contains_key(name)))
}

fn metadata(steps: &[&str], name: &str, pair: (&str, &str), sql: &str) -> Option<String> {
    let filter = format!("FROM duckdb_tables() WHERE {LOCAL} AND table_name = '{name}'");
    if let [drop] = steps
        && *drop == format!("DROP TABLE \"{name}\"")
        && sql == format!("SELECT count(*)::DECIMAL(18,0) AS N {filter}")
    {
        return Some("SELECT 0::DECIMAL(18,0) AS N".to_owned());
    }
    if sql == format!("SELECT table_name AS \"name\", comment AS \"comment\" {filter}") {
        let note = comment(steps, &format!("TABLE \"{name}\""))?.unwrap_or("NULL::VARCHAR");
        return Some(format!(
            "SELECT '{name}' AS \"name\", {note} AS \"comment\""
        ));
    }
    let note = comment(steps, &format!("COLUMN \"{name}\".\"{}\"", pair.1))?;
    columns(sql, name, pair, note).or_else(|| constant(sql))
}

pub(super) fn relation_query(steps: &[&str], sql: &str) -> Option<String> {
    let [create, first, tail @ ..] = steps else {
        return None;
    };
    let [table, key, value] = fields(
        create,
        r#"CREATE TABLE "([A-Z_]+)" \("([A-Z_]+)" DECIMAL\(38,0\)(?: NOT NULL)?, "([A-Z_]+)" DECIMAL\(38,0\)\)"#,
    )?;
    if key == value {
        return None;
    }
    let pair = (key, value);
    if first.starts_with("COMMENT ON ") {
        return view(&steps[1..], table, pair, sql);
    }
    let rows = insert(first, table)?;
    if tail.is_empty() {
        return ordered(sql, table, pair, &rows);
    }
    materialized(tail, (table, rows), pair, sql)
}
