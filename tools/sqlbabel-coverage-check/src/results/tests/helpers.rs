//! Fixtures for the result-matching measure: a catalogue of function forms and statements.

use std::collections::BTreeMap;
use std::path::Path;

use crate::check::tests::helpers::{sha256, verified_tree, write};
use crate::formats::main::content_sha256::content_sha256;
use crate::formats::main::load_coverage::load_coverage;
use crate::results::_helpers::links::function_index;
use crate::results::constants::{
    CALL, CALL_PREFIXES, EFFECT_RESULTS_DIR, FUNCTION_PREFIX, MICROSECOND_RECEIPT_DIRS,
    PROBE_PHASES, STATEMENTS_FORMAT,
};
use crate::results::main::diff_results::diff_results;
use crate::results::main::effect_receipt_problems::effect_receipt_problems;
use crate::results::main::link_signoff_problems::link_signoff_problems;
use crate::results::main::load_results_files::load_results_files;
use crate::results::main::measure_results::measure_results;
use crate::results::main::microsecond_receipt_problems::microsecond_receipt_problems;
use crate::results::main::results_baseline::results_baseline;
use crate::results::models::{
    EffectCitation, RecordedCall, RecordedStatement, ResultState, ResultsBaseline, ResultsDiff,
    ResultsReport, StatementOutcome, StatementsFile,
};

/// Links the plain select to its form and a window over IFF to the TOP form; columns name none.
pub(crate) const LINKS: &str = "[[link]]\nconstructs = [\"node:select\"]\nforms = [\"sf.query.select\"]\n\
    [[link]]\nconstructs = [\"fn:IFF\", \"node:window_function\"]\nforms = [\"sf.query.select.top\"]\n\
    [[no_form]]\nconstructs = [\"node:column\"]\nreason = \"part of other forms\"\n";
/// Lists both link subjects as unsigned, for the fixtures whose commands check other things.
pub(crate) const UNSIGNED_LINKS: &str = "[[unsigned]]\nsubject = \"form-links\"\nreason = \"a fixture\"\n\
    removed_by = \"nothing\"\n[[unsigned]]\nsubject = \"function-links\"\nreason = \"a fixture\"\n\
    removed_by = \"nothing\"\n";
/// The reason of the fixture's one not-translatable group.
const LIST_REASON: &str = "DuckDB has no such thing";

fn call_form(id: &str, grammar: &str) -> String {
    format!(
        "[[form]]\nid = \"{id}\"\nfamily = \"functions\"\nsource = \"doc.select\"\n\
         anchor = \"Syntax\"\nkind = \"call\"\ngrammar = [\"{grammar}\"]\n\
         grammar_sha256 = \"{}\"\nuses = []\nstatus = \"catalogued\"\n",
        sha256(grammar)
    )
}

/// Call shapes the fixture catalogue tells apart: plain, windowed, keyword, named and bare forms.
pub(crate) const SHAPE_FORMS: [(&str, &str); 15] = [
    ("sf.functions.sum", "SUM( <x> )"),
    (
        "sf.functions.sum-over",
        "SUM( <x> ) OVER ( [ PARTITION BY <p> ] )",
    ),
    (
        "sf.functions.regr-syy.x",
        "REGR_SYY(y, x) ( [ PARTITION BY <expr3> ] )",
    ),
    ("sf.functions.extract", "EXTRACT( <part> , <expr> )"),
    ("sf.functions.extract-from", "EXTRACT( <part> FROM <expr> )"),
    (
        "sf.functions.nth-value",
        "NTH_VALUE( <expr> , <n> ) [ FROM { FIRST | LAST } ] OVER ( ORDER BY <o> )",
    ),
    ("sf.functions.current-date", "CURRENT_DATE()"),
    ("sf.functions.current-date.syntax", "CURRENT_DATE"),
    (
        "sf.functions.percentile-cont.by",
        "PERCENTILE_CONT( <p> ) WITHIN GROUP (ORDER BY <o>)",
    ),
    (
        "sf.functions.listagg",
        "LISTAGG( <x> ) [ WITHIN GROUP ( ORDER BY <o> ) ]",
    ),
    (
        "sf.functions.string-agg-order-by",
        "STRING_AGG( <x>, <d> ORDER BY <o> )",
    ),
    (
        "sf.functions.substring-similar",
        "SUBSTRING( <s> SIMILAR <p> ESCAPE <e> )",
    ),
    ("sf.functions.window.rank", "RANK()"),
    ("sf.functions.search", "SEARCH( <x> [ , mode => <m> ] )"),
    ("sf.functions.flatten", "FLATTEN( input => <x> )"),
];

/// Links beside `LINKS`: MATCH_RECOGNIZE, and IFF linked by name only within it, as a row-pattern function is.
pub(crate) const WITHIN_LINKS: &str = "[[link]]\nconstructs = [\"node:match_recognize\"]\nforms = [\"sf.query.select\"]\n\
    [[within]]\nconstructs = [\"node:match_recognize\"]\nforms = [\"sf.functions.iff\"]\n";

/// A verified query tree under `directory/syntax` with COUNT_IF, IFF and the call-shape forms.
pub(crate) fn tree(directory: &Path) -> std::path::PathBuf {
    let root = directory.join("syntax");
    verified_tree(&root);
    write(
        &root,
        "catalogue/functions.toml",
        &[
            call_form("sf.functions.count-if", "COUNT_IF( <condition> )"),
            call_form("sf.functions.iff", "IFF( <condition> , <a> , <b> )"),
        ]
        .into_iter()
        .chain(
            SHAPE_FORMS
                .iter()
                .map(|(id, grammar)| call_form(id, grammar)),
        )
        .collect::<String>(),
    );
    root
}

/// The not-translatable group listing `form`.
pub(crate) fn list(form: &str) -> String {
    format!("[[group]]\nid = \"hosted\"\nreason = \"{LIST_REASON}\"\nforms = [\"{form}\"]\n")
}

/// A reviewer's sign-off of the group `list(form)` writes.
pub(crate) fn list_signoff(form: &str) -> String {
    format!(
        "[[signoff]]\nsubject = \"not-translatable:hosted\"\nsha256 = \"{}\"\nscope = \"full\"\n\
         reviewed_utc = \"2026-11-05T10:00:00Z\"\n",
        sha256(&format!("{LIST_REASON}\n{form}"))
    )
}

/// The not-translatable group listing `form` whose reason says DuckDB lacks each function in `absent`.
pub(crate) fn absent_list(form: &str, absent: &[&str]) -> String {
    let names: Vec<String> = absent.iter().map(|name| format!("\"{name}\"")).collect();
    format!("{}duckdb_absent = [{}]\n", list(form), names.join(", "))
}

