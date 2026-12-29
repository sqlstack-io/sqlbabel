//! ClickHouse statements converted to DuckDB, and the ones refused.

use crate::clickhouse::analysis::main::analyze::analyze;
use crate::clickhouse::conversion::models::ClickHouseType;
use crate::clickhouse::conversion::tests::test_types::{
    ConstructTestCase, ConstructorTestCase, ConvertTestCase, FieldTestCase,
};

const FIXTURE: &str = "WITH input AS (SELECT * FROM values('ordinal UInt32, x1 Int32, s String, d Float64, \
     n Nullable(Int8), m Decimal(9, 2), f FixedString(4)', (1, -7, 'a', 2.5, NULL, '1.25', '12'))) ";

const INT8: ClickHouseType = ClickHouseType::Integer {
    signed: true,
    bits: 8,
};
const INT32: ClickHouseType = ClickHouseType::Integer {
    signed: true,
    bits: 32,
};
const INT64: ClickHouseType = ClickHouseType::Integer {
    signed: true,
    bits: 64,
};
const UINT8: ClickHouseType = ClickHouseType::Integer {
    signed: false,
    bits: 8,
};
const UINT64: ClickHouseType = ClickHouseType::Integer {
    signed: false,
    bits: 64,
};

#[test]
fn given_typed_steps_when_converted_then_each_proof_names_the_ordered_types() {
    let test_cases = [
        ConstructorTestCase {
            description: "normalization names the input domain and preserves the string family",
            query: "SELECT normalizeUTF8NFD(s) AS r FROM input",
            expected_signature: Ok(
                "clickhouse.normalize_text(NFD(String,U+0001-00FF+0300-036F,ordered)->String)",
            ),
        },
        ConstructorTestCase {
            description: "a supplied separator contributes its exact bytes to the proof",
            query: "SELECT splitByString('::',s) AS r FROM input",
            expected_signature: Ok(
                "clickhouse.text_split(splitByString(String,bytes=[3a, 3a])->Array(String))",
            ),
        },
        ConstructorTestCase {
            description: "one Unicode character may be more than one byte",
            query: "SELECT splitByChar('é',s) AS r FROM input",
            expected_signature: Err("splitByChar"),
        },
        ConstructorTestCase {
            description: "a token limit changes the last field",
            query: "SELECT splitByString('::',s,2) AS r FROM input",
            expected_signature: Err("splitByString"),
        },
        ConstructorTestCase {
            description: "a nested split cannot create a nullable array through nullIf",
            query: "SELECT isNullable(nullIf(splitByChar(',',s),NULL)) AS r FROM input",
            expected_signature: Err("Nullable(Array"),
        },
        ConstructorTestCase {
            description: "binary math keeps the ordered integer domains and nullable result",
            query: "SELECT atan2(n, x1) AS r FROM input",
            expected_signature: Ok(
                "clickhouse.integer_math(atan2(Nullable(Int8))->Nullable(Float64),Int32)",
            ),
        },
        ConstructorTestCase {
            description: "a tuple distance has a different result type from an array distance",
            query: "SELECT L2SquaredDistance((255,0),(0,255)) AS r",
            expected_signature: Err("L2SquaredDistance"),
        },
        ConstructorTestCase {
            description: "a third coordinate cannot be ignored",
            query: "SELECT L1Distance([1,2],[2,3,4]) AS r",
            expected_signature: Err("L1Distance"),
        },
        ConstructorTestCase {
            description: "integer powers of two do not prove arbitrary powers",
            query: "SELECT pow(x1,6) AS r FROM input",
            expected_signature: Err("pow"),
        },
        ConstructorTestCase {
            description: "a zero in just one denominator prevents row division",
            query: "SELECT tupleIntDiv((4, 5), (2, 0)) AS r",
            expected_signature: Err("tupleIntDiv"),
        },
        ConstructorTestCase {
            description: "a constant zero index has no ordinary out-of-bounds default",
            query: "SELECT arrayElement([4, 5], 0) AS r",
            expected_signature: Err("arrayElement"),
        },
        ConstructorTestCase {
            description: "wrapping sum retains the signed nullable input width",
            query: "SELECT sumWithOverflow(n) AS r FROM input",
            expected_signature: Ok(
                "clickhouse.integer_aggregate(Aggregate(sumWithOverflow,Nullable(Int8))->Nullable(Int8))",
            ),
        },
        ConstructorTestCase {
            description: "a typed empty array has no synthetic operand",
            query: "SELECT emptyArrayUInt64() AS r",
            expected_signature: Ok("clickhouse.empty_array_uint64"),
        },
        ConstructorTestCase {
            description: "enumeration returns unsigned positions, not the input values",
            query: "SELECT arrayEnumerate(a) AS r FROM input",
            expected_signature: Ok(
                "clickhouse.array_project(arrayEnumerate(Array(Int32))->Array(UInt32))",
            ),
        },
        ConstructorTestCase {
            description: "bitmap states cannot escape through an alias",
            query: "SELECT bitmapBuild([1, 2]) AS b, bitmapCardinality(b) AS r",
            expected_signature: Err("bitmapBuild"),
        },
        ConstructorTestCase {
            description: "small bitmap iteration does not sort its elements",
            query: "SELECT bitmapToArray(bitmapBuild([4, 2, 4])) AS r",
            expected_signature: Err("bitmapBuild"),
        },
        ConstructorTestCase {
            description: "different bitmap widths cannot share a signature",
            query: "SELECT bitmapHasAll(bitmapBuild([1]), bitmapBuild([256])) AS r",
            expected_signature: Err("bitmapBuild"),
        },
        ConstructorTestCase {
            description: "the aggregate alias hides an input even inside a folded NULL test",
            query: "SELECT quantileExact(0.5)(x1) AS x1 FROM input WHERE isNotNull(x1)",
            expected_signature: Err("aggregate alias"),
        },
        ConstructorTestCase {
            description: "the lower middle preserves the nullable input type",
            query: "SELECT medianExactLow(0.5)(n) AS r FROM input WHERE isNotNull(x1)",
            expected_signature: Ok(
                "clickhouse.exact_median(Aggregate(medianExactLow,0.5,Nullable(Int8))->Nullable(Int8))",
            ),
        },
        ConstructorTestCase {
            description: "an arbitrary quantile is not a median",
            query: "SELECT quantileExact(0.25)(x1) AS r FROM input",
            expected_signature: Err("parameterized_agg"),
        },
        ConstructorTestCase {
            description: "the lambda parameter shadows the outer column",
            query: "SELECT arrayMap(x1 -> x1, a) AS r FROM input",
            expected_signature: Ok("clickhouse.array_identity(Array(Int32))"),
        },
        ConstructorTestCase {
            description: "a literal capture keeps its unsigned width",
            query: "SELECT arrayMap(x -> x + 1, a) AS r FROM input",
            expected_signature: Ok("clickhouse.array_add(Array(Int32),UInt8)"),
        },
        ConstructorTestCase {
            description: "capture nullability belongs to the second operand",
            query: "SELECT arrayMap(x -> x * n, a) AS r FROM input",
            expected_signature: Ok("clickhouse.array_multiply(Array(Int32),Nullable(Int8))"),
        },
        ConstructorTestCase {
            description: "the binder cannot be captured as an outer column",
            query: "SELECT arrayMap(x1 -> x1 + x1, a) AS r FROM input",
            expected_signature: Err("arrayMap"),
        },
        ConstructorTestCase {
            description: "a negative week count is a signed day offset",
            query: "SELECT toDate('1970-01-01') + INTERVAL -2 WEEK AS r",
            expected_signature: Ok("clickhouse.shift_days(Date,Int64)"),
        },
        ConstructorTestCase {
            description: "timestamp shifts preserve nullability",
            query: "SELECT CAST('1970-01-01 00:00:00' AS Nullable(DateTime)) - INTERVAL 3 HOUR AS r",
            expected_signature: Ok("clickhouse.shift_seconds(Nullable(DateTime),Int64)"),
        },
        ConstructorTestCase {
            description: "calendar days are not fixed UTC durations at the timestamp bounds",
            query: "SELECT toDateTime('1970-01-01 00:00:00') + INTERVAL 1 DAY AS r",
            expected_signature: Err("clickhouse.shift_seconds"),
        },
        ConstructorTestCase {
            description: "normalization would overflow Int64",
            query: "SELECT toDateTime('1970-01-01 00:00:00') + INTERVAL 2562047788015216 HOUR AS r",
            expected_signature: Err("clickhouse.shift_seconds"),
        },
        ConstructorTestCase {
            description: "a dynamic count cannot bind a constant shift",
            query: "SELECT toDate('1970-01-01') + INTERVAL x1 DAY AS r FROM input",
            expected_signature: Err("clickhouse.shift_days"),
        },
        ConstructorTestCase {
            description: "the row keeps field nullability and position",
            query: "SELECT (n, s, x1) AS r FROM input",
            expected_signature: Ok("clickhouse.tuple(Nullable(Int8),String,Int32)"),
        },
        ConstructorTestCase {
            description: "a singleton is still a tuple",
            query: "SELECT tuple(x1) AS r FROM input",
            expected_signature: Ok("clickhouse.tuple(Int32)"),
        },
        ConstructorTestCase {
            description: "map keys alternate with values in the proof",
            query: "SELECT map('z', x1, 'a', 2) AS r FROM input",
            expected_signature: Ok("clickhouse.map(String,Int32,String,UInt8)"),
        },
        ConstructorTestCase {
            description: "keys coincide after widening",
            query: "SELECT map(1, 'a', toInt16(1), 'b') AS r",
            expected_signature: Err("clickhouse.map"),
        },
        ConstructorTestCase {
            description: "one non-null column key is unique by construction",
            query: "SELECT map(s, x1) AS r FROM input",
            expected_signature: Ok("clickhouse.map(String,Int32)"),
        },
        ConstructorTestCase {
            description: "a single nullable key is still invalid",
            query: "SELECT map(n, x1) AS r FROM input",
            expected_signature: Err("clickhouse.map"),
        },
        ConstructorTestCase {
            description: "a successful OrNull conversion is still a nullable map key",
            query: "SELECT map(toUInt8OrNull('1'), 'x') AS r",
            expected_signature: Err("clickhouse.map"),
        },
        ConstructorTestCase {
            description: "folding preserves the declared nullability of text and numeric casts",
            query: "SELECT [toUInt8OrNull('1'), accurateCastOrNull(1, 'UInt8'), toUInt8(1)] AS r",
            expected_signature: Ok("clickhouse.array(Nullable(UInt8),Nullable(UInt8),UInt8)"),
        },
        ConstructorTestCase {
            description: "a column could equal the other key",
            query: "SELECT map(s, x1, 'a', 2) AS r FROM input",
            expected_signature: Err("clickhouse.map"),
        },
        ConstructorTestCase {
            description: "a computed key is not a column",
            query: "SELECT map(x1 + 1, s) AS r FROM input",
            expected_signature: Err("clickhouse.map"),
        },
        ConstructorTestCase {
            description: "a bare NULL is not a typed field",
            query: "SELECT tuple(NULL) AS r",
            expected_signature: Err("clickhouse.tuple"),
        },
        ConstructorTestCase {
            description: "typed array call",
            query: "SELECT array(x1, n, 2) AS r FROM input",
            expected_signature: Ok("clickhouse.array(Int32,Nullable(Int8),UInt8)"),
        },
        ConstructorTestCase {
            description: "brackets reverse the argument order",
            query: "SELECT [2, n, x1] AS r FROM input",
            expected_signature: Ok("clickhouse.array(UInt8,Nullable(Int8),Int32)"),
        },
        ConstructorTestCase {
            description: "empty",
            query: "SELECT [] AS r",
            expected_signature: Err("clickhouse.array"),
        },
        ConstructorTestCase {
            description: "no concrete type",
            query: "SELECT array(NULL, NULL) AS r",
            expected_signature: Err("clickhouse.array"),
        },
        ConstructorTestCase {
            description: "mixed boolean and number",
            query: "SELECT [true, 1] AS r",
            expected_signature: Err("clickhouse.array"),
        },
        ConstructorTestCase {
            description: "no common signed width",
            query: "SELECT [x1, toUInt64(1)] AS r FROM input",
            expected_signature: Err("clickhouse.array"),
        },
        ConstructorTestCase {
            description: "a NULL branch produces Variant",
            query: "SELECT if(true, [1], NULL) AS r",
            expected_signature: Err("clickhouse.array"),
        },
        ConstructorTestCase {
            description: "Nullable cannot wrap an array",
            query: "SELECT toNullable([1]) AS r",
            expected_signature: Err("clickhouse.array"),
        },
        ConstructorTestCase {
            description: "a NULL comparison cannot create a nullable array",
            query: "SELECT isNullable(nullIf([s], NULL)) AS r FROM input",
            expected_signature: Err("Nullable(Array"),
        },
        ConstructorTestCase {
            description: "a NULL comparison cannot create a nullable map",
            query: "SELECT isNullable(nullIf(map('a', s), NULL)) AS r FROM input",
            expected_signature: Err("Nullable(Map"),
        },
        ConstructorTestCase {
            description: "LowCardinality cannot wrap an array",
            query: "SELECT toLowCardinality([1]) AS r",
            expected_signature: Err("clickhouse.array"),
        },
    ];
    let input = "WITH input AS (SELECT * FROM values('ordinal UInt32, x1 Int32, s String, d Float64, \
        n Nullable(Int8), m Decimal(9, 2), f FixedString(4), a Array(Int32)', (1, -7, 'a', 2.5, NULL, '1.25', '12', [2, -3]))) ";
    for test_case in test_cases {
        let result = analyze(&format!("{input}{}", test_case.query));
        let actual = result.map(|done| done.steps).map_err(|error| {
            test_case
                .expected_signature
                .is_err_and(|id| error.reason.contains(id))
        });
        assert_eq!(
            actual,
            test_case
                .expected_signature
                .map(|signature| vec![signature.to_owned()])
                .map_err(|_| true),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_unproven_input_bounds_when_converting_then_the_query_is_refused() {
    let test_cases = [
        ConstructTestCase {
            description: "a nested list must not expose its inner elements",
            query: "WITH input AS (SELECT * FROM values('x String','[1,[2,3]]')) SELECT JSONExtractArrayRaw(x) AS r FROM input",
            expected_construct: "fn:JSONEXTRACTARRAYRAW",
        },
        ConstructTestCase {
            description: "a path argument changes the selected object",
            query: "WITH input AS (SELECT * FROM values('x String','{}')) SELECT JSONExtractKeys(x,'a') AS r FROM input",
            expected_construct: "fn:JSONEXTRACTKEYS",
        },
        ConstructTestCase {
            description: "a second placeholder needs a second field",
            query: "WITH input AS (SELECT * FROM values('x String','a')) SELECT format('{}{}',x) AS r FROM input",
            expected_construct: "fn:FORMAT",
        },
        ConstructTestCase {
            description: "printf may truncate embedded NUL bytes",
            query: "WITH input AS (SELECT * FROM values('x String','a\\0b')) SELECT printf('%s',x) AS r FROM input",
            expected_construct: "fn:PRINTF",
        },
        ConstructTestCase {
            description: "the requested Dynamic type must agree with the source byte",
            query: "WITH input AS (SELECT * FROM values('x UInt8',1)) SELECT dynamicElement(CAST(x AS Dynamic),'UInt16') AS r FROM input",
            expected_construct: "fn:DYNAMICELEMENT",
        },
        ConstructTestCase {
            description: "computed input is not a physical byte column",
            query: "WITH input AS (SELECT * FROM values('x UInt8',1)) SELECT dynamicType(CAST(toUInt8(x) AS Dynamic)) AS r FROM input",
            expected_construct: "fn:DYNAMICTYPE",
        },
        ConstructTestCase {
            description: "one fragment invalidates the entire authority proof",
            query: "WITH input AS (SELECT * FROM values('x String','https://a.test/','http://b.test/#c','http://c.test/')) SELECT netloc(x) AS r FROM input",
            expected_construct: "fn:NETLOC",
        },
        ConstructTestCase {
            description: "a multi-label suffix requires a suffix list",
            query: "WITH input AS (SELECT * FROM values('x String','https://a.b.co.uk/')) SELECT cutToFirstSignificantSubdomain(x) AS r FROM input",
            expected_construct: "fn:CUTTOFIRSTSIGNIFICANTSUBDOMAIN",
        },
        ConstructTestCase {
            description: "an empty parameter is not an omitted parameter",
            query: "WITH input AS (SELECT * FROM values('x String','http://a.test/?a=1')) SELECT cutURLParameter(x,'') AS r FROM input",
            expected_construct: "fn:CUTURLPARAMETER",
        },
        ConstructTestCase {
            description: "an embedded zero would truncate the composed text",
            query: "WITH input AS (SELECT * FROM values('x String','a\\0b')) SELECT normalizeUTF8NFC(x) AS r FROM input",
            expected_construct: "fn:NORMALIZEUTF8NFC",
        },
        ConstructTestCase {
            description: "filtering on the normalization alias is a scalar refusal",
            query: "WITH input AS (SELECT * FROM values('x String','a')) SELECT normalizeUTF8NFD(x) AS r FROM input WHERE r='a'",
            expected_construct: "fn:NORMALIZEUTF8NFD",
        },
        ConstructTestCase {
            description: "normalization must check the last row even after NULL and before filtering",
            query: "WITH input AS (SELECT * FROM values('x Nullable(String)','a',NULL,'Ā')) SELECT normalizeUTF8NFC(x) AS r FROM input WHERE x='a'",
            expected_construct: "fn:NORMALIZEUTF8NFC",
        },
        ConstructTestCase {
            description: "a computed value has no direct text facts",
            query: "WITH input AS (SELECT * FROM values('x String','a')) SELECT normalizeUTF8NFC(toString(x)) AS r FROM input",
            expected_construct: "fn:NORMALIZEUTF8NFC",
        },
        ConstructTestCase {
            description: "canonical ordering crosses character boundaries",
            query: "WITH input AS (SELECT * FROM values('x String','a\u{315}\u{300}')) SELECT normalizeUTF8NFD(x) AS r FROM input",
            expected_construct: "fn:NORMALIZEUTF8NFD",
        },
        ConstructTestCase {
            description: "decomposing the ring exposes a mark that must follow the cedilla",
            query: "WITH input AS (SELECT * FROM values('x String','Å\u{327}')) SELECT normalizeUTF8NFKD(x) AS r FROM input",
            expected_construct: "fn:NORMALIZEUTF8NFKD",
        },
        ConstructTestCase {
            description: "a missing upper endpoint cannot be treated as a point",
            query: "WITH input AS (SELECT * FROM values('x UInt32, y Nullable(UInt32)',(1,NULL),(2,5))) SELECT intervalLengthSum(x,y) AS r FROM input",
            expected_construct: "fn:INTERVALLENGTHSUM",
        },
        ConstructTestCase {
            description: "a negative boundary below Int64 promotes differently",
            query: "WITH input AS (SELECT * FROM values('x UInt8',0,1)) SELECT roundDown(x,[-9223372036854775809]) AS r FROM input",
            expected_construct: "fn:ROUNDDOWN",
        },
        ConstructTestCase {
            description: "negating a typed expression does not infer a literal width",
            query: "WITH input AS (SELECT * FROM values('x UInt8',0,1)) SELECT roundDown(x,[-toUInt32(1),0.5]) AS r FROM input",
            expected_construct: "fn:ROUNDDOWN",
        },
        ConstructTestCase {
            description: "a per-row boundary array is not constant",
            query: "WITH input AS (SELECT * FROM values('x UInt8',1,2)) SELECT roundDown(x,[x,2]) AS r FROM input",
            expected_construct: "fn:ROUNDDOWN",
        },
        ConstructTestCase {
            description: "a zero output limit is not a positive rank",
            query: "WITH input AS (SELECT * FROM values('x UInt8',1,2)) SELECT groupArraySorted(0)(x) AS r FROM input",
            expected_construct: "node:parameterized_agg",
        },
        ConstructTestCase {
            description: "a later alias replaces the byte with a value that overflows Decimal32",
            query: "WITH input AS (SELECT * FROM values('x UInt8',1)) SELECT isDecimalOverflow(toDecimal32(x,2)) AS r, toUInt32(100000000) AS x FROM input",
            expected_construct: "fn:ISDECIMALOVERFLOW",
        },
        ConstructTestCase {
            description: "a constant has a different column representation",
            query: "SELECT toColumnTypeName(1) AS r",
            expected_construct: "fn:TOCOLUMNTYPENAME",
        },
        ConstructTestCase {
            description: "the physical column type has no recorded spelling",
            query: "WITH input AS (SELECT * FROM values('x Int8',1)) SELECT toTypeName(x) AS r FROM input",
            expected_construct: "fn:TOTYPENAME",
        },
        ConstructTestCase {
            description: "scaling a byte by ten million can overflow Decimal32",
            query: "WITH input AS (SELECT * FROM values('x UInt8',255)) SELECT isDecimalOverflow(toDecimal32(x,7)) AS r FROM input",
            expected_construct: "fn:ISDECIMALOVERFLOW",
        },
        ConstructTestCase {
            description: "a column is not a literal type name",
            query: "WITH input AS (SELECT * FROM values('x String','UInt32')) SELECT defaultValueOfTypeName(x) AS r FROM input",
            expected_construct: "fn:DEFAULTVALUEOFTYPENAME",
        },
        ConstructTestCase {
            description: "fifty rows exceed the exact summary bound",
            query: "WITH input AS (SELECT * FROM values('x UInt8',0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49)) SELECT quantileGK(100,0.5)(x) AS r FROM input",
            expected_construct: "node:parameterized_agg",
        },
        ConstructTestCase {
            description: "lower accuracy can compress the summary earlier",
            query: "WITH input AS (SELECT * FROM values('x UInt8',0,255)) SELECT quantileGK(10,0.5)(x) AS r FROM input",
            expected_construct: "node:parameterized_agg",
        },
        ConstructTestCase {
            description: "a seventeenth observation can require estimation",
            query: "WITH input AS (SELECT * FROM values('x UInt32',0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16)) SELECT uniqHLL12(x) AS r FROM input",
            expected_construct: "fn:UNIQHLL12",
        },
        ConstructTestCase {
            description: "the order of quartiles is observable",
            query: "WITH input AS (SELECT * FROM values('x UInt8',0,255)) SELECT quantiles(0.75,0.25)(x) AS r FROM input",
            expected_construct: "node:parameterized_agg",
        },
        ConstructTestCase {
            description: "a missing observation can leave zero effective weight",
            query: "WITH input AS (SELECT * FROM values('x Nullable(UInt8), w UInt32',(NULL,1),(5,0))) SELECT quantileExactWeighted(0.5)(x,w) AS r FROM input",
            expected_construct: "node:parameterized_agg",
        },
        ConstructTestCase {
            description: "the weighted expansion exceeds its limit by one",
            query: "WITH input AS (SELECT * FROM values('x UInt8, w UInt32',(5,15),(1,16))) SELECT avgWeighted(x,w) AS r FROM input",
            expected_construct: "fn:AVGWEIGHTED",
        },
        ConstructTestCase {
            description: "equal ordering keys do not prove a unique maximum",
            query: "WITH input AS (SELECT * FROM values('x UInt8, k UInt32',(5,1),(1,1))) SELECT argMax(x,k) AS r FROM input",
            expected_construct: "fn:ARGMAX",
        },
        ConstructTestCase {
            description: "a fused square plus 1024 rounds differently from a rounded square plus 1024",
            query: "WITH input AS (SELECT * FROM values('x UInt32',4294967295,32)) SELECT varPop(x) AS r FROM input",
            expected_construct: "fn:VARPOP",
        },
        ConstructTestCase {
            description: "cancellation cannot prove every partial sum is exact",
            query: "WITH input AS (SELECT * FROM values('x Int64',9007199254740992,-1)) SELECT sumKahan(x) AS r FROM input",
            expected_construct: "fn:SUMKAHAN",
        },
        ConstructTestCase {
            description: "the replaced column has different values",
            query: "WITH input AS (SELECT * REPLACE (if(x=1,-2147483648,0)::Int32 AS x) \
                FROM values('x Int32',1,2)) SELECT sum(x) AS r FROM input",
            expected_construct: "node:star",
        },
        ConstructTestCase {
            description: "a large finite float can truncate differently on the two engines",
            query: "WITH input AS (SELECT * FROM values('x Float64',1e21)) SELECT toInt128(x) AS r FROM input",
            expected_construct: "fn:TOINT128",
        },
        ConstructTestCase {
            description: "a 39-digit input can overflow a signed integer",
            query: "WITH input AS (SELECT * FROM values('x String','170141183460469231731687303715884105728')) SELECT toInt128OrZero(x) AS r FROM input",
            expected_construct: "fn:TOINT128ORZERO",
        },
    ];
    for test_case in test_cases {
        let refusal = analyze(test_case.query).expect_err(test_case.description);
        assert_eq!(
            refusal.construct.map(|item| item.key()).as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_extra_fields_when_checking_a_node_then_only_its_own_spellings_pass() {
    use crate::clickhouse::conversion::_helpers::support::tree::understood;

    let test_cases = [
        FieldTestCase {
            description: "an asserted type is not a comment",
            kind: "annotated",
            field: "type_assertion",
            expected_accepted: false,
        },
        FieldTestCase {
            description: "an inferred type from another expression is not a comment",
            kind: "annotated",
            field: "type_like",
            expected_accepted: false,
        },
        FieldTestCase {
            description: "offset precedes count",
            kind: "select",
            field: "limit_comma",
            expected_accepted: true,
        },
        FieldTestCase {
            description: "an invented field can change meaning",
            kind: "select",
            field: "future_clause",
            expected_accepted: false,
        },
        FieldTestCase {
            description: "the delimiter belongs only to identifiers",
            kind: "select",
            field: "quote_delimiter",
            expected_accepted: false,
        },
        FieldTestCase {
            description: "ties change the number of rows",
            kind: "select",
            field: "limit_with_ties",
            expected_accepted: false,
        },
    ];
    for test_case in test_cases {
        let payload = serde_json::json!({(test_case.field): true});
        assert_eq!(
            understood(&payload, test_case.kind, &[]).is_ok(),
            test_case.expected_accepted,
            "{}",
            test_case.description
        );
    }
}

#[test]
fn given_a_query_over_the_fixture_when_converted_then_duckdb_sql_computes_as_clickhouse_does() {
    let test_cases = [
        ConvertTestCase {
            description: "a differently cased numeric alias cannot change the string sort order",
            query: "SELECT toInt128OrNull(s) AS S FROM input ORDER BY s LIMIT 1",
            expected_sql: &[r#"ORDER BY "input"."s" LIMIT 1"#],
            expected_types: &[ClickHouseType::Integer {
                signed: true,
                bits: 128,
            }],
        },
        ConvertTestCase {
            description: "comments preserve column names, literals and aliases",
            query: "SELECT x1 /* note */, 1 -- literal\n, x1 AS r /* alias */ FROM input",
            expected_sql: &[r#""x1" AS "x1", CAST(1 AS UTINYINT) AS "1""#, r#"AS "r""#],
            expected_types: &[INT32, UINT8, INT32],
        },
        ConvertTestCase {
            description: "unrecognised escapes preserve the path separator, while a null escape contributes no text",
            query: r"SELECT 'a/b\c\N\X41\x41\/\=' AS r FROM input ORDER BY ordinal",
            expected_sql: &[r"'a/b\c\X41A/='"],
            expected_types: &[ClickHouseType::String],
        },
        ConvertTestCase {
            description: "a byte substring guards against splitting a UTF-8 code point",
            query: "SELECT substring(s, 2, 3) AS r FROM input ORDER BY ordinal",
            expected_sql: &[
                r#"substring(CASE WHEN octet_length(encode("s")) <> length("s") THEN CAST(error("#,
            ],
            expected_types: &[ClickHouseType::String],
        },
        ConvertTestCase {
            description: "a constant narrowed into a smaller integer wraps at convert time",
            query: "SELECT toInt8(300) AS r FROM input ORDER BY ordinal",
            expected_sql: &["SELECT CAST(44 AS TINYINT) AS \"r\""],
            expected_types: &[INT8],
        },
        ConvertTestCase {
            description: "an Int64 product that may leave Int64 wraps modulo 2^64 as ClickHouse wraps it",
            query: "SELECT toInt64(x1) * toInt64(9223372036854775807) AS r FROM input ORDER BY ordinal",
            expected_sql: &[
                "+ 9223372036854775808) & 18446744073709551615) - 9223372036854775808 AS BIGINT)",
            ],
            expected_types: &[INT64],
        },
        ConvertTestCase {
            description: "a float rounds half to even in its own type, a decimal half away from zero",
            query: "SELECT round(d, 1) AS r, round(m, 1) AS q FROM input ORDER BY ordinal",
            expected_sql: &[
                "(round_even(\"d\" * 10, 0) / 10) AS \"r\"",
                "CAST(round(\"m\", 1) AS DECIMAL(9, 2)) AS \"q\"",
            ],
            expected_types: &[
                ClickHouseType::Float64,
                ClickHouseType::Decimal {
                    precision: 9,
                    scale: 2,
                },
            ],
        },
        ConvertTestCase {
            description: "a float remainder is x - trunc(x / y) * y, which differs from fmod at an infinite divisor",
            query: "SELECT d % d AS r FROM input ORDER BY ordinal",
            expected_sql: &["(\"d\" - trunc(\"d\" / \"d\") * \"d\") AS \"r\""],
            expected_types: &[ClickHouseType::Float64],
        },
        ConvertTestCase {
            description: "hex of a constant is written at its type's width at convert time",
            query: "SELECT hex(toInt8(-1)) AS r FROM input ORDER BY ordinal",
            expected_sql: &["SELECT 'FF' AS \"r\""],
            expected_types: &[ClickHouseType::String],
        },
        ConvertTestCase {
            description: "a default of the wrong type raises for the whole query, rows or none",
            query: "SELECT toInt8OrDefault(s, n) AS r FROM input ORDER BY ordinal",
            expected_sql: &["SELECT error("],
            expected_types: &[INT8],
        },
        ConvertTestCase {
            description: "valid unary, binary and variadic bit functions propagate an untyped NULL",
            query: "SELECT bitCount(NULL) AS a, bitRotateRight(NULL, 1) AS b, bitTestAny(NULL, 1, 2) AS c FROM input ORDER BY ordinal",
            expected_sql: &["CAST(NULL AS VARCHAR)"],
            expected_types: &[const { ClickHouseType::Nothing }; 3],
        },
        ConvertTestCase {
            description: "a constant bit position outside the width raises for the whole query in bitTestAll",
            query: "SELECT bitTestAll(x1, 3, 40) AS r FROM input ORDER BY ordinal",
            expected_sql: &["SELECT error("],
            expected_types: &[UINT8],
        },
        ConvertTestCase {
            description: "a constant negative shift raises for each row without a guard",
            query: "SELECT bitShiftLeft(x1, -1) AS r FROM input ORDER BY ordinal",
            expected_sql: &["SELECT CAST(error('argument rejected"],
            expected_types: &[INT32],
        },
        ConvertTestCase {
            description: "a constant factorial folds, and a column's guard keeps only the branches its bounds reach",
            query: "SELECT factorial(5) AS r, factorial(x1) AS q FROM input ORDER BY ordinal",
            expected_sql: &["CAST(120 AS UBIGINT) AS \"r\", CAST(1 AS UBIGINT) AS \"q\""],
            expected_types: &[UINT64, UINT64],
        },
        ConvertTestCase {
            description: "text read as a Date is clamped into Date's range, and text with digits no rule reads raises",
            query: "SELECT toDateOrNull(s) AS r FROM input ORDER BY ordinal",
            expected_sql: &[
                "least(greatest(CAST(\"s\" AS DATE), DATE '1970-01-01'), DATE '2149-06-06')",
                "WHEN regexp_matches(\"s\", '[0-9]') THEN CAST(error('no rule reads this text as ClickHouse does') AS DATE)",
            ],
            expected_types: &[ClickHouseType::Date],
        },
        ConvertTestCase {
            description: "a FixedString holds its text padded with zero bytes, read as a number without them",
            query: "SELECT f AS r, toInt64OrZero(f) AS q FROM input ORDER BY ordinal",
            expected_sql: &[
                "CAST('12' || repeat(chr(0), 2) AS VARCHAR)",
                "rtrim(\"f\", chr(0))",
            ],
            expected_types: &[ClickHouseType::FixedString { length: 4 }, INT64],
        },
        ConvertTestCase {
            description: "text cast to a FixedString is padded to its bytes, and longer text raises",
            query: "SELECT CAST(s AS FixedString(3)) AS r, CAST('a' AS FixedString(3)) AS q FROM input ORDER BY ordinal",
            expected_sql: &[
                "CASE WHEN strlen(\"s\") > 3 THEN CAST(error(",
                "'a' || repeat(chr(0), 2) AS \"q\"",
            ],
            expected_types: &[
                ClickHouseType::FixedString { length: 3 },
                ClickHouseType::FixedString { length: 3 },
            ],
        },
        ConvertTestCase {
            description: "a DateTime64 constant keeps only its precision's digits, truncated rather than rounded",
            query: "SELECT CAST('2024-03-05 12:34:56.789' AS DateTime64(2)) AS r FROM input ORDER BY ordinal",
            expected_sql: &["SELECT TIMESTAMP '2024-03-05 12:34:56.78' AS \"r\""],
            expected_types: &[ClickHouseType::DateTime64 { precision: 2 }],
        },
        ConvertTestCase {
            description: "text read as a DateTime64 is cut to its precision, and empty text is the epoch even in OrNull",
            query: "SELECT toDateTime64OrNull(s) AS r FROM input ORDER BY ordinal",
            expected_sql: &[
                "WHEN \"s\" = '' THEN TIMESTAMP '1970-01-01 00:00:00'",
                "CAST(regexp_replace(\"s\", '([.][0-9]{3})[0-9]+$', '\\1') AS TIMESTAMP)",
            ],
            expected_types: &[ClickHouseType::DateTime64 { precision: 3 }],
        },
        ConvertTestCase {
            description: "a month name in the minute position overrides the numeric month",
            query: "SELECT parseDateTime64OrNull(s, '%Y-%m-%d %H:%M:%S') AS r FROM input ORDER BY ordinal",
            expected_sql: &[
                "try_strptime(concat(left(\"s\", 5), substr(\"s\", 9)), '%Y-%d %H:%B:%S')",
            ],
            expected_types: &[ClickHouseType::DateTime64 { precision: 6 }],
        },
        ConvertTestCase {
            description: "best effort with zero precision returns DateTime rather than DateTime64(0)",
            query: "SELECT parseDateTime64BestEffortOrZero(s, 0, 'UTC') AS r FROM input ORDER BY ordinal",
            expected_sql: &["TIMESTAMP '1970-01-01 00:00:00'"],
            expected_types: &[ClickHouseType::DateTime],
        },
        ConvertTestCase {
            description: "whole-second Joda patterns infer scale zero",
            query: "SELECT parseDateTime64InJodaSyntax(s, 'yyyy-MM-dd HH:mm:ss') AS r FROM input ORDER BY ordinal",
            expected_sql: &["TRY_CAST(\"s\" AS TIMESTAMP)"],
            expected_types: &[ClickHouseType::DateTime64 { precision: 0 }],
        },
        ConvertTestCase {
            description: "a zoned DateTime reads its text as a wall time in the zone",
            query: "SELECT toDateTime(s, 'Asia/Kolkata') AS r FROM input ORDER BY ordinal",
            expected_sql: &["timezone('Asia/Kolkata', CAST(\"s\" AS TIMESTAMP))"],
            expected_types: &[ClickHouseType::ZonedDateTime {
                zone: "Asia/Kolkata",
            }],
        },
        ConvertTestCase {
            description: "a zoned DateTime compared with a UTC one compares instants",
            query: "SELECT toDateTime(s, 'Asia/Kolkata') = toDateTime(s) AS r FROM input ORDER BY ordinal",
            expected_sql: &[" = timezone('UTC', CASE "],
            expected_types: &[UINT8],
        },
        ConvertTestCase {
            description: "a UTC DateTime default for a zoned target keeps its instant",
            query: "SELECT toDateTimeOrDefault(s, 'Asia/Kolkata', toDateTime(s)) AS r FROM input ORDER BY ordinal",
            expected_sql: &["ELSE timezone('UTC', CASE "],
            expected_types: &[ClickHouseType::ZonedDateTime {
                zone: "Asia/Kolkata",
            }],
        },
        ConvertTestCase {
            description: "inf, infinity and nan text in any case is read as the float, not as no number",
            query: "SELECT toFloat64OrZero(s) AS r, toFloat64OrZero('NaN') AS q, toFloat64OrDefault('-Infinity', 7.) AS p FROM input ORDER BY ordinal",
            expected_sql: &[
                "[iI][nN][fF]([iI][nN][iI][tT][yY])?|[nN][aA][nN]",
                "regexp_matches(\"s\", '[0-9.]|^[+-]*([iI][nN][fF]|[nN][aA][nN])')",
                "CAST('nan' AS DOUBLE) AS \"q\"",
                "CAST('-inf' AS DOUBLE) AS \"p\"",
            ],
            expected_types: &[
                ClickHouseType::Float64,
                ClickHouseType::Float64,
                ClickHouseType::Float64,
            ],
        },
        ConvertTestCase {
            description: "a UInt8 or Bool condition chooses a branch",
            query: "SELECT if(s = 'a', 1, 2) AS r, multiIf(true, 1, 2) AS q, (s == 'a') ? 4 : 7 AS v FROM input ORDER BY ordinal",
            expected_sql: &["CASE WHEN "],
            expected_types: &[UINT8, UINT8, UINT8],
        },
        ConvertTestCase {
            description: "a structured cast keeps the nullable target for a nullable input",
            query: "SELECT CAST(n AS Nullable(Int32)) AS r FROM input ORDER BY ordinal",
            expected_sql: &["AS INTEGER)"],
            expected_types: &[INT32],
        },
        ConvertTestCase {
            description: "a whole float is written without DuckDB's .0",
            query: "SELECT toString(d) AS r FROM input ORDER BY ordinal",
            expected_sql: &["regexp_replace(CAST(\"d\" AS VARCHAR), '\\.0$', '')"],
            expected_types: &[ClickHouseType::String],
        },
        ConvertTestCase {
            description: "an unaliased literal is named by its value, a whole float by its digits and point",
            query: "SELECT 2.5, nan, -1 FROM input ORDER BY ordinal",
            expected_sql: &[
                "AS \"2.5\"",
                "CAST('nan' AS DOUBLE) AS \"nan\"",
                "AS \"-1\"",
            ],
            expected_types: &[ClickHouseType::Float64, ClickHouseType::Float64, INT8],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: refused: {refusal:?}", test_case.description));
        for fragment in test_case.expected_sql {
            assert!(
                converted.sql.contains(fragment),
                "{}: `{fragment}` not in {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<ClickHouseType> = converted
            .columns
            .into_iter()
            .map(|(_, data_type)| data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_a_query_no_rule_covers_when_converted_then_the_refusal_names_its_construct() {
    let test_cases = [
        ConstructTestCase {
            description: "a NULL dividend can still raise on its underlying logarithm",
            query: "SELECT intDiv(log10(n), 1) AS r FROM input ORDER BY ordinal",
            expected_construct: "node:intDiv",
        },
        ConstructTestCase {
            description: "math stays refused: ClickHouse's exp is not correctly rounded",
            query: "SELECT exp(d) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:EXP",
        },
        ConstructTestCase {
            description: "a time zone no rule takes",
            query: "SELECT toDateTime(s, 'Europe/Berlin') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:TODATETIME",
        },
        ConstructTestCase {
            description: "one-character UTF8 subsequence on empty input depends on the next row",
            query: "SELECT hasSubsequenceUTF8(s, 'a') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:HASSUBSEQUENCEUTF8",
        },
        ConstructTestCase {
            description: "case folding does not remove the UTF8 subsequence block dependency",
            query: "SELECT hasSubsequenceCaseInsensitiveUTF8(s, 'a') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:HASSUBSEQUENCECASEINSENSITIVEUTF8",
        },
        ConstructTestCase {
            description: "a LIKE pattern with a backslash, which ClickHouse reads as an escape",
            query: "SELECT s LIKE 'a\\\\%' AS r FROM input ORDER BY ordinal",
            expected_construct: "node:like",
        },
        ConstructTestCase {
            description: "greatest of a NaN, which ClickHouse orders unlike DuckDB",
            query: "SELECT greatest(d, nan) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:GREATEST",
        },
        ConstructTestCase {
            description: "a FixedString compared with a String, which ClickHouse compares without trailing zero bytes",
            query: "SELECT f = s AS r FROM input ORDER BY ordinal",
            expected_construct: "node:eq",
        },
        ConstructTestCase {
            description: "repeat beyond ClickHouse's maximum count",
            query: "SELECT repeat(s, 1000001) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:REPEAT",
        },
        ConstructTestCase {
            description: "a byte substring with a variable offset",
            query: "SELECT substring(s, x1, 3) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:SUBSTRING",
        },
        ConstructTestCase {
            description: "a FixedString read as a Decimal, which ClickHouse does not read as it reads a String",
            query: "SELECT toDecimal32OrZero(f, 2) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:TODECIMAL32ORZERO",
        },
        ConstructTestCase {
            description: "plain parsing of a nullable string depends on the rest of the block",
            query: "SELECT parseDateTimeBestEffort(toNullable(s)) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:PARSEDATETIMEBESTEFFORT",
        },
        ConstructTestCase {
            description: "a UTC conversion outside the session zone changes the wall time",
            query: "SELECT fromUTCTimestamp(toDateTime(s), 'Asia/Kolkata') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:FROMUTCTIMESTAMP",
        },
        ConstructTestCase {
            description: "the TO_UNIXTIME alias also rejects nullable input blocks",
            query: "SELECT TO_UNIXTIME(toNullable(s), '%Y') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:TO_UNIXTIME",
        },
        ConstructTestCase {
            description: "a date format supplied by a column",
            query: "SELECT parseDateTimeOrNull(s, s) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:PARSEDATETIMEORNULL",
        },
        ConstructTestCase {
            description: "a best effort parser with nanosecond precision",
            query: "SELECT parseDateTime64BestEffort(s, 9) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:PARSEDATETIME64BESTEFFORT",
        },
        ConstructTestCase {
            description: "a folded precision that fits UInt8 but has type UInt16",
            query: "SELECT parseDateTime64BestEffortOrNull(s, toUInt16(3), 'UTC') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:PARSEDATETIME64BESTEFFORTORNULL",
        },
        ConstructTestCase {
            description: "a nullable precision makes even an OrZero result nullable",
            query: "SELECT parseDateTime64BestEffortOrZero(s, toNullable(3)) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:PARSEDATETIME64BESTEFFORTORZERO",
        },
        ConstructTestCase {
            description: "a nullable format changes the result type",
            query: "SELECT parseDateTimeOrZero(s, toNullable('%Y')) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:PARSEDATETIMEORZERO",
        },
        ConstructTestCase {
            description: "a nullable zone changes the result type",
            query: "SELECT parseDateTimeBestEffortOrZero(s, toNullable('UTC')) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:PARSEDATETIMEBESTEFFORTORZERO",
        },
        ConstructTestCase {
            description: "a DateTime64 of nanoseconds, which DuckDB's TIMESTAMP does not hold",
            query: "SELECT toDateTime64(s, 9) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:TODATETIME64",
        },
        ConstructTestCase {
            description: "a NULL cannot supply the missing rotation distance",
            query: "SELECT bitRotateLeft(NULL) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:BITROTATELEFT",
        },
        ConstructTestCase {
            description: "a NULL cannot hide an extra rotation argument",
            query: "SELECT bitRotateRight(NULL, 1, 2) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:BITROTATERIGHT",
        },
        ConstructTestCase {
            description: "an extra argument invalidates a unary bit count even with NULL",
            query: "SELECT bitCount(NULL, 1) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:BITCOUNT",
        },
        ConstructTestCase {
            description: "an unknown bit function still has no rule when passed NULL",
            query: "SELECT bitFake(NULL) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:BITFAKE",
        },
        ConstructTestCase {
            description: "a signed bit position in bitTestAll, which ClickHouse rejects",
            query: "SELECT bitTestAll(x1, x1) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:BITTESTALL",
        },
        ConstructTestCase {
            description: "a lone point, which ClickHouse reads as 0 where no rule reads it",
            query: "SELECT toFloat64OrNull('.') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:TOFLOAT64ORNULL",
        },
        ConstructTestCase {
            description: "nan after two plus signs, which ClickHouse reads as nan where no rule reads it",
            query: "SELECT toFloat64OrNull('++nan') AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:TOFLOAT64ORNULL",
        },
        ConstructTestCase {
            description: "an Int32 condition of if, which ClickHouse rejects as not UInt8",
            query: "SELECT if(x1, 1, 2) AS r FROM input ORDER BY ordinal",
            expected_construct: "fn:IF",
        },
        ConstructTestCase {
            description: "a Nullable(Int8) condition of CASE, which ClickHouse rejects as not UInt8",
            query: "SELECT CASE WHEN n THEN 1 ELSE 2 END AS r FROM input ORDER BY ordinal",
            expected_construct: "node:case",
        },
        ConstructTestCase {
            description: "a Date compared with a zoned DateTime, which ClickHouse reads in the zone",
            query: "SELECT toDate(s) = toDateTime(s, 'Asia/Kolkata') AS r FROM input ORDER BY ordinal",
            expected_construct: "node:eq",
        },
    ];
    for test_case in test_cases {
        let refusal =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect_err(test_case.description);
        assert_eq!(
            refusal
                .construct
                .map(|construct| construct.key())
                .as_deref(),
            Some(test_case.expected_construct),
            "{}",
            test_case.description
        );
    }
}
