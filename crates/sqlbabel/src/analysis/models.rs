//! Pipeline results.

use sqlbabel_convert::bigquery::analysis::main::typed_calls::typed_calls as bigquery_typed_calls;
use sqlbabel_convert::databricks::analysis::main::typed_calls::typed_calls as databricks_typed_calls;
use sqlbabel_convert::duckdb::analysis::main::typed_calls::typed_calls as duckdb_typed_calls;
use sqlbabel_convert::postgres::analysis::main::typed_calls::typed_calls as postgres_typed_calls;
use sqlbabel_convert::sqlite::analysis::main::typed_calls::typed_calls as sqlite_typed_calls;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::analysis::errors::CasePreparationError;
use serde::Serialize;
use serde_json::Value;
use sqlbabel_blocks::layout::main::checked_layout::checked_layout;
use sqlbabel_blocks::steps::models::StepSite;
use sqlbabel_convert::duckdb::analysis::main::analyze_databricks_setup::analyze_databricks_setup;
use sqlbabel_convert::duckdb::analysis::main::closed_query::closed_query;
use sqlbabel_convert::duckdb::conversion::main::open_input::open_input;
use sqlbabel_convert::snowflake::analysis::main::analyze::analyze;
use sqlbabel_convert::snowflake::analysis::models::Analysis;
use sqlbabel_convert::snowflake::catalogue::main::builtin_catalogue::builtin_catalogue;
use sqlbabel_convert::snowflake::conversion::models::{ConversionOptions, Fixture};
use sqlbabel_diagnostics::classification::constants::PROJECT_FUNCTION_CONSTRUCT;
use sqlbabel_diagnostics::provenance::main::merge_provenance::merge_provenance;
use sqlbabel_diagnostics::provenance::models::Provenance;
use sqlbabel_diagnostics::refusals::models::RefusalCategory;
use sqlbabel_diagnostics::snowflake::classification::main::cast_type_name::cast_type_name;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_evidence::constants::{INPUT_RELATION, NO_EFFECT_RULE, ORDINAL_COLUMN};
use sqlbabel_evidence::replay::models::{PythonFunction, PythonReplay};
use sqlbabel_evidence::verify::models::{Conversion, EffectConversion};
use sqlbabel_evidence::verify::types::CaseConverter;
use sqlbabel_format::FormatDialect;
use sqlbabel_policy::policy::constants::QUOTED_IDENTIFIERS_IGNORE_CASE;
use sqlbabel_policy::policy::models::{EvidenceDialect, SessionValue};
use sqlbabel_semantics::lineage::models::SchemaColumn;
use sqlbabel_semantics::lineage::types::LineageSchema;
use sqlbabel_semantics::snowflake::typing::types::Schema;
use sqlbabel_syntax::{DataType, Dialect};

use crate::analysis::_helpers::dialects::bigquery::{
    bigquery_conversion, bigquery_effect_conversion, bigquery_source_types,
};
use crate::analysis::_helpers::dialects::clickhouse::{
    clickhouse_conversion, clickhouse_source_types,
};
use crate::analysis::_helpers::dialects::databricks::{
    databricks_conversion, databricks_effect_conversion, databricks_source_types,
};
use crate::analysis::_helpers::dialects::duckdb::{
    duckdb_binary_columns, duckdb_conversion, duckdb_effect_conversion,
};
use crate::analysis::_helpers::dialects::postgres::{
    postgres_conversion, postgres_effect_conversion, postgres_source_types,
};
use crate::analysis::_helpers::dialects::sqlite::{
    sqlite_conversion, sqlite_effect_conversion, sqlite_source_types,
};
use crate::analysis::_helpers::functions::case_functions::{
    assigned_projection, assigned_query, case_functions, isolated_read, physical_input,
};
use crate::analysis::_helpers::functions::override_definition::load_override;
use crate::analysis::_helpers::snowflake::conversion::{
    snowflake_effect_conversion, snowflake_source_types,
};
use crate::analysis::constants::{
    CASE_SETUP_UNREPLAYED, PYTHON_RUNTIME_MISSING, STATEMENT_REFUSAL,
};
use crate::analysis::main::bound_execution::bound_execution;
use crate::analysis::main::override_macros::override_macros;
use crate::analysis::main::refused_construct::refused_construct;
use crate::analysis::main::with_helpers::with_helpers;