/// A reviewer's sign-off of the group `absent_list(form, absent)` writes.
pub(crate) fn absent_list_signoff(form: &str, absent: &[&str]) -> String {
    let names: String = absent
        .iter()
        .map(|name| format!("\nduckdb_absent:{name}"))
        .collect();
    format!(
        "[[signoff]]\nsubject = \"not-translatable:hosted\"\nsha256 = \"{}\"\nscope = \"full\"\n\
         reviewed_utc = \"2026-11-05T10:00:00Z\"\n",
        sha256(&format!("{LIST_REASON}\n{form}{names}"))
    )
}

/// The statement under COUNT_IF's form that matches Snowflake, cited by no obligation.
pub(crate) const MATCHING: &str = "translation/functions/count-if.toml#t009";

/// The reason of the fixture's one corrected form.
const CORRECTED_REASON: &str = "its statements took the other overload";

/// A `corrected-forms.toml` correcting `form` from matching to refused.
pub(crate) fn corrected(form: &str) -> String {
    format!(
        "[[corrected]]\nform = \"{form}\"\nbase = \"matching\"\nhead = \"refused\"\nreason = \"{CORRECTED_REASON}\"\n"
    )
}

/// A reviewer's sign-off of the entry `corrected(form)` writes.
pub(crate) fn corrected_signoff(form: &str) -> String {
    format!(
        "[[signoff]]\nsubject = \"corrected-form:{form}\"\nsha256 = \"{}\"\nscope = \"full\"\n\
         reviewed_utc = \"2026-12-05T10:00:00Z\"\n",
        sha256(&format!("{form}\nMatching\nRefused\n{CORRECTED_REASON}"))
    )
}

/// The reason of the fixture's retired statements.
const RETIRED_REASON: &str = "its case was regenerated under another key";

/// A `retired-statements.toml` entry retiring `key`.
pub(crate) fn retired(key: &str) -> String {
    format!("[[retired]]\nkey = \"{key}\"\nreason = \"{RETIRED_REASON}\"\n")
}

/// A reviewer's sign-off of the entry `retired(key)` writes.
pub(crate) fn retired_signoff(key: &str) -> String {
    format!(
        "[[signoff]]\nsubject = \"retired-statement:{key}\"\nsha256 = \"{}\"\nscope = \"full\"\n\
         reviewed_utc = \"2026-12-07T10:00:00Z\"\n",
        sha256(&format!("{key}\n{RETIRED_REASON}"))
    )
}

/// One recorded statement using `constructs`, each function a plain call unless they give its shape.
pub(crate) fn statement(
    reference: &str,
    outcome: StatementOutcome,
    constructs: &[&str],
) -> RecordedStatement {
    RecordedStatement {
        reference: reference.to_owned(),
        hash: sha256(reference),
        outcome,
        codes: vec!["SBL0003".to_owned()],
        refused: Vec::new(),
        constructs: with_call_shapes(constructs),
        microsecond_receipt: None,
        effect: None,
        calls: Vec::new(),
        rejection_siblings: Vec::new(),
        setup_constructs: Vec::new(),
        fixture_constructs: Vec::new(),
        column_types: Vec::new(),
        error_sqlstate: None,
        environment_fault: None,
    }
}

/// `constructs` with a plain call key for each function whose call shape they do not give.
fn with_call_shapes(constructs: &[&str]) -> Vec<String> {
    let shaped = |name: &str| {
        constructs.iter().any(|key| {
            CALL_PREFIXES
                .iter()
                .any(|prefix| key.strip_prefix(prefix) == Some(name))
        })
    };
    let plain_calls = constructs
        .iter()
        .filter_map(|key| key.strip_prefix(FUNCTION_PREFIX))
        .filter(|name| !shaped(name))
        .map(|name| format!("{CALL}{name}"));
    constructs
        .iter()
        .map(|key| (*key).to_owned())
        .chain(plain_calls)
        .collect()
}

/// The measure of `statements` over the fixture tree, with the given translation files.
pub(crate) fn measure(
    statements: Vec<RecordedStatement>,
    files: (&str, &str, &str),
) -> Result<ResultsReport, Vec<String>> {
    measure_with(statements, files, &[])
}

/// As `measure`, with each further translation file in `extra` written as its name and text.
pub(crate) fn measure_with(
    statements: Vec<RecordedStatement>,
    (links, not_translatable, review): (&str, &str, &str),
    extra: &[(&str, &str)],
) -> Result<ResultsReport, Vec<String>> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let translation = directory.path().join("translation");
    write(&translation, "form-links.toml", links);
    write(&translation, "not-translatable.toml", not_translatable);
    write(&translation, "reviews/results.toml", review);
    write(&translation, "obligations/functions.toml", "");
    for (name, text) in extra {
        write(&translation, name, text);
    }
    std::fs::create_dir_all(directory.path().join("cases")).expect("cases root");
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let files = load_results_files((&translation, &directory.path().join("cases")), &coverage)?;
    measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements,
        },
    )
}

/// The `LENGTH` forms a typed call tells apart: text and geometry.
pub(crate) const LENGTH_FORMS: [(&str, &str); 2] = [
    ("sf.functions.length", "LENGTH( <text> )"),
    ("sf.functions.length-geometry", "LENGTH( <geometric_type> )"),
];

/// A keyword spelling of LENGTH, linked to both its forms by a `[[link]]` rather than by name.
const LENGTH_SPELLING: &str = "spelling:length_keyword";
/// A LENGTH call's constructs, which link to its forms by name.
pub(crate) const BY_NAME: &[&str] = &["fn:LENGTH", "call:LENGTH"];
/// The keyword spelling's constructs, which reach LENGTH only through its `[[link]]`, not by name.
pub(crate) const SPELLED: &[&str] = &["fn:LENGTH", LENGTH_SPELLING];
/// The `[[link]]` that links the keyword spelling to both LENGTH forms.
const LENGTH_SPELLING_LINK: &str = "[[link]]\nconstructs = [\"fn:LENGTH\", \"spelling:length_keyword\"]\n\
    forms = [\"sf.functions.length\", \"sf.functions.length-geometry\"]\n";

/// The `LENGTH` forms a statement with `outcome`, `constructs` and `calls` links, given `argument_types` as `argument-types.toml`'s text, or the problems loading it.
pub(crate) fn typed_credits(
    (outcome, constructs): (StatementOutcome, &[&str]),
    calls: &[(&str, &[&str])],
    argument_types: &str,
) -> Result<Vec<&'static str>, Vec<String>> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let catalogue = root.join("catalogue/functions.toml");
    let forms: String = LENGTH_FORMS
        .iter()
        .map(|(id, grammar)| call_form(id, grammar))
        .collect();
    let text = std::fs::read_to_string(&catalogue).expect("catalogue");
    std::fs::write(&catalogue, format!("{text}{forms}")).expect("catalogue written");
    let translation = directory.path().join("translation");
    for (name, text) in [
        (
            "form-links.toml",
            format!("{LINKS}{LENGTH_SPELLING_LINK}").as_str(),
        ),
        ("not-translatable.toml", ""),
        ("reviews/results.toml", ""),
        ("obligations/functions.toml", ""),
        ("argument-types.toml", argument_types),
    ] {
        write(&translation, name, text);
    }
    std::fs::create_dir_all(directory.path().join("cases")).expect("cases root");
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let files = load_results_files((&translation, &directory.path().join("cases")), &coverage)?;
    let statement = RecordedStatement {
        calls: calls
            .iter()
            .map(|(name, arguments)| RecordedCall {
                name: (*name).to_owned(),
                arguments: arguments
                    .iter()
                    .map(|family| (*family).to_owned())
                    .collect(),
                parsed: true,
            })
            .collect(),
        constructs: constructs.iter().map(|key| (*key).to_owned()).collect(),
        ..statement("f.toml#c", outcome, &[])
    };
    let report = measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements: vec![statement],
        },
    )?;
    Ok(LENGTH_FORMS
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| credited(&report, id))
        .collect())
}

