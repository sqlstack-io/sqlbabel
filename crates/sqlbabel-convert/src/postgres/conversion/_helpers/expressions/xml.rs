//! `xml` values as xml.c builds them: `xmlcomment`, `xmltext`, `XMLCONCAT`, `XMLELEMENT`, `XMLFOREST`, `XMLPI`, `XMLSERIALIZE` and `xmlagg`. An xml value is the VARCHAR of the text PostgreSQL keeps for it. A constant is read at convert time by a reader that accepts only plainly well-formed content without an XML declaration, and text read as xml at run time is refused, so no value holds a declaration and concatenation merges none.

use std::num::ParseIntError;

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::json::{clause, var_text};
use crate::postgres::conversion::_helpers::expressions::literals::{
    cast_value, quoted_text, typed,
};
use crate::postgres::conversion::_helpers::expressions::strings::{is_text_like, text_sql};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, outside_function, refused, refused_function,
    understood,
};
use crate::postgres::conversion::_helpers::support::typing::{CastTarget, cast_target};
use crate::postgres::conversion::constants::{TUPLE_NODE, XML_RULE};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// What `xmlcomment` raises for text holding `--` or ending in `-`, SQLSTATE 2200S.
const XML_COMMENT_ERROR: &str = "invalid XML comment";
/// What `xmlpi` raises for the target `xml` or content holding `?>`, SQLSTATE 2200T.
const XML_PI_ERROR: &str = "invalid XML processing instruction";
/// What `XMLSERIALIZE(DOCUMENT ...)` raises for content that is no document, SQLSTATE 2200L.
const XML_DOCUMENT_ERROR: &str = "not an XML document";
/// The characters XML reads as space between a tag's parts.
const XML_SPACE: &[char] = &[' ', '\t', '\n', '\r'];
/// The entities XML predefines, the only ones content without a DTD may name.
const XML_ENTITIES: &[&str] = &["lt", "gt", "amp", "quot", "apos"];
/// The most digits of a decimal and of a hexadecimal character reference the reader takes.
const REFERENCE_DIGITS: (usize, usize) = (7, 6);
/// The functions this module converts.
const XML_FUNCTIONS: &[&str] = &["xmlcomment", "xmltext"];
/// The characters `escape_xml` writes as references in element content.
const CONTENT_ESCAPES: &[(char, &str)] = &[
    ('&', "&amp;"),
    ('<', "&lt;"),
    ('>', "&gt;"),
    ('\r', "&#x0d;"),
];
/// The characters libxml's `xmlEncodeSpecialChars` writes as references, for `xmltext`.
const TEXT_ESCAPES: &[(char, &str)] = &[
    ('&', "&amp;"),
    ('<', "&lt;"),
    ('>', "&gt;"),
    ('"', "&quot;"),
    ('\r', "&#13;"),
];
/// The ASCII characters libxml's attribute writer writes as references; it writes every non-ASCII character as a hexadecimal reference too.
const ATTRIBUTE_ESCAPES: &[(char, &str)] = &[
    ('&', "&amp;"),
    ('<', "&lt;"),
    ('>', "&gt;"),
    ('"', "&quot;"),
    ('\n', "&#10;"),
    ('\r', "&#13;"),
    ('\t', "&#9;"),
];
/// A NULL xml value.
const NULL_XML: &str = "CAST(NULL AS VARCHAR)";

/// A text an xml function writes: a constant, NULL, or DuckDB SQL of a VARCHAR.
#[derive(Clone)]
enum Part {
    /// A constant text.
    Text(String),
    /// NULL.
    Null,
    /// DuckDB SQL, NULL where its value is.
    Sql(String),
}

/// What a value's text holds, which decides what escapes it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Holds {
    /// Text, which may hold any character.
    Text,
    /// xml, written as it is into content.
    Xml,
    /// A number or boolean's text, which holds no character XML escapes.
    Plain,
}

/// What XML content holds at its top level: its count of elements, and whether it holds text other than space.
struct TopLevel {
    elements: usize,
    text: bool,
}

