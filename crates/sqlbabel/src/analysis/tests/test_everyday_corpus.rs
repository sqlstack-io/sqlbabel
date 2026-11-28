//! Each corpus keeps its outcomes; regressions fail and new translations are only reported.

use crate::analysis::tests::helpers::{
    BASICS_CORPUS, EVERYDAY_CORPUS, EVERYDAY_MODELS_CORPUS, RERECORD_COMMAND, everyday_changes,
    everyday_snowflake_rejections_not_caught,
};
use crate::analysis::tests::test_types::EverydayCorpusTestCase;

#[test]
fn given_everyday_snowflake_queries_when_checked_and_converted_then_none_regresses() {
    let test_cases = [EverydayCorpusTestCase {
        description: "corpora/everyday: hand-written analyst queries",
        directory: EVERYDAY_CORPUS,
        // SQL Snowflake rejects (snowflake-receipts.json) that SQLBabel neither fails to parse nor
        // flags in its checks; each should become a parse or check error.
        expected_rejections_not_caught: vec![
            "SELECT COUNT(*) FILTER (WHERE status = 'shipped') AS shipped FROM orders",
            "SELECT order_id, total FROM orders PIVOT (SUM(total) FOR status IN ('shipped', 'pending')) AS p",
            "SELECT order_id FROM orders WHERE status IN 'shipped'",
            "SELECT order_id FROM orders WHERE total >> 10",
            "SELECT order_id FROM orders WHERE ordered_at > 5",
            "SELECT LENGTH(order_id, 2) AS x FROM orders",
            "SELECT order_id FROM orders o, orders o",
        ],
        expected_regressions: Vec::new(),
    }];

    for test_case in test_cases {
        assert_eq!(
            everyday_changes(test_case.directory, test_case.description),
            test_case.expected_regressions,
            "{}: regressions. If a change is intended, run `{RERECORD_COMMAND}` and commit the corpus with it",
            test_case.description
        );
        assert_eq!(
            everyday_snowflake_rejections_not_caught(test_case.directory),
            test_case.expected_rejections_not_caught,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_dbt_style_snowflake_models_when_checked_and_converted_then_none_regresses() {
    let test_cases = [EverydayCorpusTestCase {
        description: "corpora/everyday-models: dbt-style models",
        directory: EVERYDAY_MODELS_CORPUS,
        // SQL Snowflake rejects that SQLBabel neither fails to parse nor flags in its checks:
        // an ambiguous column, ON after LATERAL FLATTEN, a WINDOW clause, a pivoted-away
        // column, and CHANGES without change tracking.
        expected_rejections_not_caught: vec![
            "with customers as (\n    select * from stg_customers\n),\norders as (\n    select * from stg_orders\n),\npayments as (\n    select * from stg_payments\n),\ncustomer_orders as (\n    select\n        customer_id,\n        min(order_date) as first_order,\n        max(order_date) as most_recent_order,\n        count(order_id) as number_of_orders\n    from orders\n    group by customer_id\n),\ncustomer_payments as (\n    select\n        orders.customer_id,\n        sum(amount) as total_amount\n    from payments\n    left join orders on payments.order_id = orders.order_id\n    group by orders.customer_id\n),\nfinal as (\n    select\n        customers.customer_id,\n        customers.first_name,\n        customers.last_name,\n        customer_orders.first_order,\n        customer_orders.most_recent_order,\n        customer_orders.number_of_orders,\n        customer_payments.total_amount as customer_lifetime_value\n    from customers\n    left join customer_orders on customers.customer_id = customer_orders.customer_id\n    left join customer_payments on customers.customer_id = customer_payments.customer_id\n)\nselect * from final",
            "select\n    e.event_id,\n    f.value:sku::varchar as sku\nfrom events e\ninner join lateral flatten(input => e.payload:items) f on true",
            "select\n    order_id,\n    sum(total) over w as running_total,\n    avg(total) over w as running_avg\nfrom orders\nwindow w as (partition by customer_id order by ordered_at)",
            "select customer_id, channel, total_web, total_store\nfrom (select customer_id, channel, total from orders)\npivot (sum(total) for channel in ('web' as total_web, 'store' as total_store))",
            "select *\nfrom stg_customers\nchanges (information => default)\nat (offset => -3600)",
        ],
        expected_regressions: Vec::new(),
    }];

    for test_case in test_cases {
        assert_eq!(
            everyday_changes(test_case.directory, test_case.description),
            test_case.expected_regressions,
            "{}: regressions. If a change is intended, run `{RERECORD_COMMAND}` and commit the corpus with it",
            test_case.description
        );
        assert_eq!(
            everyday_snowflake_rejections_not_caught(test_case.directory),
            test_case.expected_rejections_not_caught,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_generated_basic_statements_in_several_spellings_when_converted_then_none_regresses() {
    let test_cases = [EverydayCorpusTestCase {
        description: "corpora/basics: generated basics, from scripts/generate_basics_corpus.py",
        directory: BASICS_CORPUS,
        expected_regressions: Vec::new(),
        expected_rejections_not_caught: Vec::new(),
    }];

    for test_case in test_cases {
        assert_eq!(
            everyday_changes(test_case.directory, test_case.description),
            test_case.expected_regressions,
            "{}: regressions. If a change is intended, run `{RERECORD_COMMAND}` and commit the corpus with it",
            test_case.description
        );
        assert_eq!(
            everyday_snowflake_rejections_not_caught(test_case.directory),
            test_case.expected_rejections_not_caught,
            "{}",
            test_case.description
        );
    }
}