/// The forms among `forms`, each an id and its grammar, that one matching statement credits by name, its ambiguous calls and its calls no form fits, when it makes `calls`: each a name, an argument count and whether a parser walk recorded it.
pub(crate) fn arity_credits(
    forms: &[(&'static str, &str)],
    calls: &[(&str, usize, bool)],
) -> (Vec<&'static str>, Vec<String>, Vec<String>) {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let catalogue = root.join("catalogue/functions.toml");
    let added: String = forms
        .iter()
        .map(|(id, grammar)| call_form(id, grammar))
        .collect();
    let text = std::fs::read_to_string(&catalogue).expect("catalogue");
    std::fs::write(&catalogue, format!("{text}{added}")).expect("catalogue written");
    let translation = directory.path().join("translation");
    for name in [
        "not-translatable.toml",
        "reviews/results.toml",
        "obligations/functions.toml",
    ] {
        write(&translation, name, "");
    }
    write(&translation, "form-links.toml", LINKS);
    std::fs::create_dir_all(directory.path().join("cases")).expect("cases root");
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let files = load_results_files((&translation, &directory.path().join("cases")), &coverage)
        .expect("files load");
    let constructs: Vec<String> = calls
        .iter()
        .map(|(name, _, _)| format!("{FUNCTION_PREFIX}{name}"))
        .collect();
    let constructs: Vec<&str> = constructs.iter().map(String::as_str).collect();
    let statement = RecordedStatement {
        calls: calls
            .iter()
            .map(|(name, count, parsed)| RecordedCall {
                name: (*name).to_owned(),
                arguments: vec!["untyped".to_owned(); *count],
                parsed: *parsed,
            })
            .collect(),
        ..statement("f.toml#c", StatementOutcome::Matching, &constructs)
    };
    let report = measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements: vec![statement],
        },
    )
    .expect("measured");
    let credited = forms
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| credited(&report, id))
        .collect();
    let ambiguous = report
        .ambiguous_calls
        .get("f.toml#c")
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    let unfitted = report
        .unfitted_calls
        .get("f.toml#c")
        .into_iter()
        .flatten()
        .cloned()
        .collect();
    (credited, ambiguous, unfitted)
}

/// The case file, under the cases root, that names DATEADD's form.
const UNFITTED_FILE: &str = "translation/functions/dateadd.toml";

/// The problems measuring the one statement of the case file naming `form`, whose grammar is `grammar`, makes, when its parsed calls are `calls`, each a name and argument count, it also uses `constructs`, `links` join `LINKS`, and `listed` is `unfitted-cases.toml`.
pub(crate) fn unfitted_problems(
    (form, grammar): (&'static str, &str),
    (calls, constructs, links): (&[(&str, usize)], &[&str], &str),
    listed: &str,
) -> Vec<String> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let catalogue = root.join("catalogue/functions.toml");
    let text = std::fs::read_to_string(&catalogue).expect("catalogue");
    std::fs::write(&catalogue, format!("{text}{}", call_form(form, grammar)))
        .expect("catalogue written");
    let translation = directory.path().join("translation");
    for name in [
        "not-translatable.toml",
        "reviews/results.toml",
        "obligations/functions.toml",
    ] {
        write(&translation, name, "");
    }
    write(&translation, "form-links.toml", &format!("{LINKS}{links}"));
    write(&translation, "unfitted-cases.toml", listed);
    let cases = directory.path().join("cases");
    write(&cases, UNFITTED_FILE, &format!("construct = \"{form}\"\n"));
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let files = load_results_files((&translation, &cases), &coverage).expect("files load");
    let constructs: Vec<String> = calls
        .iter()
        .map(|(name, _)| format!("{FUNCTION_PREFIX}{name}"))
        .chain(constructs.iter().map(|key| (*key).to_owned()))
        .collect();
    let constructs: Vec<&str> = constructs.iter().map(String::as_str).collect();
    let reference = format!("{UNFITTED_FILE}#t1");
    let statement = RecordedStatement {
        calls: calls
            .iter()
            .map(|(name, count)| RecordedCall {
                name: (*name).to_owned(),
                arguments: vec!["untyped".to_owned(); *count],
                parsed: true,
            })
            .collect(),
        ..statement(&reference, StatementOutcome::Matching, &constructs)
    };
    measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements: vec![statement],
        },
    )
    .err()
    .unwrap_or_default()
}

/// Whether a statement links to the form `id` in `report`.
fn credited(report: &ResultsReport, id: &str) -> bool {
    report
        .form_results
        .iter()
        .any(|form| form.id == id && form.statements > 0)
}

/// No translation file text, for a fixture that writes none.
pub(crate) fn nothing(_: &str) -> String {
    String::new()
}

/// A baseline holding one statement's outcome, or none.
pub(crate) fn baseline(outcome: Option<StatementOutcome>) -> ResultsBaseline {
    ResultsBaseline {
        statements: outcome
            .map(|outcome| BTreeMap::from([("f.toml#c".to_owned(), outcome)]))
            .unwrap_or_default(),
        ..ResultsBaseline::default()
    }
}

/// The state and linked statement count of form `id` in `statements`' measure.
pub(crate) fn form_state(
    statements: Vec<RecordedStatement>,
    id: &str,
) -> (ResultState, usize, usize) {
    let report = measure(statements, (LINKS, "", "")).expect("measures");
    let form = report
        .form_results
        .iter()
        .find(|form| form.id == id)
        .expect("form");
    (form.state, form.statements, report.forms.translatable)
}

/// IFF's obligation numbered `number`, citing `case` of IFF's case file.
pub(crate) fn iff_obligation(number: u32, case: &str) -> String {
    format!(
        "[[obligation]]\nid = \"sf.functions.iff.t{number:03}\"\nform = \"sf.functions.iff\"\n\
         kind = \"type_combination\"\ntarget = \"BOOLEAN\"\nnote = \"n\"\ncatches = \"c\"\n\
         reading = \"r\"\ncases = [\"cases/translation/functions/iff.toml#{case}\"]\nrequired = true\n"
    )
}

