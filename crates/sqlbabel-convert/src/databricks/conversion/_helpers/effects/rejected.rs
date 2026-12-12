//! Statements Databricks rejects where an effect case runs them, as DuckDB SQL raising the same kind of error, such as a managed table in a Hive format and an INSERT naming it, and `BEGIN ATOMIC`, which Databricks runs only on tables that commit through the catalog.

use serde_json::Value;
use sqlbabel_diagnostics::failures::constants::{
    OBJECT_EXISTS_RAISED, OBJECT_MISSING_RAISED, STATEMENT_UNSUPPORTED,
};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Relation, object_name, relation_sql,
};
use crate::databricks::conversion::_helpers::effects::materialized::read_relations;
use crate::databricks::conversion::_helpers::effects::statements::effect_node;
use crate::databricks::conversion::_helpers::queries::query::defined_query;
use crate::databricks::conversion::_helpers::support::tree::{
    Payload, flag, identifier, list, node_kind, quoted, refused, refused_syntax, understood,
};
use crate::databricks::conversion::constants::{
    ATOMIC_STATEMENTS, BLOOM_FILTER_INDEX_PREFIX, COMMON_TABLES_FIELD, INSERT_KIND, REJECTED_RULE,
};
use crate::databricks::statement_keys::constants::HIVE_FORMAT_KEY;

/// DuckDB SQL raising the error `marker` starts, followed by `reason`.
fn raised(marker: &str, reason: &str) -> String {
    format!("SELECT error('{marker}: {}')", reason.replace('\'', "''"))
}

/// DuckDB SQL raising that Databricks does not run what `reason` says.
fn unsupported(reason: &str) -> String {
    raised(STATEMENT_UNSUPPORTED, reason)
}

/// DuckDB SQL raising, under the rejected-statement rule, that the object `what` names exists already, for an object DuckDB holds nothing for, such as a SQL function convert expands at its calls.
pub(crate) fn exists_raise(what: &str, log: &ProvenanceLog) -> String {
    let _rule = log.rule(REJECTED_RULE);
    raised(OBJECT_EXISTS_RAISED, what)
}

/// DuckDB SQL raising, under the rejected-statement rule, that the object `what` names is missing, for an object DuckDB would hold nothing for anyway.
pub(crate) fn missing_raise(what: &str, log: &ProvenanceLog) -> String {
    let _rule = log.rule(REJECTED_RULE);
    raised(OBJECT_MISSING_RAISED, what)
}

/// DuckDB SQL raising, under the rejected-statement rule, that Databricks does not set the location of a partition of the Delta table `table`.
pub(crate) fn location_rejected(table: &str, log: &ProvenanceLog) -> String {
    let _rule = log.rule(REJECTED_RULE);
    unsupported(&format!(
        "SET LOCATION of a partition of the Delta table `{table}`"
    ))
}

/// A refusal of the utility statement, which its own key names.
fn refused_utility(reason: &str) -> Refusal {
    refused("utility_statement", reason.to_owned())
}

/// `CLEAR CACHE`, which a Databricks SQL warehouse does not run.
pub(crate) fn clear_cache(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if !operands.is_empty() {
        return Err(refused_utility("no rule reads this CLEAR CACHE"));
    }
    catalog.outside_transaction("utility_statement")?;
    let _rule = log.rule(REJECTED_RULE);
    Ok(unsupported("CLEAR CACHE runs on no SQL warehouse"))
}

/// `[MSCK] REPAIR TABLE name` of a table the case created, which Databricks rejects for every Delta table, as each table of an effect case is.
pub(crate) fn repair_table(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let [table] = operands else {
        return Err(refused_utility(
            "no rule reads a REPAIR TABLE that adds, drops or syncs partitions",
        ));
    };
    let Some(("table", _)) = node_kind(table) else {
        return Err(refused_utility("no rule reads this REPAIR TABLE"));
    };
    let relation = case_table(catalog, table)?;
    let _rule = log.rule(REJECTED_RULE);
    Ok(unsupported(&format!(
        "REPAIR TABLE of the Delta table `{}`",
        relation.name
    )))
}

/// `CREATE [OR REPLACE] VIEW name AS query` whose query reads a temporary table the case created: Databricks rejects a lasting view over a temporary object once the query resolves, so the query must convert first. A query defining common tables is refused, as one may take the temporary table's name.
pub(crate) fn temporary_view(
    query: &Value,
    name: &str,
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if defines_common_tables(query) {
        return Err(refused(
            "create_view",
            "a view over a temporary table whose query defines common tables, one of which may take the table's name"
                .to_owned(),
        ));
    }
    let readable: Vec<_> = catalog
        .readable()
        .into_iter()
        .filter(|(relation, _, _)| !relation.eq_ignore_ascii_case(name))
        .collect();
    defined_query(query, log, &readable)?;
    let _rule = log.rule(REJECTED_RULE);
    Ok(unsupported(&format!(
        "the lasting view `{name}` reads a temporary table"
    )))
}

