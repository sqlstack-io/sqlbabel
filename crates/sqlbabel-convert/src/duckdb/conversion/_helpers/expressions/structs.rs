//! DuckDB's STRUCTs of scalar fields, such as `{'a': 1}`, `row(x, y)`, `s.a` or `struct_insert(s, c := 2)`, written as BigQuery's STRUCTs.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::casts::{converted, target_type};
use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::lists::{never, never_null, unless_null};
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::strings::{
    is_null, known_integer, known_text,
};
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::{quoted, string_literal, struct_type_sql};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, outside_function, refused, refused_function,
    understood,
};
use crate::duckdb::conversion::constants::{STRUCT_RULE, TEXT_RAISE_DIVERGENCE};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, Field};

/// The function reading a field by its 1-based position in any STRUCT, named or not.
const EXTRACT_AT_FUNCTION: &str = "struct_extract_at";

/// The functions whose arguments are `name := value` pairs, read before conversion.
pub(crate) const NAMED_ARGUMENT_FUNCTIONS: &[&str] =
    &["struct_pack", "struct_insert", "struct_update"];

/// A STRUCT of `fields`, each `(name, value)` with an empty name in a TUPLE: a constant where every value is one, never NULL.
pub(crate) fn built(construct: &str, fields: Vec<(String, Emitted)>) -> Result<Emitted, Refusal> {
    for (index, (name, value)) in fields.iter().enumerate() {
        if !name.is_empty()
            && fields[..index]
                .iter()
                .any(|(other, _)| other.eq_ignore_ascii_case(name))
        {
            return Err(refused(
                construct,
                format!("DuckDB raises on the field `{name}` named twice"),
            ));
        }
        if matches!(
            value.data_type,
            DuckdbType::List(_) | DuckdbType::Array { .. } | DuckdbType::Struct
        ) {
            return Err(outside(
                construct,
                "no rule converts a STRUCT holding a list or STRUCT".to_owned(),
            ));
        }
    }
    let known: Option<Vec<(String, DuckdbType, Constant)>> =
        fields.iter().map(known_field).collect();
    let members: Vec<Field> = fields
        .iter()
        .map(|(name, value)| Field {
            name: name.clone(),
            data_type: value.data_type,
            sql: value.operand(),
        })
        .collect();
    let mut value = match known {
        Some(known) => constant(Constant::Struct(known), DuckdbType::Struct),
        None => never(computed(struct_sql(&members), DuckdbType::Struct, true)),
    };
    value.fields = members;
    Ok(value)
}

/// A field's name, type and value, where conversion knows the value.
fn known_field((name, value): &(String, Emitted)) -> Option<(String, DuckdbType, Constant)> {
    let known = value.constant.clone()?;
    Some((name.clone(), value.data_type, known))
}

/// A TUPLE's field: its value, with no name.
fn unnamed(value: Emitted) -> (String, Emitted) {
    (String::new(), value)
}

/// `STRUCT(a AS x, b AS y)` of `fields`; a TUPLE's `(a, b)`, or `STRUCT<T>(a)` of one, as BigQuery's `STRUCT(a, b)` names fields after the columns they read.
fn struct_sql(fields: &[Field]) -> String {
    let members: Vec<String> = fields
        .iter()
        .map(|field| match field.name.is_empty() {
            true => field.sql.clone(),
            false => format!("{} AS {}", field.sql, quoted(&field.name)),
        })
        .collect();
    match fields {
        [only] if only.name.is_empty() => format!("{}({})", struct_type_sql(fields), only.sql),
        [first, ..] if first.name.is_empty() => format!("({})", members.join(", ")),
        _ => format!("STRUCT({})", members.join(", ")),
    }
}

/// A struct literal, `{'a': 1, 'b': x}`.
pub(crate) fn struct_literal(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "struct", &["fields"])?;
    let _rule = site.log.rule(STRUCT_RULE);
    let fields = list(node, "fields")
        .iter()
        .map(|pair| match pair.as_array().map(Vec::as_slice) {
            Some([name, value]) => match name.as_str() {
                Some(name) => Ok((name.to_owned(), expression(value, site)?)),
                None => Err(refused(
                    "struct",
                    "no rule converts a struct field named otherwise than by text".to_owned(),
                )),
            },
            _ => Err(refused(
                "struct",
                "a struct field is a name and a value".to_owned(),
            )),
        })
        .collect::<Result<Vec<_>, Refusal>>()?;
    built("struct", fields)
}