/// The cited-forms section listing IFF's form, with the column key every IFF case shares.
pub(crate) const CITED_IFF: &str = "[[cited_forms]]\nforms = [\"sf.functions.iff\"]\nreason = \"no key tells it apart\"\nconstructs = [\"node:column\"]\n";

/// The cited case of the COUNT_IF obligations, as a statement reference and as a case path.
pub(crate) const COUNT_IF_CASE: &str = "translation/functions/count-if.toml#t001";

/// One COUNT_IF obligation numbered `number`, with `fields` after its descriptive keys.
pub(crate) fn obligation(number: u32, fields: &str) -> String {
    format!(
        "[[obligation]]\nid = \"sf.functions.count-if.t{number:03}\"\nform = \"sf.functions.count-if\"\n\
         kind = \"type_combination\"\ntarget = \"BOOLEAN\"\nnote = \"n\"\ncatches = \"c\"\n\
         reading = \"r\"\n{fields}\n"
    )
}

/// COUNT_IF and IFF case files under `parent`'s `cases/`, and a COUNT_IF one outside it.
pub(crate) fn count_if_cases(parent: &Path) {
    write(
        parent,
        "outside/count-if.toml",
        "construct = \"sf.functions.count-if\"\n",
    );
    write(
        parent,
        "cases/translation/functions/count-if.toml",
        "construct = \"sf.functions.count-if\"\n",
    );
    write(
        parent,
        "cases/translation/functions/iff.toml",
        "construct = \"sf.functions.iff\"\n",
    );
}

/// The fields of a required obligation citing `reference` under `cases/`.
pub(crate) fn citing(reference: &str) -> String {
    format!("cases = [\"cases/{reference}\"]\nrequired = true")
}

/// The measure of `statements` over the fixture tree, with `obligations` as the functions file.
pub(crate) fn measure_obligations(
    statements: Vec<RecordedStatement>,
    (obligations, retired): (&str, &str),
) -> Result<ResultsReport, Vec<String>> {
    measure_linked(statements, LINKS, (obligations, retired))
}

/// The measure of `statements` over the fixture tree, with `links` as the form links and `obligations` as the functions file.
pub(crate) fn measure_linked(
    statements: Vec<RecordedStatement>,
    links: &str,
    (obligations, retired): (&str, &str),
) -> Result<ResultsReport, Vec<String>> {
    measure_tolerant(statements, (links, obligations, retired), &[])
}

/// As `measure_linked`, with `tolerance` as the constructs the policy lets differ within ULPs.
pub(crate) fn measure_tolerant(
    statements: Vec<RecordedStatement>,
    (links, obligations, retired): (&str, &str, &str),
    tolerance: &[&str],
) -> Result<ResultsReport, Vec<String>> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let translation = directory.path().join("translation");
    write(&translation, "form-links.toml", links);
    write(&translation, "obligations/functions.toml", obligations);
    write(&translation, "retired-obligations.toml", retired);
    count_if_cases(directory.path());
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let mut files = load_results_files((&translation, &directory.path().join("cases")), &coverage)?;
    files.tolerance = tolerance.iter().map(|key| (*key).to_owned()).collect();
    measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements,
        },
    )
}

/// The reason of the fixture's distinct-argument exemption group.
const EXEMPTION_REASON: &str = "its other cases give each argument its own value";

/// The distinct-argument exemption group `repeated` listing COUNT_IF's form.
pub(crate) const EXEMPTION: &str = "[[group]]\nid = \"repeated\"\nreason = \"its other cases give each argument its own value\"\nforms = [\"sf.functions.count-if\"]\n";

/// A reviewer's sign-off of the group `EXEMPTION` writes.
pub(crate) fn exemption_signoff() -> String {
    format!(
        "[[signoff]]\nsubject = \"distinct-arguments:repeated\"\nsha256 = \"{}\"\nscope = \"full\"\n\
         reviewed_utc = \"2026-12-08T10:00:00Z\"\n",
        sha256(&format!("{EXEMPTION_REASON}\nsf.functions.count-if"))
    )
}

/// The measure of a matching COUNT_IF case t001 whose case file holds `rows` over two input columns, under one obligation citing it, with `exemptions` as the exemption file and `review` as the sign-offs.
pub(crate) fn measure_distinct(
    (rows, exemptions, review): (&str, &str, &str),
) -> Result<ResultsReport, Vec<String>> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let translation = directory.path().join("translation");
    write(&translation, "form-links.toml", LINKS);
    write(
        &translation,
        "obligations/functions.toml",
        &obligation(1, &citing(COUNT_IF_CASE)),
    );
    write(
        &translation,
        "distinct-argument-exemptions.toml",
        exemptions,
    );
    write(&translation, "reviews/results.toml", review);
    count_if_cases(directory.path());
    write(
        directory.path(),
        "cases/translation/functions/count-if.toml",
        &format!(
            "construct = \"sf.functions.count-if\"\n\n[[case]]\nid = \"t001\"\n\
             columns = [{{ name = \"x1\" }}, {{ name = \"x2\" }}]\nrows = {rows}\n"
        ),
    );
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let files = load_results_files((&translation, &directory.path().join("cases")), &coverage)?;
    measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements: vec![coded(COUNT_IF_CASE, (StatementOutcome::Matching, &[]))],
        },
    )
}

/// The fixture's raising entry for COUNT_IF, citing its catalogue source.
pub(crate) const RAISING: &str =
    "[[form]]\nid = \"sf.functions.count-if\"\nsource = \"doc.select\"\nquote = \"It raises.\"\n";

/// A reviewer's sign-off of the entry `RAISING` writes.
pub(crate) fn raising_signoff() -> String {
    format!(
        "[[signoff]]\nsubject = \"raising-form:sf.functions.count-if\"\nsha256 = \"{}\"\nscope = \"full\"\n\
         reviewed_utc = \"2026-12-07T10:00:00Z\"\n",
        sha256("sf.functions.count-if\ndoc.select\nIt raises.")
    )
}

/// As `measure_tolerant` over the fixture links, with `raising` as `raising-forms.toml` and `review` as the results sign-offs.
pub(crate) fn measure_raising(
    statements: Vec<RecordedStatement>,
    (obligations, raising, review): (&str, &str, &str),
    tolerance: &[&str],
) -> Result<ResultsReport, Vec<String>> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let translation = directory.path().join("translation");
    write(&translation, "form-links.toml", LINKS);
    write(&translation, "obligations/functions.toml", obligations);
    write(&translation, "raising-forms.toml", raising);
    write(&translation, "reviews/results.toml", review);
    count_if_cases(directory.path());
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let mut files = load_results_files((&translation, &directory.path().join("cases")), &coverage)?;
    files.tolerance = tolerance.iter().map(|key| (*key).to_owned()).collect();
    measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements,
        },
    )
}

