use std::collections::BTreeSet;
use std::path::Path;

use crate::formats::constants::{COVERAGE_ROOT, FAMILIES};
use crate::formats::main::load_coverage::load_coverage;
use crate::formats::tests::helpers::{
    ACCOUNT_STATE_AT, account_state, dcm_line, line_sha256, published_receipt_line, receipt_line,
    replace, restated_page, superseding_line, valid_tree, write,
};
use crate::formats::tests::test_types::{
    CommittedTestCase, FormatFaultTestCase, LoadTestCase, LoadedCounts,
};

#[test]
fn given_the_committed_tree_when_loading_then_every_family_and_record_loads() {
    let test_cases = [CommittedTestCase {
        description: "the committed catalogue, obligations, cases and imported receipts",
        expected_families: &FAMILIES,
    }];
    for test_case in test_cases {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(COVERAGE_ROOT);
        let evidence = std::env::var_os("SQLBABEL_EVIDENCE_ROOT_SNOWFLAKE")
            .map(|evidence| Path::new(&evidence).join("syntax/snowflake"));
        let coverage = load_coverage(&root, evidence.as_deref())
            .unwrap_or_else(|problems| panic!("{}: {problems:#?}", test_case.description));
        let families =
            |keys: Vec<&String>| -> BTreeSet<String> { keys.into_iter().cloned().collect() };
        let expected: BTreeSet<String> = test_case
            .expected_families
            .iter()
            .map(|family| (*family).to_owned())
            .collect();
        assert_eq!(
            [
                families(coverage.catalogue.keys().collect()),
                families(coverage.obligations.keys().collect()),
                families(coverage.cases.keys().collect()),
            ],
            [expected.clone(), expected.clone(), expected],
            "{}: {:?}",
            test_case.description,
            test_case.expected_families
        );
    }
}

