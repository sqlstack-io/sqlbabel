use sqlbabel_evidence::cases::main::load_cases::load_cases;
use sqlbabel_evidence::verify::models::Conversion;
use sqlbabel_evidence::verify::types::CaseConverter;
use sqlbabel_policy::policy::constants::EVIDENCE_FILE;
use sqlbabel_policy::policy::main::load_policy::load_policy;

use crate::analysis::models::PipelineConverter;
use crate::analysis::tests::test_types::SourceTypesTestCase;

#[test]
fn given_a_converted_case_when_its_source_types_are_claimed_then_they_are_the_names_its_recording_reports()
 {
    let test_cases = [
        SourceTypesTestCase {
            description: "a Databricks case claims its columns' Databricks names",
            policy: "crates/sqlbabel-policy/policy-databricks.toml",
            case_file: "category = \"translation\"\nconstruct = \"db.functions.to-number\"\n\
                        session_profile = \"dbx-default-v1\"\n\n[[case]]\nid = \"t001\"\ndescription = \"d\"\n\
                        columns = [{ name = \"x1\", type = \"STRING\" }]\nrows = [[\"'$1.50'\"]]\n\
                        query = \"SELECT to_number(x1, '$9.99') AS r, x1 AS s, 1 AS i FROM input\"\n\
                        order = \"ordered\"\ntags = [\"type-combination\"]\n",
            expected_types: Some(vec!["DECIMAL(3,2)", "STRING", "INT"]),
        },
        SourceTypesTestCase {
            description: "a Snowflake case claims the connector's names of its columns' types",
            policy: EVIDENCE_FILE,
            case_file: "category = \"numeric\"\nconstruct = \"fn:ABS\"\nsession_profile = \"utc-v1\"\n\n\
                        [[case]]\nid = \"t001\"\ndescription = \"d\"\n\
                        columns = [{ name = \"x0\", type = \"NUMBER(38,0)\" }]\nrows = [[\"1\"]]\n\
                        expression = \"ABS(x0)\"\ntags = [\"null\", \"zero\", \"negative\", \"boundary\"]\n",
            expected_types: Some(vec!["FIXED"]),
        },
        SourceTypesTestCase {
            description: "a Snowflake case with a semi-structured column claims nothing, as VARIANT, OBJECT and ARRAY stay open",
            policy: EVIDENCE_FILE,
            case_file: "category = \"numeric\"\nconstruct = \"fn:TO_VARIANT\"\nsession_profile = \"utc-v1\"\n\n\
                        [[case]]\nid = \"t001\"\ndescription = \"d\"\n\
                        columns = [{ name = \"x0\", type = \"VARCHAR\" }]\nrows = [[\"'1'\"]]\n\
                        expression = \"TO_VARIANT(x0)\"\ntags = [\"null\", \"zero\", \"negative\", \"boundary\"]\n",
            expected_types: None,
        },
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for test_case in test_cases {
        let policy = load_policy(&root.join(test_case.policy)).expect("the policy loads");
        let directory = tempfile::tempdir().expect("a temporary directory");
        std::fs::write(directory.path().join("case.toml"), test_case.case_file)
            .expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");
        let converter = PipelineConverter::default();

        let converted = matches!(converter.convert(&cases[0]), Conversion::Converted { .. });
        let claimed = converter.source_types(&cases[0]);

        assert!(converted, "{} converts", test_case.description);
        assert_eq!(
            claimed
                .as_ref()
                .map(|types| types.iter().map(String::as_str).collect::<Vec<&str>>()),
            test_case.expected_types,
            "{}",
            test_case.description
        );
    }
}
