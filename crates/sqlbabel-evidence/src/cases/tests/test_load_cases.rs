use crate::cases::tests::helpers::{
    load_listed, load_variant, observed_problem, row_source_count, row_source_ordinal,
    source_sql_of, translation_file, translation_problem,
};
use crate::cases::tests::test_types::{
    HandSiblingTestCase, ListedDivergenceTestCase, LoadTestCase, RowOrdinalTestCase,
    RowSourceTestCase, SourceSqlTestCase, WithExpansionTestCase,
};

#[test]
fn given_case_file_when_loading_then_format_and_policy_rules_are_enforced() {
    let test_cases = [
        LoadTestCase {
            description: "the base file loads",
            replace: "",
            with: "",
            expected_problem: None,
        },
        LoadTestCase {
            description: "an unknown key is rejected",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\ntolerance = 1",
            expected_problem: Some("unknown field `tolerance`"),
        },
        LoadTestCase {
            description: "a category's required inputs must be covered",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\"]",
            expected_problem: Some("category `string` requires inputs no case covers: empty"),
        },
        LoadTestCase {
            description: "a family no divergence gives a float limit is rejected",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nfamily = \"small-integers\"",
            expected_problem: Some(
                "no divergence declares a float limit for the family `small-integers`",
            ),
        },
        LoadTestCase {
            description: "a clock bound on a case that keeps no values is rejected",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nclock = \"statement\"\nvalues = false",
            expected_problem: Some(
                "a clock bound is only for an expression or query whose values are compared",
            ),
        },
        LoadTestCase {
            description: "a clock bound is read only as `statement`",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nclock = \"transaction\"",
            expected_problem: Some("unknown variant `transaction`"),
        },
        LoadTestCase {
            description: "a case of a tagless category carrying a tag is rejected",
            replace: "category = \"string\"",
            with: "category = \"retained\"",
            expected_problem: Some(
                "concat.toml#concat: category `retained` is tagless, so its cases carry no tag",
            ),
        },
        LoadTestCase {
            description: "an unknown category is rejected",
            replace: "category = \"string\"",
            with: "category = \"dates\"",
            expected_problem: Some("unknown category `dates`"),
        },
        LoadTestCase {
            description: "an unknown session profile is rejected",
            replace: "session_profile = \"utc-v1\"",
            with: "session_profile = \"local\"",
            expected_problem: Some("unknown session profile `local`"),
        },
        LoadTestCase {
            description: "a query needs a declared row order",
            replace: "order = \"ordered\"",
            with: "",
            expected_problem: Some("a query needs `order = \"ordered\"` or `\"bag\"`"),
        },
        LoadTestCase {
            description: "rows need one value per column",
            replace: "[\"''\", \"'wrap'\"]",
            with: "[\"''\"]",
            expected_problem: Some("every row needs one value per column"),
        },
        LoadTestCase {
            description: "a function needs exactly one return form",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\n\n[[case.function]]\nname = \"wrapped\"\narguments = [{ name = \"t\", type = \"VARCHAR\" }]\nbody = \"t\"",
            expected_problem: Some(
                "function `wrapped`: needs exactly one of `returns` and `returns_table`",
            ),
        },
        LoadTestCase {
            description: "a function body cannot hold its dollar quote",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\n\n[[case.function]]\nname = \"wrapped\"\narguments = [{ name = \"t\", type = \"VARCHAR\" }]\nreturns = \"VARCHAR\"\nbody = \"'$$'\"",
            expected_problem: Some("function `wrapped`: needs a body without `$$`"),
        },
        LoadTestCase {
            description: "case ids are unique per file",
            replace: "id = \"sorted\"",
            with: "id = \"concat\"",
            expected_problem: Some("repeats a case id"),
        },
        LoadTestCase {
            description: "a canonical spelling outside an equivalence file is rejected",
            replace: "expression = \"CONCAT(a, b)\"",
            with: "expression = \"CONCAT(a, b)\"\ncanonical = \"a || b\"",
            expected_problem: Some("`canonical` belongs only in equivalence files"),
        },
        LoadTestCase {
            description: "a file of typing cases loads",
            replace: "session_profile = \"utc-v1\"",
            with: "session_profile = \"utc-v1\"\nevidence = \"typing\"",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a typing case may keep no values",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nevidence = \"typing\"\nvalues = false",
            expected_problem: None,
        },
        LoadTestCase {
            description: "an unknown evidence kind is rejected",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nevidence = \"values\"",
            expected_problem: Some("unknown variant `values`"),
        },
        LoadTestCase {
            description: "only a typing case may keep no values",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nvalues = false",
            expected_problem: Some("only a typing case may record no values"),
        },
        LoadTestCase {
            description: "a typing case cannot expect a divergence",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nevidence = \"typing\"\nexpected_divergence = \"overflow\"",
            expected_problem: Some("a typing case has no DuckDB result to diverge"),
        },
        LoadTestCase {
            description: "setup of per-run objects, variables and session parameters loads",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "query = \"SELECT a FROM input JOIN {{run_database}}.{{run_schema}}.t USING (a) ORDER BY a\"\nsetup = [\"CREATE TABLE t (a VARCHAR)\", \"insert  into t VALUES ('a')\", \"SET (lo, hi) = (1, 2)\", \"ALTER SESSION SET WEEK_START = 1\"]",
            expected_problem: None,
        },
        LoadTestCase {
            description: "a transient clone does not permit swapping with another database",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: r#"query = "SELECT ID FROM {{run_database}}.PUBLIC.ITEMS ORDER BY ID"
setup = [
    "CREATE TRANSIENT DATABASE {{run_database}} DATA_RETENTION_TIME_IN_DAYS = 0",
    "CREATE TABLE {{run_database}}.PUBLIC.ITEMS (ID INT)",
    "CREATE TRANSIENT DATABASE {{run_database}}COPY CLONE {{run_database}} DATA_RETENTION_TIME_IN_DAYS = 0",
    "INSERT INTO {{run_database}}COPY.PUBLIC.ITEMS VALUES (8)",
    "ALTER DATABASE {{run_database}} SWAP WITH OTHER"
]"#,
            expected_problem: Some(
                "setup statement `ALTER DATABASE {{run_database}} SWAP WITH OTHER` is not",
            ),
        },
        LoadTestCase {
            description: "a setup statement outside the allowed kinds is rejected",
            replace: "order = \"ordered\"",
            with: "order = \"ordered\"\nsetup = [\"GRANT USAGE ON DATABASE d TO ROLE r\"]",
            expected_problem: Some(
                "setup statement `GRANT USAGE ON DATABASE d TO ROLE r` is not CREATE TABLE, VIEW, TYPE or SEMANTIC VIEW, INSERT INTO, SET, UNSET or ALTER SESSION",
            ),
        },
        LoadTestCase {
            description: "ALTER SESSION of a parameter the profile sets is rejected",
            replace: "order = \"ordered\"",
            with: "order = \"ordered\"\nsetup = [\"alter session set timezone = 'America/New_York'\"]",
            expected_problem: Some(
                "setup statement `alter session set timezone = 'America/New_York'` changes `TIMEZONE`, which the session profile sets or pins",
            ),
        },
        LoadTestCase {
            description: "ALTER SESSION UNSET of a parameter the profile sets is rejected",
            replace: "order = \"ordered\"",
            with: "order = \"ordered\"\nsetup = [\"ALTER SESSION UNSET TIMEZONE\"]",
            expected_problem: Some(
                "setup statement `ALTER SESSION UNSET TIMEZONE` changes `TIMEZONE`, which the session profile sets or pins",
            ),
        },
        LoadTestCase {
            description: "setup beside a case function is rejected",
            replace: "tags = [\"null\", \"empty\"]",
            with: "tags = [\"null\", \"empty\"]\nsetup = [\"SET x = 1\"]\n\n[[case.function]]\nname = \"wrapped\"\narguments = [{ name = \"t\", type = \"VARCHAR\" }]\nreturns = \"VARCHAR\"\nbody = \"t\"",
            expected_problem: Some("a case with `setup` cannot also define functions"),
        },
        LoadTestCase {
            description: "a setup entry holding two statements is rejected",
            replace: "order = \"ordered\"",
            with: "order = \"ordered\"\nsetup = [\"SET x = 1; DROP TABLE t\"]",
            expected_problem: Some(
                "setup statement `SET x = 1; DROP TABLE t` must be one statement, without `;`",
            ),
        },
        LoadTestCase {
            description: "an unknown placeholder is rejected",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "query = \"SELECT a FROM {{other_database}}.s.t ORDER BY a\"\nsetup = [\"SET x = 1\"]",
            expected_problem: Some("unknown placeholder `{{other_database}}`"),
        },
        LoadTestCase {
            description: "a placeholder in a case without setup is rejected",
            replace: "query = \"SELECT a FROM input ORDER BY a\"",
            with: "query = \"SELECT a FROM {{run_database}}.{{run_schema}}.t ORDER BY a\"",
            expected_problem: Some("placeholder `{{run_database}}` needs a case with `setup`"),
        },
        LoadTestCase {
            description: "an equivalence file needs a canonical spelling for every case",
            replace: "session_profile = \"utc-v1\"",
            with: "session_profile = \"utc-v1\"\nequivalence = \"concat_operator\"",
            expected_problem: Some("an equivalence case needs its `canonical` spelling"),
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            observed_problem(
                test_case.replace,
                test_case.with,
                test_case.expected_problem
            )
            .as_deref(),
            test_case.expected_problem,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_case_when_expanding_then_inputs_become_typed_rows_before_the_case_sql() {
    let test_cases = [
        SourceSqlTestCase {
            description: "an expression is evaluated per row in input order",
            reference: "string/concat.toml#concat",
            dialect: "snowflake",
            expected_sql: "WITH input AS (\n  \
                SELECT 1 AS ordinal, CAST('gift' AS VARCHAR) AS a, CAST(NULL AS VARCHAR) AS b\n  \
                UNION ALL\n  \
                SELECT 2 AS ordinal, CAST('' AS VARCHAR) AS a, CAST('wrap' AS VARCHAR) AS b\n)\n\
                SELECT CONCAT(a, b) AS value\nFROM input\nORDER BY ordinal",
        },
        SourceSqlTestCase {
            description: "a query follows the input relation unchanged",
            reference: "string/concat.toml#sorted",
            dialect: "snowflake",
            expected_sql: "WITH input AS (\n  \
                SELECT 1 AS ordinal, CAST('b' AS VARCHAR) AS a\n  \
                UNION ALL\n  \
                SELECT 2 AS ordinal, CAST('a' AS VARCHAR) AS a\n)\n\
                SELECT a FROM input ORDER BY a",
        },
        SourceSqlTestCase {
            description: "on Databricks the input rows are one VALUES list of CAST literals, as recorded",
            reference: "string/concat.toml#sorted",
            dialect: "databricks",
            expected_sql: "WITH input AS (SELECT * FROM VALUES (1, CAST('b' AS VARCHAR)), \
                (2, CAST('a' AS VARCHAR)) AS input(ordinal, a)) SELECT a FROM input ORDER BY a",
        },
        SourceSqlTestCase {
            description: "on Databricks an expression is selected over that VALUES list",
            reference: "string/concat.toml#concat",
            dialect: "databricks",
            expected_sql: "WITH input AS (SELECT * FROM VALUES (1, CAST('gift' AS VARCHAR), \
                CAST(NULL AS VARCHAR)), (2, CAST('' AS VARCHAR), CAST('wrap' AS VARCHAR)) \
                AS input(ordinal, a, b)) SELECT CONCAT(a, b) AS value FROM input ORDER BY ordinal",
        },
    ];

    for test_case in test_cases {
        assert_eq!(
            source_sql_of(test_case.reference, test_case.dialect).map(|(sql, _)| sql),
            Some(test_case.expected_sql.to_owned()),
            "{}",
            test_case.description
        );
    }
    let hash =
        |dialect: &str| source_sql_of("string/concat.toml#sorted", dialect).map(|(_, hash)| hash);
    assert_ne!(
        hash("snowflake"),
        hash("databricks"),
        "a case recorded on another warehouse has its own hash"
    );
}

#[test]
fn given_a_query_with_its_own_with_when_expanding_then_its_ctes_follow_the_input_relation() {
    let input = "input AS (\n  \
        SELECT 1 AS ordinal, CAST('b' AS VARCHAR) AS a\n  \
        UNION ALL\n  \
        SELECT 2 AS ordinal, CAST('a' AS VARCHAR) AS a\n)";
    let test_cases = [
        WithExpansionTestCase {
            description: "a plain WITH continues the input relation's",
            query: "WITH s AS (SELECT a FROM input) SELECT a FROM s ORDER BY a",
            expected_sql: "WITH {input}, s AS (SELECT a FROM input) SELECT a FROM s ORDER BY a",
        },
        WithExpansionTestCase {
            description: "WITH RECURSIVE leads the whole clause, its column list and a later CTE kept",
            query: "WITH RECURSIVE r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r WHERE n < 3), \
                s AS (SELECT n FROM r) SELECT a, n FROM input, s ORDER BY a, n",
            expected_sql: "WITH RECURSIVE {input}, r(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM r WHERE n < 3), \
                s AS (SELECT n FROM r) SELECT a, n FROM input, s ORDER BY a, n",
        },
        WithExpansionTestCase {
            description: "the keywords match without case",
            query: "with recursive r(n) AS (SELECT 1) SELECT n FROM r ORDER BY n",
            expected_sql: "WITH RECURSIVE {input}, r(n) AS (SELECT 1) SELECT n FROM r ORDER BY n",
        },
        WithExpansionTestCase {
            description: "a CTE named recursive_rows is no RECURSIVE keyword",
            query: "WITH recursive_rows AS (SELECT a FROM input) SELECT a FROM recursive_rows ORDER BY a",
            expected_sql: "WITH {input}, recursive_rows AS (SELECT a FROM input) \
                SELECT a FROM recursive_rows ORDER BY a",
        },
    ];

    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("temporary directory");
        let source_sql = load_variant(
            directory.path(),
            "query = \"SELECT a FROM input ORDER BY a\"",
            &format!("query = \"{}\"", test_case.query),
        )
        .expect("the variant loads")
        .into_iter()
        .find(|case| case.reference == "string/concat.toml#sorted")
        .map(|case| case.source_sql);
        assert_eq!(
            source_sql,
            Some(test_case.expected_sql.replace("{input}", input)),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_multi_row_cases_when_loading_then_only_row_by_row_results_get_single_row_sources() {
    let test_cases = [
        RowSourceTestCase {
            description: "an expression's result rows follow its input rows",
            reference: "string/concat.toml#concat",
            replace: "",
            with: "",
            expected_rows: Some(2),
        },
        RowSourceTestCase {
            description: "an expression holding a subquery couples rows, so it is not split",
            reference: "string/concat.toml#concat",
            replace: "expression = \"CONCAT(a, b)\"",
            with: "expression = \"CONCAT(a, (SELECT MAX(b) FROM input))\"",
            expected_rows: Some(0),
        },
        RowSourceTestCase {
            description: "a query ordered by another column is not split",
            reference: "string/concat.toml#sorted",
            replace: "",
            with: "",
            expected_rows: Some(0),
        },
        RowSourceTestCase {
            description: "a query over input in order is split",
            reference: "string/concat.toml#sorted",
            replace: "SELECT a FROM input ORDER BY a",
            with: "SELECT a FROM input ORDER BY ordinal",
            expected_rows: Some(2),
        },
        RowSourceTestCase {
            description: "an aggregate couples rows, so it is not split",
            reference: "string/concat.toml#sorted",
            replace: "SELECT a FROM input ORDER BY a",
            with: "SELECT COUNT(a) AS n FROM input ORDER BY ordinal",
            expected_rows: Some(0),
        },
        RowSourceTestCase {
            description: "a window couples rows, so it is not split",
            reference: "string/concat.toml#sorted",
            replace: "SELECT a FROM input ORDER BY a",
            with: "SELECT LAG(a) OVER (ORDER BY ordinal) AS p FROM input ORDER BY ordinal",
            expected_rows: Some(0),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            row_source_count(test_case.reference, (test_case.replace, test_case.with)),
            test_case.expected_rows,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_query_selecting_the_ordinal_when_splitting_rows_then_each_row_keeps_its_ordinal() {
    let test_cases = [
        RowOrdinalTestCase {
            description: "the first row alone is numbered 1",
            row: 0,
            expected_ordinal: Some(1),
        },
        RowOrdinalTestCase {
            description: "the second row alone is numbered 2, as in the whole case",
            row: 1,
            expected_ordinal: Some(2),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            row_source_ordinal(
                "string/concat.toml#sorted",
                (
                    "SELECT a FROM input ORDER BY a",
                    "SELECT ordinal, a FROM input ORDER BY ordinal",
                ),
                test_case.row,
            ),
            test_case.expected_ordinal,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_cases_the_policy_lists_when_loading_then_each_expects_its_divergence_and_the_list_fails_closed()
 {
    let listed = "\n[expected_divergences]\n\"string/concat.toml#sorted\" = \"row_order\"\n";
    let test_cases = [
        ListedDivergenceTestCase {
            description: "no list: the sorted case expects nothing",
            listed: "",
            replace: "",
            with: "",
            expected_divergence: None,
            expected_problem: None,
        },
        ListedDivergenceTestCase {
            description: "the sorted case listed: it expects the listed divergence",
            listed,
            replace: "",
            with: "",
            expected_divergence: Some("row_order"),
            expected_problem: None,
        },
        ListedDivergenceTestCase {
            description: "a listed case that does not exist",
            listed: "\n[expected_divergences]\n\"string/concat.toml#absent\" = \"row_order\"\n",
            replace: "",
            with: "",
            expected_divergence: None,
            expected_problem: Some(
                "expected_divergences: no case string/concat.toml#absent under the cases directory",
            ),
        },
        ListedDivergenceTestCase {
            description: "a listed case that also declares a divergence",
            listed,
            replace: "tags = []",
            with: "expected_divergence = \"row_order\"\ntags = []",
            expected_divergence: None,
            expected_problem: Some(
                "string/concat.toml#sorted: declares expected_divergence and is listed",
            ),
        },
        ListedDivergenceTestCase {
            description: "a listed case naming a divergence the policy does not declare",
            listed: "\n[expected_divergences]\n\"string/concat.toml#sorted\" = \"row_ordre\"\n",
            replace: "",
            with: "",
            expected_divergence: None,
            expected_problem: Some(
                "expected_divergences: string/concat.toml#sorted names unknown divergence `row_ordre`",
            ),
        },
    ];
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("directory");
        let loaded = load_listed(
            directory.path(),
            (test_case.replace, test_case.with),
            test_case.listed,
        );
        let divergence = loaded.as_ref().ok().and_then(|cases| {
            cases
                .iter()
                .find(|case| case.reference.ends_with("#sorted"))
                .and_then(|case| case.expected_divergence.clone())
        });
        let problem = loaded.err().unwrap_or_default();
        assert_eq!(
            (divergence.as_deref(), !problem.is_empty()),
            (
                test_case.expected_divergence,
                test_case.expected_problem.is_some()
            ),
            "{}: {problem}",
            test_case.description
        );
        assert!(
            problem.contains(test_case.expected_problem.unwrap_or_default()),
            "{}: {problem}",
            test_case.description
        );
    }
}

#[test]
fn given_a_generated_file_and_its_hand_sibling_when_loading_then_the_sibling_covers_its_required_inputs()
 {
    let test_cases = [
        HandSiblingTestCase {
            description: "a generated file whose type cases all raise, beside a hand file with a type-combination case, loads",
            files: vec![
                (
                    "concat.toml",
                    translation_file("translation", "t001_types_1", "\"error-parity\""),
                ),
                (
                    "concat.hand.toml",
                    translation_file("translation", "h001", "\"type-combination\""),
                ),
            ],
            expected_problem: None,
        },
        HandSiblingTestCase {
            description: "a generated file without a type-combination case and no hand sibling still fails",
            files: vec![(
                "concat.toml",
                translation_file("translation", "t001_types_1", "\"error-parity\""),
            )],
            expected_problem: Some(
                "translation/concat.toml: category `translation` requires inputs no case covers: type-combination",
            ),
        },
        HandSiblingTestCase {
            description: "a hand sibling without a type-combination case covers nothing",
            files: vec![
                (
                    "concat.toml",
                    translation_file("translation", "t001_types_1", "\"error-parity\""),
                ),
                (
                    "concat.hand.toml",
                    translation_file("translation", "h001", "\"hand-written\""),
                ),
            ],
            expected_problem: Some(
                "translation/concat.toml: category `translation` requires inputs no case covers: type-combination",
            ),
        },
        HandSiblingTestCase {
            description: "a hand file without a type-combination case still fails itself, though its generated sibling has one",
            files: vec![
                (
                    "concat.toml",
                    translation_file("translation", "t001_types_1", "\"type-combination\""),
                ),
                (
                    "concat.hand.toml",
                    translation_file("translation", "h001", "\"hand-written\""),
                ),
            ],
            expected_problem: Some(
                "translation/concat.hand.toml: category `translation` requires inputs no case covers: type-combination",
            ),
        },
        HandSiblingTestCase {
            description: "a sibling of another category covers nothing",
            files: vec![
                (
                    "concat.toml",
                    translation_file("translation", "t001_types_1", "\"error-parity\""),
                ),
                (
                    "concat.hand.toml",
                    translation_file("retained", "h001", "\"type-combination\""),
                ),
            ],
            expected_problem: Some(
                "translation/concat.toml: category `translation` requires inputs no case covers: type-combination",
            ),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            translation_problem(&test_case.files, test_case.expected_problem),
            test_case.expected_problem.map(str::to_owned),
            "{}",
            test_case.description
        );
    }
}