/// A tuple, `(x, y)`, which DuckDB reads as `row(x, y)`.
pub(crate) fn tuple(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "tuple", &["expressions"])?;
    let _rule = site.log.rule(STRUCT_RULE);
    let values = list(node, "expressions")
        .iter()
        .map(|value| Ok(unnamed(expression(value, site)?)))
        .collect::<Result<Vec<_>, Refusal>>()?;
    built("tuple", values)
}

/// A function whose arguments are `name := value` pairs: `struct_pack`, or `struct_insert` and `struct_update` after the struct.
pub(crate) fn named_call(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(STRUCT_RULE);
    let (base, pairs) = match (name, args) {
        ("struct_pack", pairs) => (None, pairs),
        (_, [base, pairs @ ..]) => (Some(expression(base, site)?), pairs),
        _ => return Err(arity(name, args.len())),
    };
    let named = pairs
        .iter()
        .map(|pair| match node_kind(pair) {
            Some(("named_argument", named)) => {
                let named = understood(named, "named_argument", &["name", "value", "separator"])?;
                Ok((
                    identifier(field(named, "name"))?,
                    expression(field(named, "value"), site)?,
                ))
            }
            _ => Err(refused_function(
                name,
                format!("no rule converts {name} of an argument other than name := value"),
            )),
        })
        .collect::<Result<Vec<_>, Refusal>>()?;
    let Some(base) = base else {
        return built(name, named);
    };
    let mut fields = readable_fields(name, &base)?;
    for (field_name, value) in named {
        let found = fields
            .iter()
            .position(|(other, _)| other.eq_ignore_ascii_case(&field_name));
        match (name, found) {
            ("struct_insert", None) => fields.push((field_name, value)),
            ("struct_update", Some(index)) => fields[index] = (field_name, value),
            _ => {
                return Err(refused_function(
                    name,
                    format!("DuckDB raises on {name} of the field `{field_name}` here"),
                ));
            }
        }
    }
    built(name, fields)
}

/// The struct functions DuckDB names, of converted arguments; `None` where `name` is none of them.
pub(crate) fn struct_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let converted = match (name, args) {
        ("row", args) => {
            let _rule = site.log.rule(STRUCT_RULE);
            let values: Vec<(String, Emitted)> = args.iter().cloned().map(unnamed).collect();
            built(name, values)
        }
        ("struct_extract" | "struct_extract_at", [x, key]) => member(name, x, key, site),
        ("struct_concat", args) => concatenated(name, args, site),
        ("remap_struct", [x, template, mapping, fallback])
            if is_null(template) && is_null(fallback) =>
        {
            remapped(x, template, mapping, site)
        }
        ("struct_keys", [x]) => keys(name, x, site),
        ("struct_values", [x]) => values(name, x, site),
        ("struct_contains" | "struct_position", [x, needle]) => searched(name, x, needle, site),
        (
            "struct_extract" | "struct_extract_at" | "struct_keys" | "struct_values"
            | "struct_contains" | "struct_position",
            args,
        ) => Err(arity(name, args.len())),
        _ => return None,
    };
    Some(converted)
}

/// A bijective identity mapping may still put the fields into a different order.
fn remapped(
    x: &Emitted,
    template: &Emitted,
    mapping: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(STRUCT_RULE);
    let sources = readable_fields("remap_struct", x)?;
    let keys = readable_fields("remap_struct", mapping)?;
    let invalid = || {
        outside_function(
            "remap_struct",
            "only a permutation of the same named fields with an identity mapping converts"
                .to_owned(),
        )
    };
    if template.fields.is_empty()
        || template.fields.len() != sources.len()
        || keys.len() != sources.len()
    {
        return Err(invalid());
    }
    let mut fields: Vec<(String, Emitted)> = Vec::new();
    for target in &template.fields {
        let source = sources
            .iter()
            .find(|(key, value)| key == &target.name && value.data_type == target.data_type)
            .ok_or_else(invalid)?;
        if !keys
            .iter()
            .any(|(key, value)| key == &target.name && known_text(value) == Some(key.as_str()))
        {
            return Err(invalid());
        }
        fields.push(source.clone());
    }
    let mut result = built("remap_struct", fields)?;
    if !never_null(x, site) {
        result.sql = format!("IF({} IS NULL, NULL, {})", x.operand(), result.sql);
        result.constant = None;
        result.list_null = crate::duckdb::conversion::models::ListNull::Unknown;
    }
    Ok(result)
}