/// How a call refuses an argument: the construct's name, the refusal where PostgreSQL rejects the argument and where no rule reads it.
type Refusals<'a> = (
    &'a str,
    fn(&str, String) -> Refusal,
    fn(&str, String) -> Refusal,
);

impl Part {
    /// The part as DuckDB SQL.
    fn sql(&self) -> String {
        match self {
            Self::Text(text) => quoted_text(text),
            Self::Null => NULL_XML.to_owned(),
            Self::Sql(sql) => sql.clone(),
        }
    }

    /// The part with its text escaped by `escapes`, and non-ASCII characters as references when `non_ascii`.
    fn escaped(self, escapes: &[(char, &str)], non_ascii: bool) -> Self {
        match self {
            Self::Text(text) => Self::Text(escaped(&text, escapes, non_ascii)),
            Self::Null => Self::Null,
            Self::Sql(sql) if non_ascii => Self::Sql(non_ascii_sql(&sql, escapes)),
            Self::Sql(sql) => Self::Sql(escaped_sql(&sql, escapes)),
        }
    }
}

/// `text` with each character of `escapes` written as its reference, and each non-ASCII one as a hexadecimal reference when `non_ascii`.
fn escaped(text: &str, escapes: &[(char, &str)], non_ascii: bool) -> String {
    let mut written = String::with_capacity(text.len());
    for character in text.chars() {
        match escapes.iter().find(|(from, _)| *from == character) {
            Some((_, reference)) => written.push_str(reference),
            None if non_ascii && !character.is_ascii() => {
                written.push_str(&format!("&#x{:X};", u32::from(character)));
            }
            None => written.push(character),
        }
    }
    written
}

/// A character as a DuckDB constant, a control character by its code.
fn char_sql(character: char) -> String {
    match character.is_ascii_control() {
        true => format!("chr({})", u32::from(character)),
        false => quoted_text(&character.to_string()),
    }
}

/// DuckDB SQL writing the VARCHAR `x` with each character of `escapes` as its reference.
fn escaped_sql(x: &str, escapes: &[(char, &str)]) -> String {
    escapes.iter().fold(x.to_owned(), |sql, (from, reference)| {
        format!("replace({sql}, {}, '{reference}')", char_sql(*from))
    })
}

/// DuckDB SQL writing the VARCHAR `x` as libxml writes an attribute's value: each character of `escapes` as its reference and each non-ASCII one as a hexadecimal reference.
fn non_ascii_sql(x: &str, escapes: &[(char, &str)]) -> String {
    let cases: String = escapes
        .iter()
        .map(|(from, reference)| format!("WHEN c = {} THEN '{reference}' ", char_sql(*from)))
        .collect();
    format!(
        "array_to_string(list_transform(string_split({x}, ''), lambda c: CASE {cases}\
         WHEN ord(c) > 127 THEN '&#x' || hex(ord(c)) || ';' ELSE c END), '')"
    )
}

/// The xml value `part` is.
fn xml_value(part: Part) -> Emitted {
    match part {
        Part::Text(text) => Emitted {
            sql: quoted_text(&text),
            data_type: PostgresType::Xml,
            literal: Some(Literal::Xml(text)),
        },
        other => typed(other.sql(), PostgresType::Xml),
    }
}

/// SQL raising `message` as an xml value.
fn raised(message: &str) -> Part {
    Part::Sql(format!("CAST(error({}) AS VARCHAR)", rejected(message)))
}

/// `parts` as SQL joined by `||`, adjacent constants written as one; every part must not be NULL.
fn joined(parts: Vec<Part>) -> Part {
    let mut merged: Vec<Part> = Vec::new();
    for part in parts {
        match (merged.last_mut(), part) {
            (Some(Part::Text(before)), Part::Text(text)) => before.push_str(&text),
            (_, part) => merged.push(part),
        }
    }
    match merged.as_slice() {
        [single] => single.clone(),
        _ => Part::Sql(
            merged
                .iter()
                .map(Part::sql)
                .collect::<Vec<_>>()
                .join(" || "),
        ),
    }
}

