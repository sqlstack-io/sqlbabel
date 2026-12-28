use crate::analysis::tests::test_types::StrictReplayTestCase;
use rayon::iter::{IntoParallelRefIterator, ParallelIterator};
use sqlbabel_convert::analysis::main::whole_statement::whole_statement;
use sqlbabel_diagnostics::diagnostics::main::diagnose::diagnose;
use sqlbabel_evidence::cases::models::LoadedCase;
use sqlbabel_parse::databricks::parse::main::parse::parse as parse_databricks;
use sqlbabel_parse::sqlite::parse::main::parse::parse as parse_sqlite;
use sqlbabel_syntax::Expression;
use std::collections::{BTreeMap, BTreeSet};

use crate::analysis::models::SourceDialect;
use sha2::{Digest, Sha256};
use sqlbabel_convert::snowflake::catalogue::main::builtin_catalogue::builtin_catalogue;
use sqlbabel_convert::snowflake::catalogue::models::{NotExpressibleDeclaration, RuleCatalogue};
use sqlbabel_convert::snowflake::conversion::models::{
    ConversionBudget, ConversionOptions, Converted,
};
use sqlbabel_diagnostics::diagnostics::models::DiagnosticSpan;
use sqlbabel_diagnostics::failures::main::engine_failure::engine_failure;
use sqlbabel_diagnostics::provenance::main::merge_provenance::merge_provenance;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_evidence::cases::main::load_cases::load_cases;
use sqlbabel_evidence::constants::CASES_DIR;
use sqlbabel_evidence::verify::models::Conversion;
use sqlbabel_evidence::verify::types::CaseConverter;
use sqlbabel_policy::config::constants::CONFIG_FILE_NAME;
use sqlbabel_policy::policy::constants::EVIDENCE_FILE;
use sqlbabel_policy::policy::constants::{PROJECT_UDF, SESSION_TIMEZONE_UTC};
use sqlbabel_policy::policy::main::load_policy::load_policy;
use sqlbabel_policy::policy::models::DivergenceMode;
use sqlbabel_semantics::schemas::models::{FunctionLanguage, FunctionTraits, Holding};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::{
    ColumnSpec, FunctionReturns, FunctionSpec, Schema,
};
use sqlbabel_syntax::tokens::models::SourceLocation;

use crate::analysis::main::check_equivalence_cases::check_equivalence_cases;
use crate::analysis::main::check_source::check_source;
use crate::analysis::main::collect_all_refusals::collect_all_refusals;
use crate::analysis::main::refused_construct::refused_construct;
use crate::analysis::main::with_helpers::with_helpers;
use crate::analysis::models::PipelineConverter;
use crate::analysis::tests::test_types::{
    AnalysisSummary, CollectedSummary, DivergenceModeOutcome, EverydayCorpus, EverydayQuery,
    ShopResult,
};
use crate::cli::main::convert_report::convert_report;
use crate::cli::models::{
    ColorArguments, ConvertArguments, OutputArguments, OutputFormat, ParseArguments,
    PolicyArguments,
};
use sqlbabel_convert::snowflake::analysis::main::analyze::analyze;
use sqlbabel_convert::snowflake::analysis::main::analyze_function::analyze_function;
use sqlbabel_convert::snowflake::analysis::main::confirm_assumption::confirm_assumption;
use sqlbabel_convert::snowflake::session::main::conversion_options::conversion_options;

fn shop_schema() -> Schema {
    let mut schema = shop_relations();
    let column = |name: &str, data_type: SnowflakeType| ColumnSpec::new(name, data_type);
    let amount = SnowflakeType::Number {
        precision: 10,
        scale: 2,
    };
    let function = |language, arguments, returns| FunctionSpec {
        language,
        arguments,
        returns,
        traits: FunctionTraits::default(),
    };
    schema.functions.insert(
        "IS_GIFT".to_owned(),
        function(
            FunctionLanguage::Python,
            vec![column("NOTE", SnowflakeType::Varchar)],
            FunctionReturns::Scalar(SnowflakeType::Boolean),
        ),
    );
    schema.functions.insert(
        "__SQLBABEL_UDF__ROUNDED".to_owned(),
        function(
            FunctionLanguage::Sql,
            vec![column("AMOUNT", amount)],
            FunctionReturns::Scalar(amount),
        ),
    );
    schema.functions.insert(
        "PAYLOAD_SIZE".to_owned(),
        function(
            FunctionLanguage::Python,
            vec![column("PAYLOAD", SnowflakeType::SemiStructured)],
            FunctionReturns::Scalar(SnowflakeType::Float),
        ),
    );
    schema.functions.insert(
        "LARGE_ORDERS".to_owned(),
        function(
            FunctionLanguage::Sql,
            vec![column("MINIMUM", amount)],
            FunctionReturns::Table(vec![column("AMOUNT", amount)]),
        ),
    );
    schema
}

fn shop_relations() -> Schema {
    let column = |name: &str, data_type: SnowflakeType| ColumnSpec::new(name, data_type);
    let mut schema = Schema::default();
    schema.relations.insert(
        "CUSTOMERS".to_owned(),
        vec![
            column(
                "CUSTOMER_ID",
                SnowflakeType::Number {
                    precision: 38,
                    scale: 0,
                },
            ),
            column("NOTE", SnowflakeType::Varchar),
        ],
    );
    schema.relations.insert(
        "EVENTS".to_owned(),
        vec![column("PAYLOAD", SnowflakeType::SemiStructured)],
    );
    schema.relations.insert(
        "ORDERS".to_owned(),
        vec![
            column(
                "CUSTOMER_ID",
                SnowflakeType::Number {
                    precision: 38,
                    scale: 0,
                },
            ),
            column(
                "AMOUNT",
                SnowflakeType::Number {
                    precision: 10,
                    scale: 2,
                },
            ),
        ],
    );
    schema
}

/// The summary of a statement that converts.
pub(crate) fn converted() -> AnalysisSummary {
    AnalysisSummary {
        parsed: true,
        statements: 1,
        categories: vec![],
        converted: true,
    }
}

/// The summary of a statement refused in one category.
pub(crate) fn refused(category: RefusalCategory) -> AnalysisSummary {
    AnalysisSummary {
        parsed: true,
        statements: 1,
        categories: vec![category],
        converted: false,
    }
}

pub(crate) fn summarise(sql: &str) -> AnalysisSummary {
    let analysis = analyze(
        sql,
        &builtin_catalogue(),
        (&shop_schema(), &ConversionOptions::default()),
    );
    eprintln!(
        "DEBUG {sql}: {:?}",
        analysis
            .refusals
            .iter()
            .map(|r| r.reason.clone())
            .collect::<Vec<_>>()
    );
    AnalysisSummary {
        parsed: analysis.parsed,
        statements: analysis.statements,
        categories: analysis
            .refusals
            .iter()
            .map(|refusal| refusal.category)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
        converted: analysis.refusals.is_empty() && analysis.conversions.len() == 1,
    }
}