/// As `measure_linked`, with `listed` as `unreached-citations.toml`.
pub(crate) fn measure_listed(
    statements: Vec<RecordedStatement>,
    (links, obligations, listed): (&str, &str, &str),
) -> Result<ResultsReport, Vec<String>> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let translation = directory.path().join("translation");
    write(&translation, "form-links.toml", links);
    write(&translation, "obligations/functions.toml", obligations);
    write(&translation, "unreached-citations.toml", listed);
    count_if_cases(directory.path());
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let files = load_results_files((&translation, &directory.path().join("cases")), &coverage)?;
    measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements,
        },
    )
}

/// The statement under COUNT_IF's form whose declared divergence raised.
pub(crate) const DIVERGED: &str = "translation/functions/count-if.toml#t068";
/// The divergence the fixture's declared refusals name.
pub(crate) const DIVERGENCE: &str = "integer_overflow_real";
/// The reason of the fixture's declared-refusal group.
const DECLARED_REASON: &str = "DuckDB raises where SQLite returns a real";

/// The declared-refusal group `overflow` naming `divergence` and listing `statements`.
pub(crate) fn declared(divergence: &str, statements: &[&str]) -> String {
    let listed: Vec<String> = statements
        .iter()
        .map(|reference| format!("\"{reference}\""))
        .collect();
    format!(
        "[[declared]]\nid = \"overflow\"\ndivergence = \"{divergence}\"\nreason = \"{DECLARED_REASON}\"\n\
         statements = [{}]\n",
        listed.join(", ")
    )
}

/// A reviewer's sign-off of the group `declared(divergence, statements)` writes.
pub(crate) fn declared_signoff(divergence: &str, statements: &[&str]) -> String {
    format!(
        "[[signoff]]\nsubject = \"declared-refusal:overflow\"\nsha256 = \"{}\"\nscope = \"full\"\n\
         reviewed_utc = \"2026-11-30T10:00:00Z\"\n",
        sha256(&format!(
            "{divergence}\n{DECLARED_REASON}\n{}",
            statements.join("\n")
        ))
    )
}

/// IFF's cited case, which matches in the scoped fixture.
pub(crate) const IFF_CASE: &str = "translation/functions/iff.toml#t001";

/// The group `declared(DIVERGENCE, [DIVERGED])` writes, scoped to `forms`.
pub(crate) fn scoped_declared(forms: &[&str]) -> String {
    let quoted: Vec<String> = forms.iter().map(|form| format!("\"{form}\"")).collect();
    format!(
        "{}forms = [{}]\n",
        declared(DIVERGENCE, &[DIVERGED]),
        quoted.join(", ")
    )
}

/// A reviewer's sign-off of `scoped_declared(forms)`, its hash spelled out here: the unscoped text, then `form <id>` per form.
pub(crate) fn scoped_signoff(forms: &[&str]) -> String {
    let listed: String = forms.iter().map(|form| format!("\nform {form}")).collect();
    format!(
        "[[signoff]]\nsubject = \"declared-refusal:overflow\"\nsha256 = \"{}\"\nscope = \"full\"\n\
         reviewed_utc = \"2026-12-10T10:00:00Z\"\n",
        sha256(&format!(
            "{DIVERGENCE}\n{DECLARED_REASON}\n{DIVERGED}{listed}"
        ))
    )
}

/// COUNT_IF's and IFF's states when each has a matching cited case and `DIVERGED`, calling both, raised its group's divergence, under `declared` and `review`; or the problems joined by lines.
pub(crate) fn scoped_states(
    declared: &str,
    review: &str,
) -> Result<(ResultState, ResultState), String> {
    let statements = vec![
        statement(COUNT_IF_CASE, StatementOutcome::Matching, &["fn:COUNT_IF"]),
        statement(IFF_CASE, StatementOutcome::Matching, &["fn:IFF"]),
        RecordedStatement {
            codes: vec![format!("divergence:{DIVERGENCE}")],
            ..statement(
                DIVERGED,
                StatementOutcome::DeclaredDivergence,
                &["fn:COUNT_IF", "fn:IFF"],
            )
        },
    ];
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let translation = directory.path().join("translation");
    write(&translation, "form-links.toml", LINKS);
    write(
        &translation,
        "obligations/functions.toml",
        &format!(
            "{}{}",
            obligation(1, &citing(COUNT_IF_CASE)),
            iff_obligation(1, "t001")
        ),
    );
    write(&translation, "declared-refusals.toml", declared);
    write(&translation, "reviews/results.toml", review);
    count_if_cases(directory.path());
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let report = load_results_files((&translation, &directory.path().join("cases")), &coverage)
        .and_then(|files| {
            measure_results(
                &coverage,
                &files,
                &StatementsFile {
                    format: STATEMENTS_FORMAT.to_owned(),
                    statements,
                },
            )
        })
        .map_err(|problems| problems.join("\n"))?;
    let state = |id: &str| {
        report
            .form_results
            .iter()
            .find(|form| form.id == id)
            .map(|form| form.state)
            .expect("the form is measured")
    };
    Ok((state("sf.functions.count-if"), state("sf.functions.iff")))
}

/// The reason of the fixture's declared convert-refusal group.
const CONVERT_REFUSAL_REASON: &str = "no exact DuckDB form reads a column at any precision";