/// The parts that are not NULL concatenated as `XMLCONCAT` and `XMLFOREST` join them, NULL when every one is; SQL parts are NULL exactly where their value is. DuckDB's `array_to_string` skips NULLs and gives NULL when every item is.
fn concatenated(parts: Vec<Part>) -> Part {
    let kept: Vec<Part> = parts
        .into_iter()
        .filter(|part| !matches!(part, Part::Null))
        .collect();
    match kept.as_slice() {
        [] => Part::Null,
        [part] => part.clone(),
        _ if kept.iter().all(|part| matches!(part, Part::Text(_))) => joined(kept),
        _ => Part::Sql(format!(
            "array_to_string([{}], '')",
            kept.iter().map(Part::sql).collect::<Vec<_>>().join(", ")
        )),
    }
}

/// `ident` as `map_sql_identifier_to_xml_name` writes it, `fully` escaping as for a column's own name; `None` for a name with a non-ASCII character, whose XML name classes no rule reads.
fn xml_name(ident: &str, fully: bool) -> Option<String> {
    if !ident.is_ascii() {
        return None;
    }
    let bytes = ident.as_bytes();
    let reserved = fully
        && bytes
            .get(..3)
            .is_some_and(|start| start.eq_ignore_ascii_case(b"xml"));
    let mut name = String::new();
    for (at, byte) in bytes.iter().copied().enumerate() {
        let first = at == 0;
        let valid = byte.is_ascii_alphabetic()
            || matches!(byte, b'_' | b':')
            || (!first && (byte.is_ascii_digit() || matches!(byte, b'.' | b'-')));
        match byte {
            b':' if first || fully => name.push_str("_x003A_"),
            b'_' if bytes.get(at + 1) == Some(&b'x') => name.push_str("_x005F_"),
            b'x' if first && reserved => name.push_str("_x0078_"),
            _ if first && reserved => name.push_str("_x0058_"),
            _ if valid => name.push(char::from(byte)),
            _ => name.push_str(&format!("_x{byte:04X}_")),
        }
    }
    Some(name)
}

/// Whether XML 1.0 takes `character` in a document; the reader also refuses a byte-order mark, which libxml may read as one.
fn is_xml_char(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\r')
        || (character >= ' ' && !matches!(character, '\u{FEFF}' | '\u{FFFE}' | '\u{FFFF}'))
}