/// The fields of `x` as `(name, value)` pairs that read them, known where `x` is; refused for a value no SQL reads the fields of.
fn readable_fields(name: &str, x: &Emitted) -> Result<Vec<(String, Emitted)>, Refusal> {
    if let Some(Constant::Struct(known)) = &x.constant {
        return Ok(known
            .iter()
            .map(|(field_name, data_type, value)| {
                (field_name.clone(), constant(value.clone(), *data_type))
            })
            .collect());
    }
    struct_fields(name, x)?
        .iter()
        .map(|member| match member.sql.is_empty() {
            true => Err(refused_function(
                name,
                "no rule reads the fields of an unnamed STRUCT column".to_owned(),
            )),
            false => Ok((member.name.clone(), read(member))),
        })
        .collect()
}

/// The fields of `x`, refused unless a STRUCT.
fn struct_fields<'a>(name: &str, x: &'a Emitted) -> Result<&'a [Field], Refusal> {
    match (x.data_type, x.fields.as_slice()) {
        (DuckdbType::Struct, fields) if !fields.is_empty() => Ok(fields),
        (data_type, _) => Err(outside_function(
            name,
            format!("no rule converts {name} of a {}", data_type.name()),
        )),
    }
}

/// The value a field's SQL reads.
fn read(member: &Field) -> Emitted {
    computed(member.sql.clone(), member.data_type, true)
}

/// A field of `x` by name, `s.a`, `s['a']` or `struct_extract(s, 'a')`, or by its 1-based position, `row(x, y)[2]` or `struct_extract_at(s, 1)`.
pub(crate) fn member(
    name: &str,
    x: &Emitted,
    key: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let fields = struct_fields(name, x)?;
    let _rule = site.log.rule(STRUCT_RULE);
    let found = match (known_text(key), known_integer(key)) {
        (Some(text), _) if name != EXTRACT_AT_FUNCTION => fields
            .iter()
            .find(|member| !member.name.is_empty() && member.name.eq_ignore_ascii_case(text)),
        (_, Some(position))
            if position >= 1
                && (name == EXTRACT_AT_FUNCTION
                    || fields.iter().all(|member| member.name.is_empty())) =>
        {
            match usize::try_from(position - 1) {
                Ok(index) => fields.get(index),
                Err(_) => None,
            }
        }
        _ => None,
    };
    match found {
        Some(member) if !member.sql.is_empty() => Ok(read(member)),
        _ => Err(refused_function(
            name,
            "no rule reads this field, which DuckDB's binder must find by a known name or position"
                .to_owned(),
        )),
    }
}

/// `struct_concat(a, b, ...)`: every field of each, in order, a NULL struct's as NULLs.
fn concatenated(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(STRUCT_RULE);
    let mut fields: Vec<(String, Emitted)> = Vec::new();
    for arg in args {
        fields.extend(readable_fields(name, arg)?);
    }
    if fields.iter().any(|(field_name, _)| field_name.is_empty()) {
        return Err(refused_function(
            name,
            "no rule concatenates unnamed STRUCTs".to_owned(),
        ));
    }
    built(name, fields)
}

/// `struct_keys(s)`: the field names, NULL for a NULL struct.
fn keys(name: &str, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let fields = struct_fields(name, x)?;
    let _rule = site.log.rule(STRUCT_RULE);
    let names: Vec<Constant> = fields
        .iter()
        .map(|member| Constant::Text(member.name.clone()))
        .collect();
    let list = constant(
        Constant::List(names),
        DuckdbType::list_of(DuckdbType::Varchar),
    );
    Ok(unless_null(&[x], list, site))
}

/// `struct_values(s)`: the field values as a TUPLE, NULL for a NULL struct.
fn values(name: &str, x: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let fields: Vec<(String, Emitted)> = readable_fields(name, x)?
        .into_iter()
        .map(|(_, value)| unnamed(value))
        .collect();
    let tuple = built(name, fields)?;
    if never_null(x, site) {
        return Ok(tuple);
    }
    let members = tuple.fields.clone();
    let mut value = computed(
        format!("IF({} IS NULL, NULL, {})", x.operand(), tuple.sql),
        DuckdbType::Struct,
        true,
    );
    value.fields = members;
    Ok(value)
}

