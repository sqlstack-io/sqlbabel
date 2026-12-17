use std::path::Path;

use sqlbabel_policy::policy::main::load_policy::load_policy;
use sqlbabel_policy::policy::models::Policy;

use crate::cases::main::load_cases::load_cases;
use crate::cases::main::missing_listed::missing_listed;
use crate::cases::models::LoadedCase;
use crate::pending::_helpers::recorded_statements::pending_effect;
use crate::pending::models::PendingEffect;

pub(crate) const POLICY: &str = r#"
schema_version = 2

[comparator]
column_names = "case_insensitive"
null_order = "nulls_last_on_asc_first_on_desc"
timestamp_tz = "instant"
type_equality = []

[comparator.float_ulps]
float32 = 0
float64 = 0

[session_profiles.utc-v1]
description = "UTC"
duckdb_time_zone = "UTC"

[session_profiles.utc-v1.snowflake]
TIMEZONE = "UTC"

[session_profiles.utc-v2]
description = "UTC, weeks from Monday"
duckdb_time_zone = "UTC"

[session_profiles.utc-v2.snowflake]
TIMEZONE = "UTC"
WEEK_START = 1

[edge_cases.string]
description = "strings"
required = ["null", "empty"]

[edge_cases.translation]
description = "per-form translation cases"
required = ["type-combination"]

[edge_cases.retained]
description = "kept, measuring no form"
required = []
tagless = true
"#;

pub(crate) const CASE_FILE: &str = r#"
category = "string"
construct = "fn:CONCAT"
session_profile = "utc-v1"

[[case]]
id = "concat"
description = "CONCAT with NULL and empty inputs."
columns = [{ name = "a", type = "VARCHAR" }, { name = "b", type = "VARCHAR" }]
rows = [["'gift'", "NULL"], ["''", "'wrap'"]]
expression = "CONCAT(a, b)"
tags = ["null", "empty"]

[[case]]
id = "sorted"
description = "Sorted values."
columns = [{ name = "a", type = "VARCHAR" }]
rows = [["'b'"], ["'a'"]]
query = "SELECT a FROM input ORDER BY a"
order = "ordered"
tags = []
"#;

fn policy(directory: &Path, dialect: &str) -> Policy {
    let path = directory.join("sqlbabel.toml");
    let text: String = format!("source_dialect = \"{dialect}\"\n{POLICY}");
    std::fs::write(&path, text).expect("policy written");
    load_policy(&path).expect("the test policy is valid")
}

pub(crate) fn load_variant(
    directory: &Path,
    replace: &str,
    with: &str,
) -> Result<Vec<LoadedCase>, String> {
    load_in_dialect(directory, (replace, with), "snowflake")
}

pub(crate) fn load_in_dialect(
    directory: &Path,
    (replace, with): (&str, &str),
    dialect: &str,
) -> Result<Vec<LoadedCase>, String> {
    let cases = directory.join("cases");
    std::fs::create_dir_all(cases.join("string")).expect("cases directory");
    std::fs::write(
        cases.join("string").join("concat.toml"),
        CASE_FILE.replacen(replace, with, 1),
    )
    .expect("case file written");
    load_cases(&cases, &policy(directory, dialect)).map_err(|error| error.to_string())
}

pub(crate) fn hashes(replace: &str, with: &str) -> Vec<String> {
    hashes_in("snowflake", (replace, with))
}

/// The case hashes once `replace` becomes `with`, under a policy naming `dialect`.
pub(crate) fn hashes_in(dialect: &str, (replace, with): (&str, &str)) -> Vec<String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    load_in_dialect(directory.path(), (replace, with), dialect)
        .expect("the variant loads")
        .into_iter()
        .map(|case| case.hash)
        .collect()
}

pub(crate) fn observed_problem(
    replace: &str,
    with: &str,
    fragment: Option<&str>,
) -> Option<String> {
    observed_problem_in("snowflake", (replace, with), fragment)
}

/// The load problem containing `fragment`, else the whole message, once `replace` becomes `with` under a policy naming `dialect`.
pub(crate) fn observed_problem_in(
    dialect: &str,
    (replace, with): (&str, &str),
    fragment: Option<&str>,
) -> Option<String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let message = load_in_dialect(directory.path(), (replace, with), dialect).err()?;
    Some(
        fragment
            .filter(|fragment| message.contains(fragment))
            .map_or(message.clone(), str::to_owned),
    )
}

