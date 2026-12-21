//! XML backed by the Python runtime, held as JSON for paths and child positions.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::schemas::models::Holding;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::project_functions::rely_on_python;
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::identifier_name;
use crate::snowflake::conversion::constants::{
    XML_CHECK, XML_GENERATE, XML_GET, XML_PARSE, XML_RULE, XML_TEXT,
};

pub(crate) fn xml_handler(
    name: &str,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(), Refusal> {
    if context.schema.functions.contains_key(name) {
        return Err(outside_conditions(
            construct.clone(),
            format!("a project function shadows {name}"),
        ));
    }
    rely_on_python(name, construct, context)
}

pub(crate) fn xml_call(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(XML_RULE);
    let refuse = || outside_conditions(construct.clone(), "unsupported XML arguments".to_owned());
    let named = arguments
        .iter()
        .any(|arg| arg.get("named_argument").is_some());
    let args = arguments
        .iter()
        .enumerate()
        .map(|(index, arg)| {
            if !named {
                return convert_expression(arg, site);
            }
            let expected = match (construct.name.as_str(), index) {
                ("CHECK_XML" | "PARSE_XML", 0) => "STR",
                ("PARSE_XML", 1) => "DISABLE_AUTO_CONVERT",
                _ => return Err(refuse()),
            };
            let field = &arg["named_argument"];
            if identifier_name(&field["name"]).as_deref() != Some(expected) {
                return Err(refuse());
            }
            convert_expression(&field["value"], site)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let text =
        |arg: &Emitted| matches!(arg.data_type, SnowflakeType::Varchar | SnowflakeType::Null);
    let (name, inputs) = match (construct.name.as_str(), args.as_slice()) {
        // XML paths can hold scalars or mixed arrays, not just elements.
        ("TO_XML", [doc])
            if doc.held == Holding::Xml
                && ["PARSE_XML", "XMLGET"].iter().any(|name| {
                    super::temporal_functions::builtin(&arguments[0], name, site).is_some()
                }) =>
        {
            (XML_TEXT, format!("CAST({} AS VARCHAR)", doc.sql))
        }
        ("TO_XML", [doc])
            if super::temporal_functions::builtin(&arguments[0], "PARSE_JSON", site).is_some() =>
        {
            (XML_GENERATE, format!("CAST({} AS VARCHAR)", doc.sql))
        }
        ("CHECK_XML", [doc]) if text(doc) => (XML_CHECK, doc.sql.clone()),
        ("PARSE_XML", [doc]) if text(doc) => (XML_PARSE, format!("{}, FALSE", doc.sql)),
        ("PARSE_XML", [doc, flag])
            if text(doc)
                && matches!(flag.data_type, SnowflakeType::Boolean | SnowflakeType::Null) =>
        {
            (XML_PARSE, format!("{}, {}", doc.sql, flag.sql))
        }
        ("XMLGET", [doc, tag, rest @ ..])
            if (doc.held == Holding::Xml || doc.data_type == SnowflakeType::Null) && text(tag) =>
        {
            let index = match rest {
                [] => "0",
                [n] if matches!(
                    n.data_type,
                    SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null
                ) =>
                {
                    &n.sql
                }
                _ => return Err(refuse()),
            };
            (
                XML_GET,
                format!(
                    "CAST({} AS VARCHAR), {}, CAST({index} AS BIGINT)",
                    doc.sql, tag.sql
                ),
            )
        }
        _ => return Err(refuse()),
    };
    xml_handler(name, construct, site.context)?;
    let call = format!("\"{name}\"({inputs})");
    if matches!(name, XML_CHECK | XML_TEXT | XML_GENERATE) {
        return Ok(Emitted::new(call, SnowflakeType::Varchar));
    }
    Ok(Emitted {
        held: Holding::Xml,
        untainted: true,
        ..Emitted::new(
            format!("CAST({call} AS JSON)"),
            SnowflakeType::SemiStructured,
        )
    })
}
