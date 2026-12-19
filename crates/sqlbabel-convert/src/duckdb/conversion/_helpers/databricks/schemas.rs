//! A newly created schema belongs to the fixture. Only its one declared table can feed the final write.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, insert_from, local_table, table_definition, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::name;
use crate::duckdb::conversion::_helpers::databricks::views::table_projection;
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};
use crate::duckdb::conversion::models::DatabricksInput as Input;

fn namespace(node: &Value) -> Result<String, Refusal> {
    let fields = understood(node, "create_schema", &["name", "if_not_exists"])?;
    let schema = match list(fields, "name") {
        [schema] => schema,
        [catalog, schema] if name(catalog)?.eq_ignore_ascii_case("memory") => schema,
        _ => return Err(unsupported("only the fixture database can own a schema")),
    };
    let schema = name(schema)?;
    if matches!(
        schema.to_ascii_lowercase().as_str(),
        "main" | "information_schema" | "pg_catalog"
    ) {
        return Err(unsupported("the schema must be new"));
    }
    Ok(schema)
}

fn scoped_table(mut node: Value, schema: &str) -> Result<Value, Refusal> {
    understood(&node, "table", &["catalog", "schema", "name"])?;
    if !name(&node["schema"])?.eq_ignore_ascii_case(schema)
        || (!node["catalog"].is_null() && !name(&node["catalog"])?.eq_ignore_ascii_case("memory"))
    {
        return Err(unsupported("table outside the newly created schema"));
    }
    node["catalog"] = Value::Null;
    node["schema"] = Value::Null;
    Ok(node)
}

fn materialize(
    create: &Value,
    (table, input): (&str, &Input),
    log: &ProvenanceLog,
) -> Result<(String, Input, String), Refusal> {
    if create["as_select"].is_null() {
        return table_definition(create);
    }
    understood(create, "create_table", &["name", "as_select"])?;
    let key = local_table(&create["name"])?;
    let query = &create["as_select"]["select"];
    let (projection, output) = table_projection(query, (table, input), log)?;
    let sql = format!("CREATE TABLE `{key}` {projection}");
    Ok((key, output, sql))
}

/// The recorder maps s1 to a fresh namespace before submitting any statement.
pub(crate) fn schema_writes(
    schema: &Value,
    rest: &[Expression],
    base: (&str, &Input),
    log: &ProvenanceLog,
) -> Result<Vec<String>, Refusal> {
    let scope = namespace(schema)?;
    let conditional = schema["if_not_exists"] == true;
    let clause = if conditional { "IF NOT EXISTS " } else { "" };
    let mut sql = vec![checked(format!("CREATE SCHEMA {clause}`s1`"))?];
    let (create, seed, write) = match rest {
        [create, write] => (create, None, write),
        [repeat, create, seed, write] if conditional => {
            let next = tree(repeat)?;
            let next = &next["create_schema"];
            if next["if_not_exists"] != true || !namespace(next)?.eq_ignore_ascii_case(&scope) {
                return Err(unsupported(
                    "only the same conditional schema creation may repeat",
                ));
            }
            sql.push(sql[0].clone());
            (create, Some(seed), write)
        }
        _ => return Err(unsupported("expected one private table and a final insert")),
    };
    let mut node = tree(create)?;
    let create = node
        .get_mut("create_table")
        .ok_or_else(|| unsupported("expected CREATE TABLE"))?;
    create["name"] = scoped_table(create["name"].take(), &scope)?;
    let (key, output, definition) = materialize(create, base, log)?;
    sql.push(checked(definition.replacen(
        "CREATE TABLE ",
        "CREATE TABLE `s1`.",
        1,
    ))?);
    if let Some(seed) = seed {
        let mut node = tree(seed)?;
        let seed = node
            .get_mut("insert")
            .ok_or_else(|| unsupported("expected a literal seed"))?;
        seed["table"] = scoped_table(seed["table"].take(), &scope)?;
        if seed["query"].get("values").is_none() {
            return Err(unsupported("the seed must use VALUES"));
        }
        let statement = insert(seed, &key, &output, log)?;
        sql.push(checked(statement.replacen(
            "INSERT INTO ",
            "INSERT INTO `s1`.",
            1,
        ))?);
    }
    let mut node = tree(write)?;
    if let Some(command) = node.get("use") {
        let fields = understood(command, "use", &["this", "parts"])?;
        if !key.eq_ignore_ascii_case(base.0)
            || !matches!(list(fields, "parts"), [catalog, schema] if name(catalog)?.eq_ignore_ascii_case("memory") && name(schema)?.eq_ignore_ascii_case(&scope))
        {
            return Err(unsupported(
                "USE must resolve the probe inside the new schema",
            ));
        }
        sql.push(checked("USE SCHEMA `s1`".to_owned())?);
        return Ok(sql);
    }
    let source = node
        .pointer_mut("/insert/query/select/from/expressions/0/table")
        .ok_or_else(|| unsupported("expected INSERT SELECT"))?;
    *source = scoped_table(source.take(), &scope)?;
    if node["insert"]["by_name"] == true {
        return Err(unsupported("expected positional INSERT SELECT"));
    }
    let statement = insert_from(&node["insert"], base, (&key, &output), log)?;
    let prefix = statement
        .strip_suffix(&format!("FROM `{key}`"))
        .ok_or_else(|| unsupported("expected the private table as source"))?;
    sql.push(checked(format!("{prefix}FROM `s1`.`{key}`"))?);
    Ok(sql)
}
