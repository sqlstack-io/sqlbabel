use crate::parse::tests::helpers::disagreements;
use crate::parse::tests::test_types::ReceiptsTestCase;

#[test]
fn given_recorded_sql_server_verdicts_when_parsing_each_statement_then_the_parser_agrees() {
    let test_cases = [
        ReceiptsTestCase {
            description: "FOR XML, FOR JSON and FOR BROWSE under SQL Server 2022 PARSEONLY",
            receipts: include_str!("fixtures/result_clause_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "FOR SYSTEM_TIME under SQL Server 2022 PARSEONLY, its variables declared, since an undeclared one fails binding (137) rather than syntax",
            receipts: include_str!("fixtures/system_time_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "TABLESAMPLE under SQL Server 2022 PARSEONLY",
            receipts: include_str!("fixtures/tablesample_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "join hints under SQL Server 2022 PARSEONLY",
            receipts: include_str!("fixtures/join_hint_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "table hints under SQL Server 2022 PARSEONLY: every pair of one-word hints, and each one-word hint after an alias without WITH, where an unknown word is refused (321)",
            receipts: include_str!("fixtures/table_hint_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "table variables under SQL Server 2022 PARSEONLY, each after its declaration, since an undeclared one fails binding (1087) rather than syntax",
            receipts: include_str!("fixtures/table_variable_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "query clauses, expressions and COLLATE boundaries under SQL Server 2022 PARSEONLY",
            receipts: include_str!("fixtures/query_forms_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "built-in expression and rowset syntax under SQL Server 2022 PARSEONLY",
            receipts: include_str!("fixtures/builtin_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "table types, DML and XML syntax under SQL Server 2022 PARSEONLY",
            receipts: include_str!("fixtures/type_dml_xml_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "remaining type, DML, XML and hierarchy controls under SQL Server 2022 CU28 PARSEONLY",
            receipts: include_str!("fixtures/type_dml_xml_hierarchy_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "plain and compound UPDATE assignments under SQL Server 2022 CU28 PARSEONLY",
            receipts: include_str!("fixtures/update_assignments_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "nested and combined forms under SQL Server 2022 CU28 PARSEONLY",
            receipts: include_str!("fixtures/grammar_wave_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "CTE, ORDER BY, OUTPUT and table variable boundaries under SQL Server 2022 CU28 PARSEONLY",
            receipts: include_str!("fixtures/grammar_edges_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "scalar receivers, combined hints and declarations under SQL Server 2022 CU28 PARSEONLY",
            receipts: include_str!("fixtures/member_rules_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "member, query hint and XML type boundaries under SQL Server 2022 CU28 PARSEONLY",
            receipts: include_str!("fixtures/member_boundaries_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "USE HINT names, pairs and OPTIMIZE FOR UNKNOWN under SQL Server 2022 CU28 PARSEONLY",
            receipts: include_str!("fixtures/use_hint_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "type modifiers in declarations, columns and casts under SQL Server 2022 CU28 PARSEONLY",
            receipts: include_str!("fixtures/type_modifiers_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "administration and utility syntax under SQL Server 2022 CU28 PARSEONLY, excluding binding and missing component errors",
            receipts: include_str!("fixtures/administration_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "administrative DDL, triggers and sequence boundaries under SQL Server 2022 CU28 PARSEONLY",
            receipts: include_str!("fixtures/administration_ddl_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
        ReceiptsTestCase {
            description: "geometry and geography instance and static members under SQL Server 2022 CU28 PARSEONLY",
            receipts: include_str!("fixtures/spatial_cu28_receipts.jsonl"),
            expected_disagreements: Vec::new(),
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            disagreements(test_case.receipts),
            test_case.expected_disagreements,
            "{}",
            test_case.description
        );
    }
}
