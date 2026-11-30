use crate::schemas::main::function_key::function_key;
use crate::schemas::models::{FunctionLanguage, FunctionTraits};
use crate::snowflake::names::tests::test_types::FunctionKeyTestCase;
use crate::snowflake::typing::models::SnowflakeType;
use crate::snowflake::typing::types::{FunctionReturns, FunctionSpec, Schema};

#[test]
fn given_declared_functions_when_resolving_a_qualified_call_then_only_the_function_it_names_matches()
 {
    let mut schema = Schema::default();
    for key in [
        "ANALYTICS.DEV.SHOUT",
        "ANALYTICS.PROD.SHOUT",
        "ANALYTICS.DEV.LABEL",
        "OTHER.DEV.LABEL",
        "WHISPER",
        "OUTER.ANALYTICS.DEV.QUIET",
    ] {
        schema.functions.insert(
            key.to_owned(),
            FunctionSpec {
                language: FunctionLanguage::Python,
                arguments: Vec::new(),
                returns: FunctionReturns::Scalar(SnowflakeType::Varchar),
                traits: FunctionTraits::default(),
            },
        );
    }
    let test_cases = [
        FunctionKeyTestCase {
            description: "a three-part call names its key exactly",
            parts: &["ANALYTICS", "DEV", "SHOUT"],
            expected_outcome: Ok("ANALYTICS.DEV.SHOUT"),
        },
        FunctionKeyTestCase {
            description: "a same-name function in another schema is never chosen",
            parts: &["ANALYTICS", "PROD", "SHOUT"],
            expected_outcome: Ok("ANALYTICS.PROD.SHOUT"),
        },
        FunctionKeyTestCase {
            description: "a two-part call matches the one key ending in it",
            parts: &["PROD", "SHOUT"],
            expected_outcome: Ok("ANALYTICS.PROD.SHOUT"),
        },
        FunctionKeyTestCase {
            description: "a two-part call matching keys in two databases refuses",
            parts: &["DEV", "LABEL"],
            expected_outcome: Err(
                "function `DEV.LABEL` matches `ANALYTICS.DEV.LABEL`, `OTHER.DEV.LABEL` in the schema; call it by its full name, or set the session's DATABASE, to pick one",
            ),
        },
        FunctionKeyTestCase {
            description: "a qualified call never reads a bare key",
            parts: &["DEV", "WHISPER"],
            expected_outcome: Err(
                "the function `DEV.WHISPER` is not in the schema; declare it under its qualified name, such as `DATABASE.SCHEMA.NAME`",
            ),
        },
        FunctionKeyTestCase {
            description: "a three-part call is complete and never reads a longer key ending in it",
            parts: &["ANALYTICS", "DEV", "QUIET"],
            expected_outcome: Err(
                "the function `ANALYTICS.DEV.QUIET` is not in the schema; declare it under its qualified name, such as `DATABASE.SCHEMA.NAME`",
            ),
        },
        FunctionKeyTestCase {
            description: "a two-part call reads only three-part keys",
            parts: &["DEV", "QUIET"],
            expected_outcome: Err(
                "the function `DEV.QUIET` is not in the schema; declare it under its qualified name, such as `DATABASE.SCHEMA.NAME`",
            ),
        },
        FunctionKeyTestCase {
            description: "a call in a schema with no such function refuses, naming it",
            parts: &["ANALYTICS", "STAGING", "SHOUT"],
            expected_outcome: Err(
                "the function `ANALYTICS.STAGING.SHOUT` is not in the schema; declare it under its qualified name, such as `DATABASE.SCHEMA.NAME`",
            ),
        },
    ];
    for test_case in test_cases {
        let parts: Vec<String> = test_case
            .parts
            .iter()
            .map(|part| (*part).to_owned())
            .collect();
        assert_eq!(
            function_key(&parts, &schema).map_err(|refusal| refusal.reason),
            test_case
                .expected_outcome
                .map(str::to_owned)
                .map_err(str::to_owned),
            "{}",
            test_case.description
        );
    }
}