/// A routine created in this script, retained so a rename can rebuild its macro.
#[derive(Debug)]
pub(crate) struct StoredRoutine<'a> {
    pub(crate) name: &'a str,
    pub(crate) signature: &'static str,
    pub(crate) body: String,
    pub(crate) column: Option<&'a str>,
}

/// The two namespaces owned by a closed transfer script.
#[derive(Debug, Default)]
pub(crate) struct StageCatalog {
    pub(crate) stages: BTreeMap<String, StageFile>,
    pub(crate) directories: BTreeSet<String>,
    pub(crate) refreshed: BTreeSet<String>,
    pub(crate) retained: BTreeSet<String>,
    pub(crate) tables: BTreeMap<String, StageTable>,
}

/// Keep named CSV files separate from the single default unload path.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StageFile {
    Empty,
    Written,
    Named(BTreeSet<String>),
    Removed,
}

/// A load consumes a fresh destination. Never infer whether Snowflake skips a repeat load.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum StageTable {
    Empty,
    Populated,
    Loaded,
}

/// A relation created in a local integer script. A view depends on its immediate source.
#[derive(Debug)]
pub(crate) struct LocalRelation<'a> {
    pub(crate) columns: Vec<&'a str>,
    pub(crate) view_source: Option<&'a str>,
    pub(crate) not_null: bool,
    pub(crate) default_column: Option<&'a str>,
}

/// Names declared by a single-table semantic view with one additive metric.
#[derive(Debug)]
pub(crate) struct SemanticView<'a> {
    pub(crate) name: &'a str,
    pub(crate) alias: &'a str,
    pub(crate) fact: &'a str,
    pub(crate) dimension: &'a str,
    pub(crate) metric: &'a str,
}

/// The production converter: the SQLBabel pipeline with the built-in rule catalogue.
#[derive(Clone, Debug, Default)]
pub struct PipelineConverter {
    /// The recording target of DuckDB queries.
    pub duckdb_target: sqlbabel_policy::policy::models::DuckdbTarget,
    /// The known divergences conversion may rely on.
    pub options: ConversionOptions,
    /// A Python interpreter that replays cases calling Python functions; without one they refuse.
    pub python: Option<PathBuf>,
}

/// The project functions a case defines, ready for its conversion and replay.
#[derive(Clone, Debug, Default)]
pub struct CaseFunctions {
    /// Their signatures, which the case's calls are typed by.
    pub schema: Schema,
    /// Temporary macros and the physical input fixture, in creation order.
    pub setup: Vec<String>,
    /// What each body's conversion used.
    pub provenance: Vec<Provenance>,
    /// The Python functions, which a Python process registers.
    pub python: Vec<PythonFunction>,
}

impl From<CasePreparationError> for Conversion {
    fn from(error: CasePreparationError) -> Self {
        let reasons = match error {
            CasePreparationError::Invalid(reason) => vec![reason],
            CasePreparationError::Body(name, refusals) => refusals
                .iter()
                .map(|refusal| format!("function {name}: {}: {}", refusal.category, refusal.reason))
                .collect(),
            CasePreparationError::MissingRuntime => {
                return Conversion::Refused {
                    reasons: vec![PYTHON_RUNTIME_MISSING.to_owned()],
                    constructs: vec![format!("fn:{PROJECT_FUNCTION_CONSTRUCT}")],
                };
            }
        };
        Conversion::Refused {
            reasons,
            constructs: vec![STATEMENT_REFUSAL.to_owned()],
        }
    }
}

