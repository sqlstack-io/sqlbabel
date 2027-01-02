use sha2::Digest;
use sqlbabel_convert::snowflake::session::main::conversion_options::conversion_options;
use sqlbabel_evidence::cases::main::load_cases::load_cases;
use sqlbabel_evidence::verify::models::{CaseVerdict, EffectConversion, Verdict};
use sqlbabel_evidence::verify::types::CaseConverter;
use sqlbabel_policy::policy::constants::EVIDENCE_FILE;
use sqlbabel_policy::policy::main::load_policy::load_policy;
use sqlbabel_policy::policy::models::DuckdbTarget;

use crate::analysis::models::PipelineConverter;
use crate::statements::_helpers::constructs::{column_types, constructs};
use crate::statements::_helpers::outcomes::{case_statement, effect_citation, refused_statement};
use crate::statements::models::Outcome;
use crate::statements::tests::test_types::{
    ColumnTypesTestCase, ConstructsTestCase, EffectRefusalTestCase, ProbedConstructsTestCase,
    RefusedStatementTestCase, ReverseCitationTestCase, StructColumnTypesTestCase,
};

/// Keys of the Snowflake numeric and text types whose forms differ only in the type name a cast writes.
const SNOWFLAKE_CAST_PROBED: &[&str] = &[
    "cast:DECIMAL",
    "cast:DOUBLE",
    "cast:FLOAT",
    "cast:NUMBER",
    "cast:STRING",
    "cast:VARCHAR",
];

/// Keys of a Databricks query and of the input fixture around it: clauses, a Databricks-only operator, the fixture's WITH and VALUES.
const PROBED: &[&str] = &[
    "clause:order_by",
    "clause:with",
    "fn:DIV",
    "node:select",
    "node:values",
];

/// Keys of calls that Databricks also writes with keywords or an operator, and of TRIM's keyword forms.
const KEYWORD_PROBED: &[&str] = &[
    "call:POSITION",
    "call:SHIFTRIGHTUNSIGNED",
    "call:SUBSTR",
    "spelling:div_operator",
    "spelling:is_distinct_from",
    "spelling:is_not_distinct_from",
    "spelling:null_safe_eq_operator",
    "spelling:overlay_placing",
    "spelling:position_in",
    "spelling:shift_right_unsigned",
    "spelling:substr_from",
    "spelling:substring_from",
    "spelling:trim_both_characters_from",
    "spelling:trim_both_from",
    "spelling:trim_characters_from",
    "spelling:trim_from",
    "spelling:trim_leading_from",
    "spelling:trim_trailing_characters_from",
];

/// Keys Snowflake's input fixture, `WITH input AS (SELECT 1 AS ordinal, CAST(… AS NUMBER(38,0)) AS k UNION ALL …)`, would hold.
const SNOWFLAKE_FIXTURE_PROBED: &[&str] = &[
    "cast:NUMBER",
    "clause:union_all",
    "clause:with",
    "node:cast",
    "node:union",
];

/// Keys of the Databricks timestamp types a cast names: the session-zone TIMESTAMP, TIMESTAMP_LTZ and TIMESTAMP_NTZ.
const TIMESTAMP_PROBED: &[&str] = &["cast:TIMESTAMP", "cast:TIMESTAMPNTZ", "cast:TIMESTAMPTZ"];

/// Keys of how a Databricks statement writes a type name or operator that shares its node with another form's: TIME with or without a precision, the timestamp type names, `=` or `==`, and `NOT` or `!`.
const WRITTEN_PROBED: &[&str] = &[
    "spelling:eq_double",
    "spelling:eq_single",
    "spelling:not_bang",
    "spelling:not_keyword",
    "spelling:time_with_precision",
    "spelling:time_without_precision",
    "spelling:timestamp_ltz_type",
    "spelling:timestamp_ntz_literal",
    "spelling:timestamp_ntz_type",
    "spelling:timestamp_type",
    "spelling:timestamp_without_time_zone",
];

/// The keys of a dot that reads a STRUCT field and of one that reads a MAP value.
const DOT_PROBED: &[&str] = &["node:dot", "node:map_dot"];

/// Keys of an ARRAY, MAP or STRUCT cast's target and the types it holds, and of a SELECT without FROM.
const ELEMENT_PROBED: &[&str] = &[
    "cast:ARRAY",
    "cast:BIGINT",
    "cast:DOUBLE",
    "cast:MAP",
    "cast:OBJECT",
    "cast:STRING",
    "spelling:select_without_from",
];

/// Keys a cast writes, and the spelling of a number with a type suffix.
const CAST_PROBED: &[&str] = &[
    "cast:BIGINT",
    "cast:DECIMAL",
    "cast:FLOAT",
    "node:cast",
    "spelling:bigint_literal",
];

/// Keys of a STRUCT type, which the classifier names OBJECT, and of the OBJECT type.
const OBJECT_PROBED: &[&str] = &["cast:OBJECT", "spelling:object_type"];

/// Keys that tell apart the forms one Databricks node stands for: IN, LIKE, ILIKE, RLIKE, an interval literal and COLLATE.
const SHAPE_PROBED: &[&str] = &[
    "call:RLIKE",
    "spelling:ilike_pattern",
    "spelling:ilike_quantified",
    "spelling:in_list",
    "spelling:in_subquery",
    "spelling:interval_day_time",
    "spelling:interval_year_month",
    "spelling:like_pattern",
    "spelling:like_quantified",
    "spelling:order_by_collate_utf8_lcase",
    "spelling:regexp",
    "spelling:rlike",
];

/// Keys of how a Databricks statement writes names and comments.
const NAME_PROBED: &[&str] = &[
    "spelling:alias_column_list",
    "spelling:alias_without_as",
    "spelling:backquoted_identifier",
    "spelling:block_comment",
    "spelling:plain_identifier",
    "spelling:qualified_column",
];

/// Keys of Databricks query forms the tree alone does not tell apart: typed number suffixes, raw strings, pipes, stars, EXCEPT, aliases, FILTER, join hints, table functions and GROUPING SETS.
const QUERY_PROBED: &[&str] = &[
    "fn:GROUPING_SETS",
    "spelling:aggregate_filter",
    "spelling:bigdecimal_literal",
    "spelling:bigint_literal",
    "spelling:double_literal",
    "spelling:except",
    "spelling:float_literal",
    "spelling:join_hint",
    "spelling:pipe_operator",
    "spelling:qualified_star",
    "spelling:raw_string",
    "spelling:smallint_literal",
    "spelling:star_except",
    "spelling:table_column_aliases",
    "spelling:table_function",
    "spelling:tinyint_literal",
];

