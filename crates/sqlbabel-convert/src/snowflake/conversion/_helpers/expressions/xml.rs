//! XML backed by the Python runtime, held as JSON for paths and child positions.

use serde_json::Value;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::schemas::models::Holding;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::project_functions::rely_on_python;
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::support::scope::Emitted;
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::constants::{XML_CHECK, XML_GET, XML_PARSE, XML_RULE};

pub(crate) fn xml_call(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(XML_RULE);
    let refuse = || outside_conditions(construct.clone(), "unsupported XML arguments".to_owned());
    let args = arguments
        .iter()
        .map(|arg| convert_expression(arg, site))
        .collect::<Result<Vec<_>, _>>()?;
    let text =
        |arg: &Emitted| matches!(arg.data_type, SnowflakeType::Varchar | SnowflakeType::Null);
    let (name, inputs) = match (construct.name.as_str(), args.as_slice()) {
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
    if site.context.schema.functions.contains_key(name) {
        return Err(refuse());
    }
    rely_on_python(name, construct, site.context)?;
    let call = format!("\"{name}\"({inputs})");
    if name == XML_CHECK {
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