/// `struct_contains(t, v)` and `struct_position(t, v)` of a TUPLE and known text: whether, or where first, a text field equals it, as DuckDB compares text with the text fields only.
fn searched(name: &str, x: &Emitted, needle: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let fields = struct_fields(name, x)?;
    let numeric = |data_type: DuckdbType| {
        data_type.is_integer()
            || matches!(data_type, DuckdbType::Decimal { .. } | DuckdbType::Double)
    };
    let text = known_text(needle);
    let comparable = fields.iter().all(|member| {
        member.name.is_empty()
            && !member.sql.is_empty()
            && (member.data_type == DuckdbType::Varchar || numeric(member.data_type))
    });
    let (Some(text), true) = (text, comparable) else {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} other than of a TUPLE of text and numbers and known text, where DuckDB compares the text fields only"
            ),
        ));
    };
    let _rule = site.log.rule(STRUCT_RULE);
    let matches: Vec<(usize, String)> = fields
        .iter()
        .enumerate()
        .filter(|(_, member)| member.data_type == DuckdbType::Varchar)
        .map(|(index, member)| {
            (
                index + 1,
                format!("{} = {}", member.sql, string_literal(text)),
            )
        })
        .collect();
    let sql = match name {
        "struct_contains" => match matches.is_empty() {
            true => "FALSE".to_owned(),
            false => matches
                .iter()
                .map(|(_, test)| format!("IFNULL({test}, FALSE)"))
                .collect::<Vec<String>>()
                .join(" OR "),
        },
        _ => match matches.is_empty() {
            true => "CAST(NULL AS INT64)".to_owned(),
            false => format!(
                "CASE {} END",
                matches
                    .iter()
                    .map(|(position, test)| format!("WHEN {test} THEN {position}"))
                    .collect::<Vec<String>>()
                    .join(" ")
            ),
        },
    };
    let data_type = match name {
        "struct_contains" => DuckdbType::Boolean,
        _ => DuckdbType::INTEGER,
    };
    Ok(unless_null(&[x], computed(sql, data_type, false), site))
}

/// `value` cast to the STRUCT type `to` names: each field cast as a value of its type is, matched by name, or by position between unnamed structs; NULL for a NULL struct.
pub(crate) fn struct_cast(
    value: Emitted,
    to: &Value,
    try_cast: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let targets = to
        .get("fields")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|member| {
            let name = member
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            Ok((
                name.to_owned(),
                target_type(member.get("data_type").unwrap_or(&Value::Null))?,
            ))
        })
        .collect::<Result<Vec<(String, DuckdbType)>, Refusal>>()?;
    let _rule = site.log.rule(STRUCT_RULE);
    if is_null(&value) {
        let fields: Vec<Field> = targets
            .iter()
            .map(|(name, data_type)| Field {
                name: name.clone(),
                data_type: *data_type,
                sql: String::new(),
            })
            .collect();
        let mut null = computed(
            format!("CAST(NULL AS {})", struct_type_sql(&fields)),
            DuckdbType::Struct,
            true,
        );
        null.constant = Some(Constant::Null);
        null.fields = fields;
        return Ok(null);
    }
    if !try_cast
        && value.data_type == DuckdbType::Varchar
        && let [(name, data_type)] = targets.as_slice()
        && *data_type == DuckdbType::INTEGER
        && !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        site.log.divergence(TEXT_RAISE_DIVERGENCE, "cast");
        let sql = format!(
            r"WITH(t AS {}, n AS SAFE_CAST(REGEXP_EXTRACT(t, r'^\{{ *{name} *: *(-?[0-9]+) *\}}$') AS INT64), IF(t IS NULL, NULL, IF(n BETWEEN -2147483648 AND 2147483647, STRUCT(n AS {}), ERROR('Invalid struct text'))))",
            value.sql,
            quoted(name)
        );
        let mut result = computed(sql, DuckdbType::Struct, true);
        result.fields.push(Field {
            name: name.clone(),
            data_type: *data_type,
            sql: format!("({}).{}", result.sql, quoted(name)),
        });
        return Ok(result);
    }
    let sources = readable_fields("cast", &value)?;
    let aligned = sources.len() == targets.len()
        && sources
            .iter()
            .zip(&targets)
            .all(|((from, _), (to, _))| from.eq_ignore_ascii_case(to));
    if !aligned {
        return Err(outside(
            "cast",
            "no rule casts a STRUCT to one of other field names or count".to_owned(),
        ));
    }
    let fields: Vec<(String, Emitted)> = sources
        .into_iter()
        .zip(targets)
        .map(|((_, from), (to_name, to_type))| {
            Ok((to_name, converted(from, to_type, try_cast, site)?))
        })
        .collect::<Result<Vec<_>, Refusal>>()?;
    let cast = built("cast", fields)?;
    if never_null(&value, site) {
        return Ok(cast);
    }
    let members = cast.fields.clone();
    let mut result = computed(
        format!("IF({} IS NULL, NULL, {})", value.operand(), cast.sql),
        DuckdbType::Struct,
        true,
    );
    result.fields = members;
    Ok(result)
}