#[test]
fn given_a_statement_snowflake_cannot_parse_when_reading_constructs_then_only_a_declared_compile_error_passes()
 {
    let test_cases = [
        ConstructsTestCase {
            description: "a declared compile error keeps its token spellings",
            compile_error_line: "compile_error = true",
            expected_ok: true,
        },
        ConstructsTestCase {
            description: "a case that does not declare one still fails",
            compile_error_line: "",
            expected_ok: false,
        },
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = load_policy(&root.join(EVIDENCE_FILE)).expect("the repository policy loads");
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let toml = format!(
            "category = \"relational\"\nconstruct = \"node:select\"\nsession_profile = \"utc-v1\"\n\n\
             [[case]]\nid = \"datetime\"\n{}\ndescription = \"d\"\n\
             columns = [{{ name = \"k\", type = \"NUMBER(38,0)\" }}]\nrows = [[\"1\"]]\n\
             query = \"SELECT DATETIME '2026-01-02 03:04:05' AS v FROM input\"\norder = \"ordered\"\ntags = [\"null\", \"duplicates\", \"empty-input\"]\n",
            test_case.compile_error_line
        );
        std::fs::write(directory.path().join("typed.toml"), toml).expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");

        let keys = constructs(&cases[0], &Default::default());

        assert_eq!(
            keys.is_ok(),
            test_case.expected_ok,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_databricks_case_when_reading_constructs_then_the_databricks_parser_reads_it() {
    let test_cases = [
        ProbedConstructsTestCase {
            description: "Databricks-only syntax keys its own query, not the VALUES fixture every case shares",
            query: "SELECT x1 DIV x1 AS r FROM input ORDER BY ordinal",
            probed: PROBED,
            expected_keys: &["clause:order_by", "fn:DIV", "node:select"],
        },
        ProbedConstructsTestCase {
            description: "SUBSTR and SUBSTRING written with FROM key their own spellings, not the comma call's shape",
            query: "SELECT SUBSTR ( x1 FROM 2 ) AS r , SUBSTRING ( x1 FROM 2 FOR 3 ) AS s FROM input ORDER BY ordinal",
            probed: KEYWORD_PROBED,
            expected_keys: &["spelling:substr_from", "spelling:substring_from"],
        },
        ProbedConstructsTestCase {
            description: "SUBSTR written with a comma keeps the call's shape",
            query: "SELECT SUBSTR ( x1 , 2 ) AS r FROM input ORDER BY ordinal",
            probed: KEYWORD_PROBED,
            expected_keys: &["call:SUBSTR"],
        },
        ProbedConstructsTestCase {
            description: "the >>> operator keys its spelling, not SHIFTRIGHTUNSIGNED's call",
            query: "SELECT x1 >>> 2 AS r FROM input ORDER BY ordinal",
            probed: KEYWORD_PROBED,
            expected_keys: &["spelling:shift_right_unsigned"],
        },
        ProbedConstructsTestCase {
            description: "DIV and OVERLAY written with keywords key their spellings",
            query: "SELECT x1 DIV 2 AS r , OVERLAY ( x1 PLACING 'a' FROM 2 ) AS s FROM input ORDER BY ordinal",
            probed: KEYWORD_PROBED,
            expected_keys: &["spelling:div_operator", "spelling:overlay_placing"],
        },
        ProbedConstructsTestCase {
            description: "IS DISTINCT FROM and IS NOT DISTINCT FROM key their spellings apart from <=>",
            query: "SELECT x1 IS DISTINCT FROM x1 AS r , x1 IS NOT DISTINCT FROM x1 AS s FROM input ORDER BY ordinal",
            probed: KEYWORD_PROBED,
            expected_keys: &["spelling:is_distinct_from", "spelling:is_not_distinct_from"],
        },
        ProbedConstructsTestCase {
            description: "<=> keys its operator spelling",
            query: "SELECT x1 <=> x1 AS r FROM input ORDER BY ordinal",
            probed: KEYWORD_PROBED,
            expected_keys: &["spelling:null_safe_eq_operator"],
        },
        ProbedConstructsTestCase {
            description: "POSITION written with IN keys its spelling, the comma call its shape",
            query: "SELECT POSITION ( 'a' IN x1 ) AS r , position ( 'a' , x1 ) AS s FROM input ORDER BY ordinal",
            probed: KEYWORD_PROBED,
            expected_keys: &["call:POSITION", "spelling:position_in"],
        },
        ProbedConstructsTestCase {
            description: "TRIM keys its position and whether it names the characters to trim",
            query: "SELECT TRIM ( BOTH 'a' FROM x1 ) AS r , TRIM ( LEADING FROM x1 ) AS s , TRIM ( 'a' FROM x1 ) AS t , TRIM ( TRAILING 'a' FROM x1 ) AS u , TRIM ( FROM x1 ) AS v FROM input ORDER BY ordinal",
            probed: KEYWORD_PROBED,
            expected_keys: &[
                "spelling:trim_both_characters_from",
                "spelling:trim_characters_from",
                "spelling:trim_from",
                "spelling:trim_leading_from",
                "spelling:trim_trailing_characters_from",
            ],
        },
        ProbedConstructsTestCase {
            description: "typed number suffixes and a raw string key their spellings, a plain number none of them",
            query: "SELECT 5Y AS a , 5S AS b , 5L AS c , 1.5D AS d , 1.5F AS e , 1.5BD AS f , r'a' AS g , 5 AS h FROM input ORDER BY ordinal",
            probed: QUERY_PROBED,
            expected_keys: &[
                "spelling:bigdecimal_literal",
                "spelling:bigint_literal",
                "spelling:double_literal",
                "spelling:float_literal",
                "spelling:raw_string",
                "spelling:smallint_literal",
                "spelling:tinyint_literal",
            ],
        },
        ProbedConstructsTestCase {
            description: "a number with a type suffix keys its spelling, not a cast",
            query: "SELECT 5L AS a , 3F AS b , 12.3BD AS c FROM input ORDER BY ordinal",
            probed: CAST_PROBED,
            expected_keys: &["spelling:bigint_literal"],
        },
        ProbedConstructsTestCase {
            description: "a written cast beside a number with a type suffix keeps its cast keys",
            query: "SELECT 5L AS a , CAST ( x1 AS BIGINT ) AS b FROM input ORDER BY ordinal",
            probed: CAST_PROBED,
            expected_keys: &["cast:BIGINT", "node:cast", "spelling:bigint_literal"],
        },
        ProbedConstructsTestCase {
            description: "a cast to OBJECT keys the OBJECT type, not the STRUCT one",
            query: "SELECT CAST ( x1 AS OBJECT < a : DOUBLE , b : STRING > ) AS r FROM input ORDER BY ordinal",
            probed: OBJECT_PROBED,
            expected_keys: &["spelling:object_type"],
        },
        ProbedConstructsTestCase {
            description: "a cast to STRUCT keys the STRUCT type, and a column named object compared with < no OBJECT type",
            query: "SELECT CAST ( x1 AS STRUCT < a : DOUBLE > ) AS r , object < 2 AS s FROM input ORDER BY ordinal",
            probed: OBJECT_PROBED,
            expected_keys: &["cast:OBJECT"],
        },
        ProbedConstructsTestCase {
            description: "VARIANT_GET's constant type string naming OBJECT keys the OBJECT type",
            query: "SELECT variant_get ( parse_json ( x1 ) , '$' , 'OBJECT<a: DOUBLE, b: STRING>' ) AS r FROM input ORDER BY ordinal",
            probed: OBJECT_PROBED,
            expected_keys: &["spelling:object_type"],
        },
        ProbedConstructsTestCase {
            description: "FROM_JSON's constant schema naming OBJECT inside a field keys the OBJECT type",
            query: "SELECT from_json ( x1 , 'a STRUCT<b: object<c: INT>>' ) AS r FROM input ORDER BY ordinal",
            probed: OBJECT_PROBED,
            expected_keys: &["spelling:object_type"],
        },
        ProbedConstructsTestCase {
            description: "OBJECT in a string that is no type argument, or in a type argument that is no string literal, keys no OBJECT type",
            query: "SELECT from_json ( 'OBJECT<a: INT>' , 'a STRING' ) AS r , variant_get ( parse_json ( x1 ) , '$.OBJECT<a>' , 'INT' ) AS s , 'OBJECT<a: INT>' AS t , variant_get ( parse_json ( x1 ) , '$' , concat ( 'OBJECT<' , 'a: INT>' ) ) AS u FROM input ORDER BY ordinal",
            probed: OBJECT_PROBED,
            expected_keys: &[],
        },
        ProbedConstructsTestCase {
            description: "IN of a list and IN of a query key their own shapes",
            query: "SELECT x1 IN ( 1 , 2 ) AS r FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:in_list"],
        },
        ProbedConstructsTestCase {
            description: "IN of a query keys no list",
            query: "SELECT x1 IN ( SELECT 1 ) AS r FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:in_subquery"],
        },
        ProbedConstructsTestCase {
            description: "LIKE of one pattern and ILIKE ANY of a list key their own shapes",
            query: "SELECT x1 LIKE 'a%' AS r , x1 ILIKE ANY ( 'a%' , 'b%' ) AS s FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:ilike_quantified", "spelling:like_pattern"],
        },
        ProbedConstructsTestCase {
            description: "the RLIKE operator keys its spelling, not RLIKE's positional call",
            query: "SELECT x1 RLIKE 'a' AS r FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:rlike"],
        },
        ProbedConstructsTestCase {
            description: "the REGEXP operator keys its spelling, and RLIKE called with arguments its call",
            query: "SELECT x1 REGEXP 'a' AS r , RLIKE ( x1 , 'b' ) AS s FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["call:RLIKE", "spelling:regexp"],
        },
        ProbedConstructsTestCase {
            description: "an interval's qualifier keys year-month or day-time",
            query: "SELECT INTERVAL '1-2' YEAR TO MONTH AS r , INTERVAL '3' MONTH AS s FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:interval_year_month"],
        },
        ProbedConstructsTestCase {
            description: "a day or hour interval keys day-time",
            query: "SELECT INTERVAL '3' DAY AS r , INTERVAL '1 02' DAY TO HOUR AS s FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:interval_day_time"],
        },
        ProbedConstructsTestCase {
            description: "COLLATE on an ordering key keys ORDER BY ... COLLATE, on a value it does not",
            query: "SELECT x1 COLLATE UTF8_BINARY AS r FROM input ORDER BY x1 COLLATE UTF8_LCASE , ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:order_by_collate_utf8_lcase"],
        },
        ProbedConstructsTestCase {
            description: "an ordering key collated other than UTF8_LCASE keys no UTF8_LCASE ordering",
            query: "SELECT x1 FROM input ORDER BY LOWER ( x1 ) COLLATE UTF8_BINARY , ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &[],
        },
        ProbedConstructsTestCase {
            description: "COLLATE on a value alone keys no ordering",
            query: "SELECT x1 COLLATE UTF8_BINARY AS r FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &[],
        },
        ProbedConstructsTestCase {
            description: "unquoted column names and aliases with AS key only plain names",
            query: "SELECT x1 AS a FROM input ORDER BY ordinal",
            probed: NAME_PROBED,
            expected_keys: &["spelling:plain_identifier"],
        },
        ProbedConstructsTestCase {
            description: "backquoted names, a qualified column and an alias without AS key their spellings",
            query: "SELECT input.x1 a , `x1` AS `b c` FROM input ORDER BY ordinal",
            probed: NAME_PROBED,
            expected_keys: &[
                "spelling:alias_without_as",
                "spelling:backquoted_identifier",
                "spelling:plain_identifier",
                "spelling:qualified_column",
            ],
        },
        ProbedConstructsTestCase {
            description: "a block comment keys its spelling, one inside a string does not",
            query: "SELECT /* a /* nested */ note */ '/* text */' AS a FROM input ORDER BY ordinal",
            probed: NAME_PROBED,
            expected_keys: &["spelling:block_comment", "spelling:plain_identifier"],
        },
        ProbedConstructsTestCase {
            description: "a string holding /* keys no comment",
            query: "SELECT '/* text */' AS a FROM input ORDER BY ordinal",
            probed: NAME_PROBED,
            expected_keys: &["spelling:plain_identifier"],
        },
        ProbedConstructsTestCase {
            description: "a block comment after the statement's last token keys its spelling",
            query: "SELECT x1 AS a FROM input ORDER BY ordinal /* trailing */",
            probed: NAME_PROBED,
            expected_keys: &["spelling:block_comment", "spelling:plain_identifier"],
        },
        ProbedConstructsTestCase {
            description: "= keys its spelling, not ==",
            query: "SELECT x1 = 1 AS a FROM input ORDER BY ordinal",
            probed: WRITTEN_PROBED,
            expected_keys: &["spelling:eq_single"],
        },
        ProbedConstructsTestCase {
            description: "== keys its spelling, not =",
            query: "SELECT x1 == 1 AS a FROM input ORDER BY ordinal",
            probed: WRITTEN_PROBED,
            expected_keys: &["spelling:eq_double"],
        },
        ProbedConstructsTestCase {
            description: "! keys its spelling, not NOT",
            query: "SELECT ! ( x1 > 1 ) AS a FROM input ORDER BY ordinal",
            probed: WRITTEN_PROBED,
            expected_keys: &["spelling:not_bang"],
        },
        ProbedConstructsTestCase {
            description: "NOT keys its spelling, not !",
            query: "SELECT NOT ( x1 > 1 ) AS a FROM input ORDER BY ordinal",
            probed: WRITTEN_PROBED,
            expected_keys: &["spelling:not_keyword"],
        },
        ProbedConstructsTestCase {
            description: "TIME ( p ) keys the precision, and a TIME literal no TIME type spelling",
            query: "SELECT CAST ( x1 AS TIME(3) ) AS r , TIME '12:00:00' AS s FROM input ORDER BY ordinal",
            probed: WRITTEN_PROBED,
            expected_keys: &["spelling:time_with_precision"],
        },
        ProbedConstructsTestCase {
            description: "TIME without a precision keys no precision",
            query: "SELECT CAST ( x1 AS TIME ) AS r FROM input ORDER BY ordinal",
            probed: WRITTEN_PROBED,
            expected_keys: &["spelling:time_without_precision"],
        },
        ProbedConstructsTestCase {
            description: "TIMESTAMP_LTZ keys its own name, apart from TIMESTAMP, and its literal neither",
            query: "SELECT CAST ( x1 AS TIMESTAMP_LTZ ) AS r , TIMESTAMP_LTZ '2026-01-01 00:00:00' AS s FROM input ORDER BY ordinal",
            probed: WRITTEN_PROBED,
            expected_keys: &["spelling:timestamp_ltz_type"],
        },
        ProbedConstructsTestCase {
            description: "TIMESTAMP keys its own name, apart from TIMESTAMP_LTZ",
            query: "SELECT CAST ( x1 AS TIMESTAMP ) AS r FROM input ORDER BY ordinal",
            probed: WRITTEN_PROBED,
            expected_keys: &["spelling:timestamp_type"],
        },
        ProbedConstructsTestCase {
            description: "TIMESTAMP_NTZ, TIMESTAMP WITHOUT TIME ZONE and a TIMESTAMP_NTZ literal key apart",
            query: "SELECT CAST ( x1 AS TIMESTAMP WITHOUT TIME ZONE ) AS r , TIMESTAMP_NTZ '2026-01-01 00:00:00' AS s FROM input ORDER BY ordinal",
            probed: WRITTEN_PROBED,
            expected_keys: &[
                "spelling:timestamp_ntz_literal",
                "spelling:timestamp_without_time_zone",
            ],
        },
        ProbedConstructsTestCase {
            description: "a cast to TIMESTAMP_NTZ keys its name, not its literal's",
            query: "SELECT CAST ( x1 AS TIMESTAMP_NTZ ) AS r FROM input ORDER BY ordinal",
            probed: WRITTEN_PROBED,
            expected_keys: &["spelling:timestamp_ntz_type"],
        },
        ProbedConstructsTestCase {
            description: "an ARRAY cast keys its element type, nested arrays too",
            query: "SELECT CAST ( array ( x1 ) AS ARRAY<BIGINT> ) AS a , CAST ( NULL AS ARRAY<ARRAY<DOUBLE>> ) AS b FROM input ORDER BY ordinal",
            probed: ELEMENT_PROBED,
            expected_keys: &["cast:ARRAY", "cast:BIGINT", "cast:DOUBLE"],
        },
        ProbedConstructsTestCase {
            description: "a MAP cast keys its key and value types, and the types an ARRAY value holds",
            query: "SELECT CAST ( NULL AS MAP<STRING, ARRAY<DOUBLE>> ) AS m FROM input ORDER BY ordinal",
            probed: ELEMENT_PROBED,
            expected_keys: &["cast:ARRAY", "cast:DOUBLE", "cast:MAP", "cast:STRING"],
        },
        ProbedConstructsTestCase {
            description: "a STRUCT cast keys its fields' types, and a MAP or ARRAY field's own",
            query: "SELECT CAST ( NULL AS STRUCT < a : BIGINT , b : MAP < STRING , DOUBLE > > ) AS s FROM input ORDER BY ordinal",
            probed: ELEMENT_PROBED,
            expected_keys: &[
                "cast:BIGINT",
                "cast:DOUBLE",
                "cast:MAP",
                "cast:OBJECT",
                "cast:STRING",
            ],
        },
        ProbedConstructsTestCase {
            description: "a dot on a MAP call reads a map value: it keys the map dot, not the struct dot",
            query: "SELECT map ( 'three' , x1 ) . three AS r FROM input ORDER BY ordinal",
            probed: DOT_PROBED,
            expected_keys: &["node:map_dot"],
        },
        ProbedConstructsTestCase {
            description: "a dot on a cast to MAP in parentheses keys the map dot",
            query: "SELECT ( CAST ( NULL AS MAP < STRING , INT > ) ) . k AS r FROM input ORDER BY ordinal",
            probed: DOT_PROBED,
            expected_keys: &["node:map_dot"],
        },
        ProbedConstructsTestCase {
            description: "a dot on a STRUCT keeps the struct dot",
            query: "SELECT named_struct ( 'a' , x1 ) . a AS r FROM input ORDER BY ordinal",
            probed: DOT_PROBED,
            expected_keys: &["node:dot"],
        },
        ProbedConstructsTestCase {
            description: "a statement reading both keys each dot by its base",
            query: "SELECT named_struct ( 'a' , x1 ) . a AS r , map ( 'b' , x1 ) . b AS s FROM input ORDER BY ordinal",
            probed: DOT_PROBED,
            expected_keys: &["node:dot", "node:map_dot"],
        },
        ProbedConstructsTestCase {
            description: "a SELECT of expressions without FROM keys it",
            query: "SELECT 1 AS a , CAST ( NULL AS BIGINT ) AS b",
            probed: ELEMENT_PROBED,
            expected_keys: &["cast:BIGINT", "spelling:select_without_from"],
        },
        ProbedConstructsTestCase {
            description: "a subquery without FROM inside a query with FROM keys no SELECT without FROM",
            query: "SELECT x1 IN ( SELECT 1 ) AS r FROM input ORDER BY ordinal",
            probed: ELEMENT_PROBED,
            expected_keys: &[],
        },
        ProbedConstructsTestCase {
            description: "an alias naming a column list keys it",
            query: "SELECT posexplode ( array ( x1 ) ) AS ( p , v ) FROM input ORDER BY ordinal",
            probed: NAME_PROBED,
            expected_keys: &["spelling:alias_column_list", "spelling:plain_identifier"],
        },
        ProbedConstructsTestCase {
            description: "a number with a type suffix keys its spelling, not a cast",
            query: "SELECT 5L AS a , 3F AS b , 12.3BD AS c FROM input ORDER BY ordinal",
            probed: CAST_PROBED,
            expected_keys: &["spelling:bigint_literal"],
        },
        ProbedConstructsTestCase {
            description: "a written cast beside a number with a type suffix keeps its cast keys",
            query: "SELECT 5L AS a , CAST ( x1 AS BIGINT ) AS b FROM input ORDER BY ordinal",
            probed: CAST_PROBED,
            expected_keys: &["cast:BIGINT", "node:cast", "spelling:bigint_literal"],
        },
        ProbedConstructsTestCase {
            description: "a cast to OBJECT keys the OBJECT type, not the STRUCT one",
            query: "SELECT CAST ( x1 AS OBJECT < a : DOUBLE , b : STRING > ) AS r FROM input ORDER BY ordinal",
            probed: OBJECT_PROBED,
            expected_keys: &["spelling:object_type"],
        },
        ProbedConstructsTestCase {
            description: "a cast to STRUCT keys the STRUCT type, and a column named object compared with < no OBJECT type",
            query: "SELECT CAST ( x1 AS STRUCT < a : DOUBLE > ) AS r , object < 2 AS s FROM input ORDER BY ordinal",
            probed: OBJECT_PROBED,
            expected_keys: &["cast:OBJECT"],
        },
        ProbedConstructsTestCase {
            description: "IN of a list and IN of a query key their own shapes",
            query: "SELECT x1 IN ( 1 , 2 ) AS r FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:in_list"],
        },
        ProbedConstructsTestCase {
            description: "IN of a query keys no list",
            query: "SELECT x1 IN ( SELECT 1 ) AS r FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:in_subquery"],
        },
        ProbedConstructsTestCase {
            description: "LIKE of one pattern and ILIKE ANY of a list key their own shapes",
            query: "SELECT x1 LIKE 'a%' AS r , x1 ILIKE ANY ( 'a%' , 'b%' ) AS s FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:ilike_quantified", "spelling:like_pattern"],
        },
        ProbedConstructsTestCase {
            description: "the RLIKE operator keys its spelling, not RLIKE's positional call",
            query: "SELECT x1 RLIKE 'a' AS r FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:rlike"],
        },
        ProbedConstructsTestCase {
            description: "the REGEXP operator keys its spelling, and RLIKE called with arguments its call",
            query: "SELECT x1 REGEXP 'a' AS r , RLIKE ( x1 , 'b' ) AS s FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["call:RLIKE", "spelling:regexp"],
        },
        ProbedConstructsTestCase {
            description: "an interval's qualifier keys year-month or day-time",
            query: "SELECT INTERVAL '1-2' YEAR TO MONTH AS r , INTERVAL '3' MONTH AS s FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:interval_year_month"],
        },
        ProbedConstructsTestCase {
            description: "a day or hour interval keys day-time",
            query: "SELECT INTERVAL '3' DAY AS r , INTERVAL '1 02' DAY TO HOUR AS s FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:interval_day_time"],
        },
        ProbedConstructsTestCase {
            description: "COLLATE on an ordering key keys ORDER BY ... COLLATE, on a value it does not",
            query: "SELECT x1 COLLATE UTF8_BINARY AS r FROM input ORDER BY x1 COLLATE UTF8_LCASE , ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &["spelling:order_by_collate_utf8_lcase"],
        },
        ProbedConstructsTestCase {
            description: "an ordering key collated other than UTF8_LCASE keys no UTF8_LCASE ordering",
            query: "SELECT x1 FROM input ORDER BY LOWER ( x1 ) COLLATE UTF8_BINARY , ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &[],
        },
        ProbedConstructsTestCase {
            description: "COLLATE on a value alone keys no ordering",
            query: "SELECT x1 COLLATE UTF8_BINARY AS r FROM input ORDER BY ordinal",
            probed: SHAPE_PROBED,
            expected_keys: &[],
        },
        ProbedConstructsTestCase {
            description: "a pipe, a qualified star and a table alias's column list key their spellings",
            query: "SELECT q.* FROM input AS q ( o , a ) |> WHERE a > 0",
            probed: QUERY_PROBED,
            expected_keys: &[
                "spelling:pipe_operator",
                "spelling:qualified_star",
                "spelling:table_column_aliases",
            ],
        },
        ProbedConstructsTestCase {
            description: "a cast to TIMESTAMP_NTZ keys the no-time-zone type, not the session-zone TIMESTAMP",
            query: "SELECT CAST ( x1 AS TIMESTAMP_NTZ ) AS r FROM input ORDER BY ordinal",
            probed: TIMESTAMP_PROBED,
            expected_keys: &["cast:TIMESTAMPNTZ"],
        },
        ProbedConstructsTestCase {
            description: "a cast to TIMESTAMP WITHOUT TIME ZONE keys the no-time-zone type too",
            query: "SELECT CAST ( x1 AS TIMESTAMP WITHOUT TIME ZONE ) AS r FROM input ORDER BY ordinal",
            probed: TIMESTAMP_PROBED,
            expected_keys: &["cast:TIMESTAMPNTZ"],
        },
        ProbedConstructsTestCase {
            description: "a cast to TIMESTAMP or TIMESTAMP_LTZ keys the session-zone type",
            query: "SELECT CAST ( x1 AS TIMESTAMP ) AS r , CAST ( x1 AS TIMESTAMP_LTZ ) AS s FROM input ORDER BY ordinal",
            probed: TIMESTAMP_PROBED,
            expected_keys: &["cast:TIMESTAMPTZ"],
        },
        ProbedConstructsTestCase {
            description: "an aggregate's FILTER, a join hint, a table function in FROM and GROUPING SETS key apart",
            query: "SELECT /*+ MERGEJOIN(b) */ count ( * ) FILTER ( WHERE x1 > 0 ) AS n FROM range ( 3 ) AS a JOIN input AS b ON a.id = b.ordinal GROUP BY GROUPING SETS ( ( b.x1 ) )",
            probed: QUERY_PROBED,
            expected_keys: &[
                "fn:GROUPING_SETS",
                "spelling:aggregate_filter",
                "spelling:join_hint",
                "spelling:table_function",
            ],
        },
        ProbedConstructsTestCase {
            description: "a partitioning hint, an unfiltered aggregate and * EXCEPT key no join hint, FILTER or set operator",
            query: "SELECT /*+ REPARTITION(2) */ count ( x1 ) AS n FROM ( SELECT * EXCEPT ( ordinal ) FROM input ) AS t",
            probed: QUERY_PROBED,
            expected_keys: &["spelling:star_except"],
        },
        ProbedConstructsTestCase {
            description: "an EXCEPT set operation keeps the set operator's spelling",
            query: "SELECT x1 FROM input EXCEPT SELECT x1 FROM input WHERE x1 > 0",
            probed: QUERY_PROBED,
            expected_keys: &["spelling:except"],
        },
        ProbedConstructsTestCase {
            description: "* EXCEPT with a MINUS set operation keys MINUS and the star, not EXCEPT",
            query: "SELECT * EXCEPT ( ordinal ) FROM input MINUS SELECT * EXCEPT ( ordinal ) FROM input WHERE x1 > 0",
            probed: QUERY_PROBED,
            expected_keys: &["spelling:star_except"],
        },
        ProbedConstructsTestCase {
            description: "a statement the parser cannot read holds no tree construct, so it links to no form",
            query: "SELECT ( x1 AS r FROM input",
            probed: PROBED,
            expected_keys: &[],
        },
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = load_policy(&root.join("crates/sqlbabel-policy/policy-databricks.toml"))
        .expect("the Databricks policy loads");
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let toml = format!(
            "category = \"translation\"\nconstruct = \"db.functions.div\"\n\
             session_profile = \"dbx-default-v1\"\n\n[[case]]\nid = \"t001\"\ndescription = \"d\"\n\
             columns = [{{ name = \"x1\", type = \"INT\" }}]\nrows = [[\"7\"]]\n\
             query = \"{}\"\norder = \"ordered\"\ntags = [\"type-combination\"]\n",
            test_case.query
        );
        std::fs::write(directory.path().join("div.toml"), toml).expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");

        let keys = constructs(&cases[0], &Default::default()).expect("constructs are read");

        let found: Vec<&str> = test_case
            .probed
            .iter()
            .copied()
            .filter(|key| keys.iter().any(|held| held == key))
            .collect();
        assert_eq!(found, test_case.expected_keys, "{}", test_case.description);
    }
}