impl PipelineConverter {
    /// Reconstruct the typed metric and its writer SQL with setup facts disabled.
    pub fn metric_binding(source: &Value, writer: &str) -> Option<Value> {
        let mut sites = crate::analysis::_helpers::snowflake::metric::metric_sites(source)?;
        let setup = sites["setup"][0].as_str()?;
        let read = sites["read"].as_str()?;
        let (profile, Ok(program)) = open_input(|| match writer {
            "databricks" => Some(("dbx-default-v1", analyze_databricks_setup(setup, read))),
            "bigquery" => Some((
                "bigquery-default-v1",
                closed_query(setup, read, (Dialect::BigQuery, Default::default()))?,
            )),
            _ => None,
        })?
        else {
            return None;
        };
        if !program.setup.is_empty() || program.warning.is_some() {
            return None;
        }
        sites["profile"] = profile.into();
        sites["writer"] = program.sql.into();
        Some(sites)
    }

    /// Only inspect accepted scripts. A missing attribute matters when the projection asks for it.
    pub(crate) fn catalogue_difference(sql: &str) -> bool {
        let Some(tokens) = crate::analysis::_helpers::snowflake::conversion::projection_words(sql)
        else {
            return false;
        };
        let words = tokens.iter().map(String::as_str).collect::<Vec<_>>();
        let mut javascript = false;
        let mut transient = false;
        let mut clustered = false;
        let mut extension = false;
        for step in words.split(|word| *word == crate::analysis::constants::TERMINATOR) {
            match step {
                ["CREATE", "FUNCTION", ..] => {
                    javascript = step.windows(2).any(|w| w == ["LANGUAGE", "JAVASCRIPT"])
                }
                ["CREATE", "TRANSIENT", ..] => {
                    transient = true;
                    clustered |= step.windows(2).any(|w| w == ["CLUSTER", "BY"]);
                }
                ["ALTER", .., "DROP", "CLUSTERING", "KEY"] => clustered = false,
                [
                    "ALTER",
                    ..,
                    "SET",
                    "MAX_DATA_EXTENSION_TIME_IN_DAYS",
                    "=",
                    _,
                ] => extension = true,
                ["ALTER", .., "UNSET", "MAX_DATA_EXTENSION_TIME_IN_DAYS"] => extension = false,
                ["SHOW", "SCHEMAS" | "DATABASES", ..] => return true,
                ["SHOW", ..]
                    if (javascript && step.contains(&"\"language\""))
                        || (transient
                            && step.contains(&"\"kind\"")
                            && step.contains(&"TABLES"))
                        || (clustered && step.contains(&"\"cluster_by\""))
                        || (extension && step.contains(&"\"override\"")) =>
                {
                    return true;
                }
                _ => (),
            }
        }
        false
    }

    pub(crate) fn unsupported_show(sql: &str) -> Option<String> {
        let tokens = crate::analysis::_helpers::snowflake::conversion::projection_words(sql)?;
        let words = tokens.iter().map(String::as_str).collect::<Vec<_>>();
        let mut names: Vec<String> = Vec::new();
        for step in words.split(|word| *word == crate::analysis::constants::TERMINATOR) {
            let name = match step {
                ["SHOW", "PRIMARY", "KEYS", ..] => "SHOW PRIMARY KEYS".to_owned(),
                ["SHOW", "DYNAMIC", "TABLES", ..] => "SHOW DYNAMIC TABLES".to_owned(),
                ["SHOW", "FILE", "FORMATS", ..] => "SHOW FILE FORMATS".to_owned(),
                ["SHOW", "USER", "FUNCTIONS", ..] => "SHOW USER FUNCTIONS".to_owned(),
                ["SHOW", kind, ..] if kind.bytes().all(|c| c.is_ascii_uppercase()) => {
                    format!("SHOW {kind}")
                }
                _ => continue,
            };
            if !names.contains(&name) {
                names.push(name);
            }
        }
        (!names.is_empty()).then(|| {
            format!(
                "No runtime catalogue translation for this script: {}",
                names.join(", ")
            )
        })
    }
    /// Convert a catalogue read with the same local objects as the recorded source.
    pub(crate) fn catalogue_script(
        setup: &[String],
        query: &str,
        namespace: bool,
        ignore_case: bool,
    ) -> Option<Vec<String>> {
        let script = format!("{};\n{query}", setup.join(";\n"));
        if namespace && !query.contains("->>") {
            return crate::analysis::main::namespace_script::namespace_script(
                &script.replace("{{run_database}}", "RUN_DATABASE"),
                &ConversionOptions::default(),
            );
        }
        let count = setup.len() + 1;
        if setup.first()?.starts_with("SET ") {
            if assigned_projection(&[], query).is_some() {
                return None;
            }
            return crate::analysis::_helpers::functions::case_functions::variable_script(
                &script, count,
            );
        }
        crate::analysis::main::routine_script::routine_script(&script, count, ignore_case)
            .or_else(|| crate::analysis::main::stage_script::stage_script(&script, count))
            .or_else(|| {
                crate::analysis::main::managed_script::managed_script(&script, count, ignore_case)
                    .map(|(sql, _)| sql)
            })
    }

