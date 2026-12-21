//! The Snowflake evidence profile.

use std::sync::LazyLock;

use regex::Regex;

use crate::cases::models::{CaseDefinition, CatalogueKind, StateProbe};
use crate::constants::ERROR_TAG;
use crate::dialects::types::EvidenceProfile;
use crate::results::models::RecordedFailure;
use crate::reverse::types::ReverseTarget;
use crate::snowflake::profile::constants::{
    CURRENT_SCHEMA_QUERY, DATABASE, LOCAL_STATEMENTS, RETENTION, SESSION_SETTINGS,
    SOURCE_STATEMENTS, TABLES_PROBE, UNSET_COMMENT,
};
use sqlbabel_policy::policy::models::EvidenceDialect;
/// Only the declared properties are observable; no access policy is applied.
pub enum NamespaceRead<'a> {
    Database(&'a str),
    FeaturePolicy(Option<&'a str>),
    Schema {
        name: &'a str,
        comment: &'a str,
        managed: bool,
    },
    Schemas(&'a str),
    Table(&'a str),
    Extension(Option<u8>),
}

/// Typed Arrow results, including both readings of each local state probe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnowflakeEvidence;

impl ReverseTarget for SnowflakeEvidence {
    fn dialect(&self) -> EvidenceDialect {
        EvidenceDialect::Snowflake
    }

    fn key_format(&self) -> &'static str {
        "sqlbabel-reverse/snowflake/1"
    }
}

impl SnowflakeEvidence {
    fn namespace_probe(query: &str) -> bool {
        [
            "SHOW SCHEMAS IN DATABASE ",
            "SHOW DATABASES LIKE '",
            "DESC DATABASE ",
            "DESC SCHEMA ",
            "SHOW PARAMETERS LIKE 'MAX_DATA_EXTENSION_TIME_IN_DAYS' IN ",
        ]
        .iter()
        .any(|prefix| query.starts_with(prefix))
            && query.contains(crate::snowflake::profile::constants::DATABASE)
            && query.contains(" ->> ")
    }

    /// Whether a fixture statement belongs to the local grammar shared with replay.
    pub fn local_statement(sql: &str) -> bool {
        static LOCAL: LazyLock<Result<Regex, regex::Error>> =
            LazyLock::new(|| Regex::new(LOCAL_STATEMENTS));
        LOCAL.as_ref().is_ok_and(|local| local.is_match(sql))
    }

    /// Additional recording grammar. Conversion must still check the specific operation.
    pub fn source_statement(sql: &str) -> bool {
        static SOURCE: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            let pattern = SOURCE_STATEMENTS.lines().map(str::trim).collect::<String>();
            Regex::new(&pattern.replace('@', "[a-z][a-z0-9_]*"))
        });
        SOURCE.as_ref().is_ok_and(|source| source.is_match(sql))
    }

    /// Only project stable metadata from the current schema, never ownership or location.
    fn metadata_read(sql: &str) -> Option<regex::Captures<'_>> {
        static METADATA: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            let pattern = r#"\A(?:
                DESC (?:TABLE|VIEW) (@) ->> SELECT "name", "type", "comment" FROM \$1 ORDER BY "name"
                |SHOW COLUMNS IN TABLE (@) ->> SELECT "table_name", "column_name", "comment" FROM \$1 ORDER BY "column_name"
                |SHOW PRIMARY KEYS IN TABLE (@) ->> SELECT "table_name", "column_name" FROM \$1
                |SHOW OBJECTS IN SCHEMA ->> SELECT "name", "kind" FROM \$1 WHERE "name" IN \('(@)', '(@)'\) ORDER BY "name"
                |SHOW TABLES IN SCHEMA ->> SELECT "name", "rows" FROM \$1 WHERE "name" = '(@)'
                |SHOW VIEWS IN SCHEMA ->> SELECT "name", "is_secure", "is_materialized" FROM \$1 WHERE "name" = '(@)'
            )\z"#;
            let pattern = pattern.lines().map(str::trim).collect::<String>();
            Regex::new(&pattern.replace('@', "[a-zA-Z][a-zA-Z0-9_]*"))
        });
        let Ok(pattern) = METADATA.as_ref() else {
            return None;
        };
        pattern.captures(sql)
    }

    fn object_read(sql: &str) -> Option<(&str, &str)> {
        static READ: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            let pattern = r#"\A(?:
                DESC SEQUENCE (@) ->> SELECT "name", "next_value", "interval", "ordered" FROM \$1
                |SHOW SEQUENCES IN SCHEMA ->> SELECT "name", "next_value", "interval", "ordered" FROM \$1 WHERE "name" = '(@)'
                |DESC FILE FORMAT (@) ->> SELECT "property", "property_value" FROM \$1 WHERE "property" IN \('FIELD_DELIMITER', 'TYPE'\) ORDER BY "property"
                |SHOW FILE FORMATS IN SCHEMA ->> SELECT "name", "type" FROM \$1 WHERE "name" = '(@)'
                |DESC STAGE (@) ->> SELECT "property", "property_value" FROM \$1 WHERE "parent_property" = 'STAGE_FILE_FORMAT' AND "property" IN \('FIELD_DELIMITER', 'TYPE'\) ORDER BY "property"
                |SHOW STAGES IN SCHEMA ->> SELECT "name", "type", "comment" FROM \$1 WHERE "name" = '(@)'
                |SHOW TABLES IN SCHEMA ->> SELECT "name" AS TABLE_NAME, "cluster_by" AS KEY_COLUMNS FROM \$1 WHERE "name" = '(@)'
                |SHOW INDEXES IN TABLE (@) ->> SELECT COUNT\(\*\) AS N FROM \$1
                |SHOW PARAMETERS LIKE 'DATA_METRIC_SCHEDULE' IN TABLE (@) ->> SELECT "key", "level" IN \('TABLE', 'VIEW'\) AS HAS_OVERRIDE FROM \$1 WHERE "key" = 'DATA_METRIC_SCHEDULE'
            )\z"#;
            let pattern = pattern.lines().map(str::trim).collect::<String>();
            Regex::new(&pattern.replace('@', "[A-Z][A-Z0-9_]*"))
        });
        let Ok(pattern) = READ.as_ref() else {
            return None;
        };
        let fields = pattern.captures(sql)?;
        let name = fields.iter().skip(1).flatten().next()?.as_str();
        let kind = match sql.split_ascii_whitespace().nth(1)? {
            "SEQUENCE" | "SEQUENCES" => "SEQUENCE",
            "FILE" => "FILE FORMAT",
            "STAGE" | "STAGES" => "STAGE",
            "TABLES" => "TABLE",
            "PARAMETERS" => "SCHEDULE",
            "INDEXES" => "INDEXES",
            _ => return None,
        };
        Some((kind, name))
    }

    /// A standard table has no physical index, even with an informational primary key.
    pub fn index_probe(steps: &[&str], query: &str) -> bool {
        let Some(("INDEXES", name)) = Self::object_read(query) else {
            return false;
        };
        matches!(steps, [create] if *create == format!("CREATE TRANSIENT TABLE {name} (ID INT PRIMARY KEY)"))
    }

    /// Inspect the local override only. No metric is attached to the new table or view.
    pub fn schedule_probe(steps: &[&str], query: &str) -> bool {
        let Some(("SCHEDULE", name)) = Self::object_read(query) else {
            return false;
        };
        let [create, rest @ ..] = steps else {
            return false;
        };
        let Some(base) = create
            .strip_prefix("CREATE TRANSIENT TABLE ")
            .and_then(|s| s.strip_suffix(" (ID INT)"))
        else {
            return false;
        };
        match rest {
            [reset] => {
                name == base && *reset == format!("ALTER TABLE {name} UNSET DATA_METRIC_SCHEDULE")
            }
            [view, reset] => {
                Self::local_name(base)
                    && base != name
                    && *view == format!("CREATE VIEW {name} AS SELECT ID FROM {base}")
                    && *reset == format!("ALTER VIEW {name} UNSET DATA_METRIC_SCHEDULE")
            }
            _ => false,
        }
    }

    /// Only a new empty relation and a policy whose condition is always false.
    pub fn lifecycle_read<'a>(steps: &[&'a str], query: &str) -> Option<(&'a str, &'a str, bool)> {
        let [create, definition, changes @ ..] = steps else {
            return None;
        };
        let base = create
            .strip_prefix("CREATE TRANSIENT TABLE ")?
            .strip_suffix(" (ID INT)")?;
        let policy = definition
            .strip_prefix("CREATE STORAGE LIFECYCLE POLICY ")?
            .strip_suffix(" AS (ID INT) RETURNS BOOLEAN -> FALSE")?;
        if !Self::local_name(base)
            || !Self::local_name(policy)
            || query
                != format!(
                    "SELECT COUNT(*) AS N, MAX(REF_ENTITY_NAME) AS OBJECT_NAME, MAX(POLICY_NAME) AS RULE_NAME FROM TABLE(INFORMATION_SCHEMA.POLICY_REFERENCES(POLICY_NAME => '{policy}'))"
                )
        {
            return None;
        }
        let (kind, name, actions) = match changes {
            ["SET LOCAL_WH = CURRENT_WAREHOUSE()", snapshot, rest @ ..] => {
                let leaf = snapshot.strip_prefix("CREATE TRANSIENT DYNAMIC TABLE ")?.strip_suffix(&format!(" TARGET_LAG = DOWNSTREAM WAREHOUSE = $LOCAL_WH REFRESH_MODE = FULL INITIALIZE = ON_CREATE AS SELECT ID FROM {base}"))?;
                if !Self::local_name(leaf) || leaf == base {
                    return None;
                }
                ("DYNAMIC TABLE", leaf, rest)
            }
            _ => ("TABLE", base, changes),
        };
        let (bind, rest) = actions.split_first()?;
        if *bind != format!("ALTER {kind} {name} ADD STORAGE LIFECYCLE POLICY {policy} ON (ID)") {
            return None;
        }
        match rest {
            [] => Some((name, policy, true)),
            [drop] if *drop == format!("ALTER {kind} {name} DROP STORAGE LIFECYCLE POLICY") => {
                Some((name, policy, false))
            }
            _ => None,
        }
    }

    fn inference_read(query: &str) -> bool {
        query.starts_with("SELECT COLUMN_NAME, TYPE, NULLABLE, ORDER_ID FROM TABLE(INFER_SCHEMA(")
    }

    fn staged_read(query: &str) -> bool {
        query.starts_with("EXECUTE IMMEDIATE FROM @")
    }

    /// Only a fresh internal stage and a single uncompressed integer SELECT from this script.
    pub fn staged_select<'a>(steps: &[&'a str], query: &str) -> Option<(i64, &'a str)> {
        let [create, copy] = steps else { return None };
        let stage = create.strip_prefix("CREATE STAGE ")?;
        let path = query.strip_prefix("EXECUTE IMMEDIATE FROM @")?;
        let file = path
            .strip_prefix(stage)?
            .strip_prefix('/')?
            .strip_suffix(".sql")?;
        let valid = |name: &str| name.is_ascii() && Self::local_name(&name.to_ascii_uppercase());
        if !valid(stage) || !valid(file) {
            return None;
        }
        let (value, alias) = copy
            .strip_prefix(&format!("COPY INTO @{path} FROM (SELECT 'SELECT "))?
            .strip_suffix("') FILE_FORMAT = (TYPE = CSV COMPRESSION = NONE) SINGLE = TRUE")?
            .split_once(" AS ")?;
        let Ok(integer) = value.parse::<i64>() else {
            return None;
        };
        (integer.to_string() == value && Self::local_name(alias)).then_some((integer, alias))
    }

    /// A single CSV row of integer literals fixes both column precisions without sampling.
    pub fn inferred_pair(steps: &[&str], query: &str) -> Option<(usize, usize)> {
        let [create, format, copy] = steps else {
            return None;
        };
        let stage = create.strip_prefix("CREATE STAGE ")?;
        let csv = format
            .strip_prefix("CREATE FILE FORMAT ")?
            .strip_suffix(" TYPE = CSV")?;
        if !steps.iter().all(|step| Self::source_statement(step))
            || query
                != format!(
                    "SELECT COLUMN_NAME, TYPE, NULLABLE, ORDER_ID FROM TABLE(INFER_SCHEMA(LOCATION => '@{stage}', FILE_FORMAT => '{csv}')) ORDER BY ORDER_ID"
                )
        {
            return None;
        }
        let (_, values) = copy
            .strip_prefix(&format!("COPY INTO @{stage}/"))?
            .split_once(".csv FROM (SELECT ")?;
        let (left, right) = values.split_once(')')?.0.split_once(", ")?;
        let (Ok(left), Ok(right)) = (left.parse::<i32>(), right.parse::<i32>()) else {
            return None;
        };
        let precision = |value: i32| value.unsigned_abs().to_string().len();
        Some((precision(left), precision(right)))
    }

    /// Only the file names are stable across recordings, not file metadata or timestamps.
    pub fn listed_stage(query: &str) -> Option<&str> {
        let name = query
            .strip_prefix("LIST @")?
            .strip_suffix(r#" ->> SELECT "name" AS FILE_NAME FROM $1 ORDER BY 1"#)?;
        Self::local_name(&name.to_ascii_uppercase()).then_some(name)
    }

    /// An empty local table can expose its declared key without clustering any data.
    pub fn cluster_read<'a>(steps: &[&str], query: &'a str) -> Option<(&'a str, &'static str)> {
        let ("TABLE", name) = Self::object_read(query)? else {
            return None;
        };
        let (create, changes) = steps.split_first()?;
        let (kind, changes) = if *create
            == format!("CREATE TRANSIENT TABLE {name} (ID INT) CLUSTER BY (ID)")
        {
            ("TABLE", changes)
        } else {
            let base = create
                .strip_prefix("CREATE TRANSIENT TABLE ")?
                .strip_suffix(" (ID INT)")?;
            let ["SET LOCAL_WH = CURRENT_WAREHOUSE()", snapshot, rest @ ..] = changes else {
                return None;
            };
            if !Self::local_name(base)
                || base == name
                || *snapshot
                    != format!(
                        "CREATE TRANSIENT DYNAMIC TABLE {name} TARGET_LAG = DOWNSTREAM WAREHOUSE = $LOCAL_WH CLUSTER BY (ID) REFRESH_MODE = FULL INITIALIZE = ON_CREATE AS SELECT ID FROM {base}"
                    )
            {
                return None;
            }
            ("DYNAMIC TABLE", rest)
        };
        match changes {
            [] => Some((name, "LINEAR(ID)")),
            [drop] if *drop == format!("ALTER {kind} {name} DROP CLUSTERING KEY") => {
                Some((name, ""))
            }
            _ => None,
        }
    }

    /// Return only the visible identifiers and the constant mask, never the protected values.
    pub fn policy_read(steps: &[&str], query: &str) -> Option<(u64, u64, usize)> {
        let [mask, filter, create] = steps else {
            return None;
        };
        let mask = mask.strip_prefix("CREATE MASKING POLICY ")?;
        let (policy, value) = mask.split_once(" AS (N NUMBER) RETURNS NUMBER -> ")?;
        let filter = filter.strip_prefix("CREATE ROW ACCESS POLICY ")?;
        let (access, visible) = filter.split_once(" AS (N NUMBER) RETURNS BOOLEAN -> N = ")?;
        let table = query
            .strip_prefix("SELECT ID, UNITS FROM ")?
            .strip_suffix(" ORDER BY ID")?;
        if ![policy, access, table].into_iter().all(Self::local_name) || policy == access {
            return None;
        }
        let rows = create.strip_prefix(&format!("CREATE TRANSIENT TABLE {table} (ID NUMBER, UNITS NUMBER MASKING POLICY {policy}) ROW ACCESS POLICY {access} ON (ID) AS SELECT COLUMN1, COLUMN2 FROM VALUES "))?;
        let (Ok(visible), Ok(value)) = (visible.parse::<u64>(), value.parse::<u64>()) else {
            return None;
        };
        let mut count = 0;
        for row in rows.strip_prefix('(')?.strip_suffix(')')?.split("), (") {
            let (id, units) = row.split_once(", ")?;
            let (Ok(id), Ok(_)) = (id.parse::<u64>(), units.parse::<u64>()) else {
                return None;
            };
            if id == visible {
                count += 1;
            }
        }
        Some((visible, value, count))
    }

    /// Bind a projection to its sole local declaration before recording or conversion.
    pub fn object_metadata<'a>(create: &str, query: &'a str) -> Option<(&'a str, &'a str)> {
        let (kind, name) = Self::object_read(query)?;
        let options = create.strip_prefix(&format!("CREATE {kind} {name} "))?;
        let allowed = match kind {
            "SEQUENCE" => options.starts_with("START = ") && options.ends_with(" ORDER"),
            "FILE FORMAT" => match options {
                "TYPE = CSV" => true,
                "TYPE = JSON" => query.starts_with("SHOW "),
                _ => false,
            },
            "STAGE" => options.starts_with("COMMENT = '"),
            _ => false,
        };
        (allowed && Self::source_statement(create)).then_some((kind, name))
    }

    /// Only declarations with directory listing disabled. Never accept credentials or file operations.
    pub fn external_stage_read<'a>(
        steps: &[&'a str],
        query: &'a str,
    ) -> Option<(&'a str, &'a str)> {
        static STAGE: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            Regex::new(
                r"\ACREATE (?:OR ALTER )?STAGE ([A-Z][A-Z0-9_]*) URL = '(s3://[a-z0-9-]+/[a-zA-Z0-9_/]+)' DIRECTORY = \(ENABLE = FALSE\) COMMENT = '([a-zA-Z0-9_ ]+)'\z",
            )
        });
        let ("STAGE", target) = Self::object_read(query)? else {
            return None;
        };
        let [first, changes @ ..] = steps else {
            return None;
        };
        let Ok(pattern) = STAGE.as_ref() else {
            return None;
        };
        let (_, [name, url, original]) = pattern.captures(first)?.extract();
        if !query.starts_with("SHOW ") || !first.starts_with("CREATE STAGE ") {
            return None;
        }
        let (clone, changes) = if target == name {
            (false, changes)
        } else {
            let [copy, rest @ ..] = changes else {
                return None;
            };
            if *copy != format!("CREATE STAGE {target} CLONE {name}") {
                return None;
            }
            (true, rest)
        };
        match changes {
            [] => Some((target, original)),
            [change] if change.starts_with("CREATE OR ALTER ") => {
                let (_, [updated, location, comment]) = pattern.captures(change)?.extract();
                (updated == name && location == url)
                    .then_some((target, if clone { original } else { comment }))
            }
            _ => None,
        }
    }

    /// Read only explicit settings on a freshly declared function, never inherited defaults.
    pub fn java_function_read<'a>(
        steps: &[&'a str],
        query: &'a str,
    ) -> Option<(&'a str, std::collections::BTreeMap<&'a str, &'a str>)> {
        let name = Self::routine_read(query)?;
        let [define, changes @ ..] = steps else {
            return None;
        };
        let alter = format!("ALTER FUNCTION {name}(INT) ");
        if changes.is_empty()
            || !Self::source_statement(define)
            || !define.starts_with(&format!(
                "CREATE FUNCTION {name}(N INT) RETURNS TABLE (UNITS INT) LANGUAGE JAVA "
            ))
        {
            return None;
        }
        let mut settings: std::collections::BTreeMap<&str, &str> = Default::default();
        for change in changes {
            let action = change.strip_prefix(&alter)?;
            if query.contains("\"is_secure\"") {
                let flag = match action {
                    "SET SECURE" => "Y",
                    "UNSET SECURE" => "N",
                    _ => return None,
                };
                settings.insert("SECURE", flag);
            } else if query.starts_with("SHOW PARAMETERS ") {
                if let Some(key) = action.strip_prefix("UNSET ") {
                    settings.remove(key)?;
                } else {
                    let (key, value) = action.strip_prefix("SET ")?.split_once(" = ")?;
                    match (key, value) {
                        ("LOG_LEVEL", "WARN" | "INFO" | "ERROR" | "DEBUG")
                        | ("TRACE_LEVEL", "ALWAYS" | "ON_EVENT") => settings.insert(key, value),
                        _ => return None,
                    };
                }
            } else {
                return None;
            }
        }
        Some((name, settings))
    }

    /// Both settings must be explicit so no account defaults enter the result.
    pub fn session_settings<'a>(
        steps: &[&'a str],
        query: &str,
    ) -> Option<std::collections::BTreeMap<&'a str, &'static str>> {
        if query != SESSION_SETTINGS {
            return None;
        }
        let keys = [
            "ERROR_ON_NONDETERMINISTIC_MERGE",
            "ERROR_ON_NONDETERMINISTIC_UPDATE",
        ];
        let mut values: std::collections::BTreeMap<&str, &str> = Default::default();
        let mut assigned: std::collections::BTreeSet<&str> = Default::default();
        for step in steps {
            if let Some(key) = step.strip_prefix("ALTER SESSION UNSET ") {
                values.remove(key)?;
            } else {
                let (key, value) = step.strip_prefix("ALTER SESSION SET ")?.split_once(" = ")?;
                if !keys.contains(&key) {
                    return None;
                }
                assigned.insert(key);
                values.insert(
                    key,
                    match value {
                        "TRUE" => "true",
                        "FALSE" => "false",
                        _ => return None,
                    },
                );
            }
        }
        (assigned.len() == keys.len()).then_some(values)
    }

    fn dynamic_read(sql: &str) -> Option<&str> {
        static READ: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            Regex::new(
                r#"\A(?:DESC DYNAMIC TABLE ([A-Z][A-Z0-9_]*) ->> SELECT "name", "type", "comment" FROM \$1 ORDER BY "name"|SHOW DYNAMIC TABLES IN SCHEMA ->> SELECT (?:"name", "target_lag", "refresh_mode", "scheduling_state"|"name", "comment"|COUNT\(\*\) AS N) FROM \$1 WHERE "name" = '([A-Z][A-Z0-9_]*)')\z"#,
            )
        });
        let Ok(pattern) = READ.as_ref() else {
            return None;
        };
        let fields = pattern.captures(sql)?;
        Some(fields.get(1).or_else(|| fields.get(2))?.as_str())
    }

    /// A fresh transient base and either an immediate view read or a downstream-only leaf.
    fn dynamic_setup(case: &CaseDefinition) -> bool {
        let [base, rows, rest @ ..] = case.setup.as_slice() else {
            return false;
        };
        let Some(query) = case.query.as_deref() else {
            return false;
        };
        static BASE: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            Regex::new(r"\ACREATE TRANSIENT TABLE ([A-Z][A-Z0-9_]*) \(ID INT, UNITS INT\)\z")
        });
        let Ok(Some(table)) = BASE.as_ref().map(|re| re.captures(base)) else {
            return false;
        };
        let (_, [source]) = table.extract();
        if !Self::integer_rows(rows, source) {
            return false;
        }
        if let [view] = rest {
            static VIEW: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
                Regex::new(
                    r"\ACREATE MATERIALIZED VIEW ([A-Z][A-Z0-9_]*) AS SELECT ID, UNITS \+ [0-9]+ AS UNITS FROM ([A-Z][A-Z0-9_]*)\z",
                )
            });
            let Ok(Some(fields)) = VIEW.as_ref().map(|re| re.captures(view)) else {
                return false;
            };
            let (_, [name, base]) = fields.extract();
            return base == source
                && name != base
                && query == format!("SELECT ID, UNITS FROM {name} ORDER BY ID");
        }
        let [binding, create, changes @ ..] = rest else {
            return false;
        };
        static LEAF: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            Regex::new(
                r"\ACREATE (OR ALTER )?TRANSIENT DYNAMIC TABLE ([A-Z][A-Z0-9_]*) (\(ID INT, UNITS INT\) )?TARGET_LAG = DOWNSTREAM WAREHOUSE = \$LOCAL_WH REFRESH_MODE = FULL INITIALIZE = ON_CREATE (?:DATA_RETENTION_TIME_IN_DAYS = 1 )?AS SELECT ID, UNITS \+ [0-9]+ AS UNITS FROM ([A-Z][A-Z0-9_]*)\z",
            )
        });
        let Ok(Some(dynamic)) = LEAF.as_ref().map(|re| re.captures(create)) else {
            return false;
        };
        let leaf = &dynamic[2];
        if dynamic.get(1).is_some() != dynamic.get(3).is_some()
            || source != &dynamic[4]
            || source == leaf
            || !matches!(binding.as_str(), "SET LOCAL_WH = CURRENT_WAREHOUSE()")
        {
            return false;
        }
        if let [label, assignment] = changes
            && let Some(tag) = label.strip_prefix("CREATE TAG ")
        {
            return Self::local_name(tag)
                && assignment
                    .strip_prefix(&format!("ALTER DYNAMIC TABLE {leaf} SET TAG {tag} = '"))
                    .and_then(|s| s.strip_suffix('\''))
                    .is_some_and(|s| {
                        !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric())
                    })
                && query
                    == format!("SELECT SYSTEM$GET_TAG('{tag}', '{leaf}', 'TABLE') AS TAG_VALUE");
        }
        let mut name = leaf;
        let mut cloned = false;
        let mut steps = changes.iter();
        while let Some(step) = steps.next() {
            if Self::integer_rows(step, source)
                || (cloned && step == &format!("ALTER DYNAMIC TABLE {leaf} REFRESH"))
            {
                continue;
            }
            if cloned {
                return step == &format!("ALTER DYNAMIC TABLE {leaf} SWAP WITH {name}")
                    && steps.next().is_none()
                    && query == format!("SELECT ID, UNITS FROM {name} ORDER BY ID");
            }
            if step == &format!("DROP DYNAMIC TABLE {name}") {
                return match steps.next() {
                    None => Self::dynamic_read(query) == Some(name) && query.contains("COUNT(*)"),
                    Some(restore) => {
                        create.contains(" DATA_RETENTION_TIME_IN_DAYS = 1 ")
                            && restore == &format!("UNDROP DYNAMIC TABLE {name}")
                            && steps.next().is_none()
                            && query == format!("SELECT ID, UNITS FROM {name} ORDER BY ID")
                    }
                };
            }
            if let Some(action) = step.strip_prefix(&format!("ALTER DYNAMIC TABLE {name} ")) {
                match action {
                    "REFRESH"
                    | "SUSPEND"
                    | "SET TARGET_LAG = DOWNSTREAM"
                    | "UNSET INITIALIZATION_WAREHOUSE" => continue,
                    _ if action.starts_with("RENAME TO ") => name = &action["RENAME TO ".len()..],
                    _ if action
                        .strip_prefix("ALTER COLUMN UNITS COMMENT '")
                        .or_else(|| action.strip_prefix("SET COMMENT = '"))
                        .and_then(|s| s.strip_suffix('\''))
                        .is_some_and(|text| {
                            !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric())
                        }) =>
                    {
                        continue;
                    }
                    _ => return false,
                }
            } else if let Some(copy) = step
                .strip_prefix("CREATE TRANSIENT DYNAMIC TABLE ")
                .and_then(|s| {
                    s.strip_suffix(&format!(
                        " CLONE {name} TARGET_LAG = DOWNSTREAM WAREHOUSE = $LOCAL_WH"
                    ))
                })
            {
                if name != leaf || copy == leaf {
                    return false;
                }
                name = copy;
                cloned = true;
            } else {
                return false;
            }
            if !Self::local_name(name) || name == source {
                return false;
            }
        }
        Self::dynamic_read(query) == Some(name)
            || query == format!("SELECT ID, UNITS FROM {name} ORDER BY ID")
    }

    fn type_read(sql: &str) -> Option<&str> {
        static READ: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            Regex::new(
                r#"\ASHOW TYPES IN SCHEMA ->> SELECT COUNT\(\*\) AS N, MAX\("comment"\) AS NOTE FROM \$1 WHERE "name" = '([A-Z][A-Z0-9_]*_TYPE)'\z"#,
            )
        });
        let Ok(pattern) = READ.as_ref() else {
            return None;
        };
        Some(pattern.captures(sql)?.get(1)?.as_str())
    }

    fn routine_read(sql: &str) -> Option<&str> {
        if let Some(name) = sql.strip_prefix("SHOW PARAMETERS IN FUNCTION ").and_then(|s| s.strip_suffix(r#"(INT) ->> SELECT "key", "value" FROM $1 WHERE "level" = 'FUNCTION' AND "key" IN ('LOG_LEVEL', 'TRACE_LEVEL') ORDER BY "key""#)) {
            return Self::local_name(name).then_some(name);
        }
        static READ: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            Regex::new(
                r#"\A(?:SHOW (?:USER )?FUNCTIONS IN SCHEMA ->> SELECT "name", "(?:description|is_secure)", "language" FROM \$1 WHERE "name" = '(CALC_[A-Z][A-Z0-9_]*)'|DESC FUNCTION (CALC_[A-Z][A-Z0-9_]*)\(NUMBER\) ->> SELECT "property", "value" FROM \$1 ORDER BY "property")\z"#,
            )
        });
        let Ok(pattern) = READ.as_ref() else {
            return None;
        };
        let fields = pattern.captures(sql)?;
        Some(fields.get(1).or_else(|| fields.get(2))?.as_str())
    }

    /// Require both the tag and the object it labels to be created in this case.
    fn tag_setup(case: &CaseDefinition) -> bool {
        let Some(query) = case.query.as_deref() else {
            return false;
        };
        let Some(index) = case.setup.iter().position(|s| s.starts_with("CREATE TAG ")) else {
            return false;
        };
        let (definitions, rest) = case.setup.split_at(index);
        let [create, set, changes @ ..] = rest else {
            return false;
        };
        let Some(tag) = create.strip_prefix("CREATE TAG ") else {
            return false;
        };
        if !Self::local_name(tag) {
            return false;
        }
        let (object, kind, target) = match definitions {
            [stage] if stage.starts_with("CREATE STAGE ") => {
                let name = &stage["CREATE STAGE ".len()..];
                if !Self::local_name(name) {
                    return false;
                }
                (format!("STAGE {name}"), "STAGE", name.to_owned())
            }
            [function] if Self::source_statement(function) => {
                let Some((name, _)) = function
                    .strip_prefix("CREATE FUNCTION ")
                    .and_then(|s| s.split_once("(N NUMBER) RETURNS NUMBER LANGUAGE SQL AS "))
                else {
                    return false;
                };
                (
                    format!("FUNCTION {name}(NUMBER)"),
                    "FUNCTION",
                    format!("{name}(NUMBER)"),
                )
            }
            [table, rows, view] if changes.is_empty() => {
                static TABLE: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
                    Regex::new(
                        r"\ACREATE TRANSIENT TABLE ([A-Z][A-Z0-9_]*) \(ID INT NOT NULL PRIMARY KEY, UNITS INT COMMENT '[a-zA-Z0-9]+'\)\z",
                    )
                });
                let Ok(pattern) = TABLE.as_ref() else {
                    return false;
                };
                let Some(fields) = pattern.captures(table) else {
                    return false;
                };
                let (_, [base]) = fields.extract();
                let Some(id) = view
                    .strip_prefix("CREATE VIEW ")
                    .and_then(|s| s.strip_suffix(&format!(" AS SELECT ID, UNITS FROM {base}")))
                else {
                    return false;
                };
                if !Self::integer_rows(rows, base) || !Self::local_name(id) || id == base {
                    return false;
                }
                if set.starts_with("ALTER VIEW ") {
                    (format!("VIEW {id}"), "TABLE", id.to_owned())
                } else if set.starts_with(&format!("ALTER TABLE {base} MODIFY COLUMN ID ")) {
                    (
                        format!("TABLE {base} MODIFY COLUMN ID"),
                        "COLUMN",
                        format!("{base}.ID"),
                    )
                } else {
                    (format!("TABLE {base}"), "TABLE", base.to_owned())
                }
            }
            _ => return false,
        };
        let Some(text) = set
            .strip_prefix(&format!("ALTER {object} SET TAG {tag} = '"))
            .and_then(|s| s.strip_suffix('\''))
        else {
            return false;
        };
        !text.is_empty()
            && text.bytes().all(|b| b.is_ascii_alphanumeric())
            && (changes.is_empty()
                || matches!(changes,[unset] if unset == &format!("ALTER {object} UNSET TAG {tag}")))
            && query == format!("SELECT SYSTEM$GET_TAG('{tag}', '{target}', '{kind}') AS TAG_VALUE")
    }

    /// Namespace cases must create their own transient database before using it.
    fn namespace_setup(steps: &[String], query: &str) -> bool {
        let db = DATABASE;
        let [create, rest @ ..] = steps else {
            return false;
        };
        if *create != format!("CREATE TRANSIENT DATABASE {db}{RETENTION}") {
            return false;
        }
        if Self::namespace_probe(query) || query.contains("INFORMATION_SCHEMA.POLICY_REFERENCES(") {
            let setup = steps.iter().map(String::as_str).collect::<Vec<_>>();
            return crate::snowflake::profile::main::namespace_read::namespace_read(&setup, query)
                .is_some();
        }
        if query.starts_with("SELECT ") && query.contains(" ORDER BY ") {
            let drop_database = format!("DROP DATABASE {db}");
            if let Some(index) = rest.iter().position(|step| step == &drop_database) {
                let Some((recreate, after)) = rest[index + 1..].split_first() else {
                    return false;
                };
                return recreate == create
                    && Self::namespace_rows(&rest[..index], query)
                    && Self::namespace_rows(after, query);
            }
            return Self::namespace_rows(rest, query) || Self::database_move(rest, query);
        }
        let prefix = format!("CREATE TRANSIENT SCHEMA {db}.");
        let (schema, rest) = match rest {
            [step, others @ ..] if step.starts_with(&prefix) => {
                let Some(name) =
                    step[prefix.len()..].strip_suffix(" DATA_RETENTION_TIME_IN_DAYS = 0")
                else {
                    return false;
                };
                if !Self::local_name(name) || matches!(name, "PUBLIC" | "INFORMATION_SCHEMA") {
                    return false;
                }
                (Some(name), others)
            }
            _ => (None, rest),
        };
        if query == CURRENT_SCHEMA_QUERY
            || query
                == format!(
                    "SELECT CURRENT_DATABASE() = '{db}' AS ACTIVE_DB, CURRENT_DATABASE() = 'OTHER' AS OTHER_DB"
                )
            || query
                == format!(
                    r#"SELECT CURRENT_SCHEMAS() = '["{db}.ORDERS", "{db}.PUBLIC"]' AS ACTIVE_PATH, CURRENT_SCHEMAS() = '["{db}.PUBLIC"]' AS DEFAULT_PATH"#
                )
        {
            let Some(name) = schema else {
                return false;
            };
            let reset = format!("USE DATABASE {db}");
            return match rest {
                [use_db] => *use_db == reset,
                [use_db, select] => {
                    *use_db == reset && *select == format!("USE SCHEMA {db}.{name}")
                }
                _ => false,
            };
        }
        let [label, assign, changes @ ..] = rest else {
            return false;
        };
        let tag = format!("{db}.PUBLIC.LABEL");
        let (kind, target) = match schema {
            Some(name) => ("SCHEMA", format!("{db}.{name}")),
            None => ("DATABASE", db.to_owned()),
        };
        *label == format!("CREATE TAG {tag}")
            && assign
                .strip_prefix(&format!("ALTER {kind} {target} SET TAG {tag} = '"))
                .and_then(|s| s.strip_suffix('\''))
                .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_alphanumeric()))
            && (changes.is_empty()
                || matches!(changes, [unset] if *unset == format!("ALTER {kind} {target} UNSET TAG {tag}")))
            && query == format!("SELECT SYSTEM$GET_TAG('{tag}', '{target}', '{kind}') AS TAG_VALUE")
    }

    /// The second name can only come from a successful rename or clone, never an existing database.
    fn database_move(steps: &[String], query: &str) -> bool {
        let copy = format!("{DATABASE}COPY");
        let Some(index) = steps.iter().position(|step| step.contains(&copy)) else {
            return false;
        };
        let (before, action) = steps.split_at(index);
        let rename = format!("ALTER DATABASE {DATABASE} RENAME TO {copy}");
        let clone = format!("CREATE TRANSIENT DATABASE {copy} CLONE {DATABASE}{RETENTION}");
        let swap = format!("ALTER DATABASE {DATABASE} SWAP WITH {copy}");
        let read_copy = query.contains(&format!(" FROM {copy}."));
        let source_query = query.replace(&copy, DATABASE);
        if !Self::namespace_rows(before, &source_query) {
            return false;
        }
        match action {
            [step] => step == &rename && read_copy,
            [step, insert] if step == &clone && read_copy => {
                insert.starts_with(&format!("INSERT INTO {DATABASE}."))
                    && Self::namespace_rows(std::slice::from_ref(insert), &source_query)
            }
            [step, insert, last] if step == &clone && last == &swap && !read_copy => {
                insert.starts_with(&format!("INSERT INTO {copy}."))
                    && Self::namespace_rows(&[insert.replace(&copy, DATABASE)], query)
            }
            _ => false,
        }
    }

    /// Permit integer tables and schema moves only inside the newly created database.
    fn namespace_rows(steps: &[String], query: &str) -> bool {
        static STEP: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            let name = "[A-Z][A-Z0-9_]*";
            let schema = format!(r"{}\.{name}", regex::escape("{{run_database}}"));
            Regex::new(&format!(
                r"(?x-u)\A(?:
                CREATE\ TRANSIENT\ SCHEMA\ {schema}(?:\ CLONE\ {schema}|\ DATA_RETENTION_TIME_IN_DAYS\ =\ 0)
                |ALTER\ SCHEMA\ {schema}\ (?:RENAME\ TO|SWAP\ WITH)\ {schema}
                |DROP\ SCHEMA\ {schema}
                |CREATE\ TABLE\ {schema}\.{name}\ \({name}\ INT\)
                |INSERT\ INTO\ {schema}\.{name}\ VALUES\ \([0-9]+\)(?:,\ \([0-9]+\))*
            )\z"
            ))
        });
        let ["SELECT", key, "FROM", path, "ORDER", "BY", order] =
            query.split(' ').collect::<Vec<_>>()[..]
        else {
            return false;
        };
        let ["{{run_database}}", schema, table] = path.split('.').collect::<Vec<_>>()[..] else {
            return false;
        };
        key == order
            && [key, schema, table].into_iter().all(Self::local_name)
            && STEP
                .as_ref()
                .is_ok_and(|re| steps.iter().all(|s| re.is_match(s)))
    }

    pub(super) fn local_name(name: &str) -> bool {
        name.starts_with(|c: char| c.is_ascii_uppercase())
            && name
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    }

    fn integer_rows(sql: &str, table: &str) -> bool {
        static ROWS: LazyLock<Result<Regex, regex::Error>> =
            LazyLock::new(|| Regex::new(r"\A\([0-9]+, [0-9]+\)(?:, \([0-9]+, [0-9]+\))*\z"));
        sql.strip_prefix(&format!("INSERT INTO {table} VALUES "))
            .is_some_and(|values| ROWS.as_ref().is_ok_and(|rows| rows.is_match(values)))
    }
}