/// What the recorder gets for each effect case once `replace` becomes `with`, under a policy naming `dialect`; else why loading or writing it failed, shortened to `fragment` when it holds it.
pub(crate) fn pending_effects_in(
    dialect: &str,
    (replace, with): (&str, &str),
    fragment: Option<&str>,
) -> Result<Vec<PendingEffect>, String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    load_in_dialect(directory.path(), (replace, with), dialect)
        .and_then(|cases| {
            cases
                .iter()
                .map(|case| pending_effect(case).map_err(|error| error.to_string()))
                .filter_map(Result::transpose)
                .collect()
        })
        .map_err(|message| {
            fragment
                .filter(|fragment| message.contains(fragment))
                .map_or(message.clone(), str::to_owned)
        })
}

/// The source SQL and hash of the case `reference` when its policy names `dialect`.
pub(crate) fn source_sql_of(reference: &str, dialect: &str) -> Option<(String, String)> {
    let directory = tempfile::tempdir().expect("temporary directory");
    load_in_dialect(directory.path(), ("", ""), dialect)
        .expect("the case file loads")
        .into_iter()
        .find(|case| case.reference == reference)
        .map(|case| (case.source_sql, case.hash))
}

/// The ordinal the single-row source `row` of the case `reference` gives its row.
pub(crate) fn row_source_ordinal(
    reference: &str,
    (replace, with): (&str, &str),
    row: usize,
) -> Option<usize> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let case = load_variant(directory.path(), replace, with)
        .expect("the variant loads")
        .into_iter()
        .find(|case| case.reference == reference)?;
    let source = case.row_sources.get(row)?;
    let (_, rest) = source.split_once("SELECT ")?;
    let (ordinal, _) = rest.split_once(" AS ordinal")?;
    ordinal.parse().ok()
}

/// How many single-row sources the case `reference` gets once `replace` becomes `with`.
pub(crate) fn row_source_count(reference: &str, (replace, with): (&str, &str)) -> Option<usize> {
    let directory = tempfile::tempdir().expect("temporary directory");
    load_variant(directory.path(), replace, with)
        .expect("the variant loads")
        .into_iter()
        .find(|case| case.reference == reference)
        .map(|case| case.row_sources.len())
}

/// A divergence the test policy declares, for cases to expect.
const ROW_ORDER_DIVERGENCE: &str = "\n[divergences.row_order]\nconstructs = [\"fn:STRING_AGG\"]\nreplay = \"warn\"\n\
    default = \"allow\"\nreason = \"order\"\nfailure = \"loud\"\nnative_errors = [\"Invalid Input Error: row_order: *\"]\n";

/// The cases once `replace` becomes `with`, under the test policy with a row-order divergence and `listed` appended, or the problem loading the policy or the cases, or a listed case they lack.
pub(crate) fn load_listed(
    directory: &Path,
    (replace, with): (&str, &str),
    listed: &str,
) -> Result<Vec<LoadedCase>, String> {
    let cases = directory.join("cases");
    std::fs::create_dir_all(cases.join("string")).expect("cases directory");
    std::fs::write(
        cases.join("string").join("concat.toml"),
        CASE_FILE.replacen(replace, with, 1),
    )
    .expect("case file written");
    let path = directory.join("sqlbabel.toml");
    std::fs::write(&path, format!("{POLICY}{ROW_ORDER_DIVERGENCE}{listed}"))
        .expect("policy written");
    let policy = load_policy(&path).map_err(|error| error.to_string())?;
    let loaded = load_cases(&cases, &policy).map_err(|error| error.to_string())?;
    let missing = missing_listed(&policy, &loaded);
    missing
        .is_empty()
        .then_some(loaded)
        .ok_or_else(|| missing.join("; "))
}

/// A case file of `category` holding one case `id` with the tag list `tags`, such as `"\"null\""`.
pub(crate) fn translation_file(category: &str, id: &str, tags: &str) -> String {
    format!(
        "category = \"{category}\"\nconstruct = \"fn:CONCAT\"\nsession_profile = \"utc-v1\"\n\n\
         [[case]]\nid = \"{id}\"\ndescription = \"d\"\ncolumns = [{{ name = \"a\", type = \"VARCHAR\" }}]\n\
         rows = [[\"'a'\"]]\nexpression = \"CONCAT(a, a)\"\ntags = [{tags}]\n"
    )
}

/// The load problem containing `fragment`, else the whole message, once each of `files` is written under `cases/translation/` by its name; none when they load.
pub(crate) fn translation_problem(
    files: &[(&str, String)],
    fragment: Option<&str>,
) -> Option<String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let cases = directory.path().join("cases");
    let folder = cases.join("translation");
    std::fs::create_dir_all(&folder).expect("cases directory");
    for (name, text) in files {
        std::fs::write(folder.join(name), text).expect("case file written");
    }
    let message = load_cases(&cases, &policy(directory.path(), "postgres"))
        .err()?
        .to_string();
    Some(
        fragment
            .filter(|fragment| message.contains(fragment))
            .map_or(message.clone(), str::to_owned),
    )
}