    /// A Snowflake case analysed with its functions and overrides, or the conversion refusing it.
    pub(super) fn snowflake_case(
        &self,
        case: &LoadedCase,
    ) -> Result<SnowflakeCase, CasePreparationError> {
        let mut options = ConversionOptions {
            fixture: Some(Fixture {
                relation: INPUT_RELATION.to_owned(),
                ordering_column: ORDINAL_COLUMN.to_owned(),
            }),
            quoted_identifiers_ignore_case: case
                .session_parameters
                .get(QUOTED_IDENTIFIERS_IGNORE_CASE)
                == Some(&SessionValue::Boolean(true)),
            ..self.options.clone()
        };
        for definition in &case.overrides {
            let (replaces, replacement) = load_override(&definition.name, &definition.definition)
                .map_err(CasePreparationError::Invalid)?;
            options.overrides.insert(replaces, replacement);
        }
        let mut functions = case_functions(&case.functions, &options)?;
        let projection;
        let mut sql = case.source_sql.as_str();
        let setup = case.setup.iter().map(String::as_str).collect::<Vec<_>>();
        if !setup.is_empty()
            && let Some((writes, query)) = assigned_projection(&setup, &case.query_sql)
                .or_else(|| assigned_query(&setup, &case.query_sql))
        {
            functions.setup = writes;
            projection = query;
            sql = &projection;
        } else if !case.setup.is_empty()
            && let Some(query) = isolated_read(case)
        {
            projection = query;
            sql = &projection;
        } else if !case.setup.is_empty() {
            functions = physical_input(case, &options, functions)
                .ok_or_else(|| CasePreparationError::Invalid(CASE_SETUP_UNREPLAYED.to_owned()))?;
        }
        let analysis = analyze(sql, &builtin_catalogue(), (&functions.schema, &options));
        if let [converted] = analysis.conversions.as_slice() {
            let signatures = crate::analysis::main::python_functions::python_functions(
                &converted.provenance.divergences,
                &functions.schema,
            )
            .map_err(CasePreparationError::Invalid)?;
            for signature in signatures {
                if !functions.schema.functions.contains_key(&signature.name) {
                    functions.python.push(PythonFunction {
                        name: signature.name,
                        abi: signature.abi,
                        arguments: signature.arguments,
                        returns: signature.returns,
                        volatility: signature.volatility,
                        null_input: signature.null_input,
                        handler: String::new(),
                        source: String::new(),
                    });
                }
            }
        }
        let python = match (&self.python, functions.python.is_empty()) {
            (_, true) => None,
            (Some(interpreter), false) => Some(Box::new(PythonReplay {
                interpreter: interpreter.clone(),
                functions: functions.python.clone(),
            })),
            (None, false) => return Err(CasePreparationError::MissingRuntime),
        };
        Ok(SnowflakeCase {
            analysis,
            functions,
            options,
            python,
        })
    }

