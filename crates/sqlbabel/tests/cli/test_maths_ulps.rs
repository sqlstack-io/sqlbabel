use crate::helpers::{java_hypot, maths_ulps_outcome, spark_logarithm};
use crate::test_types::{MathsUlpsOutcome, MathsUlpsTestCase};

const WITHIN: MathsUlpsOutcome = MathsUlpsOutcome {
    within_ulps: true,
    specials_exact: true,
};

#[test]
fn given_a_maths_function_relying_on_math_last_digits_when_converted_then_every_edge_input_is_within_16_ulps_and_exact_on_specials()
 {
    let test_cases = [
        MathsUlpsTestCase {
            description: "EXPM1, by Kahan's formula over exp and ln",
            call: "expm1(x)",
            databricks: |x, _| Some(libm::expm1(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "LOG1P, by Kahan's formula over ln, NULL at or below -1",
            call: "log1p(x)",
            databricks: |x, _| spark_logarithm(x, -1.0, libm::log1p(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "SINH, by fdlibm's construction over the EXPM1 formula",
            call: "sinh(x)",
            databricks: |x, _| Some(libm::sinh(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "HYPOT, summing squares directly or scaled by the larger magnitude",
            call: "hypot(x, y)",
            databricks: |x, y| java_hypot(x, y),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "ATAN2, each argument plus 0.0 as Spark adds it",
            call: "atan2(x, y)",
            databricks: |x, y| Some(libm::atan2(x + 0.0, y + 0.0)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "ATANH, which Spark computes from two LOG1P",
            call: "atanh(x)",
            databricks: |x, _| Some(0.5 * (libm::log1p(x) - libm::log1p(-x))),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "LOG2, which Spark computes as a quotient of logarithms",
            call: "log2(x)",
            databricks: |x, _| spark_logarithm(x, 0.0, libm::log(x) / libm::log(2.0)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "LOG10, NULL at or below 0",
            call: "log10(x)",
            databricks: |x, _| spark_logarithm(x, 0.0, libm::log10(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "COT, 1 / TAN as Spark computes it",
            call: "cot(x)",
            databricks: |x, _| Some(1.0 / libm::tan(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "SEC, 1 / COS as Spark computes it",
            call: "sec(x)",
            databricks: |x, _| Some(1.0 / libm::cos(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "CSC, 1 / SIN as Spark computes it",
            call: "csc(x)",
            databricks: |x, _| Some(1.0 / libm::sin(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "TAN",
            call: "tan(x)",
            databricks: |x, _| Some(libm::tan(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "EXP",
            call: "exp(x)",
            databricks: |x, _| Some(libm::exp(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "ACOS, NaN outside -1 to 1",
            call: "acos(x)",
            databricks: |x, _| Some(libm::acos(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "ACOSH, by fdlibm's algorithm in Spark",
            call: "acosh(x)",
            databricks: |x, _| Some(libm::acosh(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "ASINH, by fdlibm's algorithm in Spark",
            call: "asinh(x)",
            databricks: |x, _| Some(libm::asinh(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "CBRT",
            call: "cbrt(x)",
            databricks: |x, _| Some(libm::cbrt(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "COSH",
            call: "cosh(x)",
            databricks: |x, _| Some(libm::cosh(x)),
            expected_outcome: WITHIN,
        },
        MathsUlpsTestCase {
            description: "TANH",
            call: "tanh(x)",
            databricks: |x, _| Some(libm::tanh(x)),
            expected_outcome: WITHIN,
        },
    ];
    for test_case in test_cases {
        assert_eq!(
            maths_ulps_outcome(test_case.call, test_case.databricks),
            test_case.expected_outcome,
            "{}",
            test_case.description
        );
    }
}