#[test]
fn given_a_bigquery_call_named_with_a_space_when_reading_constructs_then_its_key_joins_the_words() {
    let test_cases = [
        ProbedConstructsTestCase {
            description: "GROUPING SETS keys its words joined, as a link key must be written",
            query: "SELECT x1, COUNT(*) AS r FROM input GROUP BY GROUPING SETS((x1), ())",
            probed: &["fn:GROUPING SETS", "fn:GROUPING_SETS"],
            expected_keys: &["fn:GROUPING_SETS"],
        },
        ProbedConstructsTestCase {
            description: "WITH OFFSET after UNNEST keys its words joined",
            query: "SELECT v, o FROM UNNEST(['a', 'b']) AS v WITH OFFSET AS o ORDER BY o",
            probed: &["fn:WITH OFFSET", "fn:WITH_OFFSET"],
            expected_keys: &["fn:WITH_OFFSET"],
        },
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = load_policy(&root.join("crates/sqlbabel-policy/policy-bigquery.toml"))
        .expect("the BigQuery policy loads");
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let toml = format!(
            "category = \"translation\"\nconstruct = \"bq.query.from\"\n\
             session_profile = \"bigquery-default-v1\"\n\n[[case]]\nid = \"t001\"\ndescription = \"d\"\n\
             columns = [{{ name = \"x1\", type = \"INT64\" }}]\nrows = [[\"7\"]]\n\
             query = \"{}\"\norder = \"ordered\"\ntags = [\"type-combination\"]\n",
            test_case.query
        );
        std::fs::write(directory.path().join("from.toml"), toml).expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");

        let keys = constructs(&cases[0], &Default::default()).expect("constructs are read");

        let found: Vec<&str> = test_case
            .probed
            .iter()
            .copied()
            .filter(|key| keys.iter().any(|held| held == key))
            .collect();
        assert_eq!(found, test_case.expected_keys, "{}", test_case.description);
    }
}

