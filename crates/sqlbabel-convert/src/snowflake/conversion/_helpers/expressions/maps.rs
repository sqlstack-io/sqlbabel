//! Keep local maps typed until their final read or explicit VARIANT cast.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{NULL_MAP_VALUE, OBJECT_KEY_EXISTS};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::objects::{
    boolean_literal, refused, semi_structured,
};
use crate::snowflake::conversion::_helpers::expressions::operators::boolean_operand;
use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::builtin;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::function_construct;
use crate::snowflake::conversion::constants::{IFF, MAP_RULE};

fn key(node: &Value, construct: &Construct, site: Site<'_>) -> Result<String, Refusal> {
    let value = convert_expression(node, site)?;
    match value.data_type {
        SnowflakeType::Varchar => Ok(value.sql),
        _ => Err(refused(construct, "a map key other than text")),
    }
}

fn integer(node: &Value, construct: &Construct, site: Site<'_>) -> Result<String, Refusal> {
    let value = convert_expression(node, site)?;
    match value.data_type {
        SnowflakeType::Number { scale: 0, .. } => {
            Ok(format!("CAST({} AS DECIMAL(38,0))", value.sql))
        }
        _ => Err(refused(construct, "a map value other than a whole number")),
    }
}

fn duplicate() -> String {
    raised(&tagged_message(OBJECT_KEY_EXISTS, "Duplicate field key"))
}

fn construct_map(
    args: &[Value],
    keys_only: bool,
    construct: &Construct,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let mut pairs: Vec<String> = Vec::new();
    let mut numeric = false;
    for pair in args.chunks(2) {
        let [k, v] = pair else {
            return Err(refused(construct, "an unpaired key"));
        };
        let key = convert_expression(k, site)?;
        if pairs.is_empty() && keys_only {
            numeric = matches!(key.data_type, SnowflakeType::Number { scale: 0, .. });
        }
        let (k, v) = if numeric {
            let digits = matches!(&key.literal, Some(Literal::Text(s)) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
            if !digits && !matches!(key.data_type, SnowflakeType::Number { scale: 0, .. }) {
                return Err(refused(
                    construct,
                    "a map key other than a whole number or digit literal",
                ));
            }
            let value = convert_expression(v, site)?;
            if value.data_type != SnowflakeType::Varchar {
                return Err(refused(construct, "a numeric-key map with non-text values"));
            }
            (format!("CAST({} AS DECIMAL(38,0))", key.sql), value.sql)
        } else {
            if key.data_type != SnowflakeType::Varchar {
                return Err(refused(construct, "a map key other than text"));
            }
            (key.sql, integer(v, construct, site)?)
        };
        pairs.push(format!("({k}, {v})"));
    }
    let types = if numeric {
        "DECIMAL(38,0), VARCHAR"
    } else {
        "VARCHAR, DECIMAL(38,0)"
    };
    let entries = pairs.join(", ");
    let error = duplicate();
    Ok(format!(
        "list_transform([list_filter([{entries}], lambda pair: pair[1] IS NOT NULL)], \
        lambda pairs: CASE WHEN list_unique(list_transform(pairs, lambda pair: pair[1])) < len(pairs) \
        THEN CAST({error} AS MAP({types})) ELSE map_from_entries(pairs) END)[1]"
    ))
}

fn insert(args: &[Value], construct: &Construct, site: Site<'_>) -> Result<String, Refusal> {
    let [source, k, v, flags @ ..] = args else {
        return Err(refused(construct, "missing map entry"));
    };
    let update = match flags {
        [] => false,
        [flag] => boolean_literal(flag, construct, site)?,
        _ => return Err(refused(construct, "more than one update flag")),
    };
    let Some(pairs) = builtin(source, "MAP_CONSTRUCT", site) else {
        return Err(refused(construct, "a map without a known value type"));
    };
    if !pairs
        .iter()
        .skip(1)
        .step_by(2)
        .all(|node| node.get("literal").is_some())
    {
        return Err(refused(construct, "a map with possibly nullable values"));
    }
    let map = map_sql(source, site)?;
    let k = key(k, construct, site)?;
    let v = integer(v, construct, site)?;
    let null = raised(&tagged_message(
        NULL_MAP_VALUE,
        "NULL value in non-nullable map",
    ));
    let duplicate = duplicate();
    Ok(format!(
        "list_transform([({map}, {k}, {v})], lambda entry: CASE \
        WHEN entry[2] IS NULL THEN NULL \
        WHEN entry[3] IS NULL THEN CAST({null} AS MAP(VARCHAR, DECIMAL(38,0))) \
        WHEN NOT {update} AND map_contains(entry[1], entry[2]) THEN CAST({duplicate} AS MAP(VARCHAR, DECIMAL(38,0))) \
        ELSE map_concat(entry[1], map([entry[2]], [entry[3]])) END)[1]"
    ))
}

fn map_sql(node: &Value, site: Site<'_>) -> Result<String, Refusal> {
    if let Some([condition, yes, other]) = builtin(node, "IFF", site)
        && yes.get("null").is_some()
    {
        let _rule = site.context.log.rule(IFF);
        let test = boolean_operand(condition, site)?;
        let map = map_sql(other, site)?;
        return Ok(format!("(CASE WHEN {test} THEN NULL ELSE {map} END)"));
    }
    let name = node.get("function").map(call_name).unwrap_or_default();
    let construct = function_construct(&name);
    let invalid = || refused(&construct, "expected a constructed text-to-integer map");
    let args = builtin(node, &name, site).ok_or_else(invalid)?;
    match (name.as_str(), args) {
        ("MAP_CONSTRUCT", [_, _, ..]) => construct_map(args, false, &construct, site),
        ("MAP_INSERT", _) => insert(args, &construct, site),
        ("MAP_CAT", [a, b]) => {
            let a = map_sql(a, site)?;
            let b = map_sql(b, site)?;
            Ok(format!(
                "list_transform([({a}, {b})], lambda maps: CASE WHEN maps[1] IS NOT NULL AND maps[2] IS NOT NULL THEN map_concat(maps[1], maps[2]) END)[1]"
            ))
        }
        ("MAP_PICK" | "MAP_DELETE", [source, keys @ ..]) if !keys.is_empty() => {
            let map = map_sql(source, site)?;
            if let ("MAP_PICK", [array]) = (name.as_str(), keys)
                && let Some(to) = array.pointer("/cast/to")
                && super::casts::data_type_name(to).as_deref() == Some("ARRAY")
            {
                let array = super::objects::variant(array, &construct, site)?;
                let error = raised("MAP_PICK requires an array of text keys");
                return Ok(format!(
                    "list_transform([({map}, {array})], lambda args: CASE WHEN args[2] IS NULL \
                    OR json_type(args[2]) <> 'ARRAY' OR len(list_filter(json_extract(args[2], '$[*]'), \
                    lambda k: json_type(k) <> 'VARCHAR')) > 0 THEN CAST({error} AS MAP(VARCHAR, DECIMAL(38,0))) \
                    ELSE map_from_entries(list_filter(map_entries(args[1]), lambda pair: \
                    list_contains(json_extract_string(args[2], '$[*]'), pair['key']))) END)[1]"
                ));
            }
            let keys = keys
                .iter()
                .map(|k| key(k, &construct, site))
                .collect::<Result<Vec<_>, _>>()?
                .join(", ");
            let keep = match name.as_str() {
                "MAP_PICK" => "",
                _ => "NOT ",
            };
            Ok(format!(
                "list_transform([({map}, [{keys}])], lambda args: map_from_entries(list_filter(map_entries(args[1]), lambda pair: {keep}list_contains(args[2], pair['key']))))[1]"
            ))
        }
        _ => Err(invalid()),
    }
}

pub(super) fn as_variant(node: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    let Some(call) = node.get("function") else {
        return Ok(None);
    };
    let name = call_name(call);
    if !matches!(
        name.as_str(),
        "MAP_CONSTRUCT" | "MAP_PICK" | "MAP_DELETE" | "MAP_CAT" | "MAP_INSERT"
    ) || builtin(node, &name, site).is_none()
    {
        return Ok(None);
    }
    let _rule = site.context.log.rule(MAP_RULE);
    let map = map_sql(node, site)?;
    Ok(Some(semi_structured(format!("to_json({map})"))))
}

/// MAP_CONSTRUCT uses the common precision, not the widened storage type.
fn map_precision(pairs: &[Value], construct: &Construct) -> Result<u8, Refusal> {
    let mut precision = 0;
    for value in pairs.iter().skip(1).step_by(2) {
        let Some(digits) = super::casts::number_literal_text(value) else {
            return Err(refused(
                construct,
                "GET needs literal unsigned integer map values",
            ));
        };
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(refused(construct, "GET needs unsigned integer map values"));
        }
        let width = u8::try_from(digits.trim_start_matches('0').len().max(1))
            .map_err(|_| refused(construct, "map value exceeds NUMBER precision"))?;
        precision = precision.max(width);
    }
    if precision == 0 {
        return Err(refused(construct, "an empty map"));
    }
    Ok(precision)
}

