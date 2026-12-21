//! The Snowflake evidence profile.

use std::sync::LazyLock;

use regex::Regex;

use crate::cases::models::{CaseDefinition, CatalogueKind, StateProbe};
use crate::constants::ERROR_TAG;
use crate::dialects::types::EvidenceProfile;
use crate::results::models::RecordedFailure;
use crate::reverse::types::ReverseTarget;
use crate::snowflake::profile::constants::{
    LOCAL_STATEMENTS, SOURCE_STATEMENTS, TABLES_PROBE, UNSET_COMMENT,
};
use sqlbabel_policy::policy::models::EvidenceDialect;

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
            _ => return None,
        };
        Some((kind, name))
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

    fn routine_read(sql: &str) -> Option<&str> {
        static READ: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
            Regex::new(
                r#"\A(?:SHOW (?:USER )?FUNCTIONS IN SCHEMA ->> SELECT "name", "description", "language" FROM \$1 WHERE "name" = '(CALC_[A-Z][A-Z0-9_]*)'|DESC FUNCTION (CALC_[A-Z][A-Z0-9_]*)\(NUMBER\) ->> SELECT "property", "value" FROM \$1 ORDER BY "property")\z"#,
            )
        });
        let Ok(pattern) = READ.as_ref() else {
            return None;
        };
        let fields = pattern.captures(sql)?;
        Some(fields.get(1).or_else(|| fields.get(2))?.as_str())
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
            || Self::metadata_read(query).is_some()
            || Self::object_read(query).is_some()
            || Self::routine_read(query).is_some()
    }

    fn metadata_setup(&self, case: &CaseDefinition) -> bool {
        if let ([create], Some(query)) = (case.setup.as_slice(), case.query.as_deref())
            && Self::object_metadata(create, query).is_some()
        {
            return true;
        }
        let Some(name) = case.query.as_deref().and_then(Self::routine_read) else {
            return false;
        };
        let [create, changes @ ..] = case.setup.as_slice() else {
            return false;
        };
        let signature = if create.starts_with(&format!(
            "CREATE FUNCTION {name}(N NUMBER) RETURNS NUMBER LANGUAGE SQL AS "
        )) {
            "NUMBER"
        } else if case
            .query
            .as_deref()
            .is_some_and(|sql| sql.starts_with("SHOW "))
            && create.starts_with(&format!(
                "CREATE FUNCTION {name}(N DOUBLE) RETURNS DOUBLE LANGUAGE JAVASCRIPT AS "
            ))
        {
            "DOUBLE"
        } else {
            return false;
        };
        let prefix = format!("ALTER FUNCTION {name}({signature}) ");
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
        Self::source_statement(create)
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
            if case.query.as_deref().and_then(Self::object_read).is_some()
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