impl EvidenceProfile for SnowflakeEvidence {
    fn standalone_query(&self, query: &str) -> bool {
        static READ: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            Regex::new(
                r"(?i-u)\AEXECUTE IMMEDIATE (?:'SELECT -?[0-9]+'|\$[a-z][a-z0-9_]*|\$\$DECLARE stmt VARCHAR DEFAULT 'SELECT -?[0-9]+'; res RESULTSET; BEGIN res := \(EXECUTE IMMEDIATE :stmt\); RETURN TABLE\(res\); END;\$\$)\z",
            )
        });
        READ.as_ref().is_ok_and(|read| read.is_match(query))
            || query == SESSION_SETTINGS
            || Self::namespace_probe(query)
            || Self::metadata_read(query).is_some()
            || Self::object_read(query).is_some()
            || Self::listed_stage(query).is_some()
            || Self::inference_read(query)
            || Self::staged_read(query)
            || Self::dynamic_read(query).is_some()
            || Self::routine_read(query).is_some()
            || Self::type_read(query).is_some()
    }

    fn metadata_setup(&self, case: &CaseDefinition) -> bool {
        if let Some(query) = case.query.as_deref().filter(|q| Self::staged_read(q)) {
            let steps = case.setup.iter().map(String::as_str).collect::<Vec<_>>();
            return Self::staged_select(&steps, query).is_some();
        }
        if Self::dynamic_setup(case) || Self::tag_setup(case) {
            return true;
        }
        let [create, changes @ ..] = case.setup.as_slice() else {
            return false;
        };
        let Some(query) = case.query.as_deref() else {
            return false;
        };
        if create.starts_with("CREATE TRANSIENT DATABASE ") {
            return Self::namespace_setup(&case.setup, query);
        }
        if Self::inference_read(query) {
            let steps = case.setup.iter().map(String::as_str).collect::<Vec<_>>();
            return Self::inferred_pair(&steps, query).is_some();
        }
        if let Some(name) = Self::listed_stage(query) {
            return *create == format!("CREATE STAGE {name}")
                && !changes.is_empty()
                && changes.iter().all(|step| {
                    step.starts_with(&format!("COPY INTO @{name}/"))
                        && step.contains(".csv FROM (SELECT ")
                        && Self::source_statement(step)
                });
        }
        if create.starts_with("CREATE MASKING POLICY ")
            || query.starts_with("SHOW TABLES IN SCHEMA ->>")
            || query.starts_with("SHOW INDEXES IN TABLE ")
            || query.starts_with("SHOW PARAMETERS LIKE 'DATA_METRIC_SCHEDULE'")
            || query.contains("INFORMATION_SCHEMA.POLICY_REFERENCES(")
        {
            let steps = case.setup.iter().map(String::as_str).collect::<Vec<_>>();
            return Self::policy_read(&steps, query).is_some()
                || Self::index_probe(&steps, query)
                || Self::schedule_probe(&steps, query)
                || Self::lifecycle_read(&steps, query).is_some()
                || Self::cluster_read(&steps, query).is_some();
        }
        if (query.contains("\"is_secure\"") || query.starts_with("SHOW PARAMETERS "))
            && Self::routine_read(query).is_some()
        {
            let steps = case.setup.iter().map(String::as_str).collect::<Vec<_>>();
            return Self::java_function_read(&steps, query).is_some();
        }
        if query.starts_with("SHOW STAGES ") && create.contains(" URL = ") {
            let steps = case.setup.iter().map(String::as_str).collect::<Vec<_>>();
            return Self::external_stage_read(&steps, query).is_some();
        }
        if let Some((kind, name)) = Self::object_metadata(create, query) {
            return changes.is_empty()
                || matches!(changes, [change] if kind == "STAGE"
                    && change.starts_with(&format!("ALTER STAGE {name} SET COMMENT = '"))
                    && Self::source_statement(change));
        }
        let prefix = if let Some(name) = Self::type_read(query) {
            if *create != format!("CREATE TYPE {name} AS NUMBER(10,0)") {
                return false;
            }
            if let [drop] = changes
                && *drop == format!("DROP TYPE {name}")
            {
                return true;
            }
            format!("ALTER TYPE {name} ")
        } else {
            let Some(name) = Self::routine_read(query) else {
                return false;
            };
            if !Self::source_statement(create) {
                return false;
            }
            let signature = if create.starts_with(&format!(
                "CREATE FUNCTION {name}(N NUMBER) RETURNS NUMBER LANGUAGE SQL AS "
            )) {
                "NUMBER"
            } else if query.starts_with("SHOW ")
                && create.starts_with(&format!(
                    "CREATE FUNCTION {name}(N DOUBLE) RETURNS DOUBLE LANGUAGE JAVASCRIPT AS "
                ))
            {
                "DOUBLE"
            } else {
                return false;
            };
            format!("ALTER FUNCTION {name}({signature}) ")
        };
        for sql in changes {
            let Some(action) = sql.strip_prefix(&prefix) else {
                return false;
            };
            if action == UNSET_COMMENT {
                continue;
            }
            let Some(text) = action
                .strip_prefix("SET COMMENT = '")
                .and_then(|text| text.strip_suffix('\''))
            else {
                return false;
            };
            if text.is_empty() || !text.bytes().all(|b| b.is_ascii_alphanumeric()) {
                return false;
            }
        }
        true
    }

    /// Only the anchored inline handler bodies admit semicolons inside their literals.
    fn one_statement_with_semicolons(&self, statement: &str) -> bool {
        Self::source_statement(statement)
    }

    fn compile_failure(&self, failure: &RecordedFailure) -> bool {
        let (Some("22023"), Some(message)) =
            (failure.sqlstate.as_deref(), failure.message.as_deref())
        else {
            return false;
        };
        message.starts_with("SQL compilation error:")
            && match failure.errno {
                Some(1007) => message.ends_with("for parameter 'TO_BOOLEAN'"),
                Some(1046) => message.contains("for function 'GENERATOR', parameter ROWCOUNT:"),
                _ => false,
            }
    }

    fn effect_problems(&self, label: &str, case: &CaseDefinition) -> Vec<String> {
        let Some(effect) = &case.effect else {
            if case.query.as_deref().is_some_and(Self::namespace_probe)
                && !self.metadata_setup(case)
            {
                return vec![format!("{label}: declare the inspected namespace in setup")];
            }
            if let Some(query) = case.query.as_deref().filter(|q| *q == SESSION_SETTINGS) {
                let steps = case.setup.iter().map(String::as_str).collect::<Vec<_>>();
                if Self::session_settings(&steps, query).is_none() {
                    return vec![format!(
                        "{label}: set both inspected session parameters in setup"
                    )];
                }
            }
            if (case.query.as_deref().and_then(Self::object_read).is_some()
                || case.query.as_deref().and_then(Self::listed_stage).is_some()
                || case.query.as_deref().is_some_and(Self::inference_read)
                || case.query.as_deref().is_some_and(Self::staged_read)
                || case.query.as_deref().and_then(Self::type_read).is_some()
                || case.query.as_deref().and_then(Self::dynamic_read).is_some())
                && !self.metadata_setup(case)
            {
                return vec![format!("{label}: create the inspected object in setup")];
            }
            if case.query.as_deref().and_then(Self::routine_read).is_some()
                && !self.metadata_setup(case)
            {
                return vec![format!("{label}: create the inspected function in setup")];
            }
            if let Some(read) = case.query.as_deref().and_then(Self::metadata_read) {
                for target in read.iter().skip(1).flatten() {
                    let created = case.setup.iter().any(|sql| {
                        let mut words = sql.split_ascii_whitespace();
                        words.next() == Some("CREATE")
                            && matches!(words.next(), Some("TABLE" | "VIEW"))
                            && words
                                .next()
                                .is_some_and(|id| id.eq_ignore_ascii_case(target.as_str()))
                    });
                    if !created {
                        return vec![format!("{label}: create each metadata target in setup")];
                    }
                }
            }
            if let Some(query) = case
                .query
                .as_deref()
                .filter(|query| self.standalone_query(query))
                && let Some(name) = query
                    .to_ascii_uppercase()
                    .strip_prefix("EXECUTE IMMEDIATE $")
                && !name.starts_with('$')
            {
                let [assignment] = case.setup.as_slice() else {
                    return vec![format!("{label}: assign the query variable once in setup")];
                };
                let upper = assignment.to_ascii_uppercase();
                let Some(text) = upper
                    .strip_prefix(&format!("SET {name} = 'SELECT "))
                    .and_then(|value| value.strip_suffix('\''))
                else {
                    return vec![format!(
                        "{label}: the assigned query must select a literal integer"
                    )];
                };
                if text.parse::<i64>().is_err() {
                    return vec![format!(
                        "{label}: the assigned query must select a literal integer"
                    )];
                }
            }
            return Vec::new();
        };
        let mut problems: Vec<String> = Vec::new();
        if effect.returning || case.setup.is_empty() {
            problems.push(format!(
                "{label}: Snowflake effects require setup and no returning rows"
            ));
        }
        if case.values == Some(false)
            || case.compile_error
            || case.tags.iter().any(|tag| tag == ERROR_TAG)
        {
            problems.push(format!(
                "{label}: Snowflake effects require successful row probes"
            ));
        }
        let mut transaction = false;
        for (index, sql) in case.setup.iter().chain(&effect.statements).enumerate() {
            if index >= case.setup.len() {
                match sql.trim().to_ascii_uppercase().as_str() {
                    "BEGIN" | "BEGIN TRANSACTION" | "START TRANSACTION" if !transaction => {
                        transaction = true;
                        continue;
                    }
                    "COMMIT" | "ROLLBACK" if transaction => {
                        transaction = false;
                        continue;
                    }
                    _ => {}
                }
            }
            if !transaction && Self::source_statement(sql) {
                continue;
            }
            let command = sql
                .split_ascii_whitespace()
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            if !Self::local_statement(sql)
                || transaction && !matches!(command.as_str(), "INSERT" | "UPDATE" | "DELETE")
            {
                problems.push(format!(
                    "{label}: `{sql}` is outside the local table and view grammar"
                ));
            }
        }
        if transaction {
            problems.push(format!(
                "{label}: close the transaction before reading state"
            ));
        }
        for probe in &effect.state {
            if let Err(reason) = self.probe_sql(probe) {
                problems.push(format!("{label}: {reason}"));
            }
        }
        problems
    }

    fn probe_sql(&self, probe: &StateProbe) -> Result<String, String> {
        let names = || {
            probe
                .names
                .iter()
                .map(|name| format!("'{name}'"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match (probe.catalogue, probe.table.as_deref()) {
            (None, Some(table)) if !table.contains('.') => {
                Ok(format!("SELECT * FROM {table} ORDER BY 1"))
            }
            (Some(CatalogueKind::Tables), None) => Ok(TABLES_PROBE.to_owned()),
            (Some(CatalogueKind::Comments), Some(table)) if !table.contains('.') => Ok(format!(
                "SELECT '' AS name, comment AS description FROM information_schema.tables \
                 WHERE table_schema = CURRENT_SCHEMA() AND LOWER(table_name) = '{table}' AND comment IS NOT NULL \
                 UNION ALL SELECT LOWER(column_name), comment FROM information_schema.columns \
                 WHERE table_schema = CURRENT_SCHEMA() AND LOWER(table_name) = '{table}' AND comment IS NOT NULL ORDER BY 1, 2"
            )),
            (Some(CatalogueKind::Constraints), Some(table)) if !table.contains('.') => Ok(format!(
                "SELECT LOWER(constraint_name) AS name, constraint_type, enforced FROM information_schema.table_constraints \
                 WHERE table_schema = CURRENT_SCHEMA() AND LOWER(table_name) = '{table}' AND LOWER(constraint_name) IN ({}) ORDER BY 1",
                names()
            )),
            (Some(CatalogueKind::Stages), None) => Ok(format!(
                "SELECT LOWER(stage_name) AS name, stage_type, comment FROM information_schema.stages \
                 WHERE stage_schema = CURRENT_SCHEMA() AND LOWER(stage_name) IN ({}) ORDER BY 1",
                names()
            )),
            (Some(CatalogueKind::FileFormats), None) => Ok(format!(
                "SELECT LOWER(file_format_name) AS name, file_format_type, field_delimiter, skip_header, comment FROM information_schema.file_formats \
                 WHERE file_format_schema = CURRENT_SCHEMA() AND LOWER(file_format_name) IN ({}) ORDER BY 1",
                names()
            )),
            (Some(CatalogueKind::StageRows), Some(stage)) if !stage.contains('.') => Ok(format!(
                "SELECT $1::INT AS id, $2::INT AS units FROM @{stage} ORDER BY 1, 2"
            )),
            (Some(CatalogueKind::Sequences), None) => Ok(format!(
                "SELECT LOWER(sequence_name) AS name, \"START_VALUE\", \"INCREMENT\", \"NEXT_VALUE\", \"ORDERED\", \"COMMENT\" FROM information_schema.sequences \
                 WHERE sequence_schema = CURRENT_SCHEMA() AND LOWER(sequence_name) IN ({}) ORDER BY 1",
                names()
            )),
            _ => Err(
                "Snowflake reads only local table rows and metadata in the current schema"
                    .to_owned(),
            ),
        }
    }
}