fn repository_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The translation cases: under `SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE` when make sets it, else in-repo.
fn repository_cases() -> std::path::PathBuf {
    std::env::var_os("SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE").map_or_else(
        || repository_root().join(CASES_DIR),
        |root| std::path::PathBuf::from(root).join("convert/snowflake/cases"),
    )
}

/// Converts a SQL function body declared by the shop schema, and runs its macro over `rows`.
pub(crate) fn function_body_results(name: &str, body: &str, call: &str) -> Vec<String> {
    let schema = shop_schema();
    let spec = &schema.functions[name];
    let converted = analyze_function(
        (body, spec),
        &builtin_catalogue(),
        (&schema, &ConversionOptions::default()),
    )
    .map_err(|refusals| format!("{refusals:?}"))
    .expect("the body converts");
    let connection = helped_connection(&converted.body);
    connection
        .execute_batch(&format!(
            "CREATE TABLE \"ORDERS\" (\"CUSTOMER_ID\" DECIMAL(38,0), \"AMOUNT\" DECIMAL(10,2)); \
             INSERT INTO \"ORDERS\" VALUES (1, 5.25), (2, 12.50), (3, NULL); \
             CREATE MACRO \"{name}\"({}) AS {}",
            converted.parameters.join(", "),
            converted.body
        ))
        .expect("the macro is created");
    let mut statement = connection.prepare(call).expect("the call prepares");
    statement
        .query_map([], |row| row.get::<_, Option<String>>(0))
        .expect("the call runs")
        .map(|value| value.expect("a value").unwrap_or_else(|| "NULL".to_owned()))
        .collect()
}

/// An in-memory DuckDB holding the helper macros that `sql` calls, as `convert` prints them.
fn helped_connection(sql: &str) -> duckdb::Connection {
    let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
    for statement in with_helpers(Vec::new(), sql) {
        connection
            .execute_batch(&statement)
            .expect("the helper macro is created");
    }
    connection
}

/// Converts `sql` over the shop schema under the repository policy, and runs it on one event row.
pub(crate) fn event_results(sql: &str, payload: &str) -> Vec<String> {
    event_results_allowing(sql, payload, &[])
}

/// As `event_results`, with the policy's default for each of `allowed` set to warn, as a user opts in.
pub(crate) fn event_results_allowing(sql: &str, payload: &str, allowed: &[&str]) -> Vec<String> {
    let mut policy =
        load_policy(&repository_root().join(EVIDENCE_FILE)).expect("repository policy loads");
    for id in allowed {
        policy
            .divergences
            .get_mut(*id)
            .expect("the divergence is in the policy")
            .replay = DivergenceMode::Warn;
    }
    let analysis = analyze(
        sql,
        &builtin_catalogue(),
        (&shop_schema(), &conversion_options(&policy, false)),
    );
    let [converted] = analysis.conversions.as_slice() else {
        panic!("the statement converts: {:?}", analysis.refusals);
    };
    let connection = helped_connection(&converted.sql);
    connection
        .execute_batch(&format!(
            "CREATE TABLE \"EVENTS\" (\"PAYLOAD\" JSON); \
             INSERT INTO \"EVENTS\" VALUES ('{}')",
            payload.replace('\'', "''")
        ))
        .expect("the events table is created");
    let mut statement = connection
        .prepare(&format!(
            "SELECT CAST(c AS VARCHAR) FROM ({}) AS t(c)",
            converted.sql
        ))
        .expect("the conversion prepares");
    statement
        .query_map([], |row| row.get::<_, Option<String>>(0))
        .expect("the conversion runs")
        .map(|value| value.expect("a value").unwrap_or_else(|| "NULL".to_owned()))
        .collect()
}

/// The equivalence-case problems in the repository's own cases.
pub(crate) fn equivalence_case_checks() -> Vec<String> {
    let root = repository_root();
    let policy = load_policy(&root.join(EVIDENCE_FILE)).expect("the repository policy loads");
    let cases = load_cases(&repository_cases(), &policy).expect("the repository cases load");
    check_equivalence_cases(&cases)
}

/// Converts `sql` under the repository policy's known divergences in one mode.
pub(crate) fn divergence_outcome(sql: &str, strict: bool) -> DivergenceModeOutcome {
    session_outcome(sql, (strict, false))
}

/// The outcome of `sql` in strict or default mode, with or without a confirmed Python runtime.
pub(crate) fn python_outcome(sql: &str, (strict, runtime): (bool, bool)) -> DivergenceModeOutcome {
    let policy =
        load_policy(&repository_root().join(EVIDENCE_FILE)).expect("repository policy loads");
    let options = std::iter::repeat_n(&policy, usize::from(runtime))
        .fold(conversion_options(&policy, strict), |options, policy| {
            confirm_assumption(options, policy, PROJECT_UDF)
        });
    outcome(sql, &options)
}

/// The outcome of `sql` in strict or default mode, with or without a confirmed UTC session.
pub(crate) fn session_outcome(
    sql: &str,
    (strict, utc_session): (bool, bool),
) -> DivergenceModeOutcome {
    let policy =
        load_policy(&repository_root().join(EVIDENCE_FILE)).expect("repository policy loads");
    let options = std::iter::repeat_n(&policy, usize::from(utc_session))
        .fold(conversion_options(&policy, strict), |options, policy| {
            confirm_assumption(options, policy, SESSION_TIMEZONE_UTC)
        });
    outcome(sql, &options)
}

fn outcome(sql: &str, options: &ConversionOptions) -> DivergenceModeOutcome {
    let analysis = analyze(sql, &builtin_catalogue(), (&shop_schema(), options));
    let provenance = merge_provenance(
        analysis
            .conversions
            .iter()
            .map(|converted| &converted.provenance),
    );
    DivergenceModeOutcome {
        converted: analysis.refusals.is_empty() && analysis.conversions.len() == 1,
        divergences: provenance
            .divergences
            .into_iter()
            .map(|(id, constructs)| (id, constructs.into_iter().collect()))
            .collect(),
        categories: analysis
            .refusals
            .iter()
            .map(|refusal| refusal.category)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
    }
}

/// The divergences of a conversion relying on `numeric_range` at one construct.
pub(crate) fn numeric_range(construct: &str) -> Vec<(String, Vec<String>)> {
    vec![("numeric_range".to_owned(), vec![construct.to_owned()])]
}