    /// The SQL of a Snowflake case's one converted statement and the step sites in it, or nothing when it is not Snowflake, cannot be prepared, has no sites or its conversion refuses.
    pub fn step_sites(&self, case: &LoadedCase) -> Option<(String, Vec<StepSite>)> {
        if !case.source_dialect.is_snowflake() {
            return None;
        }
        let analysis: Analysis = match self.snowflake_case(case) {
            Ok(prepared) => prepared.analysis,
            Err(_) => return None,
        };
        match (
            analysis.refusals.is_empty(),
            analysis.conversions.as_slice(),
        ) {
            (true, [converted]) if !converted.step_sites.is_empty() => {
                Some((converted.sql.clone(), converted.step_sites.clone()))
            }
            _ => None,
        }
    }
}

/// A Snowflake case analysed: the pipeline's analysis, the case's functions, the options and the Python replay it needs.
#[derive(Debug)]
pub(super) struct SnowflakeCase {
    /// The analysis of the case's statement.
    pub(super) analysis: Analysis,
    /// The case's own functions, converted.
    functions: CaseFunctions,
    /// The options it converted under.
    options: ConversionOptions,
    /// The Python runtime replaying its Python functions, if it calls any.
    python: Option<Box<PythonReplay>>,
}

impl CaseConverter for PipelineConverter {
    fn convert(&self, case: &LoadedCase) -> Conversion {
        if case.source_dialect == EvidenceDialect::Postgres {
            return postgres_conversion(case);
        }
        if case.source_dialect == EvidenceDialect::Sqlite {
            return sqlite_conversion(case);
        }
        if case.source_dialect == EvidenceDialect::Bigquery {
            return bigquery_conversion(case);
        }
        if case.source_dialect == EvidenceDialect::Duckdb {
            return duckdb_conversion(case, self.duckdb_target);
        }
        if case.source_dialect == EvidenceDialect::ClickHouse {
            return clickhouse_conversion(case);
        }
        if !case.source_dialect.is_snowflake() {
            return databricks_conversion(case);
        }
        let snapshot = case.setup.iter().any(|step| {
            step.starts_with("CREATE TRANSIENT DYNAMIC TABLE ")
                || step.starts_with("CREATE OR ALTER TRANSIENT DYNAMIC TABLE ")
                || step.starts_with("CREATE MATERIALIZED VIEW ")
        });
        let namespace = case
            .setup
            .first()
            .is_some_and(|step| step.starts_with("CREATE TRANSIENT DATABASE {{run_database}} "));
        let policy_read = case
            .query_sql
            .contains("INFORMATION_SCHEMA.POLICY_REFERENCES(")
            || case
                .setup
                .first()
                .is_some_and(|step| step.starts_with("CREATE MASKING POLICY "));
        let stage_read = case.query_sql.contains("INFER_SCHEMA(")
            || case.query_sql.starts_with("EXECUTE IMMEDIATE FROM @");
        if !case.setup.is_empty()
            && (snapshot
                || namespace
                || stage_read
                || policy_read
                || case.setup[0].contains(" USING TEMPLATE ")
                || case.query_sql.starts_with("SELECT SYSTEM$GET_TAG(")
                || case.query_sql.starts_with("SELECT * FROM SEMANTIC_VIEW(")
                || case.query_sql.starts_with("LIST @")
                || case.source_sql.starts_with("SHOW ")
                || case.source_sql.starts_with("DESC "))
        {
            let count = case.setup.len() + 1;
            let ignore_case = case.session_parameters.get(QUOTED_IDENTIFIERS_IGNORE_CASE)
                == Some(&SessionValue::Boolean(true));
            let converted = Self::catalogue_script(
                &case.setup,
                &case.query_sql,
                namespace && !policy_read,
                ignore_case,
            );
            if let Some(mut setup) = converted
                && (snapshot
                    || namespace
                    || stage_read
                    || policy_read
                    || setup.len() == count
                    || case.query_sql.starts_with("SHOW "))
                && let Some(sql) = setup.pop()
            {
                if case.query_sql.starts_with("SHOW ")
                    && Self::catalogue_difference(&format!(
                        "{};{}",
                        case.setup.join(";"),
                        case.query_sql
                    ))
                {
                    return Conversion::Refused {
                        reasons: vec![format!(
                            "{}: SHOW reports different DuckDB attributes (catalogue_attributes); no exact replay",
                            RefusalCategory::DivergenceRefused.label()
                        )],
                        constructs: vec!["node:show".to_owned()],
                    };
                }
                return Conversion::Converted {
                    sql,
                    setup,
                    raises: Default::default(),
                    python: None,
                    provenance: Box::default(),
                };
            }
            if case.source_sql.starts_with("SHOW ")
                && let Some(reason) = Self::unsupported_show(&case.source_sql)
            {
                return Conversion::Refused {
                    reasons: vec![format!(
                        "{}: {reason}",
                        RefusalCategory::MissingRule.label()
                    )],
                    constructs: vec!["node:show".to_owned()],
                };
            }
        }
        let SnowflakeCase {
            analysis,
            functions,
            options,
            python,
        } = match self.snowflake_case(case) {
            Ok(prepared) => prepared,
            Err(refused) => return refused.into(),
        };
        let reasons: BTreeSet<String> = analysis
            .refusals
            .iter()
            .map(|refusal| match refusal.location {
                Some(location) => format!(
                    "{} at {}:{}: {}",
                    refusal.category, location.line, location.column, refusal.reason
                ),
                None => format!("{}: {}", refusal.category, refusal.reason),
            })
            .collect();
        let constructs: BTreeSet<String> =
            analysis.refusals.iter().map(refused_construct).collect();
        match (reasons.is_empty(), analysis.conversions.as_slice()) {
            (true, [converted]) => Conversion::Converted {
                sql: converted.sql.clone(),
                raises: converted.raises.clone(),
                setup: with_helpers(
                    functions
                        .setup
                        .into_iter()
                        .chain(override_macros(&converted.provenance.divergences, &options))
                        .collect(),
                    &converted.sql,
                ),
                python,
                provenance: Box::new(merge_provenance(
                    std::iter::once(&converted.provenance).chain(&functions.provenance),
                )),
            },
            (true, _) => Conversion::Refused {
                reasons: vec!["a case must be exactly one convertible statement".to_owned()],
                constructs: vec![STATEMENT_REFUSAL.to_owned()],
            },
            (false, _) => Conversion::Refused {
                reasons: reasons.into_iter().collect(),
                constructs: constructs.into_iter().collect(),
            },
        }
    }