#[test]
fn given_a_valid_tree_when_loading_then_every_record_is_kept() {
    let counts = |receipts: usize| LoadedCounts {
        sources: 2,
        indexes: 1,
        aliases: 2,
        forms: 2,
        definitions: 1,
        obligations: 4,
        cases: 1,
        receipts,
        retired_receipts: 0,
        reviews: 3,
        file_hashes: 2 * FAMILIES.len() + 2,
    };
    let test_cases = [
        LoadTestCase {
            description: "a tree with records of every kind, a prose form and a run report",
            tree: valid_tree,
            expected_counts: counts(1),
        },
        LoadTestCase {
            description: "a DCM receipt whose message had its echoed location redacted loads",
            tree: |root| {
                valid_tree(root);
                let redacted = dcm_line(
                    "Asset reference '<location>' is not declared.",
                    ",\"locations_redacted\":1",
                );
                write(root, "receipts/redacted.jsonl", &format!("{redacted}\n"));
            },
            expected_counts: counts(2),
        },
        LoadTestCase {
            description: "an obligation numbered past 999 loads",
            tree: |root| {
                valid_tree(root);
                replace(
                    root,
                    "obligations/query.toml",
                    "sf.query.select.o002",
                    "sf.query.select.o1002",
                );
            },
            expected_counts: counts(1),
        },
        LoadTestCase {
            description: "a canonical-run receipt keeps only the query id hash and a Z time",
            tree: |root| {
                valid_tree(root);
                let hashed = receipt_line()
                    .replace(
                        "\"query_id\":\"01b2-0000\"",
                        "\"query_id\":null,\"query_id_sha256\":\
                         \"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc\"",
                    )
                    .replace(".048112+00:00", "Z");
                write(root, "receipts/canonical.jsonl", &format!("{hashed}\n"));
            },
            expected_counts: counts(2),
        },
        LoadTestCase {
            description: "a DDL receipt from a run-owned database counts its completed statements",
            tree: |root| {
                valid_tree(root);
                let ddl = receipt_line()
                    .replace(
                        "\"capture_method\":\"execute\"",
                        "\"capture_method\":\"execute_ddl_in_run_database\"",
                    )
                    .replace(
                        "\"phase\":\"accepted\"",
                        "\"phase\":\"accepted\",\"statements_in_request\":3,\
                         \"completed_statements\":2",
                    );
                write(root, "receipts/ddl.jsonl", &format!("{ddl}\n"));
            },
            expected_counts: counts(2),
        },
        LoadTestCase {
            description: "a receipt keeps the error the connector raised after the server ran it",
            tree: |root| {
                valid_tree(root);
                let raised = receipt_line().replace(
                    "\"errno\":null",
                    "\"errno\":253006,\"connector_errno\":253006",
                );
                write(root, "receipts/client.jsonl", &format!("{raised}\n"));
            },
            expected_counts: counts(2),
        },
        LoadTestCase {
            description: "a failed DCM PLAN keeps its inner error's line and position",
            tree: |root| {
                valid_tree(root);
                let dcm = dcm_line(
                    "SQL compilation error:\\nsyntax error line 1 at position 61 unexpected ')'.",
                    ",\"definition_line\":1,\"definition_position\":61",
                );
                write(root, "receipts/dcm.jsonl", &format!("{dcm}\n"));
            },
            expected_counts: counts(2),
        },
        LoadTestCase {
            description: "a failed DCM PLAN whose inner error gives no position has none",
            tree: |root| {
                valid_tree(root);
                let dcm = dcm_line("Object 'T1' does not exist or not authorized.", "");
                write(root, "receipts/dcm.jsonl", &format!("{dcm}\n"));
            },
            expected_counts: counts(2),
        },
        LoadTestCase {
            description: "a restated page on a form's also_sources, and a page review without a tree",
            tree: |root| {
                valid_tree(root);
                restated_page(root);
                replace(
                    root,
                    "reviews/exclusions.toml",
                    "parser_tree = \"0123456789abcdef0123456789abcdef01234567\"\n",
                    "",
                );
            },
            expected_counts: LoadedCounts {
                sources: 3,
                ..counts(1)
            },
        },
        LoadTestCase {
            description: "a folded form, absent from the source, keeps its now restated page",
            tree: |root| {
                valid_tree(root);
                restated_page(root);
                replace(
                    root,
                    "catalogue/query.toml",
                    "source = \"doc.select\"\nanchor = \"DEFINE VIEW\"",
                    "source = \"doc.select-copy\"\nanchor = \"DEFINE VIEW\"",
                );
            },
            expected_counts: LoadedCounts {
                sources: 3,
                ..counts(1)
            },
        },
        LoadTestCase {
            description: "an all-options interaction without target, pair or depths",
            tree: |root| {
                valid_tree(root);
                replace(
                    root,
                    "obligations/query.toml",
                    "kind = \"positive\"",
                    "kind = \"interaction_all_options\"",
                );
            },
            expected_counts: counts(1),
        },
        LoadTestCase {
            description: "a semantic refusal with its reason category and basis",
            tree: |root| {
                valid_tree(root);
                let refused = receipt_line().replace(
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"semantic_error\",\"reason_category\":\"missing_object\",\
                     \"reason_category_basis\":\"errno 2003\"",
                );
                write(root, "receipts/refused.jsonl", &format!("{refused}\n"));
            },
            expected_counts: counts(2),
        },
        LoadTestCase {
            description: "a published /3 receipt without run identifiers",
            tree: |root| {
                valid_tree(root);
                let published = published_receipt_line();
                write(root, "receipts/query.jsonl", &format!("{published}\n"));
            },
            expected_counts: counts(2),
        },
        LoadTestCase {
            description: "a receipt withdrawn by the published withdrawn list",
            tree: |root| {
                valid_tree(root);
                write(
                    root,
                    "withdrawn.jsonl",
                    &format!(
                        "{{\"receipt_sha256\":\"{}\",\"reason\":\"superseded capture\"}}\n",
                        line_sha256(&receipt_line())
                    ),
                );
            },
            expected_counts: LoadedCounts {
                retired_receipts: 1,
                ..counts(0)
            },
        },
        LoadTestCase {
            description: "a receipt superseded by a later one of the same case",
            tree: |root| {
                valid_tree(root);
                let later = superseding_line(&receipt_line());
                write(root, "receipts/later.jsonl", &format!("{later}\n"));
            },
            expected_counts: LoadedCounts {
                retired_receipts: 1,
                ..counts(1)
            },
        },
        LoadTestCase {
            description: "a receipt withdrawn by its run report",
            tree: |root| {
                valid_tree(root);
                write(
                    root,
                    "receipts/first.report.json",
                    &format!(
                        "{{\"withdrawn\":[{{\"receipt_sha256\":\"{}\"}}]}}",
                        line_sha256(&receipt_line())
                    ),
                );
            },
            expected_counts: LoadedCounts {
                retired_receipts: 1,
                ..counts(0)
            },
        },
        LoadTestCase {
            description: "a receipt recording the account parameter its capture ran under",
            tree: |root| {
                valid_tree(root);
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line()
                        .replace(ACCOUNT_STATE_AT, &account_state("set by the capture run")),
                );
            },
            expected_counts: counts(1),
        },
        LoadTestCase {
            description: "a tree without renames or reviews yet",
            tree: |root| {
                valid_tree(root);
                std::fs::remove_file(root.join("aliases.toml")).expect("remove");
                std::fs::remove_dir_all(root.join("reviews")).expect("remove");
            },
            expected_counts: LoadedCounts {
                aliases: 0,
                reviews: 0,
                file_hashes: 2 * FAMILIES.len() + 1,
                ..counts(1)
            },
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("temporary directory");
        (test_case.tree)(directory.path());
        let coverage = load_coverage(directory.path(), None)
            .unwrap_or_else(|problems| panic!("{}: {problems:#?}", test_case.description));
        let counts = LoadedCounts {
            sources: coverage.sources.len(),
            indexes: coverage.indexes.len(),
            aliases: coverage.aliases.len(),
            forms: coverage.catalogue.values().map(Vec::len).sum(),
            definitions: coverage.definitions.values().map(Vec::len).sum(),
            obligations: coverage.obligations.values().map(Vec::len).sum(),
            cases: coverage.cases.values().map(Vec::len).sum(),
            receipts: coverage.receipts.len(),
            retired_receipts: coverage.retired_receipts.len(),
            reviews: coverage.reviews.len(),
            file_hashes: coverage.file_hashes.len(),
        };
        assert_eq!(
            counts, test_case.expected_counts,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_format_fault_when_loading_then_the_problem_is_named() {
    let test_cases = [
        FormatFaultTestCase {
            description: "a mark whose SQL hash is not its case's",
            mutate: |root| {
                write(
                    root,
                    "marks/query.jsonl",
                    "{\"case_id\":\"select-from\",\"sql_sha256\":\"0000000000000000000000000000000000000000000000000000000000000000\",\"obligations\":[\"sf.query.select.o002\"],\"mark\":\"documented\"}\n",
                )
            },
            expected_problem: "mark select-from: matches no case's SQL and obligations",
        },
        FormatFaultTestCase {
            description: "a mark the catalogue does not define",
            mutate: |root| {
                write(
                    root,
                    "marks/query.jsonl",
                    "{\"case_id\":\"select-from\",\"sql_sha256\":\"0000000000000000000000000000000000000000000000000000000000000000\",\"obligations\":[],\"mark\":\"noted\"}\n",
                )
            },
            expected_problem: "mark select-from: unknown mark \"noted\"",
        },
        FormatFaultTestCase {
            description: "a Snowflake case with an engine referee's capture",
            mutate: |root| {
                replace(
                    root,
                    "cases/query.jsonl",
                    "\"capture\":\"execute\"",
                    "\"capture\":\"execute_in_rolled_back_transaction\"",
                )
            },
            expected_problem: "case query.select-17: receipt format /2 roots take exactly",
        },
        FormatFaultTestCase {
            description: "a deleted family catalogue",
            mutate: |root| std::fs::remove_file(root.join("catalogue/dml.toml")).expect("remove"),
            expected_problem: "catalogue/dml.toml: missing",
        },
        FormatFaultTestCase {
            description: "a deleted family case file",
            mutate: |root| {
                std::fs::remove_file(root.join("cases/scripting.jsonl")).expect("remove")
            },
            expected_problem: "cases/scripting.jsonl: missing",
        },
        FormatFaultTestCase {
            description: "a file naming no family",
            mutate: |root| write(root, "catalogue/misc.toml", ""),
            expected_problem: "catalogue/misc.toml: names no family",
        },
        FormatFaultTestCase {
            description: "a stray file among the reviews",
            mutate: |root| write(root, "reviews/notes.md", "notes"),
            expected_problem: "not a .toml file",
        },
        FormatFaultTestCase {
            description: "a missing sources file",
            mutate: |root| std::fs::remove_file(root.join("sources.toml")).expect("remove"),
            expected_problem: "sources.toml:",
        },
        FormatFaultTestCase {
            description: "a missing indexes file",
            mutate: |root| std::fs::remove_file(root.join("indexes.toml")).expect("remove"),
            expected_problem: "indexes.toml:",
        },
        FormatFaultTestCase {
            description: "an in-scope page without a family",
            mutate: |root| replace(root, "sources.toml", "family = \"query\"", "family = \"\""),
            expected_problem: "source doc.select: an out-of-scope page has no family",
        },
        FormatFaultTestCase {
            description: "an out-of-scope page with a family",
            mutate: |root| replace(root, "sources.toml", "family = \"\"", "family = \"query\""),
            expected_problem: "source doc.billing: an out-of-scope page has no family",
        },
        FormatFaultTestCase {
            description: "a source id outside doc.",
            mutate: |root| {
                replace(
                    root,
                    "sources.toml",
                    "id = \"doc.billing\"",
                    "id = \"page.billing\"",
                )
            },
            expected_problem: "source page.billing: not doc.<page-slug>",
        },
        FormatFaultTestCase {
            description: "an unknown source status",
            mutate: |root| {
                replace(
                    root,
                    "sources.toml",
                    "status = \"forms\"",
                    "status = \"partial\"",
                )
            },
            expected_problem: "unknown variant `partial`",
        },
        FormatFaultTestCase {
            description: "an unknown form field",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "anchor = \"Syntax\"",
                    "anchor = \"Syntax\"\nweight = 2",
                )
            },
            expected_problem: "unknown field `weight`",
        },
        FormatFaultTestCase {
            description: "a form id of another family",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "id = \"sf.query.select\"",
                    "id = \"sf.dml.select\"",
                )
            },
            expected_problem: "form sf.dml.select: not sf.query.<page-slug>[.<variant>] of family query",
        },
        FormatFaultTestCase {
            description: "a form whose family field disagrees with its file",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "family = \"query\"",
                    "family = \"dml\"",
                )
            },
            expected_problem: "form sf.query.select: not sf.query.<page-slug>[.<variant>] of family query",
        },
        FormatFaultTestCase {
            description: "a variant that reads as an obligation number",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "sf.query.select.define-view",
                    "sf.query.select.o001",
                )
            },
            expected_problem: "form sf.query.select.o001: not sf.query",
        },
        FormatFaultTestCase {
            description: "a form citing no pinned source",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "source = \"doc.select\"\nanchor = \"Syntax\"",
                    "source = \"doc.insert\"\nanchor = \"Syntax\"",
                )
            },
            expected_problem: "form sf.query.select: unknown source doc.insert",
        },
        FormatFaultTestCase {
            description: "a grammar edited without its hash",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "SELECT TOP <n>",
                    "SELECT TOP (<n>)",
                )
            },
            expected_problem: "form sf.query.select: grammar_sha256 does not match",
        },
        FormatFaultTestCase {
            description: "productions reordered without their hash",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "[\"SELECT [ DISTINCT | ALL ] <expr> [ , ... ]\", \"SELECT TOP <n> <expr>\"]",
                    "[\"SELECT TOP <n> <expr>\", \"SELECT [ DISTINCT | ALL ] <expr> [ , ... ]\"]",
                )
            },
            expected_problem: "form sf.query.select: grammar_sha256 does not match",
        },
        FormatFaultTestCase {
            description: "a prose form with a grammar",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "grammar = []",
                    "grammar = [\"DEFINE VIEW <name>\"]",
                )
            },
            expected_problem: "form sf.query.select.define-view: grammar_sha256 does not match",
        },
        FormatFaultTestCase {
            description: "a statement form with an empty grammar",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "kind = \"prose\"",
                    "kind = \"statement\"",
                )
            },
            expected_problem: "form sf.query.select.define-view: grammar_sha256 does not match",
        },
        FormatFaultTestCase {
            description: "a form using a definition its page lacks",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "uses = [\"expr\"]",
                    "uses = [\"expr\", \"query\"]",
                )
            },
            expected_problem: "form sf.query.select: uses query, which its page does not define",
        },
        FormatFaultTestCase {
            description: "a definition id that is not <source>::<name>",
            mutate: |root| {
                replace(
                    root,
                    "catalogue/query.toml",
                    "doc.select::expr",
                    "doc.select:expr",
                )
            },
            expected_problem: "definition doc.select:expr: not <source>::<name>",
        },
        FormatFaultTestCase {
            description: "obligation number zero",
            mutate: |root| replace(root, "obligations/query.toml", "o001", "o000"),
            expected_problem: "obligation sf.query.select.o000: not sf.query.<form>.o<NNN>",
        },
        FormatFaultTestCase {
            description: "an interaction with one member",
            mutate: |root| replace(root, "obligations/query.toml", "\"DISTINCT\", ", ""),
            expected_problem: "interaction needs a pair of two",
        },
        FormatFaultTestCase {
            description: "a receipt superseding no published receipt",
            mutate: |root| {
                let later = superseding_line("not a published line");
                write(root, "receipts/later.jsonl", &format!("{later}\n"));
            },
            expected_problem: "which is no published receipt of its case",
        },
        FormatFaultTestCase {
            description: "a receipt superseding another case's receipt",
            mutate: |root| {
                let later = superseding_line(&receipt_line()).replace(
                    "\"case_id\":\"query.select-17\"",
                    "\"case_id\":\"query.select-18\"",
                );
                write(root, "receipts/later.jsonl", &format!("{later}\n"));
            },
            expected_problem: "receipt query.select-18: supersedes",
        },
        FormatFaultTestCase {
            description: "a receipt superseded twice",
            mutate: |root| {
                let later = superseding_line(&receipt_line());
                let other = later.replace(
                    "\"phase\":\"semantic_error\"",
                    "\"phase\":\"runtime_error\"",
                );
                write(root, "receipts/later.jsonl", &format!("{later}\n{other}\n"));
            },
            expected_problem: "is superseded 2 times",
        },
        FormatFaultTestCase {
            description: "a stage on a case expected to be rejected",
            mutate: |root| {
                replace(
                    root,
                    "cases/query.jsonl",
                    "\"capture\":\"execute\"",
                    "\"capture\":\"execute\",\"expect\":\"reject\",\"stage\":\"runtime\"",
                )
            },
            expected_problem: "case query.select-17: a stage is only for a case expected to be accepted",
        },
        FormatFaultTestCase {
            description: "a withdrawal naming no published receipt",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.report.json",
                    &format!(
                        "{{\"withdrawn\":[{{\"receipt_sha256\":\"{}\"}}]}}",
                        "c".repeat(64)
                    ),
                )
            },
            expected_problem: "is not published",
        },
        FormatFaultTestCase {
            description: "a withdrawal without its receipt hash",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.report.json",
                    "{\"withdrawn\":[{\"case_id\":\"query.select-17\"}]}",
                )
            },
            expected_problem: "a withdrawn entry has no receipt_sha256",
        },
        FormatFaultTestCase {
            description: "a family review excluding a page",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "form = \"sf.query.select.define-view\"",
                    "source = \"doc.billing\"",
                )
            },
            expected_problem: "review query-2: an exclusion needs exactly one target",
        },
        FormatFaultTestCase {
            description: "an interaction without the anchor of its usage note",
            mutate: |root| {
                replace(
                    root,
                    "obligations/query.toml",
                    "anchor = \"Usage notes\"\n",
                    "",
                )
            },
            expected_problem: "interaction needs the anchor of the usage note",
        },
        FormatFaultTestCase {
            description: "a reason category on an accepted receipt",
            mutate: |root| {
                replace(
                    root,
                    "receipts/first.jsonl",
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"accepted\",\"reason_category\":\"type\",\
                     \"reason_category_basis\":\"errno 1004\"",
                )
            },
            expected_problem: "receipt query.select-17: a reason category needs its basis",
        },
        FormatFaultTestCase {
            description: "a reason category without its basis",
            mutate: |root| {
                replace(
                    root,
                    "receipts/first.jsonl",
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"runtime_error\",\"reason_category\":\"other\"",
                )
            },
            expected_problem: "receipt query.select-17: a reason category needs its basis",
        },
        FormatFaultTestCase {
            description: "an all-options interaction with a target",
            mutate: |root| {
                replace(
                    root,
                    "obligations/query.toml",
                    "kind = \"boundary_above\"",
                    "kind = \"interaction_all_options\"",
                )
            },
            expected_problem: "interaction_all_options takes no target",
        },
        FormatFaultTestCase {
            description: "depths on a kind that takes none",
            mutate: |root| {
                replace(
                    root,
                    "obligations/query.toml",
                    "kind = \"nesting_depth\"",
                    "kind = \"positive\"",
                )
            },
            expected_problem: "no other kind takes either",
        },
        FormatFaultTestCase {
            description: "a boundary obligation without a target",
            mutate: |root| replace(root, "obligations/query.toml", "target = \"TOP <n>\"\n", ""),
            expected_problem: "BoundaryAbove needs a target",
        },
        FormatFaultTestCase {
            description: "an unknown obligation kind",
            mutate: |root| {
                replace(
                    root,
                    "obligations/query.toml",
                    "kind = \"positive\"",
                    "kind = \"weighted\"",
                )
            },
            expected_problem: "unknown variant `weighted`",
        },
        FormatFaultTestCase {
            description: "a review listing no forms",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "verdict = \"approved\"\n",
                    "verdict = \"approved\"\nforms = []\n",
                )
            },
            expected_problem: "review query-1: forms, when present, lists at least one form",
        },
        FormatFaultTestCase {
            description: "a review fingerprinting a form it does not list",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "verdict = \"approved\"\n",
                    "verdict = \"approved\"\nforms = [\"sf.query.select\"]\n\
                     fingerprints = { \"sf.query.select.top\" = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }\n",
                )
            },
            expected_problem: "review query-1: fingerprint of sf.query.select.top is not a SHA-256 of a form it lists",
        },
        FormatFaultTestCase {
            description: "a review fingerprinting only some of the forms it lists",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "verdict = \"approved\"\n",
                    "verdict = \"approved\"\nforms = [\"sf.query.select\", \"sf.query.select.top\"]\n\
                     fingerprints = { \"sf.query.select\" = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }\n",
                )
            },
            expected_problem: "review query-1: fingerprints, when present, give one for every form it lists",
        },
        FormatFaultTestCase {
            description: "a review binding each form's definition and the family's files too",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "verdict = \"approved\"\n",
                    "verdict = \"approved\"\nforms = [\"sf.query.select\"]\n\
                     fingerprints = { \"sf.query.select\" = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }\n\
                     definitions = { \"sf.query.select\" = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }\n",
                )
            },
            expected_problem: "review query-1: a family review binds its catalogue and obligation hashes, or instead each listed form's definition",
        },
        FormatFaultTestCase {
            description: "a review binding a form's definition without its fingerprint",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "verdict = \"approved\"\n",
                    "verdict = \"approved\"\nforms = [\"sf.query.select\"]\n\
                     definitions = { \"sf.query.select\" = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }\n",
                )
            },
            expected_problem: "review query-1: definitions, when present, give one and a fingerprint for every form it lists",
        },
        FormatFaultTestCase {
            description: "a review binding the definition of a form it does not list",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "verdict = \"approved\"\n",
                    "verdict = \"approved\"\nforms = [\"sf.query.select\"]\n\
                     fingerprints = { \"sf.query.select\" = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }\n\
                     definitions = { \"sf.query.select.top\" = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }\n",
                )
            },
            expected_problem: "review query-1: definition of sf.query.select.top is not a SHA-256 of a form it lists",
        },
        FormatFaultTestCase {
            description: "a review listing a form of another family",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "verdict = \"approved\"\n",
                    "verdict = \"approved\"\nforms = [\"sf.dml.insert\"]\n",
                )
            },
            expected_problem: "review query-1: form sf.dml.insert is not of family query",
        },
        FormatFaultTestCase {
            description: "a page review listing forms",
            mutate: |root| {
                replace(
                    root,
                    "reviews/exclusions.toml",
                    "verdict = \"approved\"\n",
                    "verdict = \"approved\"\nforms = [\"sf.query.select\"]\n",
                )
            },
            expected_problem: "review pages-1: forms, when present, lists at least one form",
        },
        FormatFaultTestCase {
            description: "a review id declared twice, in two files",
            mutate: |root| {
                let first = std::fs::read_to_string(root.join("reviews/query.toml")).expect("read");
                write(root, "reviews/again.toml", &first);
            },
            expected_problem: "query-1: declared twice",
        },
        FormatFaultTestCase {
            description: "no limits.toml, so no form's reading can be hashed",
            mutate: |root| std::fs::remove_file(root.join("limits.toml")).expect("remove"),
            expected_problem: "limits.toml: No such file",
        },
        FormatFaultTestCase {
            description: "a form read twice",
            mutate: |root| {
                let limits = std::fs::read_to_string(root.join("limits.toml")).expect("read");
                let reading = &limits[limits.find("[[reading]]").expect("reading")..];
                write(root, "limits.toml", &format!("{limits}{reading}"));
            },
            expected_problem: "reading sf.query.select: listed twice",
        },
        FormatFaultTestCase {
            description: "a source exclusion cannot hide an accepted form",
            mutate: |root| {
                replace(
                    root,
                    "limits.toml",
                    "grammar = [\"SELECT <expr>\"]",
                    "grammar = []\nsource_rejections = [\"query.select-17\"]",
                );
            },
            expected_problem: "sf.query.select: source rejections must cover every case with an observed error",
        },
        FormatFaultTestCase {
            description: "a misspelt table in limits.toml",
            mutate: |root| {
                let limits = std::fs::read_to_string(root.join("limits.toml")).expect("read");
                write(
                    root,
                    "limits.toml",
                    &limits.replace("[[reading]]", "[[readings]]"),
                );
            },
            expected_problem: "unknown field `readings`",
        },
        FormatFaultTestCase {
            description: "an unobservable obligation of another form",
            mutate: |root| {
                write(
                    root,
                    "unobservable/query.toml",
                    "[[unobservable]]\nobligation = \"sf.query.select.o001\"\nform = \"sf.query.select.top\"\nconstruct = \"c\"\nreason = \"603\"\ncases = [{ case_id = \"query.select-17\", sql_sha256 = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }]\nruns = [\"run-1\"]\nprobes = []\n",
                )
            },
            expected_problem: "unobservable sf.query.select.o001: not an obligation of form sf.query.select.top",
        },
        FormatFaultTestCase {
            description: "an unobservable obligation listed twice",
            mutate: |root| {
                write(root, "unobservable/query.toml", &"[[unobservable]]\nobligation = \"sf.query.select.o001\"\nform = \"sf.query.select\"\nconstruct = \"c\"\nreason = \"603\"\ncases = [{ case_id = \"query.select-17\", sql_sha256 = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }]\nruns = [\"run-1\"]\nprobes = []\n".repeat(2))
            },
            expected_problem: "unobservable sf.query.select.o001: listed twice",
        },
        FormatFaultTestCase {
            description: "an unobservable case with a malformed hash",
            mutate: |root| {
                write(
                    root,
                    "unobservable/query.toml",
                    "[[unobservable]]\nobligation = \"sf.query.select.o001\"\nform = \"sf.query.select\"\nconstruct = \"c\"\nreason = \"603\"\ncases = [{ case_id = \"query.select-17\", sql_sha256 = \"abc\" }]\nruns = [\"run-1\"]\nprobes = []\n",
                )
            },
            expected_problem: "unobservable sf.query.select.o001: a sql_sha256 is not a SHA-256",
        },
        FormatFaultTestCase {
            description: "an unobservable entry with an unknown cause",
            mutate: |root| {
                write(
                    root,
                    "unobservable/query.toml",
                    "[[unobservable]]\nobligation = \"sf.query.select.o001\"\nform = \"sf.query.select\"\nconstruct = \"c\"\nreason = \"held\"\ncause = \"held_by_guard\"\ncases = [{ case_id = \"query.select-17\", sql_sha256 = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }]\nruns = []\nprobes = []\n",
                )
            },
            expected_problem: "unknown variant `held_by_guard`",
        },
        FormatFaultTestCase {
            description: "a never-submitted entry that lists a run",
            mutate: |root| {
                write(
                    root,
                    "unobservable/query.toml",
                    "[[unobservable]]\nobligation = \"sf.query.select.o001\"\nform = \"sf.query.select\"\nconstruct = \"c\"\nreason = \"held\"\ncause = \"not_submitted\"\ncases = [{ case_id = \"query.select-17\", sql_sha256 = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }]\nruns = [\"run-1\"]\nprobes = []\n",
                )
            },
            expected_problem: "unobservable sf.query.select.o001: a not_submitted entry has no runs or probes",
        },
        FormatFaultTestCase {
            description: "a 603 entry without runs",
            mutate: |root| {
                write(
                    root,
                    "unobservable/query.toml",
                    "[[unobservable]]\nobligation = \"sf.query.select.o001\"\nform = \"sf.query.select\"\nconstruct = \"c\"\nreason = \"603\"\ncases = [{ case_id = \"query.select-17\", sql_sha256 = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\" }]\nruns = []\nprobes = []\n",
                )
            },
            expected_problem: "unobservable sf.query.select.o001: needs at least one case and one run",
        },
        FormatFaultTestCase {
            description: "an unobservable entry without cases",
            mutate: |root| {
                write(
                    root,
                    "unobservable/query.toml",
                    "[[unobservable]]\nobligation = \"sf.query.select.o001\"\nform = \"sf.query.select\"\nconstruct = \"c\"\nreason = \"603\"\ncases = []\nruns = [\"run-1\"]\nprobes = []\n",
                )
            },
            expected_problem: "unobservable sf.query.select.o001: needs at least one case and one run",
        },
        FormatFaultTestCase {
            description: "a diagnostic of another form",
            mutate: |root| {
                write(
                    root,
                    "unobservable/query.toml",
                    "[[diagnostic]]\nobligation = \"sf.query.select.o001\"\n\
                     form = \"sf.query.select.top\"\nconstruct = \"c\"\nreason = \"603\"\n\
                     captured = []\nruns = [\"run-1\"]\nprobes = []\n",
                )
            },
            expected_problem: "diagnostic sf.query.select.o001: not an obligation of form",
        },
        FormatFaultTestCase {
            description: "an extreme obligation without its note",
            mutate: |root| {
                replace(
                    root,
                    "obligations/query.toml",
                    "kind = \"positive\"",
                    "kind = \"extreme\"",
                )
            },
            expected_problem: "obligation sf.query.select.o001: extreme is required and needs a note",
        },
        FormatFaultTestCase {
            description: "an extreme obligation with a target",
            mutate: |root| {
                replace(
                    root,
                    "obligations/query.toml",
                    "kind = \"positive\"",
                    "kind = \"extreme\"\nnote = \"no documented bound\"\ntarget = \"x\"",
                )
            },
            expected_problem: "takes no target, nor does extreme",
        },
        FormatFaultTestCase {
            description: "a zero-padded spelling of an existing obligation number",
            mutate: |root| {
                replace(
                    root,
                    "obligations/query.toml",
                    "sf.query.select.o002",
                    "sf.query.select.o0001",
                )
            },
            expected_problem: "obligation sf.query.select.o0001: not sf.query.<form>.o<NNN>",
        },
        FormatFaultTestCase {
            description: "a DCM definition file other than the case SQL",
            mutate: |root| {
                let dcm = dcm_line("Object 'T1' does not exist or not authorized.", "").replace(
                    "\"definition_file_sha256\":\"ef83",
                    "\"definition_file_sha256\":\"ff83",
                );
                write(root, "receipts/dcm.jsonl", &format!("{dcm}\n"))
            },
            expected_problem: "receipt query.select-17: the definition file's sha256 must equal",
        },
        FormatFaultTestCase {
            description: "a DCM inner message that does not end the whole message",
            mutate: |root| {
                let dcm = dcm_line("Object 'T1' does not exist or not authorized.", "").replace(
                    "\"inner_message\":\"Object",
                    "\"inner_message\":\"An object",
                );
                write(root, "receipts/dcm.jsonl", &format!("{dcm}\n"))
            },
            expected_problem: "an inner message belongs to a failed PLAN and ends its whole message",
        },
        FormatFaultTestCase {
            description: "a DCM position other than the inner message's",
            mutate: |root| {
                let dcm = dcm_line(
                    "SQL compilation error:\\nsyntax error line 1 at position 61 unexpected ')'.",
                    ",\"definition_line\":1,\"definition_position\":60",
                );
                write(root, "receipts/dcm.jsonl", &format!("{dcm}\n"))
            },
            expected_problem: "definition_line and definition_position must be the line and position",
        },
        FormatFaultTestCase {
            description: "DCM fields on an execute receipt",
            mutate: |root| {
                let execute = receipt_line().replace(
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"accepted\",\"dcm_project\":\"P\"",
                );
                write(root, "receipts/dcm.jsonl", &format!("{execute}\n"))
            },
            expected_problem: "receipt query.select-17: DCM fields on a capture other than",
        },
        FormatFaultTestCase {
            description: "a receipt run without privileges that Snowflake accepted",
            mutate: |root| {
                let probe = receipt_line().replace(
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"accepted\",\"no_effect\":\"probe_role\"",
                );
                write(root, "receipts/dcm.jsonl", &format!("{probe}\n"))
            },
            expected_problem: "a receipt run without privileges is neither a refusal after parsing nor a syntax error",
        },
        FormatFaultTestCase {
            description: "a receipt run without privileges that records an unsupported feature",
            mutate: |root| {
                let probe = receipt_line().replace("\"errno\":null,", "").replace(
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"unsupported_feature\",\"errno\":2,\"no_effect\":\"probe_role\"",
                );
                write(root, "receipts/dcm.jsonl", &format!("{probe}\n"))
            },
            expected_problem: "a receipt run without privileges is neither a refusal after parsing nor a syntax error",
        },
        FormatFaultTestCase {
            description: "a receipt run without privileges that records a runtime error",
            mutate: |root| {
                let probe = receipt_line().replace("\"errno\":null,", "").replace(
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"runtime_error\",\"errno\":100038,\"no_effect\":\"probe_role\"",
                );
                write(root, "receipts/dcm.jsonl", &format!("{probe}\n"))
            },
            expected_problem: "a receipt run without privileges is neither a refusal after parsing nor a syntax error",
        },
        FormatFaultTestCase {
            description: "a receipt run without privileges that records a parser syntax error other than Snowflake's syntax-error class",
            mutate: |root| {
                let probe = receipt_line().replace("\"errno\":null,", "").replace(
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"syntax_error\",\"errno\":1002,\"no_effect\":\"probe_role\"",
                );
                write(root, "receipts/dcm.jsonl", &format!("{probe}\n"))
            },
            expected_problem: "a receipt run without privileges is neither a refusal after parsing nor a syntax error",
        },
        FormatFaultTestCase {
            description: "a receipt run without privileges that records a parse error other than Snowflake's syntax-error class",
            mutate: |root| {
                let probe = receipt_line().replace("\"errno\":null,", "").replace(
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"syntax_error\",\"errno\":921,\"no_effect\":\"probe_role\"",
                );
                write(root, "receipts/dcm.jsonl", &format!("{probe}\n"))
            },
            expected_problem: "a receipt run without privileges is neither a refusal after parsing nor a syntax error",
        },
        FormatFaultTestCase {
            description: "a receipt run without privileges that records a syntax error with no errno",
            mutate: |root| {
                let probe = receipt_line().replace("\"errno\":null,", "").replace(
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"syntax_error\",\"errno\":null,\"no_effect\":\"probe_role\"",
                );
                write(root, "receipts/dcm.jsonl", &format!("{probe}\n"))
            },
            expected_problem: "a receipt run without privileges is neither a refusal after parsing nor a syntax error",
        },
        FormatFaultTestCase {
            description: "a receipt run without privileges that names a setup",
            mutate: |root| {
                let probe = receipt_line().replace(
                    "\"phase\":\"accepted\"",
                    "\"phase\":\"semantic_error\",\"no_effect\":\"probe_role\"",
                );
                write(root, "receipts/dcm.jsonl", &format!("{probe}\n"))
            },
            expected_problem: "a receipt run without privileges names a setup",
        },
        FormatFaultTestCase {
            description: "an obligation id declared twice",
            mutate: |root| replace(root, "obligations/query.toml", "o002", "o001"),
            expected_problem: "sf.query.select.o001: declared twice",
        },
        FormatFaultTestCase {
            description: "case SQL edited without its hash",
            mutate: |root| {
                replace(
                    root,
                    "cases/query.jsonl",
                    "\"sql\":\"SELECT 17\"",
                    "\"sql\":\"SELECT 31\"",
                )
            },
            expected_problem: "case query.select-17: a hash does not match",
        },
        FormatFaultTestCase {
            description: "case setup edited without its hash",
            mutate: |root| replace(root, "cases/query.jsonl", "VALUES (17)", "VALUES (31)"),
            expected_problem: "case query.select-17: a hash does not match",
        },
        FormatFaultTestCase {
            description: "case session edited without its hash",
            mutate: |root| replace(root, "cases/query.jsonl", "false", "true"),
            expected_problem: "case query.select-17: a hash does not match",
        },
        FormatFaultTestCase {
            description: "a case without obligations",
            mutate: |root| replace(root, "cases/query.jsonl", "\"sf.query.select.o001\"", ""),
            expected_problem: "case query.select-17: needs obligation ids of family query",
        },
        FormatFaultTestCase {
            description: "a case citing an obligation of another family",
            mutate: |root| {
                replace(
                    root,
                    "cases/query.jsonl",
                    "sf.query.select.o001",
                    "sf.dml.insert.o001",
                )
            },
            expected_problem: "case query.select-17: needs obligation ids of family query",
        },
        FormatFaultTestCase {
            description: "a case id holding whitespace",
            mutate: |root| {
                replace(
                    root,
                    "cases/query.jsonl",
                    "query.select-17",
                    "query select-17",
                )
            },
            expected_problem: "case query select-17: id is empty, too long or holds whitespace",
        },
        FormatFaultTestCase {
            description: "one case id in two family files",
            mutate: |root| {
                let line = std::fs::read_to_string(root.join("cases/query.jsonl")).expect("read");
                write(
                    root,
                    "cases/dml.jsonl",
                    &line.replace("sf.query.select.o001", "sf.dml.insert.o001"),
                );
            },
            expected_problem: "query.select-17: declared twice",
        },
        FormatFaultTestCase {
            description: "a blank line between cases",
            mutate: |root| {
                let line = std::fs::read_to_string(root.join("cases/query.jsonl")).expect("read");
                write(root, "cases/query.jsonl", &format!("\n{line}"));
            },
            expected_problem: "cases/query.jsonl:1:",
        },
        FormatFaultTestCase {
            description: "an account parameter without its basis",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace(ACCOUNT_STATE_AT, &account_state(" ")),
                )
            },
            expected_problem: "receipt query.select-17: account_state names at least one parameter",
        },
        FormatFaultTestCase {
            description: "an account parameter whose basis holds an address",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace(
                        ACCOUNT_STATE_AT,
                        &account_state("set by someone@example.com"),
                    ),
                )
            },
            expected_problem: "receipt query.select-17: holds an account, host, URL or address",
        },
        FormatFaultTestCase {
            description: "an account parameter with an unknown field",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line()
                        .replace(ACCOUNT_STATE_AT, &account_state("set by the capture run"))
                        .replace("\"value\":\"NONE\"", "\"value\":\"NONE\",\"scope\":\"x\""),
                )
            },
            expected_problem: "unknown field `scope`",
        },
        FormatFaultTestCase {
            description: "a DCM receipt with a redacted location it does not count",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &dcm_line("Asset reference '<location>' is not declared.", ""),
                )
            },
            expected_problem: "receipt query.select-17: locations_redacted must count",
        },
        FormatFaultTestCase {
            description: "a Snowflake execute receipt carrying a redaction count, which only the DCM import makes",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line()
                        .replace("\"outcome\":\"accepted\"", "\"outcome\":\"error\"")
                        .replace(
                            "\"errno\":null,\"sqlstate\":null,\"phase\":\"accepted\"",
                            "\"errno\":1688,\"sqlstate\":\"42704\",\"phase\":\"semantic_error\"",
                        )
                        .replace(
                            "\"packet_sha256\"",
                            "\"message\":\"Asset reference '<location>' is not declared.\",\"locations_redacted\":1,\"packet_sha256\"",
                        ),
                )
            },
            expected_problem: "receipt query.select-17: locations_redacted on a capture other than definition_plan",
        },
        FormatFaultTestCase {
            description: "a DCM redaction count with no placeholder in the message",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &dcm_line(
                        "Asset reference 'a1' is not declared.",
                        ",\"locations_redacted\":1",
                    ),
                )
            },
            expected_problem: "receipt query.select-17: locations_redacted must count",
        },
        FormatFaultTestCase {
            description: "a location echoed without redaction",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &dcm_line(
                        "Asset reference 'asset://a1/' is not declared.",
                        ",\"locations_redacted\":1",
                    ),
                )
            },
            expected_problem: "receipt query.select-17: holds an account, host, URL or address",
        },
        FormatFaultTestCase {
            description: "a receipt holding an address",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace("run-1", "someone@example.com"),
                )
            },
            expected_problem: "receipt query.select-17: holds an account, host, URL or address",
        },
        FormatFaultTestCase {
            description: "a /1 receipt holding a bare @, as an operator would",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace("run-1", "run-1 @> b"),
                )
            },
            expected_problem: "receipt query.select-17: holds an account, host, URL or address",
        },
        FormatFaultTestCase {
            description: "a receipt of another format",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace("receipt/1", "receipt/2"),
                )
            },
            expected_problem: "format sqlquack-syntax-receipt/2 is not sqlquack-syntax-receipt/1",
        },
        FormatFaultTestCase {
            description: "a receipt with an unknown phase",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line()
                        .replace("\"phase\":\"accepted\"", "\"phase\":\"probably_fine\""),
                )
            },
            expected_problem: "unknown variant `probably_fine`",
        },
        FormatFaultTestCase {
            description: "a receipt with an unknown field",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace("\"outcome\"", "\"verdict\":\"ok\",\"outcome\""),
                )
            },
            expected_problem: "unknown field `verdict`",
        },
        FormatFaultTestCase {
            description: "a receipt with an upper-case hash",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace("aaaa", "AAAA"),
                )
            },
            expected_problem: "receipt query.select-17: a hash is not a lower-case SHA-256",
        },
        FormatFaultTestCase {
            description: "a receipt whose session parameters changed after hashing",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace(":30}", ":31}"),
                )
            },
            expected_problem: "receipt query.select-17: session_sha256 does not match its parameters",
        },
        FormatFaultTestCase {
            description: "a receipt with a local time",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace("+00:00", "+01:00"),
                )
            },
            expected_problem: "recorded_at is not RFC 3339 in UTC",
        },
        FormatFaultTestCase {
            description: "a receipt with an empty fraction of a second",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace(".048112", "."),
                )
            },
            expected_problem: "recorded_at is not RFC 3339 in UTC",
        },
        FormatFaultTestCase {
            description: "a receipt time with a multi-byte character where seconds end",
            mutate: |root| {
                write(
                    root,
                    "receipts/first.jsonl",
                    &receipt_line().replace("22:45:26.048112", "22:45:2é.048112"),
                )
            },
            expected_problem: "recorded_at is not RFC 3339 in UTC",
        },
        FormatFaultTestCase {
            description: "a stray file beside the receipts",
            mutate: |root| write(root, "receipts/notes.json", "{}"),
            expected_problem: "receipts/notes.json: not a .jsonl file",
        },
        FormatFaultTestCase {
            description: "a review of an abbreviated tree",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "0123456789abcdef0123456789abcdef01234567",
                    "0123456",
                )
            },
            expected_problem: "review query-1: parser_tree is not a Git tree id",
        },
        FormatFaultTestCase {
            description: "a review accepting an exclusion of another family",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "form = \"sf.query.select.define-view\"",
                    "form = \"sf.dml.insert\"",
                )
            },
            expected_problem: "an exclusion needs exactly one target: a form id of its family",
        },
        FormatFaultTestCase {
            description: "a family review excluding a form without listing it, which would approve the whole family",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "forms = [\"sf.query.select.define-view\"]\n",
                    "",
                )
            },
            expected_problem: "review query-2: a family review that excludes forms lists exactly those forms",
        },
        FormatFaultTestCase {
            description: "a family review excluding a form and listing another",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "forms = [\"sf.query.select.define-view\"]",
                    "forms = [\"sf.query.select.define-view\", \"sf.query.select\"]",
                )
            },
            expected_problem: "review query-2: a family review that excludes forms lists exactly those forms",
        },
        FormatFaultTestCase {
            description: "a review accepting an exclusion without a reason",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "valid only inside project files",
                    " ",
                )
            },
            expected_problem: "review query-2: an exclusion needs a reason",
        },
        FormatFaultTestCase {
            description: "an alias renaming a form to itself",
            mutate: |root| replace(root, "aliases.toml", "sf.query.selects", "sf.query.select"),
            expected_problem: "alias sf.query.select: needs distinct form ids",
        },
        FormatFaultTestCase {
            description: "a split naming one id twice",
            mutate: |root| {
                replace(
                    root,
                    "aliases.toml",
                    "\"sf.functions.dayofweek\"",
                    "\"sf.functions.dayofmonth\"",
                )
            },
            expected_problem: "alias sf.functions.day: needs distinct form ids",
        },
        FormatFaultTestCase {
            description: "an alias into nothing",
            mutate: |root| replace(root, "aliases.toml", "[\"sf.query.select\"]", "[]"),
            expected_problem: "alias sf.query.selects: needs distinct form ids",
        },
        FormatFaultTestCase {
            description: "an exclusion naming both a form and a source",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "form = \"sf.query.select.define-view\"",
                    "form = \"sf.query.select.define-view\"\nsource = \"doc.select\"",
                )
            },
            expected_problem: "review query-2: an exclusion needs exactly one",
        },
        FormatFaultTestCase {
            description: "a page review excluding a form",
            mutate: |root| {
                replace(
                    root,
                    "reviews/exclusions.toml",
                    "source = \"doc.billing\"",
                    "form = \"sf.query.select\"",
                )
            },
            expected_problem: "review pages-1: an exclusion needs exactly one",
        },
        FormatFaultTestCase {
            description: "a page review binding catalogue hashes",
            mutate: |root| {
                replace(
                    root,
                    "reviews/exclusions.toml",
                    "sources_sha256",
                    "catalogue_sha256",
                )
            },
            expected_problem: "review pages-1: a family review binds its catalogue",
        },
        FormatFaultTestCase {
            description: "a family review binding the sources file",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "obligations_sha256",
                    "sources_sha256",
                )
            },
            expected_problem: "review query-1: a family review binds its catalogue",
        },
        FormatFaultTestCase {
            description: "a family review without a parser tree",
            mutate: |root| {
                replace(
                    root,
                    "reviews/query.toml",
                    "parser_tree = \"0123456789abcdef0123456789abcdef01234567\"\n",
                    "",
                )
            },
            expected_problem: "review query-1: parser_tree is not a Git tree id; only a page review",
        },
        FormatFaultTestCase {
            description: "a restated page that no form lists",
            mutate: |root| {
                restated_page(root);
                replace(
                    root,
                    "catalogue/query.toml",
                    "also_sources = [\"doc.select-copy\"]\n",
                    "",
                );
            },
            expected_problem: "source doc.select-copy: restated, but no form lists it",
        },
        FormatFaultTestCase {
            description: "a form whose own page is restated",
            mutate: |root| {
                restated_page(root);
                replace(
                    root,
                    "catalogue/query.toml",
                    "source = \"doc.select\"\nalso_sources = [\"doc.select-copy\"]",
                    "source = \"doc.select-copy\"\nalso_sources = [\"doc.select\"]",
                );
            },
            expected_problem: "form sf.query.select: its source doc.select-copy is restated",
        },
        FormatFaultTestCase {
            description: "a form listing its own page as a restatement",
            mutate: |root| {
                restated_page(root);
                replace(
                    root,
                    "catalogue/query.toml",
                    "[\"doc.select-copy\"]",
                    "[\"doc.select\", \"doc.select-copy\"]",
                );
            },
            expected_problem: "form sf.query.select: also_sources must be sorted, distinct",
        },
        FormatFaultTestCase {
            description: "a form restated on an unpinned page",
            mutate: |root| {
                restated_page(root);
                replace(
                    root,
                    "catalogue/query.toml",
                    "[\"doc.select-copy\"]",
                    "[\"doc.nowhere\", \"doc.select-copy\"]",
                );
            },
            expected_problem: "form sf.query.select: unknown also_source doc.nowhere",
        },
        FormatFaultTestCase {
            description: "a published /3 receipt that still names its run",
            mutate: |root| {
                let leaked = published_receipt_line().replace(
                    "\"capture_method\":\"execute\",",
                    "\"capture_method\":\"execute\",\"run_id\":\"run-1\",",
                );
                write(root, "receipts/query.jsonl", &format!("{leaked}\n"));
            },
            expected_problem: "format /3 carries capture_sha256 and no run_id",
        },
        FormatFaultTestCase {
            description: "a published /3 receipt whose phase basis names its query id",
            mutate: |root| {
                let leaked = published_receipt_line().replace(
                    "\"phase_basis\":\"ran\"",
                    "\"phase_basis\":\"ran; from query history 01b2c3d4-0000-4a1b-0000-0123456789ab\"",
                );
                write(root, "receipts/query.jsonl", &format!("{leaked}\n"));
            },
            expected_problem: "format /3 names a query id in a basis",
        },
        FormatFaultTestCase {
            description: "a published /3 receipt whose account basis names a query id",
            mutate: |root| {
                let leaked = published_receipt_line().replace(
                    ACCOUNT_STATE_AT,
                    &account_state("shown by query 01B2C3D4-0000-4A1B-0000-0123456789AB"),
                );
                write(root, "receipts/query.jsonl", &format!("{leaked}\n"));
            },
            expected_problem: "format /3 names a query id in a basis",
        },
        FormatFaultTestCase {
            description: "a published withdrawn entry without a reason",
            mutate: |root| {
                write(
                    root,
                    "withdrawn.jsonl",
                    &format!(
                        "{{\"receipt_sha256\":\"{}\"}}\n",
                        line_sha256(&receipt_line())
                    ),
                );
            },
            expected_problem: "every entry names a receipt_sha256 and a reason",
        },
        FormatFaultTestCase {
            description: "a form restated on an out-of-scope page",
            mutate: |root| {
                restated_page(root);
                replace(
                    root,
                    "catalogue/query.toml",
                    "[\"doc.select-copy\"]",
                    "[\"doc.billing\", \"doc.select-copy\"]",
                );
            },
            expected_problem: "form sf.query.select: also_source doc.billing has no in-scope syntax",
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("temporary directory");
        valid_tree(directory.path());
        (test_case.mutate)(directory.path());
        let problems = load_coverage(directory.path(), None).expect_err(test_case.description);
        assert!(
            problems
                .iter()
                .any(|problem| problem.contains(test_case.expected_problem)),
            "{}: {problems:#?}",
            test_case.description
        );
    }
}