/// Whether `node` holds a `WITH` clause anywhere.
fn defines_common_tables(node: &Value) -> bool {
    match node {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            (key == COMMON_TABLES_FIELD && !value.is_null()) || defines_common_tables(value)
        }),
        Value::Array(items) => items.iter().any(defines_common_tables),
        _ => false,
    }
}

/// `DROP BLOOMFILTER INDEX ON [TABLE] name FOR COLUMNS (columns)` of a table the case created: no rule creates a bloom filter index, so Databricks rejects the drop as of a column without one, as dropping a DuckDB index that does not exist fails.
pub(crate) fn drop_bloom_filter_index(
    operands: &[Value],
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let [table, columns] = operands else {
        return Err(refused_utility("no rule reads this DROP BLOOMFILTER INDEX"));
    };
    let (Some(table), Some(columns)) = (property(table, "TABLE"), property(columns, "FOR COLUMNS"))
    else {
        return Err(refused_utility("no rule reads this DROP BLOOMFILTER INDEX"));
    };
    let relation = case_table(catalog, table)?;
    let Some(("tuple", columns)) = node_kind(columns) else {
        return Err(refused_utility("no rule reads this DROP BLOOMFILTER INDEX"));
    };
    let mut named: Vec<String> = Vec::new();
    for column in list(
        understood(columns, "tuple", &["expressions"])?,
        "expressions",
    ) {
        let Some(("identifier", column)) = node_kind(column) else {
            return Err(refused_utility("no rule reads this DROP BLOOMFILTER INDEX"));
        };
        let column = identifier(column)?;
        if !relation
            .columns
            .iter()
            .any(|existing| existing.name.eq_ignore_ascii_case(&column))
        {
            return Err(refused_utility(&format!(
                "`{column}` is no column of `{}`, which Databricks rejects otherwise",
                relation.name
            )));
        }
        named.push(column.to_lowercase());
    }
    let Some(first) = named.first() else {
        return Err(refused_utility(
            "the DROP BLOOMFILTER INDEX names no column",
        ));
    };
    let _rule = log.rule(REJECTED_RULE);
    Ok(format!(
        "DROP INDEX {}",
        quoted(&format!("{BLOOM_FILTER_INDEX_PREFIX}{first}"))
    ))
}

/// `BEGIN ATOMIC statement; ... END` of INSERTs, UPDATEs and DELETEs: as one DuckDB transaction, which a failing statement rolls back whole, as Databricks does, when each table it writes commits through the catalog; when none does, Databricks runs none of it and raises, as the converted SQL does. A block writing both kinds is refused.
pub(crate) fn atomic_block(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let block = understood(payload, "scripting_block", &["atomic", "body"])?;
    let refuse = |reason: &str| refused("scripting_block", reason.to_owned());
    if !flag(block, "atomic") {
        return Err(refuse(
            "no rule converts a compound statement other than BEGIN ATOMIC",
        ));
    }
    if catalog.in_transaction {
        return Err(refuse("no rule converts BEGIN ATOMIC inside a transaction"));
    }
    let mut statements: Vec<Value> = Vec::new();
    let mut outside: Vec<String> = Vec::new();
    for item in list(block, "body") {
        let statement = item
            .pointer("/sql/statement")
            .filter(|_| item.as_object().is_some_and(|fields| fields.len() == 1))
            .ok_or_else(|| {
                refuse("no rule converts a BEGIN ATOMIC holding other than SQL statements")
            })?;
        let Some((kind, written)) =
            node_kind(statement).filter(|(kind, _)| ATOMIC_STATEMENTS.contains(kind))
        else {
            return Err(refuse(
                "no rule converts a BEGIN ATOMIC holding other than INSERT, UPDATE or DELETE",
            ));
        };
        let relation = catalog.table(
            &object_name(written.get("table").unwrap_or(&Value::Null))?,
            kind,
        )?;
        if !relation.catalog_managed {
            outside.push(relation.name.clone());
        }
        statements.push(statement.clone());
    }
    match (outside.first(), outside.len() == statements.len()) {
        _ if statements.is_empty() => Err(refuse("the BEGIN ATOMIC holds no statement")),
        (Some(table), true) => {
            let _rule = log.rule(REJECTED_RULE);
            Ok(unsupported(&format!(
                "BEGIN ATOMIC writing `{table}`, which does not commit through the catalog"
            )))
        }
        (Some(_), false) => Err(refuse(
            "no rule converts a BEGIN ATOMIC writing tables that commit through the catalog and one that does not",
        )),
        (None, _) => {
            catalog.in_transaction = true;
            let converted: Result<Vec<String>, Refusal> = statements
                .into_iter()
                .map(|statement| effect_node(statement, (catalog, log)))
                .collect();
            catalog.in_transaction = false;
            let converted = converted?;
            if converted
                .iter()
                .any(|sql| sql.trim_start().to_uppercase().starts_with("BEGIN"))
            {
                return Err(refuse(
                    "no rule converts a BEGIN ATOMIC holding a statement written as a transaction of its own",
                ));
            }
            Ok(format!(
                "BEGIN TRANSACTION; {}; COMMIT",
                converted.join("; ")
            ))
        }
    }
}

