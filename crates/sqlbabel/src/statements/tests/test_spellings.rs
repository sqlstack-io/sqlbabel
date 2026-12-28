use std::collections::BTreeSet;

use sqlbabel_evidence::cases::models::{CaseInput, InputColumn};
use sqlbabel_policy::policy::models::EvidenceDialect;
use sqlbabel_syntax::{Dialect, ParseOptions};
use sqlbabel_syntax_snowflake::parse_statements;

use sqlbabel_parse::databricks::parse::main::parse::parse as parse_databricks;

use crate::statements::_helpers::clickhouse_spellings::clickhouse_token_spellings;
use crate::statements::_helpers::databricks_effect_spellings::databricks_effect_spellings;
use crate::statements::_helpers::postgres_effect_spellings::postgres_effect_spellings;
use crate::statements::_helpers::postgres_spellings::{
    postgres_token_spellings, word_joined_calls,
};
use crate::statements::_helpers::spellings::tree_spellings;
use crate::statements::_helpers::sqlite_effect_spellings::sqlite_effect_spellings;
use crate::statements::_helpers::sqlite_spellings::{
    AGGREGATE_PAGE_FUNCTIONS, sqlite_token_spellings,
};
use crate::statements::tests::helpers::{aggregate_page_forms, sqlite_tree_keys};
use crate::statements::tests::test_types::AggregatePageTestCase;
use crate::statements::tests::test_types::{
    EffectSpellingsTestCase, PostgresSpellingsTestCase, SpellingsTestCase, SqliteSpellingsTestCase,
    WordJoinedCallsTestCase,
};

#[test]
fn given_calls_when_reading_spellings_then_each_call_keys_its_full_name_and_shape() {
    let test_cases = [
        SpellingsTestCase {
            description: "a schema-qualified call keys its qualified name",
            sql: "SELECT SNOWFLAKE.CORE.NULL_COUNT(SELECT c FROM t)",
            expected_keys: &[
                "call:SNOWFLAKE.CORE.NULL_COUNT",
                "fn:SNOWFLAKE.CORE.NULL_COUNT",
            ],
        },
        SpellingsTestCase {
            description: "a notification function keys its schema with a scalar argument",
            sql: "SELECT snowflake.notification.text_plain('message')",
            expected_keys: &[
                "call:SNOWFLAKE.NOTIFICATION.TEXT_PLAIN",
                "fn:SNOWFLAKE.NOTIFICATION.TEXT_PLAIN",
            ],
        },
        SpellingsTestCase {
            description: "a call that leaves out its schema keys the empty part, not a two-part name",
            sql: "SELECT SNOWFLAKE..NULL_COUNT(SELECT c FROM t)",
            expected_keys: &["call:SNOWFLAKE..NULL_COUNT"],
        },
        SpellingsTestCase {
            description: "a call qualified by schema alone keys both parts",
            sql: "SELECT analytics.normalize(x, 2) FROM t",
            expected_keys: &["call:ANALYTICS.NORMALIZE"],
        },
        SpellingsTestCase {
            description: "an unqualified call keys its bare name",
            sql: "SELECT NULL_COUNT(c) FROM t",
            expected_keys: &["call:NULL_COUNT"],
        },
        SpellingsTestCase {
            description: "an aggregate before WITHIN GROUP keys its WITHIN GROUP shape beside its call",
            sql: "SELECT PERCENTILE_CONT(0.5) WITHIN GROUP (ORDER BY c) FROM t",
            expected_keys: &["call:PERCENTILE_CONT", "call_within_group:PERCENTILE_CONT"],
        },
        SpellingsTestCase {
            description: "WITHIN GROUP over a window keys the window shape, not WITHIN GROUP",
            sql: "SELECT LISTAGG(c) WITHIN GROUP (ORDER BY c) OVER (PARTITION BY d) FROM t",
            expected_keys: &["call_over:LISTAGG"],
        },
    ];
    for test_case in test_cases {
        let statements =
            parse_statements(test_case.sql, Dialect::Snowflake, &ParseOptions::default())
                .expect("the SQL parses");
        let keys: BTreeSet<String> = statements
            .iter()
            .flat_map(|statement| tree_spellings(statement, EvidenceDialect::Snowflake))
            .collect();
        let calls: Vec<&str> = keys
            .iter()
            .map(String::as_str)
            .filter(|key| key.starts_with("call") || key.starts_with("fn:"))
            .collect();

        assert_eq!(calls, test_case.expected_keys, "{}", test_case.description);
    }
}