/// The declared convert-refusal group `refusing`, refusing `code` on `construct`, citing `receipts` and listing `statements`.
pub(crate) fn convert_refused(
    (code, construct): (&str, &str),
    receipts: &[&str],
    statements: &[&str],
) -> String {
    let quoted = |references: &[&str]| {
        references
            .iter()
            .map(|reference| format!("\"{reference}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "[[refused]]\nid = \"refusing\"\nrefusal = \"{code}\"\nconstruct = \"{construct}\"\n\
         reason = \"{CONVERT_REFUSAL_REASON}\"\nreceipts = [{}]\nstatements = [{}]\n",
        quoted(receipts),
        quoted(statements)
    )
}

/// A reviewer's sign-off of the group `convert_refused` writes, its hash spelled out here rather than taken from the checker.
pub(crate) fn convert_refused_signoff(
    (code, construct): (&str, &str),
    receipts: &[&str],
    statements: &[&str],
) -> String {
    let receipts: String = receipts
        .iter()
        .map(|receipt| format!("\nreceipt {receipt}"))
        .collect();
    format!(
        "[[signoff]]\nsubject = \"declared-convert-refusal:refusing\"\nsha256 = \"{}\"\n\
         scope = \"full\"\nreviewed_utc = \"2026-12-02T10:00:00Z\"\n",
        sha256(&format!(
            "convert-refusal:{code}\n{construct}\n{CONVERT_REFUSAL_REASON}{receipts}\n{}",
            statements.join("\n")
        ))
    )
}

/// COUNT_IF's state, the matching and matching-with-declared-refusals form counts, and the statements set aside by divergence and by convert-refusal groups, measured with its cited matching case and each of `extra`'s references, outcomes, codes and refused constructs; or the problems joined by lines.
pub(crate) fn convert_refused_state(
    extra: &[(&str, StatementOutcome, &str, &str)],
    files: (&str, &str),
) -> Result<(ResultState, usize, usize, usize, usize), String> {
    let statements: Vec<RecordedStatement> = std::iter::once(statement(
        COUNT_IF_CASE,
        StatementOutcome::Matching,
        &["fn:COUNT_IF"],
    ))
    .chain(
        extra
            .iter()
            .map(|(reference, outcome, code, construct)| RecordedStatement {
                codes: vec![(*code).to_owned()],
                refused: vec![(*construct).to_owned()],
                ..statement(reference, *outcome, &["fn:COUNT_IF"])
            }),
    )
    .collect();
    let report = measure_declared(statements, files).map_err(|problems| problems.join("\n"))?;
    let form = report
        .form_results
        .iter()
        .find(|form| form.id == "sf.functions.count-if")
        .expect("COUNT_IF's form is measured");
    Ok((
        form.state,
        report.forms.matching,
        report.forms.matching_with_declared_refusals,
        report.declared_refusals.len(),
        report.declared_convert_refusals.len(),
    ))
}

/// COUNT_IF's cited matching case, then each of `extra`'s references, outcomes and codes.
fn declared_statements(extra: &[(&str, StatementOutcome, Vec<String>)]) -> Vec<RecordedStatement> {
    std::iter::once(statement(
        COUNT_IF_CASE,
        StatementOutcome::Matching,
        &["fn:COUNT_IF"],
    ))
    .chain(
        extra
            .iter()
            .map(|(reference, outcome, codes)| RecordedStatement {
                codes: codes.clone(),
                ..statement(reference, *outcome, &["fn:COUNT_IF"])
            }),
    )
    .collect()
}

/// COUNT_IF's state and the matching and matching-with-declared-refusals form counts, measured with its cited matching case and each of `extra`'s references, outcomes and codes, or the problems joined by lines.
pub(crate) fn declared_state(
    extra: &[(&str, StatementOutcome, Vec<String>)],
    files: (&str, &str),
) -> Result<(ResultState, usize, usize), String> {
    let report = measure_declared(declared_statements(extra), files)
        .map_err(|problems| problems.join("\n"))?;
    let form = report
        .form_results
        .iter()
        .find(|form| form.id == "sf.functions.count-if")
        .expect("COUNT_IF's form is measured");
    Ok((
        form.state,
        report.forms.matching,
        report.forms.matching_with_declared_refusals,
    ))
}

/// The diff of a measure where `DIVERGED` has `base`'s outcome, or is absent, against one where it has `head`'s outcome and codes under the given declared refusals and sign-offs, or the problems joined by lines.
pub(crate) fn declared_diff(
    base: Option<StatementOutcome>,
    head: (StatementOutcome, Vec<String>),
    files: (&str, &str),
) -> Result<ResultsDiff, String> {
    let measured = |extra: &[(&str, StatementOutcome, Vec<String>)], files: (&str, &str)| {
        measure_declared(declared_statements(extra), files)
            .map(|report| results_baseline(&report))
            .map_err(|problems| problems.join("\n"))
    };
    let base_statements: Vec<(&str, StatementOutcome, Vec<String>)> = base
        .map(|outcome| (DIVERGED, outcome, Vec::new()))
        .into_iter()
        .collect();
    let base = measured(&base_statements, ("", ""))?;
    let head = measured(&[(DIVERGED, head.0, head.1)], files)?;
    Ok(diff_results(&base, &head, &BTreeMap::new()))
}

/// Whether a form going from `base` to `head` regresses, and how many changes the diff reports in all.
pub(crate) fn form_state_diff(base: ResultState, head: ResultState) -> (bool, usize) {
    let forms = |state: ResultState| ResultsBaseline {
        forms: [("sf.functions.count-if".to_owned(), state)].into(),
        ..ResultsBaseline::default()
    };
    let diff = diff_results(&forms(base), &forms(head), &BTreeMap::new());
    (
        !diff.regressions.is_empty(),
        diff.regressions.len() + diff.changes.len(),
    )
}

/// The measure of `statements` with COUNT_IF's one obligation met by its cited case, and the given declared refusals and sign-offs.
pub(crate) fn measure_declared(
    statements: Vec<RecordedStatement>,
    files: (&str, &str),
) -> Result<ResultsReport, Vec<String>> {
    measure_declared_citing(statements, files, &[COUNT_IF_CASE])
}

/// The measure of `statements` with `declared` and `review` as the declared-refusal and review files, and COUNT_IF's one required obligation citing `cited`.
pub(crate) fn measure_declared_citing(
    statements: Vec<RecordedStatement>,
    (declared, review): (&str, &str),
    cited: &[&str],
) -> Result<ResultsReport, Vec<String>> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let translation = directory.path().join("translation");
    write(&translation, "form-links.toml", LINKS);
    let cases: Vec<String> = cited
        .iter()
        .map(|reference| format!("\"cases/{reference}\""))
        .collect();
    write(
        &translation,
        "obligations/functions.toml",
        &obligation(
            1,
            &format!("cases = [{}]\nrequired = true", cases.join(", ")),
        ),
    );
    write(&translation, "declared-refusals.toml", declared);
    write(&translation, "reviews/results.toml", review);
    count_if_cases(directory.path());
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let files = load_results_files((&translation, &directory.path().join("cases")), &coverage)?;
    measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements,
        },
    )
}

/// Copies the files of the folder `name` under `from` to the same folder under `to`.
pub(crate) fn copy_folder(name: &str, from: &Path, to: &Path) {
    std::fs::create_dir_all(to.join(name)).expect("folder");
    for entry in std::fs::read_dir(from.join(name)).expect("folder") {
        let path = entry.expect("entry").path();
        std::fs::copy(&path, to.join(name).join(path.file_name().expect("name"))).expect("copy");
    }
}

/// The problems binding a receipt for `judged` bytes, with each folder's re-recording written as given.
pub(crate) fn receipt_problems(
    judged: &[u8],
    recorded: [Option<&[u8]>; 2],
    repeat_names: Option<&[u8]>,
) -> Vec<String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let hash = "00000000000000000000000000000000000000000000000000000000000000aa";
    let named = [None, repeat_names];
    let written = MICROSECOND_RECEIPT_DIRS.iter().zip(recorded).zip(named);
    for ((folder, bytes), names) in written.filter_map(|((f, b), n)| Some(((f, b?), n))) {
        let folder = directory.path().join(folder);
        std::fs::create_dir_all(&folder).expect("receipt folder");
        std::fs::write(folder.join(format!("{hash}.arrow")), bytes).expect("arrow written");
        let metadata = serde_json::json!({"arrow_sha256": content_sha256(names.unwrap_or(bytes))});
        std::fs::write(folder.join(format!("{hash}.json")), metadata.to_string())
            .expect("metadata written");
    }
    let mut statement = statement("f.toml#t001", StatementOutcome::Matching, &["fn:F"]);
    statement.hash = hash.to_owned();
    statement.microsecond_receipt = Some(content_sha256(judged));
    microsecond_receipt_problems(&[statement], directory.path())
}