    fn binary_columns(&self, case: &LoadedCase) -> Vec<String> {
        match case.source_dialect {
            EvidenceDialect::Duckdb => duckdb_binary_columns(case, self.duckdb_target),
            _ => Vec::new(),
        }
    }

    fn source_types(&self, case: &LoadedCase) -> Option<Vec<String>> {
        match case.source_dialect {
            EvidenceDialect::Postgres => postgres_source_types(case),
            EvidenceDialect::Sqlite => sqlite_source_types(case),
            EvidenceDialect::Bigquery => bigquery_source_types(case),
            EvidenceDialect::Duckdb => None,
            EvidenceDialect::ClickHouse => clickhouse_source_types(case),
            dialect if dialect.is_snowflake() => match self.snowflake_case(case) {
                Ok(prepared) => snowflake_source_types(&prepared.analysis),
                Err(_) => None,
            },
            _ => databricks_source_types(case),
        }
    }

    fn convert_effect(&self, case: &LoadedCase) -> EffectConversion {
        match case.source_dialect {
            EvidenceDialect::Postgres => postgres_effect_conversion(case),
            EvidenceDialect::Databricks => databricks_effect_conversion(case),
            EvidenceDialect::Sqlite => sqlite_effect_conversion(case),
            EvidenceDialect::Duckdb => duckdb_effect_conversion(case, self.duckdb_target),
            EvidenceDialect::Bigquery => bigquery_effect_conversion(case),
            EvidenceDialect::Snowflake => snowflake_effect_conversion(case),
            EvidenceDialect::ClickHouse => EffectConversion::Refused {
                reasons: vec![NO_EFFECT_RULE.to_owned()],
                constructs: vec![STATEMENT_REFUSAL.to_owned()],
            },
        }
    }

