use crate::expressions::operators::models::{Parameter, ParameterStyle};
use crate::expressions::operators::tests::helpers::parameter;
use crate::expressions::operators::tests::test_types::ParameterJsonTestCase;
use crate::expressions::types::models::DataType;

#[test]
fn given_a_parameter_when_serializing_then_a_type_appears_only_when_one_was_written() {
    let test_cases = [
        ParameterJsonTestCase {
            description:
                "a Hive ${kind:name} parameter serialises as it did before data_type existed",
            parameter: parameter(ParameterStyle::DollarBrace, Some("x"), None),
            expected_json: r#"{"name":"p","index":null,"style":"DollarBrace","quoted":false,"string_quoted":false,"expression":"x"}"#,
        },
        ParameterJsonTestCase {
            description: "a typed {name: Type} parameter keeps its type",
            parameter: parameter(
                ParameterStyle::Brace,
                None,
                Some(DataType::Custom {
                    name: "UInt32".to_owned(),
                }),
            ),
            expected_json: r#"{"name":"p","index":null,"style":"Brace","quoted":false,"string_quoted":false,"expression":null,"data_type":{"data_type":"custom","name":"UInt32"}}"#,
        },
    ];

    for test_case in test_cases {
        let json: String =
            serde_json::to_string(&test_case.parameter).expect("a parameter serialises");
        assert_eq!(json, test_case.expected_json, "{}", test_case.description);
        let back: Parameter =
            serde_json::from_str(&json).expect("a serialised parameter reads back");
        assert_eq!(back, test_case.parameter, "{}", test_case.description);
    }
}
