use crate::audit::tests::helpers::{
    HASH, clock_result, error_result, exempted, rows_result, write,
};
use crate::audit::tests::test_types::ExemptTestCase;

/// Lists the case with its clock column `r`.
const LISTED: &str = "[[case]]\nreference = \"translation/functions/datetime.now.hand.toml#h001\"\nreason = \"reads the clock: now()\"\ncolumns = [\"r\"]\n";

/// The clock at the first and the second recording.
const ONE: &str = "2026-12-10 01:00:00.1+00";
const TWO: &str = "2026-12-10 01:00:02.7+00";

#[test]
fn given_a_nondeterministic_list_when_exempting_then_only_the_listed_columns_may_change() {
    let test_cases = [
        ExemptTestCase {
            description: "a listed case whose clock column changed is exempt with its reason",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| clock_result(dir, TWO, &["1", "2"]),
            list: LISTED,
            expected_outcome: Ok("exempt: reads the clock: now(): row 0, column 0"),
        },
        ExemptTestCase {
            description: "a listed case that happened to match is still exempt, not matched",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| clock_result(dir, ONE, &["1", "2"]),
            list: LISTED,
            expected_outcome: Ok("exempt: reads the clock: now(): matched this time"),
        },
        ExemptTestCase {
            description: "a listed case whose other column changed differs",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| clock_result(dir, TWO, &["1", "3"]),
            list: LISTED,
            expected_outcome: Ok("differed: with r set aside, row 1"),
        },
        ExemptTestCase {
            description: "a listed case whose repeat raised differs",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| error_result(dir, "42883"),
            list: LISTED,
            expected_outcome: Ok("differed: stored outcome Rows, fresh outcome Error"),
        },
        ExemptTestCase {
            description: "a listed case whose clock column changed type differs",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| {
                rows_result(
                    dir,
                    &[("r", "TEXT"), ("x1", "INT4")],
                    &[&["a", "1"], &["a", "2"]],
                );
            },
            list: LISTED,
            expected_outcome: Ok("differed: the stored and fresh columns differ"),
        },
        ExemptTestCase {
            description: "a listed case whose repeat lost a row differs",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| clock_result(dir, TWO, &["1"]),
            list: LISTED,
            expected_outcome: Ok("differed: with r set aside"),
        },
        ExemptTestCase {
            description: "an unlisted case whose clock column changed still differs",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| clock_result(dir, TWO, &["1", "2"]),
            list: "case = []\n",
            expected_outcome: Ok("differed: row 0, column 0"),
        },
        ExemptTestCase {
            description: "a listed case whose repeat does not parse stays invalid",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| write(dir, &format!("{HASH}.json"), "{ not json"),
            list: LISTED,
            expected_outcome: Ok("invalid"),
        },
        ExemptTestCase {
            description: "a list naming a column the result lacks fails",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| clock_result(dir, TWO, &["1", "2"]),
            list: "[[case]]\nreference = \"translation/functions/datetime.now.hand.toml#h001\"\nreason = \"r\"\ncolumns = [\"q\"]\n",
            expected_outcome: Err("its result has no column q"),
        },
        ExemptTestCase {
            description: "a list naming a case with no re-recording fails",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| clock_result(dir, TWO, &["1", "2"]),
            list: "[[case]]\nreference = \"other.toml#a\"\nreason = \"r\"\ncolumns = [\"r\"]\n",
            expected_outcome: Err("other.toml#a, which has no re-recording"),
        },
        ExemptTestCase {
            description: "a list naming a case twice fails",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| clock_result(dir, TWO, &["1", "2"]),
            list: "[[case]]\nreference = \"a.toml#a\"\nreason = \"a\"\ncolumns = [\"r\"]\n[[case]]\nreference = \"a.toml#a\"\nreason = \"b\"\ncolumns = [\"r\"]\n",
            expected_outcome: Err("twice"),
        },
        ExemptTestCase {
            description: "a case without its columns fails to parse",
            stored: |dir| clock_result(dir, ONE, &["1", "2"]),
            fresh: |dir| clock_result(dir, TWO, &["1", "2"]),
            list: "[[case]]\nreference = \"translation/functions/datetime.now.hand.toml#h001\"\nreason = \"r\"\n",
            expected_outcome: Err("missing field `columns`"),
        },
    ];
    for test_case in test_cases {
        let actual = exempted(test_case.stored, test_case.fresh, test_case.list);
        assert!(
            actual.as_ref().map_or_else(
                |error| test_case
                    .expected_outcome
                    .is_err_and(|expected| error.contains(expected)),
                |rendered| test_case
                    .expected_outcome
                    .is_ok_and(|expected| rendered.starts_with(expected)),
            ),
            "{}: {actual:?}",
            test_case.description
        );
    }
}
