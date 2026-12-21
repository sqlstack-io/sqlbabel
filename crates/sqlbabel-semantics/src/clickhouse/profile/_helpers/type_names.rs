//! `clickhouse_type`: a type spelling as ClickHouse 26.1 names the type it denotes.

use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::types::models::ClickHouseTypeArgument;
use sqlbabel_syntax::{DataType, Expression};

use crate::clickhouse::profile::_helpers::type_parts::{decimal, family, listed};
use crate::clickhouse::profile::constants::{
    CLICKHOUSE_DECIMAL_DEFAULT, CLICKHOUSE_DECIMAL_WIDTHS, CLICKHOUSE_NUMBER_FAMILIES,
    CLICKHOUSE_WRAPPERS,
};
use crate::lineage::main::rendered_type::rendered_type;

/// The type `spelling` denotes, as `toTypeName` spells it; `None` for a spelling it does not know.
pub(crate) fn clickhouse_type(spelling: &str) -> Option<String> {
    let text: &str = spelling.trim();
    let (base, arguments): (&str, Option<&str>) = match text.find('(') {
        Some(open) => (
            text[..open].trim(),
            Some(text[open + 1..].strip_suffix(')')?),
        ),
        None => (text, None),
    };
    let words: String = base.split_whitespace().collect::<Vec<&str>>().join(" ");
    if let Some(wrapper) = CLICKHOUSE_WRAPPERS
        .iter()
        .find(|wrapper| **wrapper == words)
    {
        return Some(format!("{wrapper}({})", clickhouse_type(arguments?)?));
    }
    let family: &str = family(&words)?;
    match (family, arguments) {
        ("String", _) => Some(family.to_owned()),
        ("Decimal", None) => Some(CLICKHOUSE_DECIMAL_DEFAULT.to_owned()),
        ("Decimal", Some(arguments)) => decimal(arguments),
        ("FixedString", None) => None,
        (_, None) => Some(family.to_owned()),
        (_, Some(_))
            if CLICKHOUSE_NUMBER_FAMILIES
                .iter()
                .any(|prefix| family.starts_with(prefix)) =>
        {
            Some(family.to_owned())
        }
        (_, Some(arguments)) => {
            let width: Option<&(&str, u32)> = CLICKHOUSE_DECIMAL_WIDTHS
                .iter()
                .find(|(name, _)| *name == family);
            match width {
                Some((_, precision)) => Some(format!("Decimal({precision}, {})", arguments.trim())),
                None => Some(format!("{family}({})", listed(arguments))),
            }
        }
    }
}

/// A parsed type spelled back as ClickHouse writes it; `None` for an argument it cannot spell.
pub(crate) fn written_type(data_type: &DataType) -> Option<String> {
    match data_type {
        DataType::ClickHouse { clickhouse_type } => {
            let mut text: String = clickhouse_type.name.clone();
            if let Some(width) = &clickhouse_type.display_width {
                text.push_str(&format!("({width})"));
            }
            for word in &clickhouse_type.words {
                text.push_str(&format!(" {word}"));
            }
            if let Some(arguments) = &clickhouse_type.arguments {
                let written: Vec<String> = arguments
                    .iter()
                    .map(written_argument)
                    .collect::<Option<_>>()?;
                text.push_str(&format!("({})", written.join(",")));
            }
            Some(text)
        }
        DataType::Nullable { inner } => Some(format!("Nullable({})", written_type(inner)?)),
        DataType::Array { element_type, .. } => {
            Some(format!("Array({})", written_type(element_type)?))
        }
        DataType::Map {
            key_type,
            value_type,
        } => Some(format!(
            "Map({},{})",
            written_type(key_type)?,
            written_type(value_type)?
        )),
        DataType::Struct { fields, .. } => {
            let written: Vec<String> = fields
                .iter()
                .map(|field| {
                    let element = written_type(&field.data_type)?;
                    Some(match field.name.is_empty() {
                        true => element,
                        false => format!("{} {element}", field.name),
                    })
                })
                .collect::<Option<_>>()?;
            Some(format!("Tuple({})", written.join(",")))
        }
        _ => rendered_type(data_type),
    }
}

/// A type argument as written: a nested type, or a number or string literal.
fn written_argument(argument: &ClickHouseTypeArgument) -> Option<String> {
    match argument {
        ClickHouseTypeArgument::Type { data_type } => written_type(data_type),
        ClickHouseTypeArgument::Value {
            value: Expression::Literal(literal),
        } => match literal.as_ref() {
            Literal::Number(text) => Some(text.clone()),
            Literal::String(text) => Some(format!(
                "'{}'",
                text.replace('\\', "\\\\").replace('\'', "\\'")
            )),
            _ => None,
        },
        _ => None,
    }
}