/// The case hash of the effect receipt fixture.
const EFFECT_HASH: &str = "00000000000000000000000000000000000000000000000000000000000000ee";

/// The citation of the effect receipt fixture: one statement and one probe.
pub(crate) fn effect_citation() -> EffectCitation {
    EffectCitation {
        statements_sha256: sha256("statements"),
        setup_sha256: sha256("setup"),
        state_sha256: sha256("state"),
        parameters_sha256: sha256("parameters"),
        statements: 1,
        probes: 1,
    }
}

/// The problems binding an effect statement to a fresh receipt changed by `change`, which may also remove files.
pub(crate) fn effect_receipt_problems_after(
    change: fn(&Path, &mut serde_json::Value),
) -> Vec<String> {
    let directory = tempfile::tempdir().expect("temporary directory");
    let results = directory.path().join(EFFECT_RESULTS_DIR);
    std::fs::create_dir_all(&results).expect("results folder");
    let cited = effect_citation();
    let mut probe = serde_json::Map::new();
    for phase in PROBE_PHASES {
        let bytes = format!("{phase} rows");
        std::fs::write(
            results.join(format!("{EFFECT_HASH}.p0.{phase}.arrow")),
            &bytes,
        )
        .expect("probe written");
        probe.insert(
            phase.to_owned(),
            serde_json::json!({"columns": [], "row_count": 1, "arrow_sha256": content_sha256(bytes.as_bytes())}),
        );
    }
    let mut receipt = serde_json::json!({
        "format": 1,
        "case_hash": EFFECT_HASH,
        "statements_sha256": cited.statements_sha256,
        "setup_sha256": cited.setup_sha256,
        "state_sha256": cited.state_sha256,
        "parameters_sha256": cited.parameters_sha256,
        "outcomes": [{"outcome": "done", "affected_rows": 1}],
        "probes": [probe],
    });
    change(&results, &mut receipt);
    Some(receipt)
        .filter(|receipt| !receipt.is_null())
        .map(|receipt| {
            std::fs::write(
                results.join(format!("{EFFECT_HASH}.effect.json")),
                receipt.to_string(),
            )
        })
        .transpose()
        .expect("receipt written");
    let mut statement = statement("f.toml#e001", StatementOutcome::Matching, &["node:insert"]);
    statement.hash = EFFECT_HASH.to_owned();
    statement.effect = Some(cited);
    effect_receipt_problems(&[statement], directory.path())
}

/// Leaves the fresh receipt as it is.
pub(crate) fn receipt_kept(_: &Path, _: &mut serde_json::Value) {}

/// Marks the receipt as from executing the case, as an engine referee writes it.
pub(crate) fn receipt_executed(_: &Path, receipt: &mut serde_json::Value) {
    receipt["evidence"] = serde_json::json!("executed");
}

/// Marks the receipt as from a dry run of a statement held from execution.
pub(crate) fn receipt_dry_run_held(_: &Path, receipt: &mut serde_json::Value) {
    receipt["evidence"] = serde_json::json!("dry_run_held");
}

/// Writes no receipt: the case was never recorded.
pub(crate) fn receipt_removed(_: &Path, receipt: &mut serde_json::Value) {
    *receipt = serde_json::Value::Null;
}

pub(crate) fn statements_restated(_: &Path, receipt: &mut serde_json::Value) {
    receipt["statements_sha256"] = serde_json::json!(sha256("other statements"));
}

pub(crate) fn setup_restated(_: &Path, receipt: &mut serde_json::Value) {
    receipt["setup_sha256"] = serde_json::json!(sha256("other setup"));
}

pub(crate) fn parameters_restated(_: &Path, receipt: &mut serde_json::Value) {
    receipt["parameters_sha256"] = serde_json::json!(sha256("other parameters"));
}

pub(crate) fn probes_restated(_: &Path, receipt: &mut serde_json::Value) {
    receipt["state_sha256"] = serde_json::json!(sha256("other state"));
}

pub(crate) fn probe_dropped(_: &Path, receipt: &mut serde_json::Value) {
    receipt["probes"] = serde_json::json!([]);
}

/// Records the rows the statement returned in their own file, as the receipt names them.
pub(crate) fn returned_kept(results: &Path, receipt: &mut serde_json::Value) {
    std::fs::write(
        results.join(format!("{EFFECT_HASH}.s0.arrow")),
        "returned rows",
    )
    .expect("returned rows written");
    receipt["outcomes"][0]["returned"] = serde_json::json!({
        "columns": [], "row_count": 1, "arrow_sha256": content_sha256(b"returned rows")
    });
}

/// Names returned rows whose file holds other rows.
pub(crate) fn returned_file_changed(results: &Path, receipt: &mut serde_json::Value) {
    returned_kept(results, receipt);
    std::fs::write(
        results.join(format!("{EFFECT_HASH}.s0.arrow")),
        "other rows",
    )
    .expect("returned rows rewritten");
}

pub(crate) fn probe_file_changed(results: &Path, _: &mut serde_json::Value) {
    std::fs::write(
        results.join(format!("{EFFECT_HASH}.p0.after.arrow")),
        "other rows",
    )
    .expect("probe rewritten");
}

/// A DML form linked from INSERT, beside the fixture's query forms.
const DML_FORM: &str = "sf.dml.insert";
/// An obligations file declaring an effect obligation of the DML form, which makes it an effect form.
pub(crate) const DML_EFFECT_OBLIGATION: &str = "[[obligation]]\nid = \"sf.dml.insert.t001\"\nform = \"sf.dml.insert\"\n\
     kind = \"effect\"\ntarget = \"no input\"\nnote = \"n\"\ncatches = \"c\"\nreading = \"r\"\n\
     cases = []\nrequired = false\nreason = \"r\"\n";

/// How many statements count for the DML form when its one INSERT statement carries a citation or not.
pub(crate) fn dml_form_statements(effect: bool, obligations: &str) -> usize {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    write(
        &root,
        "catalogue/dml.toml",
        &format!(
            "[[form]]\nid = \"{DML_FORM}\"\nfamily = \"dml\"\nsource = \"doc.select\"\n\
             anchor = \"Syntax\"\nkind = \"statement\"\ngrammar = [\"INSERT INTO <t>\"]\n\
             grammar_sha256 = \"{}\"\nuses = []\nstatus = \"catalogued\"\n",
            sha256("INSERT INTO <t>")
        ),
    );
    let translation = directory.path().join("translation");
    let links =
        format!("{LINKS}[[link]]\nconstructs = [\"node:insert\"]\nforms = [\"{DML_FORM}\"]\n");
    write(&translation, "form-links.toml", &links);
    write(&translation, "not-translatable.toml", "");
    write(&translation, "reviews/results.toml", "");
    write(&translation, "obligations/functions.toml", "");
    write(&translation, "obligations/dml.toml", obligations);
    std::fs::create_dir_all(directory.path().join("cases")).expect("cases root");
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let files = load_results_files((&translation, &directory.path().join("cases")), &coverage)
        .expect("files load");
    let mut inserting = statement("f.toml#e001", StatementOutcome::Matching, &["node:insert"]);
    inserting.effect = effect.then(effect_citation);
    let report = measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements: vec![inserting],
        },
    )
    .expect("measures");
    report
        .form_results
        .iter()
        .find(|form| form.id == DML_FORM)
        .expect("the DML form is measured")
        .statements
}