/// The rules a repository case's conversion relies on, which exclude its input fixture's.
pub(crate) fn case_rules(reference: &str) -> Vec<String> {
    let root = repository_root();
    let policy = load_policy(&root.join(EVIDENCE_FILE)).expect("the repository policy loads");
    let cases = load_cases(&repository_cases(), &policy).expect("the repository cases load");
    let case = cases
        .iter()
        .find(|case| case.reference == reference)
        .expect("the case exists");
    let converter = PipelineConverter {
        duckdb_target: Default::default(),
        options: conversion_options(&policy, false),
        python: None,
    };
    let Conversion::Converted { provenance, .. } = converter.convert(case) else {
        panic!("{reference} converts");
    };
    provenance.rules.into_iter().collect()
}

/// Whether `sql`'s conversion evaluates its guarded conjuncts only behind the others.
pub(crate) fn guards_gated(sql: &str) -> bool {
    let policy =
        load_policy(&repository_root().join(EVIDENCE_FILE)).expect("repository policy loads");
    let analysis = analyze(
        sql,
        &builtin_catalogue(),
        (&shop_schema(), &conversion_options(&policy, false)),
    );
    let [converted] = analysis.conversions.as_slice() else {
        panic!("the statement converts: {:?}", analysis.refusals);
    };
    converted.sql.contains(" ELSE FALSE END")
}

/// The DuckDB SQL `sql` converts to against the shop schema, and how long conversion took.
pub(crate) fn timed_conversion(sql: &str) -> (Option<String>, std::time::Duration) {
    let policy =
        load_policy(&repository_root().join(EVIDENCE_FILE)).expect("repository policy loads");
    let started = std::time::Instant::now();
    let analysis = analyze(
        sql,
        &builtin_catalogue(),
        (&shop_schema(), &conversion_options(&policy, false)),
    );
    let elapsed = started.elapsed();
    let converted = analysis
        .conversions
        .first()
        .filter(|_| analysis.conversions.len() == 1)
        .map(|converted| converted.sql.clone());
    (converted, elapsed)
}

/// Flattened VARIANT elements unpacked into `columns` texts, each nested `depth` times in PARSE_JSON.
pub(crate) fn unpacking_query(columns: usize, depth: usize) -> String {
    let written = |key: usize| {
        (0..depth).fold(format!("f.value:k{key}"), |inner, _| {
            format!("PARSE_JSON(TO_VARCHAR({inner}))")
        })
    };
    let projections: Vec<String> = (0..columns)
        .map(|key| {
            format!(
                "CAST(COALESCE(TO_VARCHAR({}), 'none') AS VARCHAR(16777216)) AS c{key}",
                written(key)
            )
        })
        .collect();
    format!(
        "SELECT {}, TRY_TO_DATE(f.value:d::STRING) AS d FROM events AS e, \
         LATERAL FLATTEN(input => e.payload, outer => TRUE) AS f \
         WHERE f.value IS NULL OR f.value:k0::STRING = 'a'",
        projections.join(", ")
    )
}

/// The category and reason refusing `sql` under `budget`, or `None` when it converts.
pub(crate) fn budget_refusal(
    sql: &str,
    budget: ConversionBudget,
) -> Option<(RefusalCategory, String)> {
    let policy =
        load_policy(&repository_root().join(EVIDENCE_FILE)).expect("repository policy loads");
    let mut options = conversion_options(&policy, false);
    options.budget = budget;
    let analysis = analyze(sql, &builtin_catalogue(), (&shop_schema(), &options));
    analysis
        .refusals
        .first()
        .map(|refusal| (refusal.category, refusal.reason.clone()))
}

/// Each refusal of `sql`, with `declared` not expressible and `budget`: category, text and place.
pub(crate) fn refusal_places<'s>(
    sql: &'s str,
    (declared, budget): (Option<&'static str>, Option<ConversionBudget>),
) -> Vec<(RefusalCategory, &'s str, [usize; 2])> {
    let policy =
        load_policy(&repository_root().join(EVIDENCE_FILE)).expect("repository policy loads");
    let mut options = conversion_options(&policy, false);
    options.budget = budget.unwrap_or(options.budget);
    let catalogue = RuleCatalogue {
        not_expressible: declared
            .map(|construct| NotExpressibleDeclaration {
                construct,
                reason: "declared for the test",
            })
            .into_iter()
            .collect(),
    };
    let analysis = analyze(sql, &catalogue, (&shop_schema(), &options));
    analysis
        .refusals
        .iter()
        .map(|refusal| placed(sql, refusal))
        .collect()
}

/// Each refusal of a NUMBER scalar function's `body`, placed in the body as `refusal_places` does.
pub(crate) fn function_refusal_places(body: &str) -> Vec<(RefusalCategory, &str, [usize; 2])> {
    let amount = SnowflakeType::Number {
        precision: 10,
        scale: 2,
    };
    let spec = FunctionSpec {
        language: FunctionLanguage::Sql,
        arguments: vec![ColumnSpec::new("AMOUNT", amount)],
        returns: FunctionReturns::Scalar(amount),
        traits: FunctionTraits::default(),
    };
    let refusals = analyze_function(
        (body, &spec),
        &builtin_catalogue(),
        (&shop_schema(), &ConversionOptions::default()),
    )
    .err()
    .unwrap_or_default();
    refusals
        .iter()
        .map(|refusal| placed(body, refusal))
        .collect()
}

/// A refusal's category, the text of `source` at its location, and its line and column.
fn placed<'s>(source: &'s str, refusal: &Refusal) -> (RefusalCategory, &'s str, [usize; 2]) {
    let location = refusal.location.unwrap_or(SourceLocation {
        start: 0,
        end: 0,
        line: 0,
        column: 0,
    });
    let byte = |offset: usize| {
        source
            .char_indices()
            .nth(offset)
            .map_or(source.len(), |(index, _)| index)
    };
    (
        refusal.category,
        &source[byte(location.start)..byte(location.end)],
        [location.line, location.column],
    )
}

/// Tables of the shop schema with a few rows, for running converted SQL in DuckDB.
const SHOP_ROWS: &str = "CREATE TABLE \"CUSTOMERS\" (\"CUSTOMER_ID\" DECIMAL(38, 0), \"NOTE\" VARCHAR); \
     INSERT INTO \"CUSTOMERS\" VALUES (1, '1'), (2, '7'); \
     CREATE TABLE \"ORDERS\" (\"CUSTOMER_ID\" DECIMAL(38, 0), \"AMOUNT\" DECIMAL(10, 2)); \
     INSERT INTO \"ORDERS\" VALUES (1, 5.00), (2, 7.50), (2, 2.50); \
     CREATE TABLE \"EVENTS\" (\"PAYLOAD\" JSON); \
     INSERT INTO \"EVENTS\" VALUES ('{\"k\": \"a\"}'), ('{\"k\": \"b\"}')";