#[test]
fn given_a_snowflake_case_when_reading_constructs_then_its_own_casts_key_the_types_they_write() {
    let test_cases = [
        ProbedConstructsTestCase {
            description: "a cast beside a string is not a typed literal or a TABLE literal",
            query: "SELECT '10.0.0.1'::IPADDRESS, 'input' FROM input",
            probed: &["spelling:ipaddress_literal", "spelling:table_literal"],
            expected_keys: &[],
        },
        ProbedConstructsTestCase {
            description: "the type introduces the literal and TABLE takes the table name directly",
            query: "SELECT IPADDRESS '10.0.0.1' FROM TABLE('input')",
            probed: &["spelling:ipaddress_literal", "spelling:table_literal"],
            expected_keys: &["spelling:ipaddress_literal", "spelling:table_literal"],
        },
        ProbedConstructsTestCase {
            description: "the quantifier belongs to LIKE, and a separate subquery cannot qualify an IN list",
            query: "SELECT k like all ('a%', '%b'), k IN ('a','b'), (SELECT 1) FROM input",
            probed: &[
                "spelling:like_all",
                "spelling:like_any",
                "spelling:in_subquery",
            ],
            expected_keys: &["spelling:like_all"],
        },
        ProbedConstructsTestCase {
            description: "LIKE ANY and IN with a query each carry their own shape",
            query: "SELECT k LIKE ANY ('a%', '%b'), k IN (SELECT 'a') FROM input",
            probed: &[
                "spelling:like_all",
                "spelling:like_any",
                "spelling:in_subquery",
            ],
            expected_keys: &["spelling:like_any", "spelling:in_subquery"],
        },
        ProbedConstructsTestCase {
            description: "the fixture's WITH, UNION ALL and CASTs key nothing when the query has none of its own",
            query: "SELECT k FROM input ORDER BY ordinal",
            probed: SNOWFLAKE_FIXTURE_PROBED,
            expected_keys: &[],
        },
        ProbedConstructsTestCase {
            description: "a query's own WITH, UNION ALL and CAST key, though the fixture joins its WITH",
            query: "WITH q AS (SELECT CAST(k AS NUMBER(38,0)) AS c FROM input UNION ALL SELECT k FROM input) SELECT c FROM q",
            probed: SNOWFLAKE_FIXTURE_PROBED,
            expected_keys: &[
                "cast:NUMBER",
                "clause:union_all",
                "clause:with",
                "node:cast",
                "node:union",
            ],
        },
        ProbedConstructsTestCase {
            description: "NUMBER with a precision and scale keys number, not the decimal it parses to",
            query: "SELECT CAST ( k AS NUMBER ( 38 , 0 ) ) AS r FROM input ORDER BY ordinal",
            probed: SNOWFLAKE_CAST_PROBED,
            expected_keys: &["cast:NUMBER"],
        },
        ProbedConstructsTestCase {
            description: "DECIMAL, DEC and NUMERIC key decimal, through CAST, TRY_CAST and ::",
            query: "SELECT k::DECIMAL ( 10 , 2 ) AS a , CAST ( k AS DEC ) AS b , TRY_CAST ( '1' AS NUMERIC ( 5 ) ) AS c FROM input ORDER BY ordinal",
            probed: SNOWFLAKE_CAST_PROBED,
            expected_keys: &["cast:DECIMAL"],
        },
        ProbedConstructsTestCase {
            description: "DOUBLE, DOUBLE PRECISION and REAL key double, not float",
            query: "SELECT k::DOUBLE AS a , CAST ( k AS DOUBLE PRECISION ) AS b , CAST ( k AS REAL ) AS c FROM input ORDER BY ordinal",
            probed: SNOWFLAKE_CAST_PROBED,
            expected_keys: &["cast:DOUBLE"],
        },
        ProbedConstructsTestCase {
            description: "FLOAT, FLOAT4 and FLOAT8 key float",
            query: "SELECT k::FLOAT AS a , CAST ( k AS FLOAT4 ) AS b , CAST ( k AS FLOAT8 ) AS c FROM input ORDER BY ordinal",
            probed: SNOWFLAKE_CAST_PROBED,
            expected_keys: &["cast:FLOAT"],
        },
        ProbedConstructsTestCase {
            description: "VARCHAR keys varchar",
            query: "SELECT CAST ( k AS VARCHAR ( 10 ) ) AS r FROM input ORDER BY ordinal",
            probed: SNOWFLAKE_CAST_PROBED,
            expected_keys: &["cast:VARCHAR"],
        },
        ProbedConstructsTestCase {
            description: "STRING, TEXT, VARCHAR2, NVARCHAR and NVARCHAR2 key string, not varchar",
            query: "SELECT k::STRING AS a , CAST ( k AS TEXT ) AS b , CAST ( k AS VARCHAR2 ( 5 ) ) AS c , CAST ( k AS NVARCHAR ) AS d , CAST ( k AS NVARCHAR2 ) AS e FROM input ORDER BY ordinal",
            probed: SNOWFLAKE_CAST_PROBED,
            expected_keys: &["cast:STRING"],
        },
        ProbedConstructsTestCase {
            description: "an alias named like a type, inside a cast's operand or beside it, keys no type",
            query: "SELECT CAST ( ( SELECT 1 AS dec ) AS INT ) AS number , k AS text FROM input ORDER BY ordinal",
            probed: SNOWFLAKE_CAST_PROBED,
            expected_keys: &[],
        },
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = load_policy(&root.join(EVIDENCE_FILE)).expect("the repository policy loads");
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let toml = format!(
            "category = \"relational\"\nconstruct = \"node:select\"\nsession_profile = \"utc-v1\"\n\n\
             [[case]]\nid = \"fixture\"\ndescription = \"d\"\n\
             columns = [{{ name = \"k\", type = \"NUMBER(38,0)\" }}]\nrows = [[\"1\"], [\"2\"]]\n\
             query = \"{}\"\norder = \"ordered\"\ntags = [\"null\", \"duplicates\", \"empty-input\"]\n",
            test_case.query
        );
        std::fs::write(directory.path().join("fixture.toml"), toml).expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");

        let keys = constructs(&cases[0], &Default::default()).expect("constructs are read");

        let found: Vec<&str> = test_case
            .probed
            .iter()
            .copied()
            .filter(|key| keys.iter().any(|held| held == key))
            .collect();
        assert!(
            cases[0].source_sql.contains("UNION ALL"),
            "the fixture holds two rows"
        );
        assert_eq!(found, test_case.expected_keys, "{}", test_case.description);
    }
}

