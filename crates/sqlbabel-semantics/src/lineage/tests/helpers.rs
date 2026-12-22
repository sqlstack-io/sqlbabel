use std::collections::HashMap;
use std::ops::Range;

use sqlbabel_parse::parse_statements_with;
use sqlbabel_syntax::{CallMode, Dialect, Expression, ParseOptions};

use crate::dialects::types::DialectProfile;
use crate::lineage::_helpers::findings::statement::statement_findings;
use crate::lineage::main::statement_lineage::statement_lineage;
use crate::lineage::models::LineageContext;
use crate::lineage::models::NullabilityRule;
use crate::lineage::models::{Nullability, SchemaColumn, SourceColumn};
use crate::lineage::tests::test_types::{
    EngineTypeFixture, EngineTypeReplay, EngineTypeTally, FoundFinding, ShadowingReadings,
    ShopSchema, TypedShopSchema,
};
use crate::lineage::types::LineageSchema;

impl LineageSchema for ShopSchema {
    fn columns(&self, relation: &str) -> Option<&[SchemaColumn]> {
        self.0.get(relation).map(Vec::as_slice)
    }
}

/// Each output's byte range in `sql` when lineage traces `statement` under `profile`.
pub(crate) fn output_ranges(
    statement: &Expression,
    profile: &dyn DialectProfile,
    schema: &ShopSchema,
    sql: &str,
) -> Vec<Option<Range<usize>>> {
    let context = LineageContext {
        profile,
        schema,
        sql: Some(sql),
    };
    statement_lineage(statement, context)
        .outputs
        .into_iter()
        .map(|output| output.expression_range)
        .collect()
}

/// Orders, customers and products, as a Snowflake catalog spells unquoted names.
pub(crate) fn shop_schema() -> ShopSchema {
    schema_of([
        (
            "ORDERS",
            &["ID", "CUSTOMER_ID", "AMOUNT", "ITEMS", "STATUS"],
        ),
        ("CUSTOMERS", &["ID", "NAME", "COUNTRY"]),
        ("SHOP.PRODUCTS", &["SKU", "PRICE"]),
        ("EXPORTS", &["\"listingId\"", "LISTING_STATUS"]),
    ])
}

/// The same shop as DuckDB spells unquoted names, in lower case.
pub(crate) fn duckdb_shop_schema() -> ShopSchema {
    schema_of([
        (
            "orders",
            &["id", "customer_id", "amount", "items", "status"],
        ),
        ("customers", &["id", "name", "country"]),
        ("shop.products", &["sku", "price"]),
        ("exports", &["\"listingId\"", "listing_status"]),
    ])
}

/// Relations of untyped columns, a quoted column written in its quotes.
fn schema_of(relations: [(&str, &[&str]); 4]) -> ShopSchema {
    ShopSchema(
        relations
            .into_iter()
            .map(|(name, columns)| {
                (
                    name.to_owned(),
                    columns
                        .iter()
                        .map(|column| SchemaColumn {
                            name: column.trim_matches('"').to_owned(),
                            quoted: column.starts_with('"'),
                            data_type: None,
                            nullability: Nullability::Unknown,
                        })
                        .collect(),
                )
            })
            .collect(),
    )
}