/// `sql` converted over the shop schema under the repository policy, or its refusals' reasons.
pub(crate) fn shop_conversion(sql: &str) -> Result<Converted, Vec<String>> {
    let policy =
        load_policy(&repository_root().join(EVIDENCE_FILE)).expect("repository policy loads");
    let analysis = analyze(
        sql,
        &builtin_catalogue(),
        (&shop_schema(), &conversion_options(&policy, false)),
    );
    let reasons: Vec<String> = analysis
        .refusals
        .iter()
        .map(|refusal| refusal.reason.clone())
        .collect();
    let single = reasons.is_empty() && analysis.conversions.len() == 1;
    analysis
        .conversions
        .into_iter()
        .next()
        .filter(|_| single)
        .ok_or(reasons)
}

/// The steps whose sites the conversion of `sql` over `events`, its VARIANT column `payload` held as `holding`, places, or why it refuses.
pub(crate) fn placed_steps(sql: &str, holding: Holding) -> Result<Vec<String>, Vec<String>> {
    let policy =
        load_policy(&repository_root().join(EVIDENCE_FILE)).expect("repository policy loads");
    let mut payload = ColumnSpec::new("PAYLOAD", SnowflakeType::SemiStructured);
    payload.holding = holding;
    let mut schema = Schema::default();
    schema.relations.insert("EVENTS".to_owned(), vec![payload]);
    let analysis = analyze(
        sql,
        &builtin_catalogue(),
        (&schema, &conversion_options(&policy, false)),
    );
    let refused: Vec<String> = analysis
        .refusals
        .iter()
        .map(|refusal| refusal.reason.clone())
        .collect();
    let steps: Vec<String> = analysis
        .conversions
        .iter()
        .flat_map(|converted| converted.step_sites.iter().map(|site| site.step.clone()))
        .collect();
    refused.is_empty().then_some(steps).ok_or(refused)
}

/// How many rows `sql` returns when converted and run on the shop rows, or why it does not.
pub(crate) fn shop_row_count(sql: &str) -> Result<usize, Vec<String>> {
    let converted = shop_conversion(sql)?;
    let connection = helped_connection(&converted.sql);
    connection
        .execute_batch(SHOP_ROWS)
        .expect("the shop tables are created");
    connection
        .query_row(
            &format!("SELECT COUNT(*) FROM ({}) AS t", converted.sql),
            [],
            |row| row.get::<_, usize>(0),
        )
        .map_err(|error| vec![error.to_string()])
}

/// The lines and columns of each raise ID's locations in the conversion of `sql`, sorted.
pub(crate) fn raise_places(sql: &str) -> Result<Vec<Vec<[usize; 2]>>, Vec<String>> {
    let mut raises: Vec<Vec<[usize; 2]>> = shop_conversion(sql)?
        .raises
        .values()
        .map(|locations| places(locations))
        .collect();
    raises.sort();
    Ok(raises)
}

/// Where the error raised running the conversion of `sql` on the shop rows comes from.
pub(crate) fn raised_places(sql: &str) -> Result<Vec<[usize; 2]>, Vec<String>> {
    let converted = shop_conversion(sql)?;
    let connection = helped_connection(&converted.sql);
    connection
        .execute_batch(SHOP_ROWS)
        .expect("the shop tables are created");
    let error = connection
        .execute_batch(&converted.sql)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();
    Ok(places(converted.raise_locations(&error)))
}

fn places(locations: &[SourceLocation]) -> Vec<[usize; 2]> {
    locations
        .iter()
        .map(|location| [location.line, location.column])
        .collect()
}

/// Whether every SQL text converts to the same DuckDB SQL, byte for byte.
pub(crate) fn converts_identically(texts: &[&str]) -> Result<bool, Vec<String>> {
    let converted: Vec<String> = texts
        .iter()
        .map(|sql| shop_conversion(sql).map(|converted| converted.sql))
        .collect::<Result<_, _>>()?;
    Ok(converted.windows(2).all(|pair| pair[0] == pair[1]))
}

/// Every refused construct of `sql` over the shop, collected past each refusal.
pub(crate) fn collected_summary(sql: &str) -> CollectedSummary {
    let collected = collect_all_refusals(
        sql,
        SourceDialect::Snowflake,
        &builtin_catalogue(),
        (&shop_schema(), &ConversionOptions::default()),
    );
    CollectedSummary {
        constructs: collected
            .refusals
            .iter()
            .map(refused_construct)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
        possibly_incomplete: collected.possibly_incomplete,
    }
}

/// Each statement's converted SQL, or `None` where it is refused.
pub(crate) fn converted_sql(statements: &[&str]) -> Vec<Option<String>> {
    statements
        .iter()
        .map(|sql| {
            let analysis = analyze(
                sql,
                &builtin_catalogue(),
                (&shop_schema(), &ConversionOptions::default()),
            );
            let sql: Vec<String> = analysis
                .conversions
                .iter()
                .map(|converted| converted.sql.clone())
                .collect();
            analysis.refusals.is_empty().then(|| sql.join(";\n"))
        })
        .collect()
}

/// The first value `sql` returns as text when converted and run on the shop rows, or why not.
pub(crate) fn shop_first_value(sql: &str) -> Result<String, Vec<String>> {
    let converted = shop_conversion(sql)?;
    let connection = helped_connection(&converted.sql);
    connection
        .execute_batch(SHOP_ROWS)
        .expect("the shop tables are created");
    connection
        .query_row(
            &format!(
                "SELECT CAST(COLUMNS(*) AS VARCHAR) FROM ({}) AS t",
                converted.sql
            ),
            [],
            |row| row.get::<_, String>(0),
        )
        .map_err(|error| vec![error.to_string()])
}

/// `indices`' UNION ALL branches, each selecting the items `item` writes for its index.
pub(crate) fn union_all_selects(
    indices: std::ops::RangeInclusive<usize>,
    item: fn(usize) -> String,
) -> String {
    indices
        .map(|index| format!("SELECT {}", item(index)))
        .collect::<Vec<String>>()
        .join(" UNION ALL ")
}

/// Rows of text cells, sorted.
pub(crate) fn sorted_rows(cells: &[&[&str]]) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = cells
        .iter()
        .map(|row| row.iter().map(|cell| (*cell).to_owned()).collect())
        .collect();
    rows.sort();
    rows
}