#[test]
fn given_a_snowflake_case_with_setup_when_reading_constructs_then_a_placeholder_reads_as_the_name_it_stands_for()
 {
    let test_cases = [ProbedConstructsTestCase {
        description: "a three-part column name through the run schema parses and keys its dot",
        query: "SELECT {{run_schema}}.t.c AS v FROM {{run_schema}}.t",
        probed: &["node:dot"],
        expected_keys: &["node:dot"],
    }];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = load_policy(&root.join(EVIDENCE_FILE)).expect("the repository policy loads");
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let toml = format!(
            "category = \"relational\"\nconstruct = \"node:column\"\nsession_profile = \"utc-v1\"\n\n\
             [[case]]\nid = \"named\"\ndescription = \"d\"\n\
             columns = [{{ name = \"k\", type = \"NUMBER(10,0)\" }}]\nrows = [[\"1\"]]\n\
             setup = [\"CREATE TABLE t (c NUMBER(10,0))\"]\n\
             query = \"{}\"\norder = \"bag\"\ntags = [\"null\", \"duplicates\", \"empty-input\"]\n",
            test_case.query
        );
        std::fs::write(directory.path().join("named.toml"), toml).expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");

        let keys = constructs(&cases[0], &Default::default());

        let found: Vec<&str> = test_case
            .probed
            .iter()
            .copied()
            .filter(|key| keys.iter().flatten().any(|held| held == key))
            .collect();
        assert_eq!(found, test_case.expected_keys, "{}", test_case.description);
    }
}