    fn typed_calls(&self, case: &LoadedCase) -> Vec<(String, Vec<String>)> {
        match (case.source_dialect, &case.effect) {
            (EvidenceDialect::Postgres, None) => postgres_typed_calls(&case.source_sql),
            (EvidenceDialect::Sqlite, None) => sqlite_typed_calls(&case.query_sql),
            (EvidenceDialect::Databricks, None) => databricks_typed_calls(&case.query_sql),
            (EvidenceDialect::Bigquery, None) => bigquery_typed_calls(&case.query_sql),
            (EvidenceDialect::Duckdb, None) => duckdb_typed_calls(&case.source_sql),
            _ => Vec::new(),
        }
    }

    fn laid_out(&self, sql: &str) -> Result<String, String> {
        if bound_execution(sql) {
            return Ok(sql.to_owned());
        }
        checked_layout(sql, FormatDialect::DuckDB)
    }
}

/// A Python function as SQLBabel's runtime registers it in DuckDB.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PythonSignature {
    /// The name the converted SQL calls.
    pub name: String,
    /// How values cross: `scalar-v1` or `variant-json-v1`.
    pub abi: String,
    /// The DuckDB parameter types, in order.
    pub arguments: Vec<String>,
    /// The DuckDB type of the result.
    pub returns: String,
    /// `volatile`, never folded or shared, or `immutable`.
    pub volatility: String,
    /// `called` with None for a NULL argument, or `returns_null` without a call.
    pub null_input: String,
}

/// Required fields of an inline INFER_SCHEMA result, in source column order.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "SCREAMING_SNAKE_CASE")]
pub(crate) struct TemplateColumn {
    pub(crate) column_name: String,
    #[serde(rename = "TYPE")]
    pub(crate) data_type: String,
    pub(crate) nullable: bool,
}

/// A local external table projection or the reason to keep its refusal.
pub(crate) enum ExternalView {
    BoundFile(String, String),
    DeltaManualPartition,
    Unresolved,
}

/// A dialect whose own rules `check` and `convert` report before any schema or conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleDialect {
    /// PostgreSQL 18.
    Postgres,
    /// SQLite.
    Sqlite,
}

/// A schema of no relations, which the dialect rules never read.
#[derive(Debug)]
pub(crate) struct NoSchema;

impl LineageSchema for NoSchema {
    fn columns(&self, _relation: &str) -> Option<&[SchemaColumn]> {
        None
    }
}

/// A dialect SQLBabel converts from. Every entry point takes it as a parameter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceDialect {
    /// Snowflake SQL.
    Snowflake,
}

impl SourceDialect {
    /// The parser and printer dialect for this source.
    pub fn syntax(self) -> Dialect {
        match self {
            Self::Snowflake => Dialect::Snowflake,
        }
    }

    /// The lower-case name used on the command line and in reports.
    pub fn name(self) -> &'static str {
        match self {
            Self::Snowflake => "snowflake",
        }
    }

    /// The source dialect with this command-line name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "snowflake" => Some(Self::Snowflake),
            _ => None,
        }
    }

    /// How classification spells a cast's target type in this dialect.
    pub fn type_name(self) -> fn(&DataType) -> String {
        match self {
            Self::Snowflake => cast_type_name,
        }
    }
}

/// A script-local ordered sequence. Local expressions cannot consume sequence values.
#[derive(Debug)]
pub(crate) struct LocalSequence<'a> {
    pub(crate) start: i64,
    pub(crate) increment: i64,
    pub(crate) comment: Option<&'a str>,
}