/// The `(code, message, start)` findings of `sql`, parsed and read in one dialect.
pub(crate) fn found_findings(
    sql: &str,
    (dialect, profile, schema): (Dialect, &'static dyn DialectProfile, &dyn LineageSchema),
) -> Vec<(&'static str, String, usize)> {
    let context = LineageContext {
        profile,
        schema,
        sql: Some(sql),
    };
    let statements = parse_statements_with(
        sql,
        dialect,
        &ParseOptions::default(),
        CallMode::FaithfulLocated,
    )
    .unwrap_or_else(|error| panic!("{sql}: {error}"));
    statement_findings(&statements[0], context)
        .into_iter()
        .map(|finding| {
            (
                finding.code,
                finding.message,
                finding.span.map_or(0, |span| span.start),
            )
        })
        .collect()
}

/// `expected` as owned `(code, message, start)` findings.
pub(crate) fn owned_findings(
    expected: &[(&'static str, &str, usize)],
) -> Vec<(&'static str, String, usize)> {
    expected
        .iter()
        .map(|(code, message, start)| (*code, (*message).to_owned(), *start))
        .collect()
}

/// How `findings` reads each case where the output `SUM(column) AS column` shares a name with its input column.
pub(crate) fn shadowing_readings(
    findings: &dyn Fn(&str) -> Vec<FoundFinding>,
    column: &str,
) -> ShadowingReadings {
    let aggregate: String = format!("SELECT status, SUM({column}) AS {column}");
    let grouped: String = format!("{aggregate} FROM orders GROUP BY status");
    let twice: String =
        format!("{aggregate}, -MAX({column}) AS {column} FROM orders GROUP BY status");
    let read = |sqls: &[String]| -> Option<&'static str> {
        let codes: Vec<Option<&'static str>> = sqls
            .iter()
            .map(|sql| finding_code(findings(sql), sql, column))
            .collect();
        [codes[0], Some("differs between cases")]
            [usize::from(codes.iter().any(|code| *code != codes[0]))]
    };
    ShadowingReadings {
        plain_names: read(&[
            format!("{grouped} ORDER BY {column}"),
            format!("{grouped} ORDER BY status, {column} DESC"),
            format!("{grouped} ORDER BY ({column})"),
            format!("{aggregate} FROM orders WHERE {column} > 3 GROUP BY status"),
        ]),
        order_expression: read(&[
            format!("{grouped} ORDER BY {column} + 0"),
            format!("{grouped} ORDER BY {column} + {column}"),
        ]),
        having: read(&[
            format!("{grouped} HAVING {column} > 3"),
            format!("{grouped} HAVING {column} > 3 AND {column} < 100"),
        ]),
        duplicate_order: read(&[format!("{twice} ORDER BY {column}")]),
        equal_duplicate_order: read(&[format!(
            "{aggregate}, SUM({column}) AS {column} FROM orders GROUP BY status ORDER BY {column}"
        )]),
        duplicate_having: read(&[format!("{twice} HAVING {column} > 3")]),
        grouped_duplicate_order: read(&[format!(
            "SELECT {column}, -SUM({column}) AS {column} FROM orders GROUP BY {column} ORDER BY {column}"
        )]),
    }
}

/// The code of the one finding `found` holds, with its message, at the first `column` of `sql`'s last ORDER BY or HAVING; a marker for anything else.
fn finding_code(found: Vec<FoundFinding>, sql: &str, column: &str) -> Option<&'static str> {
    let clause: usize = sql
        .rfind("ORDER BY")
        .max(sql.rfind("HAVING"))
        .unwrap_or_default();
    let start: usize = clause + sql[clause..].find(column).unwrap_or_default();
    let messages: [(&'static str, String); 2] = [
        (
            "E221",
            format!("Ambiguous output column '{column}' named by 2 select items"),
        ),
        (
            "E230",
            "Column must be grouped or used in an aggregate function".to_owned(),
        ),
    ];
    let code: Option<&'static str> = found.first().map(|finding| finding.0);
    let expected: Vec<FoundFinding> = messages
        .into_iter()
        .filter(|(known, _)| Some(*known) == code)
        .map(|(known, message)| (known, message, start))
        .collect();
    [Some("unexpected findings"), code][usize::from(found == expected)]
}

/// A source column as `RELATION.column`, a quoted column in quotes.
pub(crate) fn written(source: &SourceColumn) -> String {
    let quote: &str = ["", "\""][usize::from(source.quoted)];
    format!("{}.{quote}{}{quote}", source.relation, source.column)
}

impl LineageSchema for TypedShopSchema {
    fn columns(&self, relation: &str) -> Option<&[SchemaColumn]> {
        self.closed.get(relation).map(Vec::as_slice)
    }

    fn open_columns(&self, relation: &str) -> Option<&[SchemaColumn]> {
        self.open.get(relation).map(Vec::as_slice)
    }

    fn function_type(&self, name: &str) -> Option<&str> {
        self.functions.get(&name.to_uppercase()).map(String::as_str)
    }

    fn function_nullability(&self, name: &str) -> Option<NullabilityRule> {
        self.rules.get(&name.to_uppercase()).copied()
    }

    fn function_arities(&self, name: &str, canonical: &str) -> Option<Vec<(usize, Option<usize>)>> {
        let _ = name;
        self.arities.get(canonical).cloned()
    }

    fn known_function(&self, name: &str) -> bool {
        self.declared
            .iter()
            .any(|declared| declared.eq_ignore_ascii_case(name))
    }

    fn known_type(&self, name: &str) -> bool {
        self.types.iter().any(|declared| declared == name)
    }
}

/// Orders and customers with types and nullability, an open events relation, and two functions.
pub(crate) fn typed_shop_schema() -> TypedShopSchema {
    let column = |name: &str, data_type: &str, nullability: Nullability| SchemaColumn {
        name: name.to_owned(),
        quoted: false,
        data_type: Some(data_type.to_owned()),
        nullability,
    };
    TypedShopSchema {
        closed: HashMap::from([
            (
                "ORDERS".to_owned(),
                vec![
                    column("ID", "NUMBER(38,0)", Nullability::NonNull),
                    column("CUSTOMER_ID", "NUMBER(38,0)", Nullability::Unknown),
                    column("AMOUNT", "NUMBER(10,2)", Nullability::Nullable),
                    column("STATUS", "VARCHAR", Nullability::Unknown),
                ],
            ),
            (
                "CUSTOMERS".to_owned(),
                vec![
                    column("ID", "NUMBER(38,0)", Nullability::NonNull),
                    column("NAME", "VARCHAR(100)", Nullability::NonNull),
                ],
            ),
            (
                "SHIPMENTS".to_owned(),
                vec![
                    column("SHIPPED_ON", "DATE", Nullability::NonNull),
                    column("SHIPPED_AT", "TIMESTAMP_NTZ(9)", Nullability::NonNull),
                    column("CUTOFF", "TIME(9)", Nullability::NonNull),
                    column("PICKUP_TIME", "TIME(3)", Nullability::NonNull),
                    column("PACKED_AT", "TIMESTAMP_NTZ(3)", Nullability::NonNull),
                ],
            ),
        ]),
        open: HashMap::from([(
            "EVENTS".to_owned(),
            vec![column("PAYLOAD", "VARIANT", Nullability::NonNull)],
        )]),
        functions: HashMap::from([
            ("TO_JSON".to_owned(), "TEXT".to_owned()),
            ("LISTAGG".to_owned(), "TEXT".to_owned()),
            ("TO_VARIANT".to_owned(), "VARIANT".to_owned()),
            ("PARSE_JSON".to_owned(), "VARIANT".to_owned()),
        ]),
        rules: HashMap::from([
            ("IFF".to_owned(), NullabilityRule::ConditionalResult),
            ("UPPER".to_owned(), NullabilityRule::FirstArgument),
        ]),
        declared: Vec::new(),
        arities: HashMap::new(),
        types: Vec::new(),
    }
}

/// A DuckDB shop of typed columns: orders with numbers, text and a timestamp.
pub(crate) fn typed_duckdb_shop_schema() -> TypedShopSchema {
    TypedShopSchema {
        closed: HashMap::from([
            (
                "orders".to_owned(),
                vec![
                    typed_column("id", "INTEGER"),
                    typed_column("quantity", "INTEGER"),
                    typed_column("price", "DECIMAL(10,2)"),
                    typed_column("status", "VARCHAR"),
                    typed_column("ordered_at", "TIMESTAMP"),
                ],
            ),
            (
                "customers".to_owned(),
                vec![
                    typed_column("id", "INTEGER"),
                    typed_column("name", "VARCHAR"),
                ],
            ),
        ]),
        declared: vec!["shop_score".to_owned()],
        arities: HashMap::from([
            ("substring".to_owned(), vec![(2, Some(3))]),
            ("coalesce".to_owned(), vec![(1, None)]),
        ]),
        ..TypedShopSchema::default()
    }
}

pub(crate) fn typed_column(name: &str, data_type: &str) -> SchemaColumn {
    SchemaColumn {
        name: name.to_owned(),
        quoted: false,
        data_type: Some(data_type.to_owned()),
        nullability: Nullability::Unknown,
    }
}

fn engine_schema(fixture: &EngineTypeFixture) -> TypedShopSchema {
    TypedShopSchema {
        closed: fixture
            .schema
            .tables
            .iter()
            .map(|table| {
                (
                    table.name.clone(),
                    table
                        .columns
                        .iter()
                        .map(|column| typed_column(&column.name, &column.data_type))
                        .collect(),
                )
            })
            .collect(),
        open: HashMap::new(),
        functions: HashMap::new(),
        rules: HashMap::new(),
        declared: Vec::new(),
        arities: HashMap::new(),
        types: Vec::new(),
    }
}

/// Each recorded engine type, in canonical form, against the type the lineage reports.
pub(crate) fn replayed_types(
    fixture: &str,
    canonical: fn(&str) -> String,
    output_type: fn(&TypedShopSchema, &str) -> Option<String>,
) -> EngineTypeReplay {
    let fixture: EngineTypeFixture =
        serde_json::from_str(fixture).unwrap_or_else(|error| panic!("fixture: {error}"));
    let schema: TypedShopSchema = engine_schema(&fixture);
    let mut replay = EngineTypeReplay::default();
    let recorded = fixture.cases.iter().filter_map(|case| {
        let engine_type: String = canonical(case.engine_type.as_deref()?);
        let reported: Option<String> =
            output_type(&schema, &case.sql).map(|reported| canonical(&reported));
        Some((case, engine_type, reported))
    });
    for (case, engine_type, reported) in recorded {
        let exact: bool = reported.as_deref() == Some(engine_type.as_str());
        let counts: &mut EngineTypeTally = replay.tally.entry(case.category.clone()).or_default();
        counts.exact += usize::from(exact);
        counts.untyped += usize::from(reported.is_none());
        replay.typed += usize::from(exact);
        replay.wrong.extend(
            reported
                .filter(|_| !exact)
                .map(|reported| format!("{}: {reported} != {engine_type}", case.id)),
        );
    }
    replay
}