#[test]
fn given_input_columns_when_reading_column_types_then_only_a_referenced_column_adds_its_type() {
    let test_cases = [
        ColumnTypesTestCase {
            description: "the query reads the timestamptz column",
            query: "SELECT x2 AS r FROM input ORDER BY ordinal",
            expected_timestamptz: true,
        },
        ColumnTypesTestCase {
            description: "the timestamptz column only exists in the fixture: its type reaches nothing",
            query: "SELECT x1 AS r FROM input ORDER BY ordinal",
            expected_timestamptz: false,
        },
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = load_policy(&root.join("crates/sqlbabel-policy/policy-postgres.toml"))
        .expect("the PostgreSQL policy loads");
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let toml = format!(
            "category = \"translation\"\nconstruct = \"pg.expressions.datatype.timestamptz\"\n\
             session_profile = \"pg-default-v1\"\n\n[[case]]\nid = \"t001\"\ndescription = \"d\"\n\
             columns = [{{ name = \"x1\", type = \"integer\" }}, {{ name = \"x2\", type = \"timestamptz\" }}]\n\
             rows = [[\"1\", \"'2026-01-02 03:04:05+00'\"]]\n\
             query = \"{}\"\norder = \"ordered\"\ntags = [\"type-combination\"]\n",
            test_case.query
        );
        std::fs::write(directory.path().join("typed.toml"), toml).expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");
        let typed = |data_type: &str| {
            let case = &cases[0];
            constructs(
                &sqlbabel_evidence::cases::models::LoadedCase {
                    query_sql: format!("SELECT CAST(NULL AS {data_type})"),
                    inputs: Vec::new(),
                    ..case.clone()
                },
                &Default::default(),
            )
            .expect("the cast reads")
        };
        let timestamptz: Vec<String> = typed("timestamptz")
            .into_iter()
            .filter(|key| key.starts_with("cast:"))
            .collect();

        let types = column_types(&cases[0]);

        assert!(!timestamptz.is_empty(), "the cast keys a type");
        assert_eq!(
            types
                .iter()
                .any(|keys| timestamptz.iter().all(|key| keys.contains(key))),
            test_case.expected_timestamptz,
            "{}: {types:?}",
            test_case.description
        );
    }
}

