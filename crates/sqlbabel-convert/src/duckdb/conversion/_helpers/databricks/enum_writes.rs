//! Closed enum definitions followed by a single write of their labels.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::databricks::effects::{
    checked, insert, local_table, setup_table, tree, unsupported,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::{column, expression};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::typed_updates::{
    enum_operand, enum_rows, labels,
};
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};
use crate::duckdb::conversion::models::{ConvertedEffect, DatabricksInput as Input, DuckdbType};

fn text_operand(value: &Value) -> Result<&Value, Refusal> {
    let cast = &value["cast"];
    understood(cast, "cast", &["this", "to"])?;
    understood(&cast["to"], "type", &["data_type"])?;
    if !matches!(cast["to"]["data_type"].as_str(), Some("var_char")) {
        return Err(unsupported("expected a label cast to VARCHAR"));
    }
    Ok(&cast["this"])
}

fn replacement_insert(
    query: &Value,
    (key, domain): (&str, &[&str]),
    (table, input): (&str, &Input),
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let values = understood(&query["values"], "values", &["expressions"])?;
    let [row] = list(values, "expressions") else {
        return Err(unsupported("expected one enum row"));
    };
    let fields = understood(row, "row", &["expressions"])?;
    let [number, label] = list(fields, "expressions") else {
        return Err(unsupported("expected an integer and a label"));
    };
    let label = literal(enum_operand(&text_operand(label)?["cast"], key)?)?;
    let (sql, ty) = expression(number, &Input::default(), log)?;
    if !matches!(
        input.columns.as_slice(),
        [(_, DuckdbType::INTEGER), (_, DuckdbType::Varchar)]
    ) || ty != DuckdbType::INTEGER
        || !domain.contains(&label)
    {
        return Err(unsupported(
            "expected an integer and a label in the replacement enum",
        ));
    }
    checked(format!(
        "INSERT INTO `{table}` SELECT {sql}, `enum_label` FROM `sqb_{key}` WHERE `enum_label` = '{label}'"
    ))
}

fn derived_labels(node: &Value, table: &str, input: &Input) -> Result<String, Refusal> {
    let sub = &node["definition"]["EnumQuery"]["subquery"];
    understood(sub, "subquery", &["this"])?;
    let select = &sub["this"]["select"];
    let fields = understood(
        select,
        "select",
        &["expressions", "from", "where_clause", "order_by"],
    )?;
    let from = understood(&select["from"], "from", &["expressions"])?;
    let order = understood(&select["order_by"], "order", &["expressions"])?;
    let ([item], [source], [sort]) = (
        list(fields, "expressions"),
        list(from, "expressions"),
        list(order, "expressions"),
    ) else {
        return Err(unsupported("expected one ordered label column"));
    };
    understood(sort, "order item", &["this"])?;
    understood(&select["where_clause"], "where", &["this"])?;
    let test = &select["where_clause"]["this"]["is_null"];
    understood(test, "is_null", &["this", "not"])?;
    let col = |v: &Value| column(&v["column"], &input.columns);
    let field = col(item)?;
    if !local_table(&source["table"])?.eq_ignore_ascii_case(table)
        || test["not"] != true
        || field.1 != DuckdbType::Varchar
        || col(&test["this"])? != field
        || col(&sort["this"])? != field
    {
        return Err(unsupported(
            "expected the same ordered non-null text column",
        ));
    }
    let name = field.0;
    Ok(format!(
        "SELECT DISTINCT `{name}` AS `enum_label` FROM `{table}` WHERE `{name}` IS NOT NULL"
    ))
}

fn range_insert(query: &Value, key: &str, target: &str) -> Result<String, Refusal> {
    let fields = understood(&query["select"], "select", &["expressions"])?;
    let [item] = list(fields, "expressions") else {
        return Err(unsupported("expected one enum range"));
    };
    let (unnest, [range]) = scalar(&text_operand(item)?["function"])? else {
        return Err(unsupported("expected one list"));
    };
    let (function, [arg]) = scalar(&range["function"])? else {
        return Err(unsupported("expected one enum"));
    };
    if !unnest.eq_ignore_ascii_case("unnest")
        || !function.eq_ignore_ascii_case("enum_range")
        || enum_operand(&arg["cast"], key)?.get("null").is_none()
    {
        return Err(unsupported("expected all labels of the declared enum"));
    }
    checked(format!(
        "INSERT INTO `{target}` SELECT `enum_label` FROM `sqb_{key}` ORDER BY `enum_label`"
    ))
}

pub(crate) fn enum_write(
    (table, input, create): (String, Input, String),
    (initial, domain): (&Expression, &Expression),
    (definition, write): (&Expression, &Expression),
    probe: &str,
) -> Result<ConvertedEffect, Refusal> {
    let log = ProvenanceLog::default();
    let mut setup = vec![
        create,
        insert(&tree(initial)?["insert"], &table, &input, &log)?,
    ];
    let definition = tree(definition)?;
    let node = &definition["create_type"];
    understood(node, "create_type", &["name", "definition", "or_replace"])?;
    let key = local_table(&node["name"])?;
    let view = format!("sqb_{key}");
    let write = tree(write)?;
    let dest = &write["insert"];
    understood(dest, "insert", &["table", "query"])?;
    let target = local_table(&dest["table"])?;
    if !target.eq_ignore_ascii_case(probe)
        || view.eq_ignore_ascii_case(&table)
        || view.eq_ignore_ascii_case(&target)
    {
        return Err(unsupported(
            "expected a separate enum view and a probe of the destination",
        ));
    }
    let statements = if node["or_replace"] == true {
        let previous = tree(domain)?;
        let old = &previous["create_type"];
        understood(old, "create_type", &["name", "definition"])?;
        if !local_table(&old["name"])?.eq_ignore_ascii_case(&key)
            || !target.eq_ignore_ascii_case(&table)
        {
            return Err(unsupported("expected replacement of the local enum"));
        }
        let rows = enum_rows(&labels(old)?);
        setup.push(checked(format!("CREATE VIEW `{view}` AS {rows}"))?);
        let domain = labels(node)?;
        let rows = enum_rows(&domain);
        vec![
            checked(format!("CREATE OR REPLACE VIEW `{view}` AS {rows}"))?,
            replacement_insert(&dest["query"], (&key, &domain), (&table, &input), &log)?,
        ]
    } else {
        let (name, output, create) = setup_table(domain)?;
        if !name.eq_ignore_ascii_case(&target)
            || name.eq_ignore_ascii_case(&table)
            || !matches!(output.columns.as_slice(), [(_, DuckdbType::Varchar)])
        {
            return Err(unsupported(
                "expected a separate destination with one text column",
            ));
        }
        setup.push(create);
        let rows = derived_labels(node, &table, &input)?;
        vec![
            checked(format!("CREATE VIEW `{view}` AS {rows}"))?,
            range_insert(&dest["query"], &key, &target)?,
        ]
    };
    Ok(ConvertedEffect {
        setup,
        statements,
        probes: vec![checked(format!("SELECT * FROM `{target}`"))?],
        provenance: log.finish(),
    })
}