/// The statement `reference` with `outcome` and the diagnostic `codes` verify gave it.
pub(crate) fn coded(
    reference: &str,
    (outcome, codes): (StatementOutcome, &[&str]),
) -> RecordedStatement {
    RecordedStatement {
        codes: codes.iter().map(|code| (*code).to_owned()).collect(),
        ..statement(reference, outcome, &["fn:COUNT_IF"])
    }
}

/// The matching COUNT_IF case using `constructs`, its setup using `setup`, and one referenced column whose type adds `column_type`.
pub(crate) fn reaching(
    constructs: &[&str],
    setup: &[&str],
    column_type: &[&str],
) -> RecordedStatement {
    RecordedStatement {
        setup_constructs: setup.iter().map(|key| (*key).to_owned()).collect(),
        fixture_constructs: Vec::new(),
        column_types: [column_type]
            .into_iter()
            .filter(|keys| !keys.is_empty())
            .map(|keys| keys.iter().map(|key| (*key).to_owned()).collect())
            .collect(),
        ..statement(COUNT_IF_CASE, StatementOutcome::Matching, constructs)
    }
}

/// The argument types under which a COUNT_IF call of an `INT4` fits no overload.
const COUNT_IF_TYPES: &str = "[[form]]\nid = \"sf.functions.count-if\"\nfirst = [\"BOOLEAN\"]\n";

/// A statement of `reference` with `outcome` calling COUNT_IF on an `INT4`, which fits no overload, recording `sqlstate`.
pub(crate) fn stray_count_if(
    reference: &str,
    outcome: StatementOutcome,
    sqlstate: Option<&str>,
) -> RecordedStatement {
    RecordedStatement {
        calls: vec![RecordedCall {
            name: "COUNT_IF".to_owned(),
            arguments: vec!["INT4".to_owned()],
            parsed: true,
        }],
        error_sqlstate: sqlstate.map(str::to_owned),
        ..statement(reference, outcome, &["node:select", "fn:COUNT_IF"])
    }
}

/// The measure of `statements` with `groups` beside `LINKS`, COUNT_IF's obligation citing its case, and argument types no `INT4` call fits.
pub(crate) fn measure_no_overload(
    statements: Vec<RecordedStatement>,
    (groups, kind): (&str, &str),
) -> Result<ResultsReport, Vec<String>> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let translation = directory.path().join("translation");
    write(&translation, "form-links.toml", &format!("{LINKS}{groups}"));
    write(
        &translation,
        "obligations/functions.toml",
        &obligation(1, &citing(COUNT_IF_CASE)).replace("type_combination", kind),
    );
    write(&translation, "argument-types.toml", COUNT_IF_TYPES);
    count_if_cases(directory.path());
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let files = load_results_files((&translation, &directory.path().join("cases")), &coverage)?;
    measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements,
        },
    )
}

/// The measure of `statements` under `links`, in the fixture catalogue with a GREATEST form for numbers and one for dates.
pub(crate) fn measure_greatest(
    statements: Vec<RecordedStatement>,
    links: &str,
) -> Result<ResultsReport, Vec<String>> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let catalogue = root.join("catalogue/functions.toml");
    let text = std::fs::read_to_string(&catalogue).expect("catalogue");
    let forms = call_form("sf.functions.greatest", "GREATEST( <x> , <y> )")
        + &call_form("sf.functions.greatest-date", "GREATEST( <date> , <date> )");
    std::fs::write(&catalogue, format!("{text}{forms}")).expect("catalogue written");
    let translation = directory.path().join("translation");
    write(&translation, "form-links.toml", links);
    write(&translation, "not-translatable.toml", "");
    write(&translation, "reviews/results.toml", "");
    write(&translation, "obligations/functions.toml", "");
    std::fs::create_dir_all(directory.path().join("cases")).expect("cases root");
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let files = load_results_files((&translation, &directory.path().join("cases")), &coverage)?;
    measure_results(
        &coverage,
        &files,
        &StatementsFile {
            format: STATEMENTS_FORMAT.to_owned(),
            statements,
        },
    )
}

/// A SHA-256 neither link file of the fixture hashes to: the hash of an earlier version.
pub(crate) const STALE_SHA256: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

/// The fixture's link sign-off problems with `review` as `reviews/results.toml` and `unsigned` as `unsigned-signoffs.toml`, or the problems loading them; `{form}` and `{function}` in `review` stand for the two links' current SHA-256s.
pub(crate) fn signoff_problems(review: &str, unsigned: &str) -> Result<Vec<String>, Vec<String>> {
    let directory = tempfile::tempdir().expect("directory");
    let root = tree(directory.path());
    let coverage = load_coverage(&root, None).expect("coverage loads");
    let function = function_index(&coverage, &BTreeMap::new()).sha256;
    let form = content_sha256(LINKS.as_bytes());
    let translation = directory.path().join("translation");
    write(&translation, "form-links.toml", LINKS);
    write(&translation, "not-translatable.toml", "");
    write(&translation, "obligations/functions.toml", "");
    let review = review
        .replace("{form}", &form)
        .replace("{function}", &function);
    write(&translation, "reviews/results.toml", &review);
    write(&translation, "unsigned-signoffs.toml", unsigned);
    std::fs::create_dir_all(directory.path().join("cases")).expect("cases root");
    let files = load_results_files((&translation, &directory.path().join("cases")), &coverage)?;
    Ok(link_signoff_problems(&coverage, &files))
}

/// A reviewer's sign-off of the link subject `subject` at `sha256`.
pub(crate) fn link_signoff(subject: &str, sha256: &str) -> String {
    format!(
        "[[signoff]]\nsubject = \"{subject}\"\nsha256 = \"{sha256}\"\nscope = \"full\"\n\
         reviewed_utc = \"2026-12-05T00:00:00Z\"\n"
    )
}

/// An `unsigned-signoffs.toml` entry for the link subject `subject`.
pub(crate) fn unsigned_entry(subject: &str) -> String {
    format!(
        "[[unsigned]]\nsubject = \"{subject}\"\nreason = \"not reviewed yet\"\n\
         removed_by = \"a review of the links\"\n"
    )
}

/// `values` as owned strings.
pub(crate) fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}