#[test]
fn given_a_struct_input_column_when_a_field_of_it_is_read_then_its_type_counts_unless_a_relation_has_its_name()
 {
    let test_cases = [
        StructColumnTypesTestCase {
            description: "x1.a reads a field of the STRUCT column x1",
            policy: "policy-bigquery.toml",
            construct: "bq.expressions.data-types.struct",
            session_profile: "bigquery-default-v1",
            struct_type: "STRUCT<a INT64>",
            row: "STRUCT(1 AS a)",
            query: "SELECT x1.a AS r FROM input ORDER BY ordinal",
            expected_counted: true,
        },
        StructColumnTypesTestCase {
            description: "x1.a reads the column a of the table aliased x1, not the STRUCT column",
            policy: "policy-bigquery.toml",
            construct: "bq.expressions.data-types.struct",
            session_profile: "bigquery-default-v1",
            struct_type: "STRUCT<a INT64>",
            row: "STRUCT(1 AS a)",
            query: "SELECT x1.a AS r FROM input AS x1 ORDER BY ordinal",
            expected_counted: false,
        },
        StructColumnTypesTestCase {
            description: "x1.a reads the column a of the subquery aliased x1, not the STRUCT column",
            policy: "policy-bigquery.toml",
            construct: "bq.expressions.data-types.struct",
            session_profile: "bigquery-default-v1",
            struct_type: "STRUCT<a INT64>",
            row: "STRUCT(1 AS a)",
            query: "SELECT x1.a AS r FROM (SELECT 1 AS a) AS x1",
            expected_counted: false,
        },
        StructColumnTypesTestCase {
            description: "x1.a reads the column a of the LATERAL VIEW named x1, whose alias the tree holds as bare text",
            policy: "policy-databricks.toml",
            construct: "db.functions.explode",
            session_profile: "dbx-default-v1",
            struct_type: "STRUCT<a: INT>",
            row: "named_struct('a', 1)",
            query: "SELECT x1.a AS r FROM input LATERAL VIEW explode(array(1)) x1 AS a ORDER BY ordinal",
            expected_counted: false,
        },
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for test_case in test_cases {
        let policy = load_policy(&root.join("crates/sqlbabel-policy").join(test_case.policy))
            .expect("the policy loads");
        let directory = tempfile::tempdir().expect("a temporary directory");
        let toml = format!(
            "category = \"translation\"\nconstruct = \"{}\"\n\
             session_profile = \"{}\"\n\n[[case]]\nid = \"t001\"\ndescription = \"d\"\n\
             columns = [{{ name = \"x1\", type = \"{}\" }}]\n\
             rows = [[\"{}\"]]\n\
             query = \"{}\"\norder = \"ordered\"\ntags = [\"type-combination\"]\n",
            test_case.construct,
            test_case.session_profile,
            test_case.struct_type,
            test_case.row,
            test_case.query
        );
        std::fs::write(directory.path().join("typed.toml"), toml).expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");

        let types = column_types(&cases[0]);

        assert_eq!(
            !types.is_empty(),
            test_case.expected_counted,
            "{}: {types:?}",
            test_case.description
        );
    }
}

#[test]
fn given_clickhouse_effects_when_the_operation_is_unsupported_then_the_report_keeps_nested_expressions_without_refusing_them()
 {
    let test_cases = [
        EffectRefusalTestCase {
            description: "an update keeps arithmetic and the predicate",
            operation: "update",
            sql: "ALTER TABLE items UPDATE units = units + 1 WHERE id = 2",
            expected_refused: "spelling:stmt_alter_update",
            expected_node: "node:eq",
            expected_add: true,
        },
        EffectRefusalTestCase {
            description: "a delete keeps just the predicate",
            operation: "delete",
            sql: "ALTER TABLE items DELETE WHERE id = 2",
            expected_refused: "spelling:stmt_alter_delete",
            expected_node: "node:eq",
            expected_add: false,
        },
        EffectRefusalTestCase {
            description: "column names do not declare a codec or table comment",
            operation: "create",
            sql: "CREATE TABLE items (comment Int32, codec Int32) ENGINE = MergeTree ORDER BY comment",
            expected_refused: "spelling:stmt_create_engine",
            expected_node: "node:order_by",
            expected_add: false,
        },
        EffectRefusalTestCase {
            description: "a default reading ephemeral does not define an ephemeral column",
            operation: "create",
            sql: "CREATE TABLE items (ephemeral Int32, units Int32 DEFAULT ephemeral) ENGINE = Memory",
            expected_refused: "spelling:stmt_create_engine",
            expected_node: "node:create_table",
            expected_add: false,
        },
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = load_policy(&root.join("crates/sqlbabel-policy/policy-clickhouse.toml"))
        .expect("the ClickHouse policy loads");
    let converter = PipelineConverter {
        duckdb_target: Default::default(),
        options: conversion_options(&policy, false),
        python: None,
    };
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let toml = format!(
            r#"category = "effect"
construct = "ch.dml.alter.{}"
session_profile = "clickhouse-default-v1"
[[case]]
id = "e001"
description = "{}"
columns = []
rows = []
setup = ["CREATE TABLE items (id Int32, units Int32) ENGINE = MergeTree ORDER BY id"]
tags = ["effect"]
[case.effect]
statements = ["{}"]
state = [{{ table = "items" }}]"#,
            test_case.operation, test_case.description, test_case.sql
        );
        std::fs::write(directory.path().join("effect.toml"), toml).expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");
        let case = &cases[0];
        let EffectConversion::Refused {
            reasons,
            constructs,
        } = converter.convert_effect(case)
        else {
            panic!("the ClickHouse effect has no conversion rule");
        };
        let verdict = CaseVerdict {
            reference: case.reference.clone(),
            hash: case.hash.clone(),
            verdict: Verdict::Refused {
                reasons,
                constructs,
                snowflake_rejected: false,
            },
            provenance: None,
            error_check: None,
            snowflake_message: None,
            float64_ulps: None,
            microsecond_receipt: None,
        };
        let statement =
            case_statement(case, &verdict, &converter, (None, None)).expect("a statement report");
        assert_eq!(
            statement.refused,
            [test_case.expected_refused],
            "{}",
            test_case.description
        );
        assert_eq!(
            statement.constructs.iter().any(|key| key == "node:add"),
            test_case.expected_add,
            "{}",
            test_case.description
        );
        assert!(
            statement
                .constructs
                .iter()
                .any(|key| key == test_case.expected_node),
            "{}",
            test_case.description
        );
        assert!(
            !statement.constructs.iter().any(|key| key == "fn:WHERE"),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_refused_effect_case_when_finding_where_it_stopped_then_the_refused_statement_and_its_own_keys_are_named()
 {
    let test_cases = [
        RefusedStatementTestCase {
            description: "a setup volume no rule converts stops the case before its statements run",
            setup: &["CREATE TABLE log (a INT)", "DESCRIBE VOLUME v1"],
            statements: &["INSERT INTO log VALUES (1)"],
            expected_stopped: Some((true, "spelling:stmt_describe_volume")),
        },
        RefusedStatementTestCase {
            description: "the second statement under test is refused after the first converted",
            setup: &["CREATE TABLE log (a INT)"],
            statements: &["INSERT INTO log VALUES (1)", "DESCRIBE VOLUME v1"],
            expected_stopped: Some((false, "spelling:stmt_describe_volume")),
        },
        RefusedStatementTestCase {
            description: "a case that converts stopped nowhere",
            setup: &["CREATE TABLE log (a INT)"],
            statements: &["INSERT INTO log VALUES (1)"],
            expected_stopped: None,
        },
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = load_policy(&root.join("crates/sqlbabel-policy/policy-databricks.toml"))
        .expect("the Databricks policy loads");
    let converter = PipelineConverter {
        duckdb_target: Default::default(),
        options: conversion_options(&policy, false),
        python: None,
    };
    let quoted = |sql: &[&str]| -> String {
        sql.iter()
            .map(|statement| format!("\"{statement}\""))
            .collect::<Vec<_>>()
            .join(", ")
    };
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let toml = format!(
            "category = \"effect\"\nconstruct = \"db.ddl.create-volume\"\n\
             session_profile = \"dbx-default-v1\"\n\n[[case]]\nid = \"e001\"\ndescription = \"d\"\n\
             columns = []\nrows = []\nsetup = [{}]\ntags = [\"effect\"]\n\n\
             [case.effect]\nstatements = [{}]\nstate = [{{ table = \"log\" }}]\n",
            quoted(test_case.setup),
            quoted(test_case.statements)
        );
        std::fs::write(directory.path().join("effect.toml"), toml).expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");
        let stopped = refused_statement(&cases[0], &converter);

        assert_eq!(
            stopped.map(|stopped| (
                stopped.setup,
                stopped.keys.iter().any(|key| test_case
                    .expected_stopped
                    .is_some_and(|(_, own)| key == own))
            )),
            test_case.expected_stopped.map(|(setup, _)| (setup, true)),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_duckdb_effect_when_converting_then_each_target_cites_its_own_statement() {
    let test_cases = [
        ReverseCitationTestCase {
            description: "a converted DELETE cites the statement the target receipt names",
            statement: "DELETE FROM t",
            expected_pending: Outcome::UnrecordedTranslates,
            expected_cited: Some("DELETE FROM main.t WHERE TRUE"),
            expected_databricks: Some("DELETE FROM `t`"),
        },
        ReverseCitationTestCase {
            description: "a refused conversion has no receipt to cite",
            statement: "CREATE TABLE k (a INTEGER PRIMARY KEY)",
            expected_pending: Outcome::UnrecordedRefused,
            expected_cited: None,
            expected_databricks: None,
        },
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let policy = load_policy(&root.join("crates/sqlbabel-policy/policy-duckdb.toml"))
        .expect("the DuckDB policy loads");
    let converter = PipelineConverter {
        duckdb_target: Default::default(),
        options: conversion_options(&policy, false),
        python: None,
    };
    for test_case in test_cases {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let toml = format!(
            "category = \"effect\"\nconstruct = \"dd.dml.delete.delete-from\"\n\
             session_profile = \"bigquery-default-v1\"\n\n[[case]]\nid = \"e001\"\ndescription = \"d\"\n\
             columns = []\nrows = []\nsetup = [\"CREATE TABLE t (a INTEGER)\", \"INSERT INTO t VALUES (1)\"]\n\
             tags = [\"effect\"]\n\n[case.effect]\nstatements = [\"{}\"]\nstate = [{{ table = \"t\" }}]\n",
            test_case.statement
        );
        std::fs::write(directory.path().join("effect.toml"), toml).expect("the case file writes");
        let cases = load_cases(directory.path(), &policy).expect("the case loads");
        let sha256 = |statement: &str| -> String {
            let json = serde_json::to_vec(&[statement]).expect("the statements serialise");
            sha2::Sha256::digest(json)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect()
        };

        let cited = effect_citation(&cases[0], &converter);
        let databricks = PipelineConverter {
            duckdb_target: DuckdbTarget::Databricks,
            ..Default::default()
        };
        let export = |verdict| {
            let result = CaseVerdict {
                reference: cases[0].reference.clone(),
                hash: cases[0].hash.clone(),
                verdict,
                provenance: None,
                error_check: None,
                snowflake_message: None,
                float64_ulps: None,
                microsecond_receipt: None,
            };
            case_statement(&cases[0], &result, &databricks, (None, None))
                .expect(test_case.description)
        };
        let pending = export(Verdict::Pending);
        assert_eq!(
            (pending.outcome, pending.effect.is_some()),
            (test_case.expected_pending, false),
            "{}",
            test_case.description
        );

        assert_eq!(
            export(Verdict::Passed)
                .effect
                .map(|citation| citation.statements_sha256),
            test_case.expected_databricks.map(sha256),
            "{}",
            test_case.description
        );
        assert_eq!(
            cited.map(|citation| citation.statements_sha256),
            test_case.expected_cited.map(sha256),
            "{}",
            test_case.description
        );
    }
}
