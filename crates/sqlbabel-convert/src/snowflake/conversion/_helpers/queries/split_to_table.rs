//! LATERAL SPLIT_TO_TABLE of a text: one row per delimited part.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::text::main::split_to_rows::split_to_rows;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::text_scalars::split_tokens;
use crate::snowflake::conversion::_helpers::queries::flatten::Flattened;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Literal, Scope};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, function_construct, integer_literal, list,
};
use crate::snowflake::conversion::constants::{
    CHR_NAME, SPLIT_TO_TABLE_COLUMNS, SPLIT_TO_TABLE_RULE,
};
use sqlbabel_semantics::snowflake::typing::types::ColumnSpec;
use sqlbabel_semantics::snowflake::typing::types::ScopeRelation;

/// The name of the table function this module converts.
pub(crate) const SPLIT_TO_TABLE_NAME: &str = "SPLIT_TO_TABLE";
/// The tokenizing variant skips empty parts.
pub(crate) const STRTOK_TABLE_NAME: &str = "STRTOK_SPLIT_TO_TABLE";

/// `LATERAL SPLIT_TO_TABLE(text, delimiter) alias` over the relations before it.
pub(crate) fn lateral_split(
    call: &Payload,
    lateral: &Payload,
    (earlier, outer): (&[ScopeRelation], Option<&Scope<'_>>),
    context: &Context<'_>,
) -> Result<Flattened, Refusal> {
    let tokenizing = call
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case(STRTOK_TABLE_NAME));
    let function = function_construct(if tokenizing {
        STRTOK_TABLE_NAME
    } else {
        SPLIT_TO_TABLE_NAME
    });
    let _rule = context.log.rule(SPLIT_TO_TABLE_RULE);
    let alias = lateral
        .get("alias")
        .and_then(Value::as_str)
        .map(str::to_ascii_uppercase)
        .ok_or_else(|| {
            missing(
                function.clone(),
                "a SPLIT_TO_TABLE without an alias".to_owned(),
            )
        })?;
    let (text, delimiter) = match list(call, "args") {
        [text, delimiter] => (text, Some(delimiter)),
        [text] if tokenizing => (text, None),
        _ => {
            return Err(outside_conditions(
                function,
                "expected text and a delimiter".to_owned(),
            ));
        }
    };
    let scope = Scope::new(earlier.to_vec(), outer);
    let site = Site {
        scope: &scope,
        context,
        placement: Placement::ROW,
    };
    let text = convert_expression(text, site)?;
    if text.data_type != SnowflakeType::Varchar {
        return Err(outside_conditions(
            function,
            format!(
                "SPLIT_TO_TABLE of a {} value, not a VARCHAR",
                text.data_type
            ),
        ));
    }
    let log = context.log;
    let rows = if tokenizing {
        let delimiters = match delimiter {
            None => "' '".to_owned(),
            Some(arg) => {
                let value = convert_expression(arg, site)?;
                if !matches!(
                    value.data_type,
                    SnowflakeType::Varchar | SnowflakeType::Null
                ) {
                    return Err(outside_conditions(
                        function,
                        "expected a VARCHAR delimiter list".to_owned(),
                    ));
                }
                value.sql
            }
        };
        let tokens = split_tokens(&text.sql, &delimiters);
        format!(
            "SELECT CAST(generate_subscripts(_SPLIT_INPUT.parts, 1) AS DECIMAL(38,0)) AS \"INDEX\", unnest(_SPLIT_INPUT.parts) AS \"VALUE\" FROM (SELECT {tokens} AS parts) AS _SPLIT_INPUT"
        )
    } else {
        let (delimiter, nonempty) =
            delimiter_sql(delimiter.unwrap_or(&Value::Null), &function, site)?;
        split_to_rows(&text.sql, &delimiter, nonempty, log)
    };
    let columns: Vec<ColumnSpec> = SPLIT_TO_TABLE_COLUMNS
        .iter()
        .map(|(column, data_type)| ColumnSpec::new(*column, *data_type))
        .collect();
    Ok(Flattened {
        sql: format!(
            " CROSS JOIN LATERAL ({}) AS {}",
            rows,
            quoted_identifier(&alias, log)
        ),
        relation: ScopeRelation {
            alias,
            columns,
            merged: Vec::new(),
            flatten: false,
        },
    })
}

/// A text delimiter, including CHR of a literal code point.
fn delimiter_sql(
    node: &Value,
    function: &Construct,
    site: Site<'_>,
) -> Result<(String, bool), Refusal> {
    if let Some(character) = character_literal(node) {
        return Ok((
            string_literal(&character.to_string(), site.context.log),
            true,
        ));
    }
    let delimiter = convert_expression(node, site)?;
    match delimiter.data_type {
        SnowflakeType::Varchar | SnowflakeType::Null => Ok((
            delimiter.sql,
            matches!(delimiter.literal, Some(Literal::Text(s)) if !s.is_empty()),
        )),
        _ => Err(outside_conditions(
            function.clone(),
            "expected a VARCHAR delimiter".to_owned(),
        )),
    }
}

/// The character of `CHR(n)` for a literal code point n of a character other than NUL.
fn character_literal(node: &Value) -> Option<char> {
    let call = node.get("function")?;
    if !call.get("name")?.as_str()?.eq_ignore_ascii_case(CHR_NAME) {
        return None;
    }
    let [code] = call.get("args")?.as_array()?.as_slice() else {
        return None;
    };
    let code = u32::try_from(integer_literal(code)?).unwrap_or(u32::MAX);
    char::from_u32(code).filter(|character| *character != '\0')
}