/// A name the reader takes, ASCII without a colon, and the text after it.
fn name_prefix(text: &str) -> Option<(&str, &str)> {
    let first = text.bytes().next()?;
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return None;
    }
    let end = text
        .bytes()
        .position(|byte| !(byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')))
        .unwrap_or(text.len());
    Some((text.get(..end)?, text.get(end..)?))
}

/// Whether a parsed character code is one XML takes.
fn char_code(code: Result<u32, ParseIntError>) -> bool {
    match code {
        Ok(code) => char::from_u32(code).is_some_and(is_xml_char),
        Err(_) => false,
    }
}

/// The text after a reference that starts after its `&`, if it names a predefined entity or a character XML takes.
fn reference_rest(after: &str) -> Option<&str> {
    let end = after.find(';')?;
    let name = after.get(..end)?;
    let (decimal, hexadecimal) = REFERENCE_DIGITS;
    let valid = match (name.strip_prefix("#x"), name.strip_prefix('#')) {
        (Some(hex), _) => {
            (1..=hexadecimal).contains(&hex.len())
                && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                && char_code(u32::from_str_radix(hex, 16))
        }
        (None, Some(digits)) => {
            (1..=decimal).contains(&digits.len())
                && digits.bytes().all(|byte| byte.is_ascii_digit())
                && char_code(digits.parse::<u32>())
        }
        (None, None) => XML_ENTITIES.contains(&name),
    };
    match valid {
        true => after.get(end + 1..),
        false => None,
    }
}

/// Whether an attribute's value holds only characters XML takes, no `<`, and an `&` only to start a reference.
fn attribute_value(value: &str) -> bool {
    let mut rest = value;
    loop {
        let end = rest.find(['<', '&']).unwrap_or(rest.len());
        let (Some(run), Some(after)) = (rest.get(..end), rest.get(end..)) else {
            return false;
        };
        if !run.chars().all(is_xml_char) {
            return false;
        }
        let Some(reference) = after.strip_prefix('&') else {
            return after.is_empty();
        };
        let Some(next) = reference_rest(reference) else {
            return false;
        };
        rest = next;
    }
}

/// A start tag's attributes after its name, each name once and none declaring a namespace: whether the tag closes itself, and the text after it.
fn start_tag_rest(mut rest: &str) -> Option<(bool, &str)> {
    let mut names: Vec<&str> = Vec::new();
    loop {
        let trimmed = rest.trim_start_matches(XML_SPACE);
        if let Some(after) = trimmed.strip_prefix("/>") {
            return Some((true, after));
        }
        if let Some(after) = trimmed.strip_prefix('>') {
            return Some((false, after));
        }
        if trimmed.len() == rest.len() {
            return None;
        }
        let (name, after) = name_prefix(trimmed)?;
        if name.starts_with("xmlns") || names.contains(&name) {
            return None;
        }
        names.push(name);
        let after = after
            .trim_start_matches(XML_SPACE)
            .strip_prefix('=')?
            .trim_start_matches(XML_SPACE);
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let after = after.get(1..)?;
        let end = after.find(quote)?;
        if !attribute_value(after.get(..end)?) {
            return None;
        }
        rest = after.get(end + 1..)?;
    }
}

/// What `text` holds at its top level, read as XML content libxml takes: elements with attributes, text, the predefined entities and character references, comments and processing instructions. `None` for text this reader does not take, such as an XML declaration, CDATA, a DTD, a namespace or a non-ASCII name, which PostgreSQL may reject or read otherwise.
fn read_content(text: &str) -> Option<TopLevel> {
    let mut rest = text;
    let mut open: Vec<&str> = Vec::new();
    let mut top = TopLevel {
        elements: 0,
        text: false,
    };
    while !rest.is_empty() {
        let at_top = open.is_empty();
        if let Some(after) = rest.strip_prefix("<!--") {
            let end = after.find("-->")?;
            let body = after.get(..end)?;
            if body.contains("--") || body.ends_with('-') || !body.chars().all(is_xml_char) {
                return None;
            }
            rest = after.get(end + 3..)?;
        } else if let Some(after) = rest.strip_prefix("<?") {
            let (target, after) = name_prefix(after)?;
            let end = after.find("?>")?;
            let body = after.get(..end)?;
            if target.eq_ignore_ascii_case("xml")
                || !(body.is_empty() || body.starts_with(XML_SPACE))
                || !body.chars().all(is_xml_char)
            {
                return None;
            }
            rest = after.get(end + 2..)?;
        } else if let Some(after) = rest.strip_prefix("</") {
            let (name, after) = name_prefix(after)?;
            if open.pop() != Some(name) {
                return None;
            }
            rest = after.trim_start_matches(XML_SPACE).strip_prefix('>')?;
            top.elements += usize::from(open.is_empty());
        } else if let Some(after) = rest.strip_prefix('<') {
            let (name, after) = name_prefix(after)?;
            let (closed, after) = start_tag_rest(after)?;
            match closed {
                true => top.elements += usize::from(at_top),
                false => open.push(name),
            }
            rest = after;
        } else if let Some(after) = rest.strip_prefix('&') {
            rest = reference_rest(after)?;
            top.text |= at_top;
        } else {
            let end = rest.find(['<', '&']).unwrap_or(rest.len());
            let run = rest.get(..end)?;
            if run.contains("]]>") || !run.chars().all(is_xml_char) {
                return None;
            }
            top.text |= at_top && !run.trim_matches(XML_SPACE).is_empty();
            rest = rest.get(end..)?;
        }
    }
    open.is_empty().then_some(top)
}

/// An xml constant read from `value` as `xml_in` reads content; `None` for text the reader does not take.
pub(crate) fn xml_literal(value: &str) -> Option<Emitted> {
    read_content(value)?;
    Some(xml_value(Part::Text(value.to_owned())))
}

/// `value` as an argument PostgreSQL coerces to xml: an xml value, NULL, or an untyped literal read as xml.
fn xml_part(value: &Emitted, (name, outside, missing): Refusals<'_>) -> Result<Part, Refusal> {
    match (&value.literal, value.data_type) {
        (_, PostgresType::Null) => Ok(Part::Null),
        (Some(Literal::Xml(text)), _) => Ok(Part::Text(text.clone())),
        (Some(Literal::Text(text)), _) => match read_content(text) {
            Some(_) => Ok(Part::Text(text.clone())),
            None => Err(missing(
                name,
                "no rule reads this text as xml, which xml_in may reject or read otherwise"
                    .to_owned(),
            )),
        },
        (_, PostgresType::Xml) => Ok(Part::Sql(value.sql.clone())),
        (_, data_type) => Err(outside(
            name,
            format!(
                "PostgreSQL rejects {name} of {}: the argument must be xml",
                data_type.name()
            ),
        )),
    }
}

/// `value` coerced to xml for the aggregate `name`, or the refusal of an argument PostgreSQL rejects or no rule reads.
pub(crate) fn as_xml(name: &str, value: &Emitted) -> Result<Emitted, Refusal> {
    xml_part(value, (name, outside_function, refused_function)).map(xml_value)
}

/// `value`'s text as `map_sql_value_to_xml_value` writes it, and what the text holds; `None` for a type no rule writes as it does.
fn value_part(value: &Emitted) -> Option<(Part, Holds)> {
    use PostgresType as T;
    Some(match (&value.literal, value.data_type) {
        (_, T::Null) => (Part::Null, Holds::Plain),
        (Some(Literal::Xml(text)), _) => (Part::Text(text.clone()), Holds::Xml),
        (Some(Literal::Text(text)), _) => (Part::Text(text.clone()), Holds::Text),
        (Some(Literal::Number(digits)), data_type) if data_type.is_integral() => {
            let Ok(number) = digits.parse::<i128>() else {
                return None;
            };
            (Part::Text(number.to_string()), Holds::Plain)
        }
        (_, T::Xml) => (Part::Sql(value.sql.clone()), Holds::Xml),
        (_, T::Boolean) => match value.sql.as_str() {
            "TRUE" => (Part::Text("true".to_owned()), Holds::Plain),
            "FALSE" => (Part::Text("false".to_owned()), Holds::Plain),
            sql => (Part::Sql(format!("CAST({sql} AS VARCHAR)")), Holds::Plain),
        },
        _ if is_text_like(value) => (Part::Sql(value.sql.clone()), Holds::Text),
        (_, data_type) if data_type.is_exact() || data_type.is_float() => {
            let text = cast_value(value, CastTarget::Exact(T::Text))?;
            (Part::Sql(text.sql), Holds::Plain)
        }
        _ => return None,
    })
}

/// `value` as element content, text escaped as `escape_xml` escapes it.
fn content_part(value: &Emitted) -> Result<Part, Refusal> {
    match value_part(value) {
        Some((part, Holds::Text)) => Ok(part.escaped(CONTENT_ESCAPES, false)),
        Some((part, _)) => Ok(part),
        None => Err(refused(
            "keyword_call",
            format!(
                "no rule writes {} as XML content as PostgreSQL writes it",
                value.data_type.name()
            ),
        )),
    }
}

/// `XMLATTRIBUTES` or `XMLFOREST` items, each `(value)` of a column, named by the column, or `(value, name)`; with `unique`, names must differ.
fn named_values(
    items: &[Value],
    unique: bool,
    site: Site<'_>,
) -> Result<Vec<(String, Emitted)>, Refusal> {
    let mut named: Vec<(String, Emitted)> = Vec::new();
    for item in items {
        let Some((TUPLE_NODE, tuple)) = node_kind(item) else {
            return Err(refused(
                "keyword_call",
                "no rule reads this XML argument".to_owned(),
            ));
        };
        let tuple = understood(tuple, TUPLE_NODE, &["expressions"])?;
        let (value, name) = match list(tuple, "expressions") {
            [value, name] => (value, xml_name(&label(name)?, false)),
            [value] => {
                let Some(("column", column)) = node_kind(value) else {
                    return Err(outside(
                        "keyword_call",
                        "PostgreSQL rejects an unnamed XML attribute or element value other than a column reference".to_owned(),
                    ));
                };
                let column = understood(column, "column", &["name", "table"])?;
                (value, xml_name(&identifier(field(column, "name"))?, true))
            }
            _ => {
                return Err(refused(
                    "keyword_call",
                    "no rule reads this XML argument".to_owned(),
                ));
            }
        };
        let Some(name) = name else {
            return Err(refused(
                "keyword_call",
                "no rule maps a non-ASCII name to an XML name as PostgreSQL does".to_owned(),
            ));
        };
        if unique && named.iter().any(|(seen, _)| *seen == name) {
            return Err(outside(
                "keyword_call",
                format!("PostgreSQL rejects the XML attribute name \"{name}\" written twice"),
            ));
        }
        named.push((name, expression(value, site)?));
    }
    Ok(named)
}

/// The name an `identifier` node holds, as `AS name` and `NAME name` write it.
fn label(node: &Value) -> Result<String, Refusal> {
    match node_kind(node) {
        Some(("identifier", payload)) => identifier(payload),
        _ => Err(refused(
            "keyword_call",
            "no rule reads this XML name".to_owned(),
        )),
    }
}

/// The XML name of a `NAME label` option.
fn label_name(node: &Value) -> Result<String, Refusal> {
    xml_name(&label(node)?, false).ok_or_else(|| {
        refused(
            "keyword_call",
            "no rule maps a non-ASCII name to an XML name as PostgreSQL does".to_owned(),
        )
    })
}

/// `XMLELEMENT(NAME name [, XMLATTRIBUTES(...)] [, content, ...])`: a NULL attribute is left out, NULL content skipped, and an element without content closes itself.
fn element_call(operands: &[Value], options: &[Value], site: Site<'_>) -> Result<Part, Refusal> {
    let mut name: Option<String> = None;
    let mut attributes: Vec<(String, Emitted)> = Vec::new();
    for option in options {
        match clause(option) {
            Some(("NAME", [label])) => name = Some(label_name(label)?),
            Some(("XMLATTRIBUTES", items)) => attributes = named_values(items, true, site)?,
            _ => {
                return Err(refused(
                    "keyword_call",
                    "no rule converts XMLELEMENT with these clauses".to_owned(),
                ));
            }
        }
    }
    let Some(name) = name else {
        return Err(refused("keyword_call", "XMLELEMENT has no name".to_owned()));
    };
    let mut parts: Vec<Part> = vec![Part::Text(format!("<{name}"))];
    for (attribute, value) in &attributes {
        let Some((part, holds)) = value_part(value) else {
            return Err(refused(
                "keyword_call",
                format!(
                    "no rule writes {} as an XML attribute as PostgreSQL writes it",
                    value.data_type.name()
                ),
            ));
        };
        let part = match holds {
            Holds::Plain => part,
            _ => part.escaped(ATTRIBUTE_ESCAPES, true),
        };
        let opening = format!(" {attribute}=\"");
        match part {
            Part::Text(text) => parts.push(Part::Text(format!("{opening}{text}\""))),
            Part::Null => {}
            Part::Sql(sql) => parts.push(Part::Sql(format!(
                "coalesce({} || {sql} || '\"', '')",
                quoted_text(&opening)
            ))),
        }
    }
    let mut contents: Vec<Part> = Vec::new();
    for operand in operands {
        contents.push(content_part(&expression(operand, site)?)?);
    }
    let closing = format!("</{name}>");
    let known = contents.iter().any(|part| matches!(part, Part::Text(_)));
    match (concatenated(contents), known) {
        (Part::Null, _) => parts.push(Part::Text("/>".to_owned())),
        (Part::Sql(inner), false) => {
            parts.push(Part::Sql(format!(
                "coalesce('>' || {inner} || {}, '/>')",
                quoted_text(&closing)
            )));
        }
        (inner, _) => parts.extend([Part::Text(">".to_owned()), inner, Part::Text(closing)]),
    }
    Ok(joined(parts))
}

/// `XMLFOREST(value [AS name], ...)`: an element of each value that is not NULL, NULL when every one is.
fn forest_call(operands: &[Value], site: Site<'_>) -> Result<Part, Refusal> {
    let mut parts: Vec<Part> = Vec::new();
    for (name, value) in named_values(operands, false, site)? {
        let part = match content_part(&value)? {
            Part::Text(text) => Part::Text(format!("<{name}>{text}</{name}>")),
            Part::Null => Part::Null,
            Part::Sql(sql) => Part::Sql(format!(
                "{} || {sql} || {}",
                quoted_text(&format!("<{name}>")),
                quoted_text(&format!("</{name}>"))
            )),
        };
        parts.push(part);
    }
    Ok(concatenated(parts))
}

/// `XMLCONCAT(xml, ...)`: the values that are not NULL, NULL when every one is.
fn concat_call(operands: &[Value], site: Site<'_>) -> Result<Part, Refusal> {
    let mut parts: Vec<Part> = Vec::new();
    for operand in operands {
        parts.push(xml_part(
            &expression(operand, site)?,
            ("keyword_call", outside, refused),
        )?);
    }
    Ok(concatenated(parts))
}

/// `value` as a text argument: NULL, an untyped literal, or text, `character(n)` without its padding.
fn text_part(
    name: &str,
    value: &Emitted,
    outside: fn(&str, String) -> Refusal,
) -> Result<Part, Refusal> {
    match (&value.literal, value.data_type) {
        (_, PostgresType::Null) => Ok(Part::Null),
        (Some(Literal::Text(text)), _) => Ok(Part::Text(text.clone())),
        _ if is_text_like(value) => Ok(Part::Sql(text_sql(value))),
        (_, data_type) => Err(outside(
            name,
            format!("PostgreSQL has no {name} of {}", data_type.name()),
        )),
    }
}

/// `XMLPI(NAME target [, content])`: the target `xml` raises on every row, before a NULL content gives NULL; content holding `?>` raises, and leading spaces are dropped.
fn pi_call(operands: &[Value], options: &[Value], site: Site<'_>) -> Result<Part, Refusal> {
    let [option] = options else {
        return Err(refused(
            "keyword_call",
            "no rule converts XMLPI with these clauses".to_owned(),
        ));
    };
    let Some(("NAME", [label])) = clause(option) else {
        return Err(refused(
            "keyword_call",
            "no rule converts XMLPI with these clauses".to_owned(),
        ));
    };
    let target = label_name(label)?;
    if target.eq_ignore_ascii_case("xml") {
        return Ok(raised(XML_PI_ERROR));
    }
    let content = match operands {
        [] => return Ok(Part::Text(format!("<?{target}?>"))),
        [value] => text_part("XMLPI", &expression(value, site)?, outside)?,
        _ => {
            return Err(refused(
                "keyword_call",
                "no rule converts XMLPI with these arguments".to_owned(),
            ));
        }
    };
    Ok(match content {
        Part::Null => Part::Null,
        Part::Text(text) if text.contains("?>") => raised(XML_PI_ERROR),
        Part::Text(text) => Part::Text(format!("<?{target} {}?>", text.trim_start_matches(' '))),
        Part::Sql(x) => Part::Sql(format!(
            "CASE WHEN contains({x}, '?>') THEN {} ELSE {} || ltrim({x}, ' ') || '?>' END",
            raised(XML_PI_ERROR).sql(),
            quoted_text(&format!("<?{target} "))
        )),
    })
}

/// `XMLSERIALIZE(CONTENT | DOCUMENT xml AS text | varchar)`: the value's text as it is; `DOCUMENT` only of a constant, raising where it is no document.
fn serialize_call(
    operands: &[Value],
    options: &[Value],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let unconverted = || {
        refused(
            "keyword_call",
            "no rule converts XMLSERIALIZE with these clauses".to_owned(),
        )
    };
    let [value] = operands else {
        return Err(unconverted());
    };
    let mut document = false;
    let mut to: Option<&Value> = None;
    for option in options {
        match (var_text(option), clause(option)) {
            (Some("CONTENT"), _) => document = false,
            (Some("DOCUMENT"), _) => document = true,
            (_, Some(("AS", [data_type]))) => to = Some(data_type),
            _ => return Err(unconverted()),
        }
    }
    let Some(to) = to else {
        return Err(unconverted());
    };
    let result = match cast_target(node_kind(to).map_or(to, |(_, payload)| payload))? {
        CastTarget::Exact(data_type @ (PostgresType::Text | PostgresType::Varchar)) => data_type,
        _ => {
            return Err(refused(
                "keyword_call",
                "no rule converts XMLSERIALIZE to a type other than text or varchar".to_owned(),
            ));
        }
    };
    let part = xml_part(
        &expression(value, site)?,
        ("keyword_call", outside, refused),
    )?;
    let part = match (document, part) {
        (true, Part::Text(text)) => match read_content(&text) {
            Some(top) if top.elements == 1 && !top.text => Part::Text(text),
            Some(_) => raised(XML_DOCUMENT_ERROR),
            None => return Err(unconverted()),
        },
        (true, Part::Sql(_)) => {
            return Err(refused(
                "keyword_call",
                "no rule checks at run time that an xml value is a document".to_owned(),
            ));
        }
        (_, part) => part,
    };
    Ok(typed(part.sql(), result))
}

/// A SQL/XML call PostgreSQL's grammar spells with keywords.
pub(crate) fn xml_call(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let call = understood(payload, "keyword_call", &["kind", "options", "operands"])?;
    let kind = field(call, "kind").as_str().unwrap_or_default();
    let (operands, options) = (list(call, "operands"), list(call, "options"));
    let _rule = site.log.rule(XML_RULE);
    let part = match kind {
        "XMLCONCAT" if options.is_empty() => concat_call(operands, site)?,
        "XMLELEMENT" => element_call(operands, options, site)?,
        "XMLFOREST" if options.is_empty() => forest_call(operands, site)?,
        "XMLPI" => pi_call(operands, options, site)?,
        "XMLSERIALIZE" => return serialize_call(operands, options, site),
        _ => {
            return Err(refused("keyword_call", format!("no rule converts {kind}")));
        }
    };
    Ok(xml_value(part))
}

/// `xmlcomment` or `xmltext` of its converted argument; `None` for another function.
pub(crate) fn xml(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    if !XML_FUNCTIONS.contains(&name) {
        return None;
    }
    let _rule = site.log.rule(XML_RULE);
    Some(xml_function(name, args))
}

/// `xmlcomment(text)`, raising for text holding `--` or ending in `-`, or `xmltext(text)`, escaped as libxml escapes text.
fn xml_function(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let [value] = args else {
        return Err(outside_function(
            name,
            format!("PostgreSQL has no {name} of {} arguments", args.len()),
        ));
    };
    if value.data_type == PostgresType::Xml {
        return Err(refused_function(
            name,
            format!("no rule converts {name} of xml"),
        ));
    }
    let part = text_part(name, value, outside_function)?;
    let built = match (name, part) {
        ("xmlcomment", Part::Text(text)) if text.contains("--") || text.ends_with('-') => {
            raised(XML_COMMENT_ERROR)
        }
        ("xmlcomment", Part::Text(text)) => Part::Text(format!("<!--{text}-->")),
        ("xmlcomment", Part::Sql(x)) => Part::Sql(format!(
            "CASE WHEN contains({x}, '--') OR ends_with({x}, '-') THEN {} ELSE '<!--' || {x} || '-->' END",
            raised(XML_COMMENT_ERROR).sql()
        )),
        (_, part) => part.escaped(TEXT_ESCAPES, false),
    };
    Ok(xml_value(built))
}
