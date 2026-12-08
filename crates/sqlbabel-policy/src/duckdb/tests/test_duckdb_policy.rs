use crate::duckdb::constants::POLICY_TEXT;
use crate::policy::main::parse_policy_text::parse_policy_text;
use crate::policy::models::{EvidenceDialect, NullOrder};

#[test]
fn given_the_compiled_in_duckdb_policy_when_parsing_then_it_compares_exactly_in_duckdbs_order() {
    let policy = parse_policy_text(POLICY_TEXT)
        .unwrap_or_else(|error| panic!("policy-duckdb.toml must parse: {error}"));
    assert_eq!(policy.source_dialect, EvidenceDialect::Duckdb);
    assert_eq!(policy.comparator.null_order, NullOrder::NullsLast);
    assert_eq!(
        (
            policy.comparator.float_ulps.float32,
            policy.comparator.float_ulps.float64
        ),
        (0, 0)
    );
}