#[test]
fn given_postgres_calls_when_reading_their_joining_then_only_names_never_called_with_commas_are_word_joined()
 {
    let test_cases = [
        WordJoinedCallsTestCase {
            description: "FROM, FOR, SIMILAR and PLACING join the arguments of every call of the name",
            sql: "SELECT substring(s FROM 1 FOR 2), substring(s SIMILAR 'a' ESCAPE '#'), overlay(s PLACING 'x' FROM 2) FROM t",
            expected_names: &["OVERLAY", "SUBSTRING"],
        },
        WordJoinedCallsTestCase {
            description: "a comma-separated call of the name beside a word-joined one",
            sql: "SELECT substring(s FROM 2), substring(s, 'a', '#') FROM t",
            expected_names: &[],
        },
        WordJoinedCallsTestCase {
            description: "a query's FROM inside a call joins no arguments",
            sql: "SELECT array(SELECT a FROM u), exists(SELECT 1 FROM u) FROM t",
            expected_names: &[],
        },
        WordJoinedCallsTestCase {
            description: "a FROM inside a nested call or a comma beside it joins nothing at the top level",
            sql: "SELECT upper(substring(s FROM 2)), coalesce(x, 1) FROM t",
            expected_names: &["SUBSTRING"],
        },
    ];
    for test_case in test_cases {
        let names = word_joined_calls(test_case.sql);
        assert_eq!(
            names.iter().map(String::as_str).collect::<Vec<_>>(),
            test_case.expected_names,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_postgres_calls_and_typed_strings_when_reading_spellings_then_each_keys_the_form_it_writes()
{
    let test_cases = [
        PostgresSpellingsTestCase {
            description: "a plain aggregate, ALL, DISTINCT and * each key their aggregate shape",
            sql: "SELECT sum(x), sum(ALL x), count(DISTINCT x), count(*) FROM t",
            columns: &[],
            expected_keys: &[
                "spelling:aggregate_call",
                "spelling:aggregate_all",
                "spelling:aggregate_distinct",
                "spelling:aggregate_star",
            ],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "TABLE and VALUES key their commands where a query starts: first, in parentheses or after a set operator",
            sql: "SELECT * FROM (TABLE a) t UNION ALL VALUES (1)",
            columns: &[],
            expected_keys: &["spelling:table_command", "spelling:values_command"],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "a string starting with a character beyond ASCII keys a quoted string, and U& a unicode string",
            sql: "SELECT 'é😀', U&'d\\0061t'",
            columns: &[],
            expected_keys: &["spelling:quoted_string", "spelling:unicode_string"],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "the VALUES of INSERT keys no command",
            sql: "INSERT INTO t (a) VALUES (1)",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:table_command", "spelling:values_command"],
        },
        PostgresSpellingsTestCase {
            description: "a column qualified by its relation keys a column reference, and OPERATOR(schema.op) an operator call",
            sql: "SELECT input.x, x OPERATOR(pg_catalog.+) 1 FROM input",
            columns: &[],
            expected_keys: &["spelling:qualified_column", "spelling:operator_call"],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "a qualified relation, type or function, a three-part name and a field selection key no column reference",
            sql: "SELECT pg_catalog.abs(x)::pg_catalog.int4, a.b.c, (r).f FROM s.t JOIN s.u ON true",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:qualified_column", "spelling:operator_call"],
        },
        PostgresSpellingsTestCase {
            description: "a join ON keys its form, at its own level past a parenthesised join",
            sql: "SELECT * FROM a JOIN (b JOIN c USING (x)) ON a.x = b.x",
            columns: &[],
            expected_keys: &["spelling:join_on"],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "joins USING columns, NATURAL or CROSS, and DISTINCT ON key no join ON",
            sql: "SELECT DISTINCT ON (x) * FROM a JOIN b USING (x) NATURAL JOIN c CROSS JOIN d WHERE x IN (SELECT 1)",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:join_on"],
        },
        PostgresSpellingsTestCase {
            description: "a call with every argument named keys each separator, one naming after a positional argument keys mixed notation",
            sql: "SELECT make_interval(days => 1, hours := 2), make_date(2020, day => f(1, 2), month => 2) FROM t",
            columns: &[],
            expected_keys: &[
                "spelling:named_arrow",
                "spelling:named_colon_equals",
                "spelling:mixed_notation",
            ],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "positional arguments alone, and a named argument of an inner call, key no outer notation",
            sql: "SELECT make_date(2020, 1, 2), f(g(a => 1)) FROM t",
            columns: &[],
            expected_keys: &["spelling:named_arrow"],
            expected_absent_keys: &["spelling:mixed_notation", "spelling:named_colon_equals"],
        },
        PostgresSpellingsTestCase {
            description: "OVER a definition or a name, after a FILTER, keys the window shape",
            sql: "SELECT sum(x) FILTER (WHERE x > 1) OVER (ORDER BY x), count(*) OVER w FROM t WINDOW w AS (ORDER BY x)",
            columns: &[],
            expected_keys: &[
                "spelling:window_call_definition",
                "spelling:window_star_name",
            ],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "a date or time string keys a datetime literal, an interval string the interval literal",
            sql: "SELECT TIMESTAMP '2016-07-30 12:00', time with time zone '12:00+00', INTERVAL '1 day' FROM t",
            columns: &[],
            expected_keys: &[
                "spelling:datetime_string",
                "spelling:interval_string",
                "spelling:type_timestamp",
                "spelling:type_time_with_time_zone",
                "spelling:type_interval",
            ],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "a cast target keys its type with or without a zone, and an interval's fields",
            sql: "SELECT CAST(x AS timestamp(3) with time zone), x::time, x::interval day to second FROM t",
            columns: &[],
            expected_keys: &[
                "spelling:type_timestamp_with_time_zone",
                "spelling:type_time",
                "spelling:type_interval_fields",
            ],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "the zone of AT TIME ZONE types no literal, and WITHIN GROUP is no plain call",
            sql: "SELECT x AT TIME ZONE 'UTC', mode() WITHIN GROUP (ORDER BY x) FROM t",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:type_string", "spelling:aggregate_call"],
        },
        PostgresSpellingsTestCase {
            description: "an operator beside a date, time or interval column, cast or typed string keys its datetime form",
            sql: "SELECT x1 * x2, -x1, d + 7, x2::date - 1, INTERVAL '1 day' / 2, 3 * interval '1 hour' FROM t",
            columns: &[
                ("x1", "interval"),
                ("x2", "double precision"),
                ("d", "timestamp(3) with time zone"),
            ],
            expected_keys: &[
                "syntax:datetime_star",
                "syntax:datetime_minus",
                "syntax:datetime_plus",
                "syntax:datetime_slash",
            ],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "WITHIN GROUP, ORDER BY among the arguments, SIMILAR and key VALUE pairs key the call's special shape",
            sql: "SELECT rank(1) WITHIN GROUP (ORDER BY x), string_agg(s, ',' ORDER BY s), substring(s SIMILAR 'a' ESCAPE '#'), json_object('k' VALUE 1), json_object('k' : 2) FROM t",
            columns: &[],
            expected_keys: &[
                "call_within_group:RANK",
                "call_ordered:STRING_AGG",
                "call_similar:SUBSTRING",
                "call_key_value:JSON_OBJECT",
            ],
            expected_absent_keys: &["call_ordered:RANK"],
        },
        PostgresSpellingsTestCase {
            description: "plain calls, an ORDER BY inside a nested query or OVER, and a slice's colon key no special shape",
            sql: "SELECT string_agg(s, ','), rank() OVER (ORDER BY x), count((SELECT max(a) FROM u ORDER BY 1)), json_object(ARRAY['a'], a[1:2]), substring(s FROM 1) FROM t",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &[
                "call_ordered:STRING_AGG",
                "call_ordered:RANK",
                "call_ordered:COUNT",
                "call_key_value:JSON_OBJECT",
                "call_similar:SUBSTRING",
                "call_within_group:RANK",
            ],
        },
        PostgresSpellingsTestCase {
            description: "+ - * / between numbers, number columns and casts key the numeric form",
            sql: "SELECT x1 + 1, 2.5 * x1::numeric, x1 / x2, 'a' || x1, 7 - x1",
            columns: &[("x1", "integer"), ("x2", "double precision")],
            expected_keys: &[
                "syntax:numeric_plus",
                "syntax:numeric_star",
                "syntax:numeric_slash",
                "syntax:numeric_minus",
            ],
            expected_absent_keys: &["syntax:datetime_plus"],
        },
        PostgresSpellingsTestCase {
            description: "a datetime or pg_lsn operand, a unary minus, text alone or an operand of unknown type keys no numeric form",
            sql: "SELECT d + 1, 2 * interval '1 hour', -x1, abs(x1) / 2, (x1 + x1) * 3, l - 2, l - l, s / s FROM t",
            columns: &[
                ("x1", "integer"),
                ("d", "date"),
                ("l", "pg_lsn"),
                ("s", "text"),
            ],
            expected_keys: &[
                "syntax:datetime_plus",
                "syntax:datetime_star",
                "syntax:numeric_plus",
            ],
            expected_absent_keys: &[
                "syntax:numeric_star",
                "syntax:numeric_minus",
                "syntax:numeric_slash",
            ],
        },
        PostgresSpellingsTestCase {
            description: "a text column or a cast to text beside a number keys no numeric form; an untyped string literal does",
            sql: "SELECT s + 1, x1::text * 2, 3 / s::varchar, '1' - 2 FROM t",
            columns: &[("x1", "integer"), ("s", "text")],
            expected_keys: &["syntax:numeric_minus"],
            expected_absent_keys: &[
                "syntax:numeric_plus",
                "syntax:numeric_star",
                "syntax:numeric_slash",
            ],
        },
        PostgresSpellingsTestCase {
            description: "N'...' is the scanner's NCHAR '...', a typed string, and a positional argument after a named one is mixed notation",
            sql: "SELECT N'ab ', make_interval(days => 1, x1) FROM t",
            columns: &[("x1", "integer")],
            expected_keys: &[
                "spelling:type_string",
                "spelling:mixed_notation",
                "spelling:named_arrow",
            ],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "an operator PostgreSQL resolves for no operand types keys every form of its spelling, prefix apart",
            sql: "SELECT - s, x1 - s, s + x1, s * 2.5, ~ s, x1 @@ p FROM t",
            columns: &[("x1", "integer"), ("s", "text"), ("p", "jsonpath")],
            expected_keys: &[
                "syntax:unresolved_prefix_minus",
                "syntax:unresolved_minus",
                "syntax:unresolved_plus",
                "syntax:unresolved_star",
                "syntax:unresolved_prefix_tilde",
                "syntax:unresolved_at_at",
            ],
            expected_absent_keys: &["syntax:numeric_minus", "syntax:numeric_plus"],
        },
        PostgresSpellingsTestCase {
            description: "operands PostgreSQL resolves, an untyped literal, or operands reached by a tighter operator key no unresolved form",
            sql: "SELECT - x1, x1 - 2, s || s, s ~ 'a', '1' - x1, d - x1, s::int - 1, x1 * s - 1, s - 1 AT TIME ZONE 'UTC', n - q FROM t",
            columns: &[
                ("x1", "integer"),
                ("s", "text"),
                ("d", "date"),
                ("n", "numeric(10, 2)"),
                ("q", "no_such_type"),
            ],
            expected_keys: &[],
            expected_absent_keys: &[
                "syntax:unresolved_prefix_minus",
                "syntax:unresolved_minus",
                "syntax:unresolved_bar_bar",
                "syntax:unresolved_tilde",
            ],
        },
        PostgresSpellingsTestCase {
            description: "a minus opening a number column or a cast to a number is numeric negation",
            sql: "SELECT - x1, (- n::numeric) FROM t",
            columns: &[("x1", "integer"), ("n", "text")],
            expected_keys: &["syntax:numeric_prefix_minus"],
            expected_absent_keys: &["syntax:numeric_minus", "syntax:unresolved_prefix_minus"],
        },
        PostgresSpellingsTestCase {
            description: "a minus before a number literal is part of the constant, and one between operands or before a text column negates no number",
            sql: "SELECT -1, - 2.5, x1 - 1, - s FROM t",
            columns: &[("x1", "integer"), ("s", "text")],
            expected_keys: &["syntax:numeric_minus", "syntax:unresolved_prefix_minus"],
            expected_absent_keys: &["syntax:numeric_prefix_minus"],
        },
        PostgresSpellingsTestCase {
            description: "a minus after a date or number column, before a number column, subtracts and negates nothing",
            sql: "SELECT d - x1, x1 - x2 FROM t",
            columns: &[("d", "date"), ("x1", "integer"), ("x2", "integer")],
            expected_keys: &["syntax:numeric_minus"],
            expected_absent_keys: &["syntax:numeric_prefix_minus"],
        },
        PostgresSpellingsTestCase {
            description: "a collation COLLATE names is no column reference",
            sql: "SELECT v COLLATE s.c1 < 'a' FROM w",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:qualified_column"],
        },
        PostgresSpellingsTestCase {
            description: "a column definition's qualified type is no column reference",
            sql: "CREATE TABLE u (a s.d)",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:qualified_column"],
        },
        PostgresSpellingsTestCase {
            description: "the view REFRESH MATERIALIZED VIEW names is no column reference",
            sql: "REFRESH MATERIALIZED VIEW s.mv",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:qualified_column"],
        },
        PostgresSpellingsTestCase {
            description: "a parenthesised list in an expression is a row constructor",
            sql: "SELECT (x1, 2) = (1, 2), ARRAY[(1, 'a')] FROM t WHERE (x1, x1) IN ((1, 1))",
            columns: &[("x1", "integer")],
            expected_keys: &["spelling:row_constructor"],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "VALUES rows, column lists, IN lists, DISTINCT ON and a subquery are no row constructor",
            sql: "INSERT INTO t (a, b) SELECT DISTINCT ON (a, b) a, b FROM (VALUES (1, 2), (3, 4)) AS v(a, b) WHERE a IN (1, 2) AND b = (SELECT max(a), 1 FROM t)",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:row_constructor"],
        },
        PostgresSpellingsTestCase {
            description: "a field selected from a parenthesised row keys field selection; a qualified column does not",
            sql: "SELECT (i).x1, (i).* FROM t WHERE t.x1 > 0",
            columns: &[],
            expected_keys: &["spelling:field_selection", "spelling:qualified_column"],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "the column COMMENT ON COLUMN names is neither a column reference nor a field selection",
            sql: "COMMENT ON COLUMN t.b IS 'b'",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:qualified_column", "spelling:field_selection"],
        },
        PostgresSpellingsTestCase {
            description: "|| and @> beside an array or a JSON column key the operator form of that type, not the string or other one",
            sql: "SELECT a || b, a @> b, j || '{}', j - 'k', j <@ jsonb '{}', s || 'x' FROM t",
            columns: &[
                ("a", "integer[]"),
                ("b", "integer[]"),
                ("j", "jsonb"),
                ("s", "text"),
            ],
            expected_keys: &[
                "syntax:array_bar_bar",
                "syntax:array_at_gt",
                "syntax:json_bar_bar",
                "syntax:json_minus",
                "syntax:json_lt_at",
                "spelling:op_at_gt",
            ],
            expected_absent_keys: &[
                "syntax:datetime_minus",
                "syntax:json_at_gt",
                "syntax:array_lt_at",
            ],
        },
        PostgresSpellingsTestCase {
            description: "an operator beside a geometric column or typed string keys its geometric form, unary ones included, and not beside a number",
            sql: "SELECT p <-> point '(1,2)', b ?# b, @-@ l, # p, n << 2, n # 3 FROM t",
            columns: &[
                ("p", "point"),
                ("b", "box"),
                ("l", "lseg"),
                ("n", "integer"),
            ],
            expected_keys: &[
                "syntax:geometry_lt_minus_gt",
                "syntax:geometry_qmark_hash",
                "syntax:geometry_at_minus_at",
                "syntax:geometry_hash",
            ],
            expected_absent_keys: &["syntax:geometry_lt_lt"],
        },
        PostgresSpellingsTestCase {
            description: "an operator beside a network or range column or cast keys its form, unary ~ and -|- included, and not beside a number or text",
            sql: "SELECT a <<= cidr '10.0.0.0/8', ~ m, r -|- '[1,2)'::int4range, mr * mr, n & 3, s ~ 'x' FROM t",
            columns: &[
                ("a", "inet"),
                ("m", "macaddr8"),
                ("r", "int4range"),
                ("mr", "datemultirange"),
                ("n", "integer"),
                ("s", "text"),
            ],
            expected_keys: &[
                "syntax:network_lt_lt_eq",
                "syntax:network_tilde",
                "syntax:range_minus_bar_minus",
                "syntax:range_star",
            ],
            expected_absent_keys: &[
                "syntax:network_amp",
                "syntax:range_tilde",
                "syntax:datetime_star",
            ],
        },
        PostgresSpellingsTestCase {
            description: "IN, NOT IN, ANY, SOME and ALL over a subquery key their value or row form; IN over a list keys the list form",
            sql: "SELECT x IN (SELECT y FROM u), (x, y) NOT IN (SELECT y, x FROM u), x <> ANY (SELECT y FROM u), ROW(x, y) = SOME (SELECT y, x FROM u), coalesce(x, y) < ALL (SELECT y FROM u), x NOT IN (1, 2) FROM t",
            columns: &[],
            expected_keys: &[
                "spelling:in_query",
                "spelling:row_not_in_query",
                "spelling:any_query",
                "spelling:row_some_query",
                "spelling:all_query",
                "spelling:not_in",
            ],
            expected_absent_keys: &[
                "spelling:in",
                "spelling:not_in_query",
                "spelling:row_all_query",
                "spelling:scalar_subquery",
            ],
        },
        PostgresSpellingsTestCase {
            description: "ANY, SOME and ALL after a comparison over anything but a subquery, however parenthesised, key their array forms",
            sql: "SELECT x = ANY (a), x < SOME ('{1,2}'), x <> ALL (ARRAY[1, 2]), x = ANY ((SELECT y FROM u)), x LIKE ANY (b) FROM t",
            columns: &[],
            expected_keys: &[
                "spelling:any_array",
                "spelling:some_array",
                "spelling:all_array",
            ],
            expected_absent_keys: &["spelling:any_query", "spelling:all_query"],
        },
        PostgresSpellingsTestCase {
            description: "ALL after UNION, INTERSECT or EXCEPT quantifies the set operation, not a comparison with the subquery after it",
            sql: "SELECT x FROM t UNION ALL (SELECT y FROM u) INTERSECT ALL (SELECT y FROM u) EXCEPT ALL (SELECT y FROM u)",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:all_query", "spelling:all_array"],
        },
        PostgresSpellingsTestCase {
            description: "a row beside a comparison keys the row or subquery comparison, IS DISTINCT FROM its row form, and a lone subquery the scalar one",
            sql: "SELECT (x, y) < (1, 2), ROW(x, y) IS NOT DISTINCT FROM ROW(1, NULL), (x, y) = (SELECT 1, 2), (SELECT max(y) FROM u), (x + 1) < (2) FROM t",
            columns: &[],
            expected_keys: &[
                "spelling:row_comparison",
                "spelling:row_not_distinct",
                "spelling:row_query_comparison",
                "spelling:scalar_subquery",
            ],
            expected_absent_keys: &["spelling:row_distinct"],
        },
        PostgresSpellingsTestCase {
            description: "OVERLAPS keys its length form where a period's second value is an interval column, an INTERVAL string or a cast to interval",
            sql: "SELECT (a, n) OVERLAPS (b, c), (a, INTERVAL '1 day') OVERLAPS (b, c), (a, b) OVERLAPS (c, '1 day'::interval) FROM t",
            columns: &[
                ("a", "timestamp"),
                ("b", "timestamp"),
                ("c", "timestamp"),
                ("n", "interval"),
            ],
            expected_keys: &["spelling:overlaps_length"],
            expected_absent_keys: &["spelling:overlaps"],
        },
        PostgresSpellingsTestCase {
            description: "OVERLAPS of two ends in each period keys its two-ends form, a timestamp column being no length",
            sql: "SELECT (a, b) OVERLAPS (c, a + n) FROM t",
            columns: &[
                ("a", "timestamp"),
                ("b", "timestamp"),
                ("c", "timestamp"),
                ("n", "interval"),
            ],
            expected_keys: &["spelling:overlaps"],
            expected_absent_keys: &["spelling:overlaps_length"],
        },
        PostgresSpellingsTestCase {
            description: "a call's parenthesis and a single parenthesised value are no row, and EXISTS takes no scalar subquery",
            sql: "SELECT greatest(x, y) = least(x, y), (x) = (y), EXISTS (SELECT 1 FROM u) FROM t",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:row_comparison", "spelling:scalar_subquery"],
        },
        PostgresSpellingsTestCase {
            description: "the SQL/JSON calls key their names, and a cast to json or jsonb its type",
            sql: "SELECT JSON(x), json_scalar(x), JSON_SERIALIZE(x), json_array(), json_object(), x::json, CAST(x AS jsonb) FROM t",
            columns: &[],
            expected_keys: &[
                "spelling:sql_json",
                "spelling:sql_json_scalar",
                "spelling:sql_json_serialize",
                "spelling:sql_json_array",
                "spelling:sql_json_object",
                "spelling:type_json",
                "spelling:type_jsonb",
            ],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "the SQL/JSON query functions and aggregates key their names, and plain JSON aggregates key none",
            sql: "SELECT json_exists(x, '$'), JSON_VALUE(x, '$'), json_query(x, '$'), json_arrayagg(x), json_objectagg(k : x), json_agg(x), json_object_agg(k, x) FROM t",
            columns: &[],
            expected_keys: &[
                "spelling:sql_json_exists",
                "spelling:sql_json_value",
                "spelling:sql_json_query",
                "spelling:sql_json_arrayagg",
                "spelling:sql_json_objectagg",
            ],
            expected_absent_keys: &["spelling:sql_json_array", "spelling:sql_json_object"],
        },
        PostgresSpellingsTestCase {
            description: "an operator beside a tsvector or tsquery column or cast keys its text search form, and not beside text alone",
            sql: "SELECT v @@ q, q || q, q && CAST('a' AS tsquery), q <-> q, q @> q, q <@ q, s || s FROM t",
            columns: &[("v", "tsvector"), ("q", "tsquery"), ("s", "text")],
            expected_keys: &[
                "syntax:textsearch_at_at",
                "syntax:textsearch_bar_bar",
                "syntax:textsearch_amp_amp",
                "syntax:textsearch_lt_minus_gt",
                "syntax:textsearch_at_gt",
                "syntax:textsearch_lt_at",
            ],
            expected_absent_keys: &["syntax:array_bar_bar", "syntax:geometry_lt_minus_gt"],
        },
        PostgresSpellingsTestCase {
            description: "the XML constructors and JSON_TABLE, which the grammar writes as keyword calls, key their names",
            sql: "SELECT XMLCONCAT(x, x), xmlelement(name a, x), xmlforest(x), xmlpi(name p), XMLSERIALIZE(CONTENT x AS text) FROM t, json_table(j, '$' COLUMNS (k text)) AS jt",
            columns: &[],
            expected_keys: &[
                "spelling:sql_xmlconcat",
                "spelling:sql_xmlelement",
                "spelling:sql_xmlforest",
                "spelling:sql_xmlpi",
                "spelling:sql_xmlserialize",
                "spelling:sql_json_table",
            ],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "a JSON or array column cast or subscripted beside an operator, a CTE's subquery and json_object of arrays key no JSON, array or SQL/JSON form",
            sql: "WITH u AS (SELECT 1), v AS MATERIALIZED (SELECT 2) SELECT 'a' || j::text, 'x' || a[1], json_object(ARRAY['k', 'v']), x UNION DISTINCT (SELECT 2) FROM t",
            columns: &[("j", "jsonb"), ("a", "text[]")],
            expected_keys: &[],
            expected_absent_keys: &[
                "syntax:json_bar_bar",
                "syntax:array_bar_bar",
                "spelling:sql_json_object",
                "spelling:scalar_subquery",
            ],
        },
        PostgresSpellingsTestCase {
            description: "merge_action() in MERGE RETURNING keys its own form, which the tree reads as a bare keyword call",
            sql: "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN DELETE RETURNING merge_action(), t.a",
            columns: &[],
            expected_keys: &["spelling:merge_action"],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "another bare keyword call in MERGE RETURNING, and a column named merge_action, key no merge_action",
            sql: "MERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN DELETE RETURNING CURRENT_DATE, current_user, s.merge_action",
            columns: &[],
            expected_keys: &[],
            expected_absent_keys: &["spelling:merge_action"],
        },
        PostgresSpellingsTestCase {
            description: "a subquery after SELECT DISTINCT is a scalar subquery",
            sql: "SELECT DISTINCT (SELECT max(y) FROM u) FROM t",
            columns: &[],
            expected_keys: &["spelling:scalar_subquery"],
            expected_absent_keys: &[],
        },
        PostgresSpellingsTestCase {
            description: "numeric arithmetic, and a datetime column away from the operator, key no datetime form",
            sql: "SELECT x2 * 2 + 1 - x2 / 3, extract(day FROM x1) FROM t",
            columns: &[("x1", "interval"), ("x2", "double precision")],
            expected_keys: &[],
            expected_absent_keys: &[
                "syntax:datetime_star",
                "syntax:datetime_plus",
                "syntax:datetime_minus",
                "syntax:datetime_slash",
            ],
        },
    ];
    for test_case in test_cases {
        let inputs: Vec<CaseInput> = test_case
            .columns
            .iter()
            .map(|(name, data_type)| CaseInput {
                column: InputColumn {
                    name: (*name).to_owned(),
                    data_type: (*data_type).to_owned(),
                },
                cells: Vec::new(),
            })
            .collect();
        let keys = postgres_token_spellings(test_case.sql, &inputs);
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            present, test_case.expected_keys,
            "{}: {keys:?}",
            test_case.description
        );
    }
}

#[test]
fn given_effect_statements_when_reading_spellings_then_each_keys_the_statement_form_it_is() {
    let test_cases = [
        EffectSpellingsTestCase {
            description: "RENAME COLUMN and RENAME without COLUMN rename a column, RENAME TO the table",
            sql: "ALTER TABLE t RENAME COLUMN b TO c;\nALTER TABLE t RENAME a TO z",
            expected_keys: &["spelling:stmt_alter_table_rename_column"],
            expected_absent_keys: &["spelling:stmt_alter_table_rename_to"],
        },
        EffectSpellingsTestCase {
            description: "ALTER TABLE ... RENAME TO renames the table",
            sql: "ALTER TABLE IF EXISTS t RENAME TO u",
            expected_keys: &["spelling:stmt_alter_table_rename_to"],
            expected_absent_keys: &["spelling:stmt_alter_table_rename_column"],
        },
        EffectSpellingsTestCase {
            description: "ROLLBACK TO a savepoint is not ROLLBACK",
            sql: "BEGIN;\nSAVEPOINT p;\nROLLBACK TO p",
            expected_keys: &[
                "spelling:stmt_begin",
                "spelling:stmt_rollback_to_savepoint",
                "spelling:stmt_savepoint",
            ],
            expected_absent_keys: &["spelling:stmt_rollback"],
        },
        EffectSpellingsTestCase {
            description: "CREATE TABLE with a column list stays the column form; AS a query is CTAS",
            sql: "CREATE TABLE u (a integer DEFAULT 1);\nCREATE TABLE w (a) AS SELECT 1",
            expected_keys: &[
                "spelling:stmt_create_table",
                "spelling:stmt_create_table_as",
            ],
            expected_absent_keys: &["spelling:stmt_create_table_of"],
        },
        EffectSpellingsTestCase {
            description: "CREATE TYPE AS RANGE is the range form, not the composite one; AS ENUM stays the enum form",
            sql: "CREATE TYPE floatrange AS RANGE (subtype = float8);\nCREATE TYPE mood AS ENUM ('ok')",
            expected_keys: &[
                "spelling:stmt_create_type_range",
                "spelling:stmt_create_type_enum",
            ],
            expected_absent_keys: &["spelling:stmt_create_type_composite"],
        },
        EffectSpellingsTestCase {
            description: "ADD of a constraint USING INDEX is its own form; USING INDEX TABLESPACE is a plain ADD",
            sql: "ALTER TABLE t ADD CONSTRAINT u UNIQUE USING INDEX i;\nALTER TABLE t ADD PRIMARY KEY USING INDEX j",
            expected_keys: &["spelling:stmt_alter_table_add_constraint_using_index"],
            expected_absent_keys: &["spelling:stmt_alter_table_add_constraint"],
        },
        EffectSpellingsTestCase {
            description: "a constraint whose index names a tablespace is a plain ADD of a constraint",
            sql: "ALTER TABLE t ADD PRIMARY KEY (a) USING INDEX TABLESPACE ts",
            expected_keys: &["spelling:stmt_alter_table_add_constraint"],
            expected_absent_keys: &["spelling:stmt_alter_table_add_constraint_using_index"],
        },
        EffectSpellingsTestCase {
            description: "ADD of a constraint is not ADD COLUMN, and ALTER COLUMN TYPE is its own form",
            sql: "ALTER TABLE t ADD CONSTRAINT c CHECK (a > 0);\nALTER TABLE t ALTER a SET DATA TYPE bigint",
            expected_keys: &[
                "spelling:stmt_alter_table_add_constraint",
                "spelling:stmt_alter_table_type",
            ],
            expected_absent_keys: &["spelling:stmt_alter_table_add_column"],
        },
        EffectSpellingsTestCase {
            description: "a dotted name after INTO is schema-qualified; a column reference after ON is not",
            sql: "INSERT INTO k.u VALUES (1);\nMERGE INTO t USING s ON t.a = s.a WHEN MATCHED THEN DELETE",
            expected_keys: &["spelling:schema_qualified_name"],
            expected_absent_keys: &["spelling:database_qualified_name"],
        },
        EffectSpellingsTestCase {
            description: "a serial column of a created table keys its pseudo-type; a materialized view is no view",
            sql: "CREATE TABLE u (id bigserial, b text);\nCREATE MATERIALIZED VIEW m AS SELECT 1",
            expected_keys: &["spelling:stmt_create_table", "spelling:type_bigserial"],
            expected_absent_keys: &["spelling:type_serial", "spelling:stmt_create_view"],
        },
        EffectSpellingsTestCase {
            description: "a function's signature keys its pseudo-types, a string body's words and a table's columns do not",
            sql: "CREATE OR REPLACE FUNCTION f(x anyelement, y anycompatiblearray) RETURNS void LANGUAGE sql AS 'SELECT record';\nCREATE TABLE record (void integer)",
            expected_keys: &[
                "spelling:type_anyelement",
                "spelling:type_anycompatiblearray",
                "spelling:type_void",
            ],
            expected_absent_keys: &["spelling:type_record", "spelling:type_anyarray"],
        },
        EffectSpellingsTestCase {
            description: "a BEGIN ATOMIC body's statements and its END stay in the CREATE, even after a CASE ... END",
            sql: "CREATE FUNCTION f(a int) RETURNS int BEGIN ATOMIC SELECT CASE WHEN a > 0 THEN a END; END;\nCREATE FUNCTION g() RETURNS int BEGIN ATOMIC END;\nDROP FUNCTION g",
            expected_keys: &[
                "spelling:stmt_create_function_atomic",
                "spelling:stmt_drop_function",
            ],
            expected_absent_keys: &[
                "spelling:stmt_end",
                "spelling:stmt_create_function_return",
                "spelling:stmt_create_function",
            ],
        },
        EffectSpellingsTestCase {
            description: "a RETURN body and a string body are two forms; RETURNS NULL ON NULL INPUT is no RETURN body",
            sql: "CREATE FUNCTION f(a int) RETURNS int RETURN a;\nCREATE FUNCTION g(a int) RETURNS int RETURNS NULL ON NULL INPUT LANGUAGE sql AS 'SELECT a'",
            expected_keys: &[
                "spelling:stmt_create_function_return",
                "spelling:stmt_create_function",
            ],
            expected_absent_keys: &["spelling:stmt_create_function_atomic"],
        },
        EffectSpellingsTestCase {
            description: "DROP, RENAME and SET SCHEMA of a function or routine, and a function's NULL-input behaviour, are forms; its volatility is not",
            sql: "ALTER FUNCTION f(int) RENAME TO g;\nALTER ROUTINE g SET SCHEMA s;\nALTER FUNCTION s.g(int) RETURNS NULL ON NULL INPUT RESTRICT;\nALTER FUNCTION h IMMUTABLE;\nDROP ROUTINE s.g;\nDROP FUNCTION IF EXISTS h(int)",
            expected_keys: &[
                "spelling:stmt_alter_function_rename_to",
                "spelling:stmt_alter_routine_set_schema",
                "spelling:stmt_alter_function_null_input",
                "spelling:stmt_drop_routine",
                "spelling:stmt_drop_function",
            ],
            expected_absent_keys: &[
                "spelling:stmt_alter_routine_rename_to",
                "spelling:stmt_alter_function_set_schema",
            ],
        },
        EffectSpellingsTestCase {
            description: "DISCARD of any kind is one form; DEALLOCATE is another",
            sql: "DISCARD TEMP;\nDISCARD ALL",
            expected_keys: &["spelling:stmt_discard"],
            expected_absent_keys: &["spelling:stmt_deallocate"],
        },
        EffectSpellingsTestCase {
            description: "SET TIME ZONE, SET of a parameter and SET ROLE are three forms, the last none here",
            sql: "SET TIME ZONE 'UTC';\nSET LOCAL TimeZone = 'UTC';\nSET ROLE r",
            expected_keys: &["spelling:stmt_set_parameter", "spelling:stmt_set_time_zone"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "SET TRANSACTION, its SNAPSHOT and SET SESSION CHARACTERISTICS are three forms, none a parameter",
            sql: "SET TRANSACTION READ WRITE;\nSET TRANSACTION SNAPSHOT '1';\nSET SESSION CHARACTERISTICS AS TRANSACTION READ WRITE",
            expected_keys: &[
                "spelling:stmt_set_transaction",
                "spelling:stmt_set_transaction_snapshot",
                "spelling:stmt_set_session_characteristics",
            ],
            expected_absent_keys: &["spelling:stmt_set_parameter"],
        },
        EffectSpellingsTestCase {
            description: "domains, collations and materialized views are created, renamed, moved and dropped as forms of their own; their other actions are none of these",
            sql: "CREATE DOMAIN d AS integer;\nALTER DOMAIN d RENAME TO e;\nALTER DOMAIN e SET SCHEMA s;\nALTER DOMAIN s.e ADD CONSTRAINT k CHECK (VALUE > 0);\nDROP DOMAIN s.e;\nCREATE COLLATION c1 FROM \"C\";\nCREATE COLLATION c3 (locale = 'C');\nALTER COLLATION c1 RENAME TO c2;\nALTER COLLATION c2 SET SCHEMA s;\nDROP COLLATION s.c2;\nCREATE MATERIALIZED VIEW mv AS SELECT 1 AS a;\nALTER MATERIALIZED VIEW mv RENAME COLUMN a TO b;\nALTER MATERIALIZED VIEW mv RENAME TO mv2;\nALTER MATERIALIZED VIEW mv2 SET SCHEMA s;\nALTER MATERIALIZED VIEW s.mv2 SET TABLESPACE x;\nREFRESH MATERIALIZED VIEW s.mv2;\nDROP MATERIALIZED VIEW s.mv2",
            expected_keys: &[
                "spelling:stmt_create_domain",
                "spelling:stmt_alter_domain_rename_to",
                "spelling:stmt_alter_domain_set_schema",
                "spelling:stmt_drop_domain",
                "spelling:stmt_create_collation_from",
                "spelling:stmt_alter_collation_rename_to",
                "spelling:stmt_alter_collation_set_schema",
                "spelling:stmt_drop_collation",
                "spelling:stmt_create_materialized_view",
                "spelling:stmt_alter_materialized_view_rename_column",
                "spelling:stmt_alter_materialized_view_rename_to",
                "spelling:stmt_alter_materialized_view_set_schema",
                "spelling:stmt_refresh_materialized_view",
                "spelling:stmt_drop_materialized_view",
            ],
            expected_absent_keys: &[
                "spelling:stmt_create_view",
                "spelling:stmt_drop_view",
                "spelling:stmt_alter_view_rename_to",
                "spelling:stmt_alter_view_set_schema",
            ],
        },
        EffectSpellingsTestCase {
            description: "ALTER TYPE's actions are a form each by their first action; its OWNER TO is none",
            sql: "ALTER TYPE mood ADD VALUE 'great' BEFORE 'ok';\nALTER TYPE mood RENAME VALUE 'ok' TO 'fine';\nALTER TYPE comp RENAME ATTRIBUTE a TO z;\nALTER TYPE comp ALTER ATTRIBUTE b TYPE bigint, ADD ATTRIBUTE e date;\nALTER TYPE comp DROP ATTRIBUTE IF EXISTS zz;\nALTER TYPE mood RENAME TO feeling;\nALTER TYPE feeling SET SCHEMA s;\nALTER TYPE s.feeling OWNER TO r",
            expected_keys: &[
                "spelling:stmt_alter_type_add_value",
                "spelling:stmt_alter_type_rename_value",
                "spelling:stmt_alter_type_rename_attribute",
                "spelling:stmt_alter_type_alter_attribute",
                "spelling:stmt_alter_type_drop_attribute",
                "spelling:stmt_alter_type_rename_to",
                "spelling:stmt_alter_type_set_schema",
            ],
            expected_absent_keys: &["spelling:stmt_alter_type_add_attribute"],
        },
        EffectSpellingsTestCase {
            description: "a typed table's OF and NOT OF and turning row-level security off are forms; turning it on is not one here",
            sql: "ALTER TABLE u OF comp;\nALTER TABLE u NOT OF;\nALTER TABLE t DISABLE ROW LEVEL SECURITY;\nALTER TABLE t ENABLE ROW LEVEL SECURITY",
            expected_keys: &[
                "spelling:stmt_alter_table_of",
                "spelling:stmt_alter_table_not_of",
                "spelling:stmt_alter_table_disable_row_level_security",
            ],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "DECLARE, FETCH, MOVE and CLOSE of a cursor are four forms",
            sql: "BEGIN;\nDECLARE c CURSOR FOR SELECT 1 AS a ORDER BY a;\nMOVE 1 IN c;\nFETCH ALL FROM c;\nCLOSE ALL;\nCOMMIT",
            expected_keys: &[
                "spelling:stmt_declare",
                "spelling:stmt_move",
                "spelling:stmt_fetch",
                "spelling:stmt_close",
            ],
            expected_absent_keys: &[],
        },
    ];
    for test_case in test_cases {
        let keys = postgres_effect_spellings(test_case.sql);
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            present, test_case.expected_keys,
            "{}: {keys:?}",
            test_case.description
        );
    }
}

#[test]
fn given_sqlite_clauses_the_tree_reads_as_others_when_reading_spellings_then_each_keys_its_own_form()
 {
    let test_cases = [
        SqliteSpellingsTestCase {
            description: "a comma between the relations of a FROM, after a subquery too",
            sql: "SELECT * FROM (SELECT a, b FROM t) AS s, u",
            expected_keys: &["spelling:from_comma"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "commas in a select list, a call, an IN list, USING and ORDER BY join no relations",
            sql: "SELECT a, coalesce(a, 1) FROM t JOIN u USING (a, b) WHERE a IN (1, 2) ORDER BY a, b",
            expected_keys: &[],
            expected_absent_keys: &["spelling:from_comma"],
        },
        SqliteSpellingsTestCase {
            description: "a comma in a subquery's FROM, inside an outer select list",
            sql: "SELECT (SELECT count(*) FROM t, u) AS n, a FROM t",
            expected_keys: &["spelling:from_comma"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "an aggregate's FILTER, and a window frame of ROWS",
            sql: "SELECT count(*) FILTER (WHERE a > 0), sum(a) OVER (ORDER BY b ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM t",
            expected_keys: &["spelling:aggregate_filter", "spelling:window_frame"],
            expected_absent_keys: &["spelling:from_comma"],
        },
        SqliteSpellingsTestCase {
            description: "a frame of RANGE starting UNBOUNDED",
            sql: "SELECT sum(a) OVER (ORDER BY b RANGE UNBOUNDED PRECEDING) FROM t",
            expected_keys: &["spelling:window_frame"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a column named filter or rows is no FILTER clause or frame",
            sql: "SELECT filter, rows FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:aggregate_filter", "spelling:window_frame"],
        },
        SqliteSpellingsTestCase {
            description: "a comma after IS DISTINCT FROM in the select list joins no relations",
            sql: "SELECT a IS NOT DISTINCT FROM b, c FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:from_comma"],
        },
        SqliteSpellingsTestCase {
            description: "a column named range compared BETWEEN is no frame outside a window",
            sql: "SELECT * FROM t WHERE range BETWEEN 1 AND 5",
            expected_keys: &[],
            expected_absent_keys: &["spelling:window_frame"],
        },
        SqliteSpellingsTestCase {
            description: "a frame in a WINDOW clause's definition, after another window",
            sql: "SELECT sum(a) OVER w FROM t WINDOW v AS (ORDER BY a), w AS (ORDER BY b ROWS 1 PRECEDING)",
            expected_keys: &["spelling:window_frame"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "subqueries read as relations after FROM, JOIN and a FROM comma",
            sql: "SELECT * FROM (SELECT 1) AS s JOIN (VALUES (2)) AS v, (WITH c AS (SELECT 3) SELECT * FROM c) AS w",
            expected_keys: &["spelling:from_comma", "spelling:from_subquery"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a subquery after IS DISTINCT FROM is no relation",
            sql: "SELECT a IS DISTINCT FROM (SELECT 1) AS x FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:from_subquery"],
        },
        SqliteSpellingsTestCase {
            description: "a JOIN led by its keywords, in any order, is a keyword join",
            sql: "SELECT * FROM t LEFT OUTER JOIN u ON t.a = u.a NATURAL JOIN v",
            expected_keys: &["spelling:join_keyword"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a bare JOIN and a comma join are no keyword join",
            sql: "SELECT * FROM t JOIN u ON t.a = u.a, v",
            expected_keys: &[],
            expected_absent_keys: &["spelling:join_keyword"],
        },
        SqliteSpellingsTestCase {
            description: "a scalar subquery, an IN subquery and a nested join read no subquery as a relation",
            sql: "SELECT (SELECT 1) AS x FROM (t JOIN u USING (a)) WHERE a IN (SELECT 1)",
            expected_keys: &[],
            expected_absent_keys: &["spelling:from_subquery"],
        },
    ];
    for test_case in test_cases {
        let keys = sqlite_token_spellings(test_case.sql);
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            present, test_case.expected_keys,
            "{}: {keys:?}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_effect_statements_when_reading_spellings_then_each_keys_the_statement_form_it_is()
 {
    let test_cases = [
        EffectSpellingsTestCase {
            description: "a parenthesized column list is the ADD or DROP COLUMNS form; one bare column is ALTER TABLE's own",
            sql: "ALTER TABLE t ADD COLUMNS (c INT, d STRING);\nALTER TABLE t DROP COLUMN c",
            expected_keys: &[
                "spelling:stmt_alter_table_add_columns",
                "spelling:stmt_alter_table_drop_column",
            ],
            expected_absent_keys: &[
                "spelling:stmt_alter_table_add_column",
                "spelling:stmt_alter_table_drop_columns",
            ],
        },
        EffectSpellingsTestCase {
            description: "ADD COLUMN with parentheses is the ADD COLUMNS form; DROP COLUMNS (...) the DROP COLUMNS form",
            sql: "ALTER TABLE t ADD COLUMN (c INT);\nALTER TABLE t DROP COLUMNS IF EXISTS (c, d)",
            expected_keys: &[
                "spelling:stmt_alter_table_add_columns",
                "spelling:stmt_alter_table_drop_columns",
            ],
            expected_absent_keys: &[
                "spelling:stmt_alter_table_add_column",
                "spelling:stmt_alter_table_drop_column",
            ],
        },
        EffectSpellingsTestCase {
            description: "CHANGE COLUMN is not ALTER COLUMN, and a constraint is not a column",
            sql: "ALTER TABLE t CHANGE COLUMN c COMMENT 'x';\nALTER TABLE t ADD CONSTRAINT k PRIMARY KEY (a)",
            expected_keys: &[
                "spelling:stmt_alter_table_add_constraint",
                "spelling:stmt_alter_table_change_column",
            ],
            expected_absent_keys: &[
                "spelling:stmt_alter_table_add_column",
                "spelling:stmt_alter_table_alter_column",
            ],
        },
        EffectSpellingsTestCase {
            description: "CREATE TABLE LIKE is its own form; a primary key and the table clauses each key theirs",
            sql: "CREATE TABLE u LIKE t;\nCREATE TABLE w (a INT NOT NULL, CONSTRAINT k PRIMARY KEY (a)) PARTITIONED BY (a) TBLPROPERTIES ('x' = '1')",
            expected_keys: &[
                "spelling:stmt_create_table",
                "spelling:stmt_create_table_like",
                "spelling:stmt_partitioned_by",
                "spelling:stmt_table_constraint",
                "spelling:stmt_tblproperties",
            ],
            expected_absent_keys: &["spelling:stmt_cluster_by"],
        },
        EffectSpellingsTestCase {
            description: "INSERT OVERWRITE wins over its column list, BY NAME over VALUES, and DEFAULT in VALUES is its own form",
            sql: "INSERT OVERWRITE t (a) VALUES (1);\nINSERT INTO t BY NAME SELECT 1 AS a;\nINSERT INTO t VALUES (DEFAULT, 1)",
            expected_keys: &[
                "spelling:stmt_insert_by_name",
                "spelling:stmt_insert_overwrite",
                "spelling:stmt_insert_values_default",
            ],
            expected_absent_keys: &["spelling:stmt_insert_into"],
        },
        EffectSpellingsTestCase {
            description: "SET VAR of a list from a query, SET VAR of one value, and the two time zone spellings are four forms",
            sql: "SET VAR (x, y) = (SELECT 1, 2);\nSET VARIABLE x = 3;\nSET TIME ZONE 'UTC';\nSET TIMEZONE = 'UTC'",
            expected_keys: &[
                "spelling:stmt_set_time_zone",
                "spelling:stmt_set_timezone",
                "spelling:stmt_set_variable",
                "spelling:stmt_set_variable_query",
            ],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a configuration SET keys no form; the transaction statements and DROP TEMPORARY VARIABLE each key theirs",
            sql: "SET spark.sql.ansi.enabled = true;\nBEGIN TRANSACTION;\nCOMMIT;\nROLLBACK;\nDROP TEMPORARY VARIABLE x",
            expected_keys: &[
                "spelling:stmt_begin",
                "spelling:stmt_commit",
                "spelling:stmt_drop_variable",
                "spelling:stmt_rollback",
            ],
            expected_absent_keys: &["spelling:stmt_set_variable", "spelling:stmt_set_time_zone"],
        },
        EffectSpellingsTestCase {
            description: "CLONE keys its CREATE or REPLACE form, not CREATE TABLE",
            sql: "CREATE TABLE u SHALLOW CLONE t;\nCREATE OR REPLACE TABLE v DEEP CLONE t",
            expected_keys: &[
                "spelling:stmt_create_table_clone",
                "spelling:stmt_replace_table_clone",
            ],
            expected_absent_keys: &["spelling:stmt_create_table"],
        },
        EffectSpellingsTestCase {
            description: "INSERT REPLACE ON and REPLACE USING key their forms, and a PARTITION spec its own",
            sql: "INSERT INTO t AS x REPLACE ON x.a <=> y.a (SELECT * FROM u) AS y;\nINSERT INTO t REPLACE USING (a) SELECT * FROM u;\nINSERT INTO p PARTITION (b = 3) VALUES (7)",
            expected_keys: &[
                "spelling:stmt_insert_into",
                "spelling:stmt_insert_replace_on",
                "spelling:stmt_insert_replace_using",
                "spelling:stmt_partition_spec",
            ],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a plain INSERT keys no REPLACE form and no PARTITION spec",
            sql: "INSERT INTO t SELECT * FROM u",
            expected_keys: &["spelling:stmt_insert_into"],
            expected_absent_keys: &[
                "spelling:stmt_insert_replace_on",
                "spelling:stmt_insert_replace_using",
                "spelling:stmt_partition_spec",
            ],
        },
        EffectSpellingsTestCase {
            description: "EXECUTE IMMEDIATE, ANALYZE, REFRESH TABLE and REFRESH FUNCTION each key theirs",
            sql: "EXECUTE IMMEDIATE 'UPDATE t SET a = 1';\nANALYZE TABLE t COMPUTE STATISTICS;\nREFRESH TABLE t;\nREFRESH FUNCTION f",
            expected_keys: &[
                "spelling:stmt_analyze_table",
                "spelling:stmt_execute_immediate",
                "spelling:stmt_refresh_function",
                "spelling:stmt_refresh_table",
            ],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a SET of a setting that is a form of its own keys that setting, a query tag by its setting, any case",
            sql: "SET use_cached_result = FALSE;\nSET QUERY_TAGS['k'] = 'v';\nSET MAX_PARTITION_BYTES = 64mb",
            expected_keys: &[
                "spelling:stmt_set_max_partition_bytes",
                "spelling:stmt_set_query_tags",
                "spelling:stmt_set_use_cached_result",
            ],
            expected_absent_keys: &["spelling:stmt_set_variable"],
        },
        EffectSpellingsTestCase {
            description: "each SHOW keys what it lists: DATABASES is not SCHEMAS, and USER FUNCTIONS lists functions",
            sql: "SHOW DATABASES LIKE 's1';\nSHOW USER FUNCTIONS;\nSHOW CREATE TABLE t",
            expected_keys: &[
                "spelling:stmt_show_create_table",
                "spelling:stmt_show_databases",
                "spelling:stmt_show_functions",
            ],
            expected_absent_keys: &["spelling:stmt_show_schemas", "spelling:stmt_show_tables"],
        },
        EffectSpellingsTestCase {
            description: "a column mask, a partition's location, SHOW TABLE EXTENDED, SET PATH, a volume, a streaming table's AUTO CDC flow and LIST each key their own form",
            sql: "ALTER TABLE t ALTER COLUMN b SET MASK f1;\nALTER TABLE t ALTER COLUMN b DROP MASK;\n\
                  ALTER TABLE t PARTITION (p = 1) SET LOCATION '/x';\nSHOW TABLE EXTENDED LIKE 't';\n\
                  SET PATH = SYSTEM_PATH;\nCREATE VOLUME v1;\n\
                  CREATE STREAMING TABLE st FLOW AUTO CDC FROM STREAM(src) KEYS (a) SEQUENCE BY s;\n\
                  LIST '/x'",
            expected_keys: &[
                "spelling:stmt_alter_column_mask",
                "spelling:stmt_alter_table_partition_set_location",
                "spelling:stmt_create_streaming_table_auto_cdc",
                "spelling:stmt_create_volume",
                "spelling:stmt_list",
                "spelling:stmt_set_path",
                "spelling:stmt_show_table",
            ],
            expected_absent_keys: &[
                "spelling:stmt_alter_column",
                "spelling:stmt_create_streaming_table",
                "spelling:stmt_show_tables",
            ],
        },
        EffectSpellingsTestCase {
            description: "an AUTO CDC flow from a bare source is the AUTO CDC form, not the plain streaming table",
            sql: "CREATE OR REFRESH STREAMING TABLE st FLOW AUTO CDC FROM src KEYS (id) SEQUENCE BY ts",
            expected_keys: &["spelling:stmt_create_streaming_table_auto_cdc"],
            expected_absent_keys: &[
                "spelling:stmt_create_streaming_table",
                "spelling:stmt_create_streaming_table_auto_cdc_snapshot",
            ],
        },
        EffectSpellingsTestCase {
            description: "an AUTO CDC flow once from a snapshot is the snapshot form",
            sql: "CREATE OR REFRESH STREAMING TABLE st FLOW AUTO CDC ONCE FROM SNAPSHOT (SELECT * FROM src) KEYS (id)",
            expected_keys: &["spelling:stmt_create_streaming_table_auto_cdc_snapshot"],
            expected_absent_keys: &[
                "spelling:stmt_create_streaming_table",
                "spelling:stmt_create_streaming_table_auto_cdc",
            ],
        },
        EffectSpellingsTestCase {
            description: "SHOW EFFECTIVE POLICIES is SHOW POLICIES",
            sql: "SHOW EFFECTIVE POLICIES ON TABLE t",
            expected_keys: &["spelling:stmt_show_policies"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "SHOW FUNCTIONS without a kind lists functions",
            sql: "SHOW FUNCTIONS",
            expected_keys: &["spelling:stmt_show_functions"],
            expected_absent_keys: &["spelling:stmt_show_tables"],
        },
        EffectSpellingsTestCase {
            description: "DESC without a kind describes a table; DESCRIBE QUERY a query",
            sql: "DESC t;\nDESCRIBE QUERY SELECT a FROM t",
            expected_keys: &[
                "spelling:stmt_describe_query",
                "spelling:stmt_describe_table",
            ],
            expected_absent_keys: &[
                "spelling:stmt_describe_function",
                "spelling:stmt_describe_schema",
            ],
        },
        EffectSpellingsTestCase {
            description: "a materialized view's column action is its own form, not the schedule's",
            sql: "ALTER MATERIALIZED VIEW mv ALTER COLUMN b SET MASK f1;\nALTER MATERIALIZED VIEW mv ALTER COLUMN b COMMENT 'c'",
            expected_keys: &["spelling:stmt_alter_materialized_view_column"],
            expected_absent_keys: &["spelling:stmt_alter_materialized_view"],
        },
        EffectSpellingsTestCase {
            description: "a schedule action stays the materialized view's ALTER",
            sql: "ALTER MATERIALIZED VIEW mv ADD SCHEDULE EVERY 1 HOUR",
            expected_keys: &["spelling:stmt_alter_materialized_view"],
            expected_absent_keys: &["spelling:stmt_alter_materialized_view_column"],
        },
        EffectSpellingsTestCase {
            description: "CREATE FUNCTION AS a class name is its own form; a SQL function keys none",
            sql: "CREATE FUNCTION f1 AS 'org.example.Abs';\nCREATE FUNCTION f2(b STRING) RETURNS STRING RETURN b",
            expected_keys: &["spelling:stmt_create_function_class"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "DESCRIBE VOLUME describes a volume, not the table its name reads as",
            sql: "DESCRIBE VOLUME v1",
            expected_keys: &["spelling:stmt_describe_volume"],
            expected_absent_keys: &["spelling:stmt_describe_table"],
        },
        EffectSpellingsTestCase {
            description: "USE without a kind is USE SCHEMA, not USE DATABASE; SET CATALOG is USE CATALOG",
            sql: "USE s1;\nSET CATALOG 'c1'",
            expected_keys: &["spelling:stmt_use_catalog", "spelling:stmt_use_schema"],
            expected_absent_keys: &["spelling:stmt_use_database"],
        },
        EffectSpellingsTestCase {
            description: "BEGIN ATOMIC is its own form",
            sql: "BEGIN ATOMIC INSERT INTO t VALUES (1); END",
            expected_keys: &["spelling:stmt_begin_atomic"],
            expected_absent_keys: &["spelling:stmt_compound_statement", "spelling:stmt_begin"],
        },
        EffectSpellingsTestCase {
            description: "BEGIN NOT ATOMIC is the compound statement",
            sql: "BEGIN NOT ATOMIC INSERT INTO t VALUES (1); END",
            expected_keys: &["spelling:stmt_compound_statement"],
            expected_absent_keys: &["spelling:stmt_begin_atomic"],
        },
        EffectSpellingsTestCase {
            description: "ALTER STREAMING TABLE of its schedule is the table's form; an ALTER COLUMN action is a form apart",
            sql: "ALTER STREAMING TABLE st ADD SCHEDULE EVERY 1 WEEK;\nALTER STREAMING TABLE st ALTER COLUMN b SET MASK f1",
            expected_keys: &[
                "spelling:stmt_alter_streaming_table",
                "spelling:stmt_alter_streaming_table_column",
            ],
            expected_absent_keys: &["spelling:stmt_alter_materialized_view_column"],
        },
        EffectSpellingsTestCase {
            description: "UNDROP VOLUME by name or by ID is UNDROP VOLUME",
            sql: "UNDROP VOLUME v1;\nUNDROP VOLUME WITH ID '00000000-0000-0000-0000-000000000000'",
            expected_keys: &["spelling:stmt_undrop_volume"],
            expected_absent_keys: &["spelling:stmt_drop_volume"],
        },
        EffectSpellingsTestCase {
            description: "UNDROP TABLE by name is not UNDROP VOLUME",
            sql: "UNDROP TABLE t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:stmt_undrop_volume"],
        },
        EffectSpellingsTestCase {
            description: "COPY INTO with a target credential is a form apart; a plain COPY INTO has no key",
            sql: "COPY INTO log WITH (CREDENTIAL c1) FROM '/Volumes/c/s/v/d' FILEFORMAT = CSV",
            expected_keys: &["spelling:stmt_copy_into_target_credential"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "INSERT OVERWRITE DIRECTORY with USING and in the Hive format are their own forms, not INSERT OVERWRITE",
            sql: "INSERT OVERWRITE DIRECTORY '/Volumes/c/s/v/d' USING CSV SELECT a FROM t;\nINSERT OVERWRITE DIRECTORY '/Volumes/c/s/v/h' STORED AS PARQUET SELECT a FROM t",
            expected_keys: &[
                "spelling:stmt_insert_overwrite_directory",
                "spelling:stmt_insert_overwrite_directory_hive",
            ],
            expected_absent_keys: &["spelling:stmt_insert_overwrite"],
        },
        EffectSpellingsTestCase {
            description: "REFRESH of a path, the connector's PUT, GET and REMOVE, and SHOW VOLUMES each key their form",
            sql: "REFRESH '/Volumes/c/s/v/d';\nPUT '/s/t.csv' INTO '/Volumes/c/s/v/t.csv' OVERWRITE;\nGET '/Volumes/c/s/v/t.csv' TO '/s/o.csv';\nREMOVE '/Volumes/c/s/v/t.csv';\nSHOW VOLUMES LIKE 'v1';\nSHOW VOLUMES DROPPED",
            expected_keys: &[
                "spelling:stmt_refresh_resource",
                "spelling:stmt_put_into",
                "spelling:stmt_get",
                "spelling:stmt_remove",
                "spelling:stmt_show_volumes",
                "spelling:stmt_show_volumes_dropped",
            ],
            expected_absent_keys: &["spelling:stmt_refresh_table"],
        },
    ];
    for test_case in test_cases {
        let statements = parse_databricks(test_case.sql)
            .map(|parsed| parsed.statements)
            .unwrap_or_default();
        let keys: BTreeSet<String> = statements
            .iter()
            .flat_map(databricks_effect_spellings)
            .collect();
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            present, test_case.expected_keys,
            "{}: {keys:?}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_stars_when_reading_spellings_then_only_one_in_a_select_list_keys_the_select_star()
 {
    let test_cases = [
        EffectSpellingsTestCase {
            description: "a plain * in the select list keys the select star",
            sql: "SELECT * FROM t",
            expected_keys: &["spelling:select_star"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a qualified * in the select list keys it too",
            sql: "SELECT t.* FROM t",
            expected_keys: &["spelling:select_star"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a * with EXCEPT in the select list keys it too",
            sql: "SELECT * EXCEPT (a) FROM t",
            expected_keys: &["spelling:select_star"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a * in a subquery's select list keys it",
            sql: "SELECT a FROM (SELECT * FROM t) AS q",
            expected_keys: &["spelling:select_star"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a * written in a pipe's SELECT keys it",
            sql: "FROM t |> SELECT *",
            expected_keys: &["spelling:select_star"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "COUNT(*) keys no select star",
            sql: "SELECT COUNT(*) FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:select_star"],
        },
        EffectSpellingsTestCase {
            description: "a column list keys no select star",
            sql: "SELECT a, b FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:select_star"],
        },
        EffectSpellingsTestCase {
            description: "TABLE t, whose star the parser writes, keys no select star",
            sql: "TABLE t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:select_star"],
        },
        EffectSpellingsTestCase {
            description: "FROM t without SELECT keys no select star",
            sql: "FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:select_star"],
        },
        EffectSpellingsTestCase {
            description: "pipe DROP keys no select star",
            sql: "FROM t |> DROP a",
            expected_keys: &[],
            expected_absent_keys: &["spelling:select_star"],
        },
        EffectSpellingsTestCase {
            description: "pipe SET keys no select star",
            sql: "FROM t |> SET a = 1",
            expected_keys: &[],
            expected_absent_keys: &["spelling:select_star"],
        },
        EffectSpellingsTestCase {
            description: "pipe AS and WHERE key no select star",
            sql: "FROM t |> AS q |> WHERE a > 0",
            expected_keys: &[],
            expected_absent_keys: &["spelling:select_star"],
        },
    ];
    for test_case in test_cases {
        let statements = parse_databricks(test_case.sql)
            .map(|parsed| parsed.statements)
            .unwrap_or_default();
        let keys: BTreeSet<String> = statements
            .iter()
            .flat_map(|statement| tree_spellings(statement, EvidenceDialect::Databricks))
            .collect();
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            (present.as_slice(), !statements.is_empty()),
            (test_case.expected_keys, true),
            "{}: {keys:?}",
            test_case.description
        );
    }
}

#[test]
fn given_databricks_pipelines_when_reading_spellings_then_only_one_starting_with_table_or_from_keys_the_table_pipeline()
 {
    let test_cases = [
        EffectSpellingsTestCase {
            description: "a pipeline starting TABLE keys the table pipeline",
            sql: "TABLE t |> WHERE a > 0",
            expected_keys: &["spelling:table_pipeline"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a TABLE pipeline in a subquery keys it too",
            sql: "SELECT * FROM (TABLE t |> WHERE a > 0) AS q",
            expected_keys: &["spelling:table_pipeline"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a pipeline starting FROM keys it too",
            sql: "FROM t |> WHERE a > 0",
            expected_keys: &["spelling:table_pipeline"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a FROM pipeline whose first pipe rebuilds the query, as AS does, keys it too",
            sql: "FROM t |> AS q |> WHERE a > 0",
            expected_keys: &["spelling:table_pipeline"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a pipeline starting SELECT keys no table pipeline",
            sql: "SELECT * FROM t |> WHERE a > 0",
            expected_keys: &[],
            expected_absent_keys: &["spelling:table_pipeline"],
        },
        EffectSpellingsTestCase {
            description: "a TABLE pipeline whose first pipe rebuilds the query keys it too",
            sql: "TABLE t |> AS q |> WHERE a > 0",
            expected_keys: &["spelling:table_pipeline"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a FROM pipeline whose first pipe is SELECT keys it too",
            sql: "FROM t |> SELECT a |> WHERE a > 0",
            expected_keys: &["spelling:table_pipeline"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a FROM pipeline with a later SELECT pipe keys it too",
            sql: "FROM t |> WHERE a > 0 |> SELECT a",
            expected_keys: &["spelling:table_pipeline"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a FROM pipeline in a subquery keys it too",
            sql: "SELECT * FROM (FROM t |> WHERE a > 0 |> SELECT a) AS q",
            expected_keys: &["spelling:table_pipeline"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a FROM query with its own SELECT before the pipe keys no table pipeline",
            sql: "FROM t SELECT * |> WHERE a > 0",
            expected_keys: &[],
            expected_absent_keys: &["spelling:table_pipeline"],
        },
        EffectSpellingsTestCase {
            description: "a FROM query selecting columns before the pipe keys no table pipeline",
            sql: "FROM t SELECT a |> WHERE a > 0",
            expected_keys: &[],
            expected_absent_keys: &["spelling:table_pipeline"],
        },
        EffectSpellingsTestCase {
            description: "a written SELECT's pipe over a FROM subquery without a pipe keys no table pipeline",
            sql: "SELECT * FROM (FROM t) AS q |> WHERE a > 0",
            expected_keys: &[],
            expected_absent_keys: &["spelling:table_pipeline"],
        },
        EffectSpellingsTestCase {
            description: "a TABLE or FROM statement without a pipe keys no table pipeline",
            sql: "TABLE t;\nFROM t;\nFROM t SELECT a",
            expected_keys: &[],
            expected_absent_keys: &["spelling:table_pipeline"],
        },
    ];
    for test_case in test_cases {
        let statements = parse_databricks(test_case.sql)
            .map(|parsed| parsed.statements)
            .unwrap_or_default();
        let keys: BTreeSet<String> = statements
            .iter()
            .flat_map(|statement| tree_spellings(statement, EvidenceDialect::Databricks))
            .collect();
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            (present.as_slice(), !statements.is_empty()),
            (test_case.expected_keys, true),
            "{}: {keys:?}",
            test_case.description
        );
    }
}

#[test]
fn given_sqlite_effect_statements_when_reading_spellings_then_each_part_keys_its_own_form() {
    let test_cases = [
        EffectSpellingsTestCase {
            description: "a column CHECK keys the column constraint, not the table constraint",
            sql: "CREATE TABLE t (a INTEGER CHECK (a > 0), b TEXT)",
            expected_keys: &[
                "spelling:column_check",
                "spelling:column_def",
                "spelling:create_table_columns",
            ],
            expected_absent_keys: &["spelling:table_check"],
        },
        EffectSpellingsTestCase {
            description: "a table CHECK keys the table constraint, not a column one",
            sql: "CREATE TABLE t (a INTEGER, b TEXT, CHECK (a > 0))",
            expected_keys: &["spelling:column_def", "spelling:table_check"],
            expected_absent_keys: &["spelling:column_check"],
        },
        EffectSpellingsTestCase {
            description: "a table PRIMARY KEY without AUTOINCREMENT is the primary-key-or-unique form",
            sql: "CREATE TABLE t (a INTEGER, b TEXT, PRIMARY KEY (a))",
            expected_keys: &["spelling:table_primary_key_or_unique"],
            expected_absent_keys: &[
                "spelling:table_primary_key_autoincrement",
                "spelling:column_primary_key",
            ],
        },
        EffectSpellingsTestCase {
            description: "a table PRIMARY KEY with AUTOINCREMENT is its own form",
            sql: "CREATE TABLE t (a INTEGER, CONSTRAINT p PRIMARY KEY (a AUTOINCREMENT))",
            expected_keys: &["spelling:table_primary_key_autoincrement"],
            expected_absent_keys: &["spelling:table_primary_key_or_unique"],
        },
        EffectSpellingsTestCase {
            description: "a column REFERENCES and a table FOREIGN KEY each key their constraint and the foreign-key clause",
            sql: "CREATE TABLE t (a INTEGER REFERENCES u (a), b TEXT, CONSTRAINT f FOREIGN KEY (b) REFERENCES u (c) ON DELETE CASCADE)",
            expected_keys: &[
                "spelling:column_references",
                "spelling:foreign_key_clause",
                "spelling:table_foreign_key",
            ],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "a generated column, NOT NULL, DEFAULT and COLLATE each key their constraint",
            sql: "CREATE TABLE t (a INTEGER, b INTEGER AS (a + 1) STORED, c TEXT NOT NULL DEFAULT 'd' COLLATE NOCASE)",
            expected_keys: &[
                "spelling:column_collate",
                "spelling:column_default",
                "spelling:column_generated",
                "spelling:column_not_null",
            ],
            expected_absent_keys: &["spelling:column_check", "spelling:column_unique"],
        },
        EffectSpellingsTestCase {
            description: "a constraint's ON CONFLICT is the conflict clause, WITHOUT ROWID a table option",
            sql: "CREATE TABLE t (a INTEGER UNIQUE ON CONFLICT IGNORE, b TEXT) WITHOUT ROWID",
            expected_keys: &[
                "spelling:column_unique",
                "spelling:conflict_clause",
                "spelling:table_options",
            ],
            expected_absent_keys: &["spelling:table_strict"],
        },
        EffectSpellingsTestCase {
            description: "STRICT is a table option and the strict-table form",
            sql: "CREATE TABLE t (a INTEGER, b TEXT) STRICT",
            expected_keys: &["spelling:table_options", "spelling:table_strict"],
            expected_absent_keys: &[],
        },
        EffectSpellingsTestCase {
            description: "CREATE TABLE AS a query has no columns of its own",
            sql: "CREATE TEMP TABLE s AS SELECT count(*) AS n FROM t",
            expected_keys: &["spelling:create_table_as"],
            expected_absent_keys: &[
                "spelling:create_table_columns",
                "spelling:column_def",
                "spelling:column_generated",
            ],
        },
        EffectSpellingsTestCase {
            description: "an INSERT with a column list and VALUES",
            sql: "INSERT INTO t (b, a) VALUES ('w', 4)",
            expected_keys: &["spelling:column_name_list", "spelling:insert_values"],
            expected_absent_keys: &["spelling:insert_select", "spelling:returning"],
        },
        EffectSpellingsTestCase {
            description: "an INSERT of a query, with no column list",
            sql: "INSERT INTO t SELECT a + 10, b FROM t",
            expected_keys: &["spelling:insert_select"],
            expected_absent_keys: &["spelling:column_name_list", "spelling:insert_values"],
        },
        EffectSpellingsTestCase {
            description: "DEFAULT VALUES is its own INSERT form, and REPLACE is an INSERT",
            sql: "INSERT INTO t DEFAULT VALUES;\nREPLACE INTO t VALUES (6, 'r')",
            expected_keys: &["spelling:insert_default_values", "spelling:insert_values"],
            expected_absent_keys: &["spelling:insert_select"],
        },
        EffectSpellingsTestCase {
            description: "an upsert's ON CONFLICT target is neither a conflict clause nor a column list",
            sql: "INSERT INTO t VALUES (1, 'x') ON CONFLICT (a) DO UPDATE SET b = 'y'",
            expected_keys: &["spelling:insert_values"],
            expected_absent_keys: &[
                "spelling:conflict_clause",
                "spelling:column_name_list",
                "spelling:qualified_table_name",
            ],
        },
        EffectSpellingsTestCase {
            description: "RETURNING's alias names no table: UPDATE t is not qualified",
            sql: "UPDATE t SET b = 'q' WHERE a > 1 RETURNING a, b AS c",
            expected_keys: &["spelling:returning"],
            expected_absent_keys: &["spelling:qualified_table_name"],
        },
        EffectSpellingsTestCase {
            description: "a schema, an alias or an index hint qualifies the table name",
            sql: "DELETE FROM main.t WHERE a = 2;\nUPDATE t AS x SET b = 'q' WHERE x.a = 1;\nDELETE FROM t NOT INDEXED WHERE a = 1",
            expected_keys: &["spelling:qualified_table_name"],
            expected_absent_keys: &["spelling:returning"],
        },
        EffectSpellingsTestCase {
            description: "NOT in a DELETE's WHERE qualifies nothing",
            sql: "DELETE FROM t WHERE a NOT IN (1, 2)",
            expected_keys: &[],
            expected_absent_keys: &["spelling:qualified_table_name"],
        },
        EffectSpellingsTestCase {
            description: "a SELECT keys no statement form",
            sql: "SELECT 1 AS a",
            expected_keys: &[],
            expected_absent_keys: &[
                "spelling:create_table_as",
                "spelling:insert_select",
                "spelling:returning",
            ],
        },
    ];
    for test_case in test_cases {
        let keys = sqlite_effect_spellings(test_case.sql);
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            present, test_case.expected_keys,
            "{}: {keys:?}",
            test_case.description
        );
    }
}

#[test]
fn given_sqlite_calls_when_reading_tree_spellings_then_each_keys_the_call_form_it_writes() {
    let test_cases = [
        SqliteSpellingsTestCase {
            description: "an aggregate the aggregate-function page names, outside a window, is an aggregate call with arguments",
            sql: "SELECT group_concat(a, ',' ORDER BY a) AS r FROM t",
            expected_keys: &["spelling:aggregate_call", "spelling:call_arguments"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "COUNT(*) nested in a scalar call is an aggregate call",
            sql: "SELECT abs(count(*)) AS r FROM t",
            expected_keys: &["spelling:aggregate_call", "spelling:call_arguments"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "an aggregate called over a window is a window call, not an aggregate call",
            sql: "SELECT sum(a) OVER (ORDER BY a) AS r FROM t",
            expected_keys: &["spelling:call_arguments"],
            expected_absent_keys: &["spelling:aggregate_call"],
        },
        SqliteSpellingsTestCase {
            description: "MAX with one argument is the aggregate",
            sql: "SELECT max(a) AS r FROM t",
            expected_keys: &["spelling:aggregate_call", "spelling:call_arguments"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "MIN with two arguments is the scalar function, not an aggregate call",
            sql: "SELECT min(a, 1) AS r FROM t",
            expected_keys: &["spelling:call_arguments"],
            expected_absent_keys: &["spelling:aggregate_call"],
        },
        SqliteSpellingsTestCase {
            description: "a scalar call writes arguments but is no aggregate call",
            sql: "SELECT upper(a) AS r FROM t",
            expected_keys: &["spelling:call_arguments"],
            expected_absent_keys: &["spelling:aggregate_call"],
        },
        SqliteSpellingsTestCase {
            description: "CURRENT_DATE written without parentheses writes no arguments",
            sql: "SELECT CURRENT_DATE AS r FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:call_arguments", "spelling:aggregate_call"],
        },
    ];
    for test_case in test_cases {
        let keys = sqlite_tree_keys(test_case.sql);
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            present, test_case.expected_keys,
            "{}: {keys:?}",
            test_case.description
        );
    }
}

#[test]
fn given_the_sqlite_catalogue_when_reading_aggregate_calls_then_the_names_are_its_aggregate_page_forms()
 {
    let test_cases = [AggregatePageTestCase {
        description: "the aggregate calls name exactly the forms the catalogue reads from the aggregate-function page",
        source: "doc.lang-aggfunc",
        expected_names: AGGREGATE_PAGE_FUNCTIONS,
    }];
    for test_case in test_cases {
        let names = aggregate_page_forms(test_case.source);

        assert_eq!(names, test_case.expected_names, "{}", test_case.description);
    }
}

#[test]
fn given_clickhouse_query_shapes_when_reading_spellings_then_each_keys_its_own_form() {
    use sqlbabel_parse::clickhouse::parse::main::parse::parse;

    let test_cases = [
        SqliteSpellingsTestCase {
            description: "a table CTE names a query",
            sql: "WITH q AS (SELECT 1) SELECT * FROM q",
            expected_keys: &["spelling:with_table", "spelling:plain_star"],
            expected_absent_keys: &["spelling:with_scalar"],
        },
        SqliteSpellingsTestCase {
            description: "an exclusion is not a plain star",
            sql: "SELECT * EXCEPT (x) FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:plain_star"],
        },
        SqliteSpellingsTestCase {
            description: "a replacement is not a plain star",
            sql: "SELECT * REPLACE (x + 1 AS x) FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:plain_star"],
        },
        SqliteSpellingsTestCase {
            description: "a scalar WITH binds an expression",
            sql: "WITH 3 AS x SELECT x",
            expected_keys: &["spelling:with_scalar"],
            expected_absent_keys: &["spelling:with_table"],
        },
        SqliteSpellingsTestCase {
            description: "comma sources differ from an explicit join",
            sql: "SELECT x FROM a, b",
            expected_keys: &["spelling:from_comma"],
            expected_absent_keys: &["spelling:with_table"],
        },
        SqliteSpellingsTestCase {
            description: "a derived source carries the FROM key",
            sql: "SELECT x FROM (SELECT 1 AS x) AS t",
            expected_keys: &["node:from", "spelling:from_subquery"],
            expected_absent_keys: &["spelling:from_comma"],
        },
        SqliteSpellingsTestCase {
            description: "a scalar subquery does not supply the input relation",
            sql: "SELECT (SELECT 1) FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:from_subquery"],
        },
        SqliteSpellingsTestCase {
            description: "scalar formatting over a different table function",
            sql: "SELECT format('{}', number) FROM numbers(2)",
            expected_keys: &["spelling:format_scalar"],
            expected_absent_keys: &["spelling:format_table"],
        },
        SqliteSpellingsTestCase {
            description: "an aliased format source supplies rows",
            sql: "SELECT * FROM format(CSV, 'x UInt8', '1') AS t",
            expected_keys: &["spelling:format_table"],
            expected_absent_keys: &["spelling:format_scalar"],
        },
        SqliteSpellingsTestCase {
            description: "a framed window over an explicit join",
            sql: "SELECT count() OVER (ROWS BETWEEN 1 PRECEDING AND CURRENT ROW) FROM a JOIN b ON a.x = b.x",
            expected_keys: &["spelling:window_frame"],
            expected_absent_keys: &["spelling:from_comma"],
        },
        SqliteSpellingsTestCase {
            description: "the parameterized spelling preserves the selected alias",
            sql: "SELECT lttb(3)(x, y) FROM a",
            expected_keys: &["spelling:parameterized_lttb"],
            expected_absent_keys: &["spelling:parameterized_largesttrianglethreebuckets"],
        },
    ];
    for test_case in test_cases {
        let parsed = parse(test_case.sql).expect("valid ClickHouse query");
        let keys = tree_spellings(&parsed.statements[0], EvidenceDialect::ClickHouse);
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            present, test_case.expected_keys,
            "{}: {keys:?}",
            test_case.description
        );
    }
}

#[test]
fn given_clickhouse_spellings_the_tree_reads_as_one_when_reading_spellings_then_each_keys_its_own_form()
 {
    let test_cases = [
        SqliteSpellingsTestCase {
            description: "CAST with AS keys the AS spelling",
            sql: "SELECT CAST(x AS Int32) FROM t",
            expected_keys: &["spelling:cast_as"],
            expected_absent_keys: &["spelling:cast_comma"],
        },
        SqliteSpellingsTestCase {
            description: "CAST with a comma keys the comma spelling, not an AS inside a nested call",
            sql: "SELECT CAST(f(CAST(y AS String)), 'Int32') FROM t",
            expected_keys: &["spelling:cast_as", "spelling:cast_comma"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a tuple element by index after a column keys the dot index",
            sql: "SELECT x.1 FROM t",
            expected_keys: &["spelling:dot_index"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a qualified column and a decimal are no dot index",
            sql: "SELECT t.x, .5 FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:dot_index"],
        },
        SqliteSpellingsTestCase {
            description: "UNSIGNED after a type name keys the signed alias",
            sql: "SELECT CAST(x AS INT UNSIGNED) FROM t",
            expected_keys: &["spelling:signed_alias"],
            expected_absent_keys: &[],
        },
        SqliteSpellingsTestCase {
            description: "a bare SIGNED type after AS is no alias suffix",
            sql: "SELECT CAST(x AS SIGNED) FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:signed_alias"],
        },
        SqliteSpellingsTestCase {
            description: "an empty array keys its own spelling, a filled one does not",
            sql: "SELECT [], [1] FROM t",
            expected_keys: &["spelling:empty_array"],
            expected_absent_keys: &["spelling:json_array_path"],
        },
        SqliteSpellingsTestCase {
            description: "JSON path brackets do not construct an empty array",
            sql: "SELECT c1.a.b [ ] . c FROM t",
            expected_keys: &["spelling:json_array_path"],
            expected_absent_keys: &["spelling:empty_array"],
        },
        SqliteSpellingsTestCase {
            description: "a filled array keys no empty array",
            sql: "SELECT [1], x[1] FROM t",
            expected_keys: &[],
            expected_absent_keys: &["spelling:empty_array"],
        },
        SqliteSpellingsTestCase {
            description: "a comma limit writes the offset first",
            sql: "SELECT x FROM t LIMIT 1, 3",
            expected_keys: &["spelling:limit_comma"],
            expected_absent_keys: &["spelling:limit_offset", "spelling:limit_count"],
        },
        SqliteSpellingsTestCase {
            description: "a count with an explicit offset is not a comma limit",
            sql: "SELECT x FROM t LIMIT 3 OFFSET 1",
            expected_keys: &["spelling:limit_offset"],
            expected_absent_keys: &["spelling:limit_comma", "spelling:limit_count"],
        },
        SqliteSpellingsTestCase {
            description: "a per-group limit is distinct from a global one",
            sql: "SELECT x FROM t LIMIT 2 BY x",
            expected_keys: &["spelling:limit_by"],
            expected_absent_keys: &["spelling:limit_count"],
        },
    ];
    for test_case in test_cases {
        let keys = clickhouse_token_spellings(test_case.sql);
        let present: Vec<&str> = test_case
            .expected_keys
            .iter()
            .chain(test_case.expected_absent_keys)
            .copied()
            .filter(|key| keys.contains(*key))
            .collect();
        assert_eq!(
            present, test_case.expected_keys,
            "{}: {keys:?}",
            test_case.description
        );
    }
}