/// The result of `sql` converted and run on the shop rows: its column names and DuckDB types, then its rows as text, sorted.
pub(crate) fn shop_result(sql: &str) -> Result<ShopResult, Vec<String>> {
    let converted = shop_conversion(sql)?;
    let connection = helped_connection(&converted.sql);
    connection
        .execute_batch(SHOP_ROWS)
        .expect("the shop tables are created");
    let failed = |error: duckdb::Error| vec![error.to_string()];
    let mut described = connection
        .prepare(&format!("DESCRIBE {}", converted.sql))
        .map_err(failed)?;
    let columns: Vec<String> = described
        .query_map([], |row| {
            Ok(format!(
                "{} {}",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?
            ))
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    let mut statement = connection
        .prepare(&format!(
            "SELECT CAST(COLUMNS(*) AS VARCHAR) FROM ({}) AS t",
            converted.sql
        ))
        .map_err(failed)?;
    let width = columns.len();
    let mut rows: Vec<Vec<String>> = statement
        .query_map([], |row| {
            (0..width)
                .map(|index| {
                    Ok(row
                        .get::<_, Option<String>>(index)?
                        .unwrap_or_else(|| "NULL".to_owned()))
                })
                .collect()
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)?;
    rows.sort();
    Ok((columns, rows))
}

/// The first value, or the expected fragment when a reason contains it, else every reason.
pub(crate) fn shop_first_outcome(
    sql: &str,
    expected: Result<&str, &str>,
) -> Result<String, String> {
    let fragment = expected.err();
    shop_first_value(sql).map_err(|reasons| {
        reasons
            .iter()
            .find(|reason| fragment.is_some_and(|fragment| reason.contains(fragment)))
            .and(fragment)
            .map_or_else(|| reasons.join("; "), str::to_owned)
    })
}

/// How many times the converted `wrapper` writes `ARGUMENT`, to the nearest copy, as it grows.
pub(crate) fn argument_copies(wrapper: &str, short: &str, long: &str) -> usize {
    let length = |argument: &str| {
        shop_conversion(&wrapper.replace("ARGUMENT", argument))
            .map(|converted| converted.sql.len())
            .expect("the wrapper converts")
    };
    let bare = |argument: &str| {
        shop_conversion(&format!("SELECT {argument} AS v"))
            .map(|converted| converted.sql.len())
            .expect("the argument converts")
    };
    let grown = bare(long) - bare(short);
    (length(long) - length(short) + grown / 2) / grown
}

/// The outcome of a statement that converts relying only on `session_timezone_utc` at `constructs`.
pub(crate) fn relying_on_utc_session(constructs: &[&str]) -> DivergenceModeOutcome {
    DivergenceModeOutcome {
        converted: true,
        divergences: vec![(
            "session_timezone_utc".to_owned(),
            constructs
                .iter()
                .map(|construct| (*construct).to_owned())
                .collect(),
        )],
        categories: vec![],
    }
}

/// A corpus's regressions against its recorded outcomes; improvements and rates are printed.
pub(crate) fn everyday_changes(directory: &str, description: &str) -> Vec<String> {
    let (root, corpus) = everyday_corpus(directory);
    let strict = everyday_arguments(&root, true);
    let repository = everyday_arguments(&root, false);
    let fixture = std::fs::read_to_string(root.join(EVERYDAY_FIXTURE)).ok();
    let mut regressions = Vec::new();
    let mut improvements = Vec::new();
    let recorded: Vec<EverydayQuery> = corpus
        .query
        .iter()
        .map(|query| {
            let policies = [
                (STRICT, &strict, &query.expect, &query.result),
                (
                    REPOSITORY,
                    &repository,
                    &query.expect_repository,
                    &query.result_repository,
                ),
            ];
            let [
                (strict_outcome, strict_result),
                (repository_outcome, repository_result),
            ] = policies.map(|(policy, arguments, expected, expected_result)| {
                let (outcome, translated) = everyday_outcome(&query.sql, arguments);
                let result = fixture
                    .as_deref()
                    .zip(translated.as_deref())
                    .map(|(rows, sql)| fixture_result(rows, sql));
                let place = format!("{} under {policy}", query.sql);
                let changed = (outcome != *expected)
                    .then(|| format!("{place}: expected {expected}, got {outcome}"));
                // Only a refusal that now translates improves; a parse or check diagnostic that
                // disappears means SQL Snowflake may reject now converts, so it fails.
                let improved = expected == UNRECORDED
                    || (outcome == TRANSLATED && expected.starts_with(REFUSED));
                improvements.extend(changed.clone().filter(|_| improved));
                regressions.extend(changed.filter(|_| !improved));
                regressions.extend((outcome == *expected && result != *expected_result).then(
                    || {
                        format!(
                            "{place}: the result on the fixture rows was {}, is now {}",
                            expected_result.as_deref().unwrap_or("none"),
                            result.as_deref().unwrap_or("none")
                        )
                    },
                ));
                (outcome, result)
            });
            EverydayQuery {
                expect: strict_outcome,
                result: strict_result,
                expect_repository: repository_outcome,
                result_repository: repository_result,
                ..query.clone()
            }
        })
        .collect();
    let rerecording = std::env::var_os(RERECORD_VARIABLE).is_some();
    rerecording.then(|| rerecord(&root, &recorded));
    eprintln!(
        "{description}: {} refused statements now translate; run `{RERECORD_COMMAND}` to record them:\n{}",
        improvements.len(),
        improvements.join("\n")
    );
    eprintln!("{description}: {}", everyday_translation_rates(directory));
    regressions.into_iter().filter(|_| !rerecording).collect()
}

/// The rates of valid queries, not DDL, recorded as translated: strict, and repository policy.
pub(crate) fn everyday_translation_rates(directory: &str) -> String {
    let (_, corpus) = everyday_corpus(directory);
    let valid: Vec<&EverydayQuery> = corpus
        .query
        .iter()
        .filter(|query| !EVERYDAY_NOT_TRANSLATABLE.contains(&query.category.as_str()))
        .filter(|query| {
            query.snowflake.as_deref().map_or_else(
                || !query.category.starts_with(EVERYDAY_INVALID_PREFIX),
                |verdict| verdict == SNOWFLAKE_COMPILES,
            )
        })
        .collect();
    let strict = valid
        .iter()
        .filter(|query| query.expect == TRANSLATED)
        .count();
    let repository = valid
        .iter()
        .filter(|query| query.expect_repository == TRANSLATED)
        .count();
    format!(
        "{strict} of {} strict, {repository} of {} repository",
        valid.len(),
        valid.len()
    )
}

/// Queries Snowflake rejects that pass SQLBabel's parse and checks, once every receipt matches.
pub(crate) fn everyday_snowflake_rejections_not_caught(directory: &str) -> Vec<String> {
    let (root, corpus) = everyday_corpus(directory);
    let Ok(text) = std::fs::read_to_string(root.join("snowflake-receipts.json")) else {
        return Vec::new();
    };
    let receipts: serde_json::Value = serde_json::from_str(&text).expect("receipts parse");
    // Results are a list, or an object keyed by query id; a receipt without a verdict is skipped.
    let results: Vec<&serde_json::Value> = receipts["results"].as_array().map_or_else(
        || {
            receipts["results"]
                .as_object()
                .into_iter()
                .flat_map(|by_id| by_id.values())
                .collect()
        },
        |list| list.iter().collect(),
    );
    for receipt in results
        .into_iter()
        .filter(|receipt| receipt["compiles"].is_boolean())
    {
        let sql = receipt["sql"]
            .as_str()
            .expect("a receipt names its SQL")
            .trim();
        let verdict = receipt["compiles"]
            .as_bool()
            .filter(|compiles| *compiles)
            .map_or_else(
                || format!("rejects {}", receipt["errno"]),
                |_| SNOWFLAKE_COMPILES.to_owned(),
            );
        let query = corpus.query.iter().find(|query| query.sql.trim() == sql);
        assert_eq!(
            query.and_then(|query| query.snowflake.clone()),
            Some(verdict),
            "{sql}"
        );
    }
    let strict = everyday_arguments(&root, true);
    corpus
        .query
        .iter()
        .filter(|query| {
            query
                .snowflake
                .as_deref()
                .is_some_and(|verdict| verdict != SNOWFLAKE_COMPILES)
        })
        .filter(|query| {
            let (outcome, _) = everyday_outcome(&query.sql, &strict);
            !outcome.starts_with("parse ") && !outcome.starts_with("check ")
        })
        .map(|query| query.sql.clone())
        .collect()
}

/// The everyday corpus directory and its queries.
fn everyday_corpus(directory: &str) -> (std::path::PathBuf, EverydayCorpus) {
    let root = repository_root().join(directory);
    let text = std::fs::read_to_string(root.join(EVERYDAY_QUERIES)).expect("the corpus reads");
    let corpus: EverydayCorpus = toml::from_str(&text).expect("the corpus parses");
    assert!(corpus.query.len() > 300, "{} queries", corpus.query.len());
    (root, corpus)
}

/// Rewrites the corpus file with `queries`' outcomes, keeping its comments.
fn rerecord(root: &std::path::Path, queries: &[EverydayQuery]) {
    let path = root.join(EVERYDAY_QUERIES);
    let text = std::fs::read_to_string(&path).expect("the corpus reads");
    let mut chunks = text.split("[[query]]");
    let header = chunks.next().unwrap_or_default();
    // Comment lines between queries end the previous chunk; keep them before the next query.
    let separators: Vec<String> = chunks
        .map(|chunk| {
            let lines: Vec<&str> = chunk.lines().collect();
            let kept = lines
                .iter()
                .rev()
                .take_while(|line| line.is_empty() || line.starts_with('#'))
                .count();
            lines[lines.len() - kept..]
                .iter()
                .map(|line| format!("{line}\n"))
                .collect()
        })
        .collect();
    let blocks: String = queries
        .iter()
        .enumerate()
        .map(|(index, query)| {
            let optional: String = [
                ("snowflake", &query.snowflake),
                ("result", &query.result),
                ("result_repository", &query.result_repository),
            ]
            .into_iter()
            .filter_map(|(key, value)| value.as_ref().map(|value| format!("{key} = {value:?}\n")))
            .collect();
            let uncertain = query.uncertain.then_some("uncertain = true\n");
            let separator = separators
                .get(index)
                .filter(|separator| !separator.is_empty())
                .cloned()
                .unwrap_or_else(|| "\n".repeat(usize::from(index + 1 < queries.len())));
            format!(
                "[[query]]\ncategory = {:?}\nsql = '''{}'''\nexpect = {:?}\nexpect_repository = {:?}\n{optional}{}{separator}",
                query.category,
                query.sql,
                query.expect,
                query.expect_repository,
                uncertain.unwrap_or_default()
            )
        })
        .collect();
    std::fs::write(path, format!("{header}{blocks}")).expect("the corpus writes");
}

/// `convert`'s arguments: the defaults alone, or with the repository's `sqlbabel.toml`.
fn everyday_arguments(root: &std::path::Path, no_config: bool) -> ConvertArguments {
    ConvertArguments {
        placed_steps: false,
        path: None,
        dialect: crate::cli::models::SourceDialect::Snowflake,
        target: crate::cli::models::TargetDialect::Duckdb,
        schema: None,
        overrides: None,
        verified_overrides: Vec::new(),
        session: Vec::new(),
        bindings: Vec::new(),
        compact: true,
        no_bind_check: false,
        view: false,
        verbose: false,
        output: OutputArguments {
            format: OutputFormat::Json,
            json: false,
        },
        colors: ColorArguments {
            color: clap::ColorChoice::Never,
        },
        conversion: PolicyArguments {
            project: Some(root.to_path_buf()),
            config: Some(repository_root().join(CONFIG_FILE_NAME)),
            no_config,
            strict: false,
            allow_differences: false,
            defer_allowances: false,
            python_runtime: false,
            allow: std::collections::BTreeMap::new(),
            allow_location: None,
            parse: ParseArguments::default(),
        },
    }
}

/// What SQLBabel does with `sql`: its first diagnostic or refusal, with span, or `translated`.
fn everyday_outcome(sql: &str, arguments: &ConvertArguments) -> (String, Option<String>) {
    let diagnostics = check_source(sql, None).expect("the query holds a statement");
    diagnostics.first().map_or_else(
        || converted_outcome(sql, arguments),
        |found| {
            let stage = (found.code == PARSE_FAILURE_CODE).then_some("parse");
            let outcome = format!("{} {}", stage.unwrap_or("check"), found.code);
            (with_span(outcome, found.span.as_ref()), None)
        },
    )
}

/// The conversion's first refusal with its span, or `translated` with the converted SQL.
fn converted_outcome(sql: &str, arguments: &ConvertArguments) -> (String, Option<String>) {
    let report = convert_report(arguments, sql).expect("the query converts or refuses");
    report.refusals.first().map_or_else(
        || (TRANSLATED.to_owned(), Some(report.sql.clone())),
        |refusal| {
            let found = refusal.diagnostic.as_ref();
            let code = found.map_or("", |found| found.code);
            let outcome = format!("refused {code} {}", refusal.construct);
            (
                with_span(outcome, found.and_then(|found| found.span.as_ref())),
                None,
            )
        },
    )
}

/// `outcome` with the characters its diagnostic underlines, when it has a span.
fn with_span(outcome: String, span: Option<&DiagnosticSpan>) -> String {
    span.map_or_else(
        || outcome.clone(),
        |span| format!("{outcome} at {}..{}", span.start, span.end),
    )
}

/// The fixture rows `sql` returns, sorted and hashed, or the Snowflake error it raises.
fn fixture_result(fixture: &str, sql: &str) -> String {
    let connection = helped_connection(sql);
    connection
        .execute_batch(fixture)
        .expect("the fixture loads");
    let query = format!("SELECT COLUMNS(*)::VARCHAR FROM ({sql}) AS result");
    let rows = connection.prepare(&query).and_then(|mut statement| {
        statement
            .query_map([], |row| {
                let width = row.as_ref().column_count();
                (0..width)
                    .map(|index| {
                        row.get::<_, Option<String>>(index)
                            .map(|value| value.unwrap_or_else(|| "NULL".to_owned()))
                    })
                    .collect::<Result<Vec<String>, _>>()
                    .map(|values| values.join("\t"))
            })?
            .collect::<Result<Vec<String>, _>>()
    });
    rows.map_or_else(
        |error| {
            engine_failure(&error.to_string())
                .and_then(|failure| failure.snowflake)
                .map_or_else(
                    || "raises a DuckDB error".to_owned(),
                    |code| format!("raises {}", code.errno),
                )
        },
        |mut rows| {
            rows.sort();
            let digest = Sha256::digest(rows.join("\n").as_bytes());
            let hex: String = digest[..8]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            format!("{} rows {hex}", rows.len())
        },
    )
}

/// The command that rewrites every corpus's recorded outcomes.
pub(crate) const RERECORD_COMMAND: &str = "make corpus-rerecord";

/// Set to rewrite the recorded outcomes instead of comparing with them.
const RERECORD_VARIABLE: &str = "SQLBABEL_RERECORD";

/// Each corpus directory's queries and their recorded outcomes.
const EVERYDAY_QUERIES: &str = "queries.toml";

/// DuckDB SQL creating and filling a corpus's relations, where it has one.
const EVERYDAY_FIXTURE: &str = "fixture.sql";

/// How a recorded refusal's outcome begins.
const REFUSED: &str = "refused ";

/// The outcome the basics generator writes, for `make corpus-rerecord` to fill in.
const UNRECORDED: &str = "unrecorded";

/// The policy each query is converted under: the built-in one.
const STRICT: &str = "strict";

/// The policy each query is converted under: the repository's, in a UTC session.
const REPOSITORY: &str = "repository";

/// The everyday corpus directory, under the repository root.
pub(crate) const EVERYDAY_CORPUS: &str = "corpora/everyday";

/// The generated corpus of basic statements, laid out as the everyday corpus.
pub(crate) const BASICS_CORPUS: &str = "corpora/basics";

/// The dbt-style model corpus directory, laid out as the everyday corpus.
pub(crate) const EVERYDAY_MODELS_CORPUS: &str = "corpora/everyday-models";

/// Corpus categories of statements no rule translates: DDL and DML.
const EVERYDAY_NOT_TRANSLATABLE: [&str; 1] = ["ddl_dml"];

/// The prefix of corpus categories of SQL Snowflake rejects.
const EVERYDAY_INVALID_PREFIX: &str = "invalid";

/// Snowflake's verdict on a query it compiles.
const SNOWFLAKE_COMPILES: &str = "compiles";

/// The outcome of a query that converts.
const TRANSLATED: &str = "translated";

/// The diagnostic code of SQL that does not parse.
const PARSE_FAILURE_CODE: &str = "SBL0001";

/// Why DuckDB did not create `statement` laid out as convert prints it, if it did not.
pub(crate) fn laid_out_creation_failure(
    connection: &duckdb::Connection,
    statement: &str,
) -> Result<(), String> {
    let laid_out = sqlbabel_blocks::layout::main::checked_layout::checked_layout(
        statement,
        sqlbabel_format::FormatDialect::DuckDB,
    )?;
    connection
        .execute_batch(&laid_out)
        .map_err(|error| format!("{laid_out}: {error}"))
}

/// DuckDB's value for `operation` over SQLite `rows` of `(a, b)` converted, or the kind of error it raises.
pub(crate) fn sqlite_arithmetic_value(
    rows: &str,
    operation: &str,
) -> Result<duckdb::types::Value, String> {
    let sql = format!("WITH t(a, b) AS (VALUES {rows}) SELECT {operation} AS r FROM t");
    let converted = sqlbabel_convert::sqlite::analysis::main::analyze::analyze(&sql)
        .unwrap_or_else(|refusal| panic!("{sql} converts: {refusal:?}"));
    duckdb::Connection::open_in_memory()
        .expect("DuckDB opens")
        .query_row(&converted.sql, [], |found| {
            found.get::<_, duckdb::types::Value>(0)
        })
        .map_err(|error| {
            error
                .to_string()
                .split(':')
                .next()
                .unwrap_or_default()
                .to_owned()
        })
}

/// The row a SQLite case file's first case returns replayed on DuckDB, and its columns' SQLite types.
pub(crate) fn bound_replay(case_file: &str) -> ((i64, String, Vec<u8>), Option<Vec<String>>) {
    let policy = load_policy(&repository_root().join("crates/sqlbabel-policy/policy-sqlite.toml"))
        .expect("the policy loads");
    let directory = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(directory.path().join("case.toml"), case_file).expect("the case file writes");
    let cases = load_cases(directory.path(), &policy).expect("the case loads");
    let converter = PipelineConverter::default();
    let Conversion::Converted { sql, setup, .. } = converter.convert(&cases[0]) else {
        panic!("the bound case converts");
    };
    let connection = duckdb::Connection::open_in_memory().expect("DuckDB opens");
    for statement in &setup {
        connection
            .execute_batch(statement)
            .expect("the statement prepares");
    }
    let row = connection
        .query_row(&sql, [], |found| {
            Ok((found.get(0)?, found.get(1)?, found.get(2)?))
        })
        .unwrap_or_else(|error| panic!("{setup:?} {sql}: {error}"));
    (row, converter.source_types(&cases[0]))
}

/// Whether verify lays `sql` out as itself, or `None` when it fails `sql`'s layout.
pub(crate) fn own_layout(sql: &str) -> Option<bool> {
    PipelineConverter::default()
        .laid_out(sql)
        .ok()
        .map(|laid_out| laid_out == sql)
}

/// The function and aggregate call nodes in `statement`, counted in its serialized tree rather than by the tree walk the converter uses.
fn call_nodes(statement: Option<Expression>) -> usize {
    let text: String = statement
        .and_then(|statement| serde_json::to_string(&statement).ok())
        .unwrap_or_default();
    ["\"function\":{", "\"aggregate_function\":{"]
        .iter()
        .map(|key| text.matches(key).count())
        .sum()
}

/// The call nodes of the one SQLite statement `sql` holds, read whole, or none.
pub(crate) fn sqlite_call_nodes(sql: &str) -> usize {
    call_nodes(whole_statement(parse_sqlite(sql)))
}

/// The call nodes of the one Databricks statement `sql` holds, read whole, or none.
pub(crate) fn databricks_call_nodes(sql: &str) -> usize {
    call_nodes(whole_statement(parse_databricks(sql)))
}

/// The calls the converter records as written across one dialect's recorded query cases, and the cases whose count differs from the call nodes `nodes` counts in the case's own query, without the shared input fixture.
pub(crate) fn miscounted_calls(
    (evidence_root, dialect): (&str, &str),
    nodes: fn(&str) -> usize,
) -> (usize, Vec<String>) {
    let root = std::env::var_os(evidence_root)
        .unwrap_or_else(|| panic!("{evidence_root} names the pinned evidence; make sets it"));
    let policy = load_policy(
        &repository_root().join(format!("crates/sqlbabel-policy/policy-{dialect}.toml")),
    )
    .expect("the policy loads");
    let cases = load_cases(
        &std::path::Path::new(&root).join(format!("convert/{dialect}/cases")),
        &policy,
    )
    .expect("the cases load");
    let converter = PipelineConverter::default();
    let counted: Vec<(String, usize, usize)> = cases
        .iter()
        .filter(|case| case.effect.is_none())
        .map(|case| {
            let calls = converter.typed_calls(case).len();
            (case.reference.clone(), calls, nodes(&case.query_sql))
        })
        .collect();
    let recorded: usize = counted.iter().map(|(_, calls, _)| calls).sum();
    let miscounted: Vec<String> = counted
        .into_iter()
        .filter(|(_, calls, nodes)| calls != nodes)
        .map(|(reference, calls, nodes)| {
            format!("{reference}: {calls} recorded, {nodes} call nodes")
        })
        .collect();
    (recorded, miscounted)
}

/// Strict conversion never reads results or executes the translated SQL.
pub(crate) fn strict_changes(test_case: &StrictReplayTestCase) -> Vec<String> {
    let dialect = test_case.dialect;
    let name = dialect.name();
    let root = repository_root();
    let variable = format!("SQLBABEL_EVIDENCE_ROOT_{}", name.to_ascii_uppercase());
    let pinned = std::env::var_os(&variable).unwrap_or_else(|| panic!("make sets {variable}"));
    let policy_path = root
        .join("crates/sqlbabel-policy")
        .join(test_case.policy_file);
    let policy = load_policy(&policy_path).expect("the policy loads");
    let cases = load_cases(
        &std::path::Path::new(&pinned).join(format!("convert/{name}/cases")),
        &policy,
    )
    .expect("the cases load");
    let converter = PipelineConverter {
        duckdb_target: Default::default(),
        options: conversion_options(&policy, true),
        python: Some(root.join(".venv/bin/python")),
    };
    let actual: BTreeMap<String, String> = cases
        .par_iter()
        .map(|case| {
            let codes = (test_case.convert)(case, &converter);
            let outcome = codes
                .first()
                .map_or_else(|| TRANSLATED.to_owned(), |_| codes.join(","));
            (case.reference.clone(), outcome)
        })
        .collect();
    assert_eq!(actual.len(), cases.len(), "unique references in {name}");
    let baseline = root.join(format!("coverage/strict/{name}.json"));
    let candidate = root.join(format!("target/strict-{name}.json"));
    let json = serde_json::to_string_pretty(&actual).expect("outcomes serialize") + "\n";
    std::fs::write(&candidate, &json).expect("write the candidate baseline");
    let expected: BTreeMap<String, String> =
        serde_json::from_slice(&std::fs::read(&baseline).expect("strict baseline exists"))
            .expect("strict baseline parses");
    expected
        .keys()
        .chain(actual.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|key| expected.get(*key) != actual.get(*key))
        .map(|key| format!("{key}: {:?} -> {:?}", expected.get(key), actual.get(key)))
        .take(20)
        .collect()
}

/// Recorded functions, overrides and physical inputs need the replay schema.
pub(crate) fn strict_snowflake(
    case: &LoadedCase,
    converter: &PipelineConverter,
) -> Vec<&'static str> {
    converter.snowflake_case(case).map_or_else(
        |error| {
            let crate::analysis::errors::CasePreparationError::Body(name, refusals) = error else {
                let ([_, ..], crate::analysis::errors::CasePreparationError::Invalid(_)) =
                    (case.setup.as_slice(), &error)
                else {
                    panic!("{}: {error:?}", case.reference);
                };
                return strict_cli(
                    case,
                    crate::cli::models::SourceDialect::Snowflake,
                    crate::cli::models::TargetDialect::Duckdb,
                );
            };
            let function = case
                .functions
                .iter()
                .find(|f| f.name == name)
                .expect("the refused function exists");
            diagnose(&refusals, &function.body)
                .iter()
                .map(|d| d.code)
                .collect()
        },
        |prepared| {
            let analysis = prepared.analysis;
            assert!(
                !analysis.refusals.is_empty() || analysis.conversions.len() == 1,
                "{}: expected one statement",
                case.reference
            );
            diagnose(&analysis.refusals, &case.source_sql)
                .iter()
                .map(|d| d.code)
                .collect()
        },
    )
}

/// Use both the CLI's translation switches and its post-conversion policy check.
pub(crate) fn strict_cli(
    case: &LoadedCase,
    dialect: crate::cli::models::SourceDialect,
    target: crate::cli::models::TargetDialect,
) -> Vec<&'static str> {
    let sql = &case.source_sql;
    let mut arguments = everyday_arguments(&repository_root(), true);
    arguments.conversion.project = None;
    arguments.conversion.config = None;
    arguments.conversion.strict = true;
    arguments.no_bind_check = true;
    arguments.dialect = dialect;
    arguments.target = target;
    arguments.bindings = case
        .bindings
        .iter()
        .map(|b| format!("{}={}", b.marker, b.value))
        .collect();
    let script = case
        .setup
        .iter()
        .chain([sql])
        .map(|s| s.trim_end().trim_end_matches(';'))
        .collect::<Vec<_>>()
        .join(";\n");
    let report = convert_report(&arguments, &script)
        .unwrap_or_else(|error| panic!("{}: {error}", case.reference));
    assert!(
        dialect != crate::cli::models::SourceDialect::Clickhouse || report.divergences.is_empty(),
        "{}: unexpected ClickHouse differences",
        case.reference
    );
    assert_eq!(
        report.converted,
        report.refusals.is_empty(),
        "{}",
        case.reference
    );
    report
        .refusals
        .into_iter()
        .map(|r| r.diagnostic.expect("refusals have codes").code)
        .collect()
}