/// The value of the utility operand `operand` when it is the property written `words`.
fn property<'a>(operand: &'a Value, words: &str) -> Option<&'a Value> {
    (operand
        .pointer("/property/this/var/this")
        .and_then(Value::as_str)
        == Some(words))
    .then(|| operand.pointer("/property/value"))
    .flatten()
}

/// `CREATE TABLE name (columns) [ROW FORMAT ...] STORED AS format`, a managed table in a Hive format, which Unity Catalog does not create: DuckDB SQL raising as Databricks does, and the name kept so a later INSERT naming it fails as of a missing table; `None` for a table of no Hive format. A shape no recording shows is refused.
pub(crate) fn hive_table(
    create: &Payload,
    name: &str,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<Option<String>, Refusal> {
    let properties = list(create, "properties");
    let hive = properties.iter().any(|property| {
        property.pointer("/file_format_property/hive_format/boolean/value")
            == Some(&Value::Bool(true))
    });
    if !hive {
        return Ok(None);
    }
    let recorded = !name.contains('.')
        && catalog.position.is_none()
        && !catalog.defines(name)
        && !flag(create, "or_replace")
        && !flag(create, "if_not_exists")
        && !flag(create, "temporary")
        && !list(create, "columns").is_empty()
        && list(create, "constraints").is_empty()
        && create.get("as_select").is_none_or(Value::is_null)
        && create.get("clone_source").is_none_or(Value::is_null)
        && properties.iter().all(|property| {
            matches!(
                node_kind(property),
                Some(("file_format_property" | "row_format_delimited_property", _))
            )
        });
    if !recorded {
        return Err(refused_syntax(
            HIVE_FORMAT_KEY,
            "no rule converts this table stored in a Hive format".to_owned(),
        ));
    }
    catalog.outside_transaction("create_table")?;
    let _rule = log.rule(REJECTED_RULE);
    catalog.rejected_tables.push(name.to_owned());
    Ok(Some(unsupported(&format!(
        "a managed table `{name}` stored in a Hive format"
    ))))
}

/// DuckDB SQL failing as of a missing table, for an INSERT naming the table `name` whose CREATE Databricks rejected; `None` for another statement.
pub(crate) fn rejected_insert(
    (kind, payload): (&str, &Value),
    (catalog, log): (&Catalog, &ProvenanceLog),
) -> Option<String> {
    if kind != INSERT_KIND || catalog.rejected_tables.is_empty() {
        return None;
    }
    let mut named: Vec<String> = match payload.get("table").map(object_name) {
        Some(Ok(target)) => vec![target],
        _ => Vec::new(),
    };
    named.extend(read_relations(payload));
    let missing = catalog
        .rejected_tables
        .iter()
        .find(|rejected| names(&named, rejected))?;
    let _rule = log.rule(REJECTED_RULE);
    Some(format!("SELECT * FROM {}", relation_sql(missing)))
}

/// Whether `named` holds `name`, compared without case.
fn names(named: &[String], name: &str) -> bool {
    named.iter().any(|named| named.eq_ignore_ascii_case(name))
}

/// The lasting table the case created that the table node `node` names, outside a transaction.
fn case_table(catalog: &Catalog, node: &Value) -> Result<Relation, Refusal> {
    catalog.outside_transaction("utility_statement")?;
    let name = object_name(node)?;
    let relation = catalog.table(&name, "utility_statement")?.clone();
    catalog.lasting(&name, "utility_statement")?;
    Ok(relation)
}