pub(super) fn read(
    name: &str,
    args: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(MAP_RULE);
    match (name, args) {
        ("GET", [source, lookup]) => {
            let Some(pairs) = builtin(source, "MAP_CONSTRUCT", site) else {
                return Err(refused(construct, "expected a constructed map"));
            };
            let keys = key(lookup, construct, site)?;
            let map = map_sql(source, site)?;
            let precision = map_precision(pairs, construct)?;
            Ok(Emitted::new(
                format!("CAST(map_extract_value({map}, {keys}) AS DECIMAL({precision},0))"),
                SnowflakeType::Number {
                    precision,
                    scale: 0,
                },
            ))
        }
        ("MAP_SIZE", [source]) => {
            let map = map_sql(source, site)?;
            Ok(Emitted::new(
                format!("CAST(cardinality({map}) AS DECIMAL(9,0))"),
                SnowflakeType::Number {
                    precision: 9,
                    scale: 0,
                },
            ))
        }
        ("MAP_KEYS" | "MAP_ENTRIES", [source]) => {
            let map = match (name, builtin(source, "MAP_CONSTRUCT", site)) {
                ("MAP_KEYS", Some(pairs @ [_, _, ..])) => {
                    construct_map(pairs, true, construct, site)?
                }
                _ => map_sql(source, site)?,
            };
            Ok(semi_structured(format!("to_json({name}({map}))")))
        }
        ("MAP_CONTAINS_KEY", [k, source]) => {
            let k = key(k, construct, site)?;
            let map = map_sql(source, site)?;
            Ok(Emitted::new(
                format!("map_contains({map}, {k})"),
                SnowflakeType::Boolean,
            ))
        }
        _ => Err(refused(construct, "incorrect map argument count")),
    }
}
