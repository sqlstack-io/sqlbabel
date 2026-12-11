//! JSON, CSV, XML and VARIANT functions: their result types, and which calls are Databricks's compile-time rejections and which only lack a rule.

use sqlbabel_diagnostics::refusals::models::RefusalCategory;

use crate::databricks::analysis::main::analyze::analyze;
use crate::databricks::conversion::models::{DatabricksType, Element, StructField};
use crate::databricks::conversion::tests::test_types::{CategoryTestCase, ConvertTestCase};

const FIXTURE: &str = "WITH input AS (SELECT * FROM VALUES (1, CAST(-7 AS INT), CAST('a' AS STRING)), \
     (2, CAST(NULL AS INT), CAST(NULL AS STRING)) AS input(ordinal, x1, s)) ";

/// `STRUCT<a: INT, b: STRING>`, the struct the schema `a INT, b STRING` names.
const ROW: DatabricksType = DatabricksType::Struct(&[
    StructField {
        name: "a",
        data_type: DatabricksType::Int,
    },
    StructField {
        name: "b",
        data_type: DatabricksType::String,
    },
]);

#[test]
fn given_a_document_function_of_supported_arguments_when_converted_then_it_returns_databricks_types()
 {
    let test_cases = [
        ConvertTestCase {
            description: "FROM_JSON and FROM_CSV read a schema of fields, a constant string or one cast to STRING, into a struct",
            query: "SELECT from_json(s, 'a INT' || ', b STRING') AS j, from_csv(s, CAST('a INT, b STRING' AS STRING)) AS c FROM input",
            expected_sql: &["AS STRUCT(\"a\" INTEGER, \"b\" VARCHAR)"],
            expected_types: &[ROW, ROW],
        },
        ConvertTestCase {
            description: "FROM_CSV reads an integer field of ASCII text with no digit as NULL, leaving other text to raise, as Java reads other scripts' digits",
            query: "SELECT from_csv(s, 'a INT, b STRING') AS c FROM input",
            expected_sql: &["regexp_full_match(element[1], '[\\t !#-&(-/:-~]+|"],
            expected_types: &[ROW],
        },
        ConvertTestCase {
            description: "FROM_CSV with a sep option splits at it and reads DATE, TIMESTAMP and BOOLEAN fields",
            query: "SELECT from_csv(s, 'd DATE, t TIMESTAMP, b BOOLEAN', map('sep', ';')) AS r FROM input",
            expected_sql: &["|| ';', ", "[^\\;\"", "TRY_CAST(element[2] AS TIMESTAMPTZ)"],
            expected_types: &[DatabricksType::Struct(&[
                StructField {
                    name: "d",
                    data_type: DatabricksType::Date,
                },
                StructField {
                    name: "t",
                    data_type: DatabricksType::Timestamp,
                },
                StructField {
                    name: "b",
                    data_type: DatabricksType::Boolean,
                },
            ])],
        },
        ConvertTestCase {
            description: "FROM_JSON reads DOUBLE, BOOLEAN, DATE and TIMESTAMP fields, a date of one-digit month or day too, from year 0001 and before hour 24",
            query: "SELECT from_json(s, 'x DOUBLE, y BOOLEAN, z DATE, t TIMESTAMP') AS r FROM input",
            expected_sql: &[
                "'([1-9][0-9]{3}|0[1-9][0-9]{2}|00[1-9][0-9]|000[1-9])-[0-9]{1,2}-[0-9]{1,2}') THEN TRY_CAST(",
                "[T ]([01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9]",
                "sqlbabel.databricks_json_checked_v1(",
            ],
            expected_types: &[DatabricksType::Struct(&[
                StructField {
                    name: "x",
                    data_type: DatabricksType::Double,
                },
                StructField {
                    name: "y",
                    data_type: DatabricksType::Boolean,
                },
                StructField {
                    name: "z",
                    data_type: DatabricksType::Date,
                },
                StructField {
                    name: "t",
                    data_type: DatabricksType::Timestamp,
                },
            ])],
        },
        ConvertTestCase {
            description: "FROM_JSON reads a top-level ARRAY<INT> and MAP<STRING, INT>, NULL for JSON of the other shape, the MAP through the check that raises for a repeated top-level key",
            query: "SELECT from_json(s, 'ARRAY<INT>') AS a, from_json(s, 'MAP<STRING, INT>') AS m FROM input",
            expected_sql: &[
                "json_type(json_document) IN ('NULL', 'OBJECT') THEN NULL",
                "sqlbabel.databricks_json_checked_v2(",
                "sqlbabel.databricks_json_checked_v1(",
                "map(json_keys(json_document), ",
            ],
            expected_types: &[
                DatabricksType::Array(Element::Int),
                DatabricksType::Map(Element::String, Element::Int),
            ],
        },
        ConvertTestCase {
            description: "FROM_JSON reads a schema naming a STRUCT type as that struct",
            query: "SELECT from_json(s, 'STRUCT<a: INT, b: STRING>') AS r FROM input",
            expected_sql: &["json_type(json_document, '$.\"a\"')"],
            expected_types: &[ROW],
        },
        ConvertTestCase {
            description: "TO_JSON, TO_CSV and TO_XML write a struct as STRING",
            query: "SELECT to_json(named_struct('a', x1, 'b', s)) AS j, to_csv(named_struct('a', x1, 'b', s)) AS c, \
                    to_xml(named_struct('a', x1, 'b', s)) AS x FROM input",
            expected_sql: &["'<ROW' || '>' || document_text0 || chr(10) || '</ROW>'"],
            expected_types: &[
                DatabricksType::String,
                DatabricksType::String,
                DatabricksType::String,
            ],
        },
        ConvertTestCase {
            description: "TO_CSV writes a struct of a string and a DOUBLE as STRING, quoting the string where it must and escaping its quotes",
            query: "SELECT to_csv(named_struct('s', s, 'd', CAST(x1 AS DOUBLE))) AS c FROM input",
            expected_sql: &["replace(struct_extract(json_document, 's'), '\"', '\\\"')"],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "TO_CSV raises for a first field starting with univocity's comment character, and for any character up to U+0020 at a string's edge, which univocity trims",
            query: "SELECT to_csv(named_struct('s', s, 't', s)) AS c FROM input",
            expected_sql: &[
                r"WHEN regexp_matches(struct_extract(json_document, 's'), '^[\x00-\x20]*#') THEN",
                r#"regexp_full_match(struct_extract(json_document, 't'), '[^,"\\\x00-\x20]([^,"\\\r\n]*[^,"\\\x00-\x20])?')"#,
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "TO_JSON writes DOUBLE, DECIMAL, DATE and TIMESTAMP fields, a TIMESTAMP to the millisecond with a Z",
            query: "SELECT to_json(named_struct('d', CAST(x1 AS DOUBLE), 'n', CAST(x1 AS DECIMAL(5,2)), \
                    'dt', DATE'2024-02-29', 'ts', TIMESTAMP'2024-02-29 12:34:56')) AS j FROM input",
            expected_sql: &[
                "'%Y-%m-%dT%H:%M:%S.%g') || 'Z' END ELSE CAST(error('the year of the time is outside those no rule shows Databricks writing') AS VARCHAR) END) || '\"'",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "TO_XML writes a nested struct, an array's elements each on a line, a field named _id as an attribute, and a rowTag's element",
            query: "SELECT to_xml(named_struct('_id', x1, 'arr', array(x1, 2), 'n', named_struct('d', CAST(x1 AS DOUBLE), 'dt', DATE'2024-02-29'))) AS r, \
                    to_xml(named_struct('a', x1), map('rowTag', 'item')) AS t FROM input",
            expected_sql: &[
                "' id=\"' || CASE WHEN struct_extract(json_document, '_id') IS NULL THEN",
                "lambda element0: element0 IS NOT NULL), lambda element0: chr(10) || '    <arr>'",
                "chr(10) || '        <d>' ||",
                "WHEN document_text0 = '' THEN '<item/>'",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::String],
        },
        ConvertTestCase {
            description: "VARIANT_GET and TRY_VARIANT_GET read the type their literal names",
            query: "SELECT variant_get(parse_json(s), '$.a', 'INT') AS g, try_variant_get(parse_json(s), '$[0].b', 'STRING') AS t FROM input",
            expected_sql: &["json_extract(json_document, '$[0].\"b\"')"],
            expected_types: &[DatabricksType::Int, DatabricksType::String],
        },
        ConvertTestCase {
            description: "VARIANT_GET into DOUBLE reads a whole number or plain decimal, and into BOOLEAN a boolean",
            query: "SELECT variant_get(parse_json(s), '$.d', 'DOUBLE') AS d, try_variant_get(parse_json(s), '$.t', 'BOOLEAN') AS t FROM input",
            expected_sql: &[
                "AS DOUBLE)",
                "json_type(json_extract(json_document, '$.\"t\"')) = 'BOOLEAN'",
            ],
            expected_types: &[DatabricksType::Double, DatabricksType::Boolean],
        },
        ConvertTestCase {
            description: "VARIANT_GET into ARRAY<INT> reads each element of an array as INT",
            query: "SELECT try_variant_get(parse_json(s), '$.c', 'ARRAY<INT>') AS r FROM input",
            expected_sql: &[
                r#"list_transform(json_extract(json_extract(json_document, '$."c"'), '$[*]')"#,
                "AS INTEGER[])",
            ],
            expected_types: &[DatabricksType::Array(Element::Int)],
        },
        ConvertTestCase {
            description: "VARIANT_GET into DECIMAL reads a whole number or plain decimal at the type's scale",
            query: "SELECT variant_get(parse_json(s), '$', 'DECIMAL(5,2)') AS r FROM input",
            expected_sql: &["TRY_CAST(json_extract_string(json_document, '$') AS DECIMAL(5, 2))"],
            expected_types: &[DatabricksType::Decimal {
                precision: 5,
                scale: 2,
            }],
        },
        ConvertTestCase {
            description: "SCHEMA_OF_JSON of constant JSON names the schema Databricks infers, merging an array's elements and naming a null STRING",
            query: "SELECT schema_of_json('[{\"a\":1},{\"b\":\"x\",\"a\":2.5}]') AS a, \
                    schema_of_json('{\"g\":12345678901234567890,\"e\":null,\"f\":[]}') AS b FROM input",
            expected_sql: &[
                "'ARRAY<STRUCT<a: DOUBLE, b: STRING>>'",
                "'STRUCT<e: STRING, f: ARRAY<STRING>, g: DECIMAL(20,0)>'",
            ],
            expected_types: &[DatabricksType::String, DatabricksType::String],
        },
        ConvertTestCase {
            description: "SCHEMA_OF_JSON of constant JSON merged by a rule no recording shows reads it when the query runs",
            query: "SELECT schema_of_json('[1, true]') AS r FROM input",
            expected_sql: &["json_type("],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "SCHEMA_OF_JSON of a column raises loudly for text Databricks's lenient defaults may read, before DuckDB's malformed-JSON error",
            query: "SELECT schema_of_json(s) AS r FROM input",
            expected_sql: &[
                r"WHEN regexp_matches(document_text, '^\s*(\x27|\+|-?(NaN|INF|Infinity))') THEN CAST(CAST('json_fidelity#?: text DuckDB does not read as JSON",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "TO_VARIANT_OBJECT of an array is a VARIANT, and SCHEMA_OF_VARIANT a STRING",
            query: "SELECT to_variant_object(array(x1)) AS v, schema_of_variant(parse_json(s)) AS t FROM input",
            expected_sql: &["CAST(to_json("],
            expected_types: &[DatabricksType::Variant, DatabricksType::String],
        },
        ConvertTestCase {
            description: "SCHEMA_OF_CSV of a constant line is inferred while converting",
            query: "SELECT schema_of_json(s) AS j, schema_of_csv('-1,abc,2.5') AS c FROM input",
            expected_sql: &["'STRUCT<_c0: INT, _c1: STRING, _c2: DOUBLE>'"],
            expected_types: &[DatabricksType::String, DatabricksType::String],
        },
        ConvertTestCase {
            description: "SCHEMA_OF_CSV infers a quoted number, BOOLEAN, DATE, TIMESTAMP, DECIMAL past BIGINT, an exponent and NaN as DOUBLE, and an empty field as STRING",
            query: "SELECT schema_of_csv('\"7\",false,2024-02-29,2000-12-31 23:59:59,-12345678901234567890,1e5,NaN,') AS c FROM input",
            expected_sql: &[
                "'STRUCT<_c0: INT, _c1: BOOLEAN, _c2: DATE, _c3: TIMESTAMP, _c4: DECIMAL(20,0), _c5: DOUBLE, _c6: DOUBLE, _c7: STRING>'",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "SCHEMA_OF_AVRO of a record of primitive fields names every field NOT NULL but the nullable union",
            query: r#"SELECT schema_of_avro('{"type": "record", "name": "r", "fields": [{"name": "a", "type": "int"}, {"name": "b", "type": ["null", "string"]}, {"name": "c", "type": "double"}, {"name": "d", "type": "boolean"}]}') AS r FROM input"#,
            expected_sql: &[
                "'STRUCT<a: INT NOT NULL, b: STRING, c: DOUBLE NOT NULL, d: BOOLEAN NOT NULL>'",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "SCHEMA_OF_AVRO of an array, a map and a nested record leaves array elements and map values unmarked",
            query: r#"SELECT schema_of_avro('{"type": "record", "name": "r", "fields": [{"name": "xs", "type": {"type": "array", "items": "long"}}, {"name": "m", "type": {"type": "map", "values": "string"}}, {"name": "n", "type": {"type": "record", "name": "n", "fields": [{"name": "k", "type": "string"}]}}]}') AS r FROM input"#,
            expected_sql: &[
                "'STRUCT<xs: ARRAY<BIGINT> NOT NULL, m: MAP<STRING, STRING> NOT NULL, n: STRUCT<k: STRING NOT NULL> NOT NULL>'",
            ],
            expected_types: &[DatabricksType::String],
        },
        ConvertTestCase {
            description: "VARIANT_EXPLODE in FROM returns an INT position, a STRING key and a VARIANT value",
            query: "SELECT pos, key, value FROM variant_explode_outer(parse_json('{\"a\":1}'))",
            expected_sql: &["list_sort(json_keys(json_document))"],
            expected_types: &[
                DatabricksType::Int,
                DatabricksType::String,
                DatabricksType::Variant,
            ],
        },
    ];
    for test_case in test_cases {
        let converted = analyze(&format!("{FIXTURE}{}", test_case.query))
            .unwrap_or_else(|refusal| panic!("{}: {}", test_case.description, refusal.reason));
        for expected in test_case.expected_sql {
            assert!(
                converted.sql.contains(expected),
                "{}: {}",
                test_case.description,
                converted.sql
            );
        }
        let types: Vec<DatabricksType> = converted
            .columns
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        assert_eq!(types, test_case.expected_types, "{}", test_case.description);
    }
}

#[test]
fn given_a_document_call_databricks_rejects_or_no_rule_reads_when_converted_then_its_refusal_says_which()
 {
    let test_cases = [
        CategoryTestCase {
            description: "FROM_JSON's schema read from a column, which Databricks rejects as no string literal",
            query: "SELECT from_json(s, s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "FROM_CSV's schema as a NULL cast to STRING, which Databricks rejects",
            query: "SELECT from_csv(s, CAST(NULL AS STRING)) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "a schema naming no type, which Databricks's parser rejects",
            query: "SELECT from_json(s, 'Spark SQL') AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "FROM_CSV with a quote as its separator, which no recording shows Databricks reading, only lacks a rule",
            query: "SELECT from_csv(s, 'a INT', map('sep', '\"')) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "FROM_CSV with an option other than sep only lacks a rule",
            query: "SELECT from_csv(s, 'a INT', map('mode', 'FAILFAST')) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "an empty schema, which Databricks rejects as an empty statement",
            query: "SELECT from_csv(s, '') AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "a schema naming VARCHAR, which Databricks reads though the parser does not, only lacks a rule",
            query: "SELECT from_json(s, 'a VARCHAR(3)') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "a DECIMAL field, which Databricks reads but no rule reads as it does",
            query: "SELECT from_json(s, 'a DECIMAL(5,2)') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "a schema from a function of a literal, which Databricks may fold, only lacks a rule",
            query: "SELECT from_json(s, upper('a INT')) AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "a schema with a comment, which this reading does not judge",
            query: "SELECT from_json(s, 'a INT COMMENT ''x''') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "TO_JSON of text, which Databricks rejects as no struct, array, map or variant",
            query: "SELECT to_json(s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "TO_XML of text, which Databricks rejects as no struct",
            query: "SELECT to_xml(s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_CSV of a column, which Databricks rejects as no constant",
            query: "SELECT schema_of_csv(s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_CSV of a whole number INT cannot hold, which no recording shows Databricks inferring",
            query: "SELECT schema_of_csv('2147483648') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_CSV of a day February does not hold, which no recording shows Databricks inferring",
            query: "SELECT schema_of_csv('2023-02-29') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_CSV of a time at hour 24, which no recording shows Databricks inferring",
            query: "SELECT schema_of_csv('2024-01-01 24:00:00') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_CSV of an exponent with a fraction, which Spark may infer as DECIMAL",
            query: "SELECT schema_of_csv('1.5e1') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_CSV of an empty line, which Databricks fails on",
            query: "SELECT schema_of_csv('') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_CSV of a quoted field holding a comma, which the line's split cannot read",
            query: "SELECT schema_of_csv('\"a,b\"') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_CSV of a 39-digit whole number, past the widest DECIMAL",
            query: "SELECT schema_of_csv('123456789012345678901234567890123456789') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_AVRO of a column, which Databricks rejects as no constant",
            query: "SELECT schema_of_avro(s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_AVRO of a union of two non-null types, which no recording shows Databricks naming",
            query: r#"SELECT schema_of_avro('{"type": "record", "name": "r", "fields": [{"name": "a", "type": ["int", "string"]}]}') AS r FROM input"#,
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "SCHEMA_OF_AVRO of a record that defines its own name twice, which Avro rejects",
            query: r#"SELECT schema_of_avro('{"type": "record", "name": "r", "fields": [{"name": "n", "type": {"type": "record", "name": "r", "fields": [{"name": "k", "type": "int"}]}}]}') AS r FROM input"#,
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "VARIANT_GET of text, which Databricks rejects as no VARIANT",
            query: "SELECT variant_get(s, '$.a', 'INT') AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "VARIANT_GET into ARRAY<FLOAT>, whose elements no rule casts as Databricks does",
            query: "SELECT variant_get(parse_json(s), '$.a', 'ARRAY<FLOAT>') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "VARIANT_GET into DATE, which no rule casts as Databricks does",
            query: "SELECT variant_get(parse_json(s), '$.a', 'DATE') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "VARIANT_GET of a wildcard path, which no rule reads",
            query: "SELECT variant_get(parse_json(s), '$.a[*]', 'INT') AS r FROM input",
            expected_category: RefusalCategory::MissingRule,
        },
        CategoryTestCase {
            description: "TO_VARIANT_OBJECT of text, which Databricks rejects as no cast to VARIANT",
            query: "SELECT to_variant_object(s) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "VARIANT_EXPLODE in a SELECT list, which Databricks resolves only as a table function",
            query: "SELECT variant_explode(parse_json(s)) AS r FROM input",
            expected_category: RefusalCategory::TypeCondition,
        },
        CategoryTestCase {
            description: "VARIANT_EXPLODE of text in FROM, which Databricks rejects as no VARIANT",
            query: "SELECT pos FROM variant_explode('[1]')",
            expected_category: RefusalCategory::TypeCondition,
        },
    ];
    for test_case in test_cases {
        let refusal =
            analyze(&format!("{FIXTURE}{}", test_case.query)).expect_err(test_case.description);
        assert_eq!(
            refusal.category, test_case.expected_category,
            "{}: {}",
            test_case.description, refusal.reason
        );
    }
}
