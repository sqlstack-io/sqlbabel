//! SQLite's JSON functions, the `->` and `->>` operators and `json_each` and `json_tree` to DuckDB, each over plain JSON both engines read and write alike.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::expressions::dispatch::{nullable, text_value};
use crate::sqlite::conversion::_helpers::support::scope::{Columns, Site};
use crate::sqlite::conversion::_helpers::support::tree::{
    outside as outside_node, outside_function, quoted, refused_function,
};
use crate::sqlite::conversion::_helpers::support::values::{
    literal_emitted, real_text, single, text_sql,
};
use crate::sqlite::conversion::constants::{
    ARRAY_ELEMENT_ERROR, ARRAY_INSERT_ARGUMENTS, JSON_ARGUMENT_RULE, JSON_ARROW_KIND,
    JSON_DOUBLE_ARROW_KIND, JSON_FIXED_REALS, JSON_LABEL_ERROR, JSON_LAYOUT_COLUMNS,
    JSON_LOWER_TYPES, JSON_PAIR, JSON_RULE, JSON_TYPE_NAMES, LENIENT_JSON_WORDS, LETTERED_CONTROLS,
    MAX_JSON_DEPTH, MAX_JSON_INDEX_DIGITS, NEGATIVE_ZERO_INTEGER,
};
use crate::sqlite::conversion::models::{Emitted, JsonText, Literal, StorageClass};

/// A JSON value as conversion reads it from text: strings decoded, numbers read.
#[derive(Clone, Debug, PartialEq)]
enum Node {
    Null,
    Boolean(bool),
    Integer(i64),
    Real(f64),
    Text(String),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
}

/// What reading JSON text found: the value when the text is JSON, whether it is plain, and whether an engine may read it otherwise than the reading says.
struct Reading {
    node: Option<Node>,
    plain: bool,
    uncertain: bool,
}

/// A reader of strict JSON text, or with `lenient` of the trailing commas, not-a-number and infinities DuckDB's reader also accepts.
struct Reader<'a> {
    text: &'a str,
    at: usize,
    lenient: bool,
    plain: bool,
    uncertain: bool,
    depth: usize,
}

/// One step of a JSON path: an object member or an array element.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Key(String),
    Index(usize),
}

/// The JSON paths each row names, `None` for NULL.
type Paths = Vec<Option<Vec<Step>>>;

/// The documents a JSON argument holds: each row's when known, `None` for NULL; or plain JSON a JSON function returned, unknown.
enum Documents {
    Known(Vec<Option<Node>>),
    Unknown,
}

/// A piece of JSON text a function builds: known at convert time, or DuckDB SQL of VARCHAR.
enum Piece {
    Known(String),
    Sql(String),
}

/// One SQL value as JSON functions write it into JSON: its text as SQLite writes it, DuckDB SQL of its JSON when DuckDB writes it back alike, and whether the text is plain.
struct JsonValue {
    text: Piece,
    json: Option<String>,
    plain: bool,
    /// A real's DuckDB SQL as `to_json` reads it, `-0.0` made `0.0` as SQLite writes it.
    real: Option<String>,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.at += usize::from(found);
        found
    }

    /// Skips JSON's four space characters.
    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn word(&mut self, word: &str) -> bool {
        let found = self.text[self.at..].starts_with(word);
        self.at += if found { word.len() } else { 0 };
        found
    }

    /// One of the words DuckDB's reader takes as not-a-number or infinity, matched without regard to case.
    fn lenient_word(&mut self) -> bool {
        let rest = &self.text.as_bytes()[self.at..];
        match LENIENT_JSON_WORDS.iter().find(|word| {
            rest.get(..word.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(word.as_bytes()))
        }) {
            Some(word) => {
                self.at += word.len();
                true
            }
            None => false,
        }
    }

    fn value(&mut self) -> Option<Node> {
        match self.peek()? {
            b'{' => self.container(b'}'),
            b'[' => self.container(b']'),
            b'"' => self.string().map(Node::Text),
            b't' if self.word("true") => Some(Node::Boolean(true)),
            b'f' if self.word("false") => Some(Node::Boolean(false)),
            b'n' if self.word("null") => Some(Node::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ if self.lenient && self.lenient_word() => Some(Node::Null),
            _ => None,
        }
    }

    /// An object or array, `close` its closing bracket; a key given twice leaves it not plain, as DuckDB may read either.
    fn container(&mut self, close: u8) -> Option<Node> {
        self.depth += 1;
        if self.depth > MAX_JSON_DEPTH {
            self.uncertain = true;
            return None;
        }
        self.at += 1;
        let object = close == b'}';
        let mut items: Vec<Node> = Vec::new();
        let mut members: Vec<(String, Node)> = Vec::new();
        self.space();
        if !self.eat(close) {
            loop {
                if object {
                    if self.peek() != Some(b'"') {
                        return None;
                    }
                    let key = self.string()?;
                    self.space();
                    if !self.eat(b':') {
                        return None;
                    }
                    self.space();
                    let value = self.value()?;
                    if members.iter().any(|(other, _)| *other == key) {
                        self.plain = false;
                    }
                    members.push((key, value));
                } else {
                    items.push(self.value()?);
                }
                self.space();
                if self.eat(close) {
                    break;
                }
                if !self.eat(b',') {
                    return None;
                }
                self.space();
                if self.lenient && self.eat(close) {
                    break;
                }
            }
        }
        self.depth -= 1;
        Some(match object {
            true => Node::Object(members),
            false => Node::Array(items),
        })
    }

    /// A string, decoded; plain when it is written as `json_string` writes it.
    fn string(&mut self) -> Option<String> {
        let start = self.at;
        self.at += 1;
        let mut decoded = String::new();
        loop {
            let character = self.text[self.at..].chars().next()?;
            self.at += character.len_utf8();
            match character {
                '"' => break,
                '\\' => decoded.push(self.escape()?),
                control if control < ' ' => return None,
                other => decoded.push(other),
            }
        }
        if json_string(&decoded).as_deref() != Some(&self.text[start..self.at]) {
            self.plain = false;
        }
        Some(decoded)
    }

    /// The character an escape names; a `\u` escape of a surrogate half leaves the reading uncertain.
    fn escape(&mut self) -> Option<char> {
        let byte = self.peek()?;
        self.at += 1;
        Some(match byte {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let digits = self.text.get(self.at..self.at + 4)?;
                if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
                    return None;
                }
                self.at += 4;
                let Ok(unit) = u32::from_str_radix(digits, 16) else {
                    return None;
                };
                char::from_u32(unit).unwrap_or_else(|| {
                    self.uncertain = true;
                    char::REPLACEMENT_CHARACTER
                })
            }
            _ => return None,
        })
    }

    fn digits(&mut self) -> usize {
        let start = self.at;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.at += 1;
        }
        self.at - start
    }

    /// A number: plain when it is an integer of 64 bits other than `-0`, or a real written as both engines print it without an exponent.
    fn number(&mut self) -> Option<Node> {
        let start = self.at;
        self.eat(b'-');
        if self.lenient && self.lenient_word() {
            return Some(Node::Null);
        }
        let integer_start = self.at;
        let digits = self.digits();
        if digits == 0 || (digits > 1 && self.text.as_bytes()[integer_start] == b'0') {
            return None;
        }
        let mut whole = true;
        if self.eat(b'.') {
            whole = false;
            if self.digits() == 0 {
                return None;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            whole = false;
            self.at += 1;
            if !self.eat(b'+') {
                self.eat(b'-');
            }
            if self.digits() == 0 {
                return None;
            }
        }
        let token = &self.text[start..self.at];
        if whole && let Ok(integer) = token.parse::<i64>() {
            self.plain &= token != NEGATIVE_ZERO_INTEGER;
            return Some(Node::Integer(integer));
        }
        let Ok(value) = token.parse::<f64>() else {
            return None;
        };
        self.plain &=
            !whole && !token.contains(['e', 'E']) && real_text(value).as_deref() == Some(token);
        Some(Node::Real(value))
    }
}

/// Reads `text` as one JSON value between spaces.
fn read(text: &str, lenient: bool) -> Reading {
    let mut reader = Reader {
        text,
        at: 0,
        lenient,
        plain: true,
        uncertain: false,
        depth: 0,
    };
    reader.space();
    let node = reader.value();
    reader.space();
    Reading {
        node: node.filter(|_| reader.at == text.len()),
        plain: reader.plain,
        uncertain: reader.uncertain,
    }
}

/// The value of plain JSON text.
fn plain_node(text: &str) -> Option<Node> {
    let reading = read(text, false);
    reading.node.filter(|_| reading.plain && !reading.uncertain)
}

/// Text as a JSON string, as SQLite's `jsonAppendString` and DuckDB's `to_json` both write it; `None` for text holding NUL or a control character the two escape with differently cased letters.
fn json_string(text: &str) -> Option<String> {
    let mut written = String::with_capacity(text.len() + 2);
    written.push('"');
    for character in text.chars() {
        match character {
            '"' => written.push_str("\\\""),
            '\\' => written.push_str("\\\\"),
            '\u{8}' => written.push_str("\\b"),
            '\u{c}' => written.push_str("\\f"),
            '\n' => written.push_str("\\n"),
            '\r' => written.push_str("\\r"),
            '\t' => written.push_str("\\t"),
            '\0' => return None,
            control if LETTERED_CONTROLS.contains(&control) => return None,
            control if control < ' ' => written.push_str(&format!("\\u{:04x}", u32::from(control))),
            other => written.push(other),
        }
    }
    written.push('"');
    Some(written)
}

/// A plain value's text, as SQLite and DuckDB both write it without spaces.
fn minified(node: &Node) -> Option<String> {
    Some(match node {
        Node::Null => "null".to_owned(),
        Node::Boolean(true) => "true".to_owned(),
        Node::Boolean(false) => "false".to_owned(),
        Node::Integer(integer) => integer.to_string(),
        Node::Real(real) => real_text(*real)?,
        Node::Text(text) => json_string(text)?,
        Node::Array(items) => {
            let items: Option<Vec<String>> = items.iter().map(minified).collect();
            format!("[{}]", items?.join(","))
        }
        Node::Object(members) => {
            let members: Option<Vec<String>> = members
                .iter()
                .map(|(key, value)| Some(format!("{}:{}", json_string(key)?, minified(value)?)))
                .collect();
            format!("{{{}}}", members?.join(","))
        }
    })
}

/// A JSON path both engines read alike: `$`, then members named as identifiers and array elements by index.
fn path_steps(text: &str) -> Option<Vec<Step>> {
    let mut rest = text.strip_prefix('$')?;
    let mut steps: Vec<Step> = Vec::new();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('.') {
            let end = after
                .find(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                .unwrap_or(after.len());
            let key = &after[..end];
            if key.is_empty() || key.starts_with(|character: char| character.is_ascii_digit()) {
                return None;
            }
            steps.push(Step::Key(key.to_owned()));
            rest = &after[end..];
        } else {
            let (digits, tail) = rest.strip_prefix('[')?.split_once(']')?;
            let canonical = digits.len() == 1 || !digits.starts_with('0');
            if digits.is_empty()
                || digits.len() > MAX_JSON_INDEX_DIGITS
                || !canonical
                || !digits.bytes().all(|digit| digit.is_ascii_digit())
            {
                return None;
            }
            let Ok(index) = digits.parse() else {
                return None;
            };
            steps.push(Step::Index(index));
            rest = tail;
        }
    }
    Some(steps)
}

/// The value of an object's member `key`.
fn member<'n>(members: &'n [(String, Node)], key: &str) -> Option<&'n Node> {
    members
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

/// The value `steps` lead to from `node`, `None` where it has none.
fn lookup<'n>(node: &'n Node, steps: &[Step]) -> Option<&'n Node> {
    steps
        .iter()
        .try_fold(node, |node, step| match (node, step) {
            (Node::Object(members), Step::Key(key)) => member(members, key),
            (Node::Array(items), Step::Index(index)) => items.get(*index),
            _ => None,
        })
}

/// A refusal of the function or operator `name` for arguments outside its rule.
fn outside(name: &str, reason: &str) -> Refusal {
    match name {
        JSON_ARROW_KIND | JSON_DOUBLE_ARROW_KIND => outside_node(name, reason.to_owned()),
        _ => outside_function(name, reason.to_owned()),
    }
}

/// The text values of a text argument conversion knows, `None` for NULL; `None` overall for anything else.
fn known_texts(arg: &Emitted) -> Option<Vec<Option<&str>>> {
    if arg.class != StorageClass::Text || arg.boolean || arg.json.is_some() {
        return None;
    }
    arg.values
        .as_ref()?
        .iter()
        .map(|value| match value {
            None => Some(None),
            Some(Literal::Text(text)) => Some(Some(text.as_str())),
            Some(_) => None,
        })
        .collect()
}

/// The documents a JSON argument holds, each plain JSON or NULL.
fn documents(name: &str, arg: &Emitted) -> Result<Documents, Refusal> {
    if arg.class == StorageClass::Null {
        return Ok(Documents::Known(vec![None]));
    }
    let texts: Vec<Option<&str>> = match &arg.json {
        Some(JsonText { plain: false, .. }) => {
            return Err(outside(
                name,
                "no rule reads JSON holding a number DuckDB writes back otherwise",
            ));
        }
        Some(JsonText { texts: None, .. }) => return Ok(Documents::Unknown),
        Some(JsonText {
            texts: Some(texts), ..
        }) => texts.iter().map(Option::as_deref).collect(),
        None => known_texts(arg).ok_or_else(|| {
            outside(
                name,
                "no rule reads JSON other than text whose every value conversion knows",
            )
        })?,
    };
    texts
        .into_iter()
        .map(|text| match text {
            None => Ok(None),
            Some(text) => plain_node(text).map(Some).ok_or_else(|| {
                outside(
                    name,
                    "no rule shows the text is plain JSON, which both engines read and write alike",
                )
            }),
        })
        .collect::<Result<_, _>>()
        .map(Documents::Known)
}

/// The JSON paths a path argument names, `None` for NULL.
fn paths(name: &str, arg: &Emitted) -> Result<Paths, Refusal> {
    if arg.class == StorageClass::Null {
        return Ok(vec![None]);
    }
    let texts = known_texts(arg).ok_or_else(|| {
        outside(
            name,
            "no rule reads a JSON path other than text whose every value conversion knows",
        )
    })?;
    texts
        .into_iter()
        .map(|text| match text {
            None => Ok(None),
            Some(text) => path_steps(text).map(Some).ok_or_else(|| {
                outside(
                    name,
                    &format!("no rule shows both engines read the JSON path `{text}` alike"),
                )
            }),
        })
        .collect()
}

/// The rows known values of these lengths stand for, a single value standing beside every row.
fn row_count(lengths: &[usize]) -> Option<usize> {
    let rows = lengths.iter().copied().max().unwrap_or(1);
    lengths
        .iter()
        .all(|length| *length == 1 || *length == rows)
        .then_some(rows)
}

/// The value of `row` among values standing for the rows.
fn nth<T>(values: &[T], row: usize) -> &T {
    &values[if values.len() == 1 { 0 } else { row }]
}

/// Each row's value at the row's path, `None` for a NULL document or path or a path that finds nothing; `None` overall when the counts of values differ.
fn found<'d>(
    documents: &'d [Option<Node>],
    paths: &[Option<Vec<Step>>],
) -> Option<Vec<Option<&'d Node>>> {
    let rows = row_count(&[documents.len(), paths.len()])?;
    Some(
        (0..rows)
            .map(|row| match (nth(documents, row), nth(paths, row)) {
                (Some(document), Some(steps)) => lookup(document, steps),
                _ => None,
            })
            .collect(),
    )
}

/// The storage class of the SQL value SQLite's `jsonReturnFromBlob` gives a value, `None` for JSON null.
fn class_of(node: &Node) -> Option<StorageClass> {
    match node {
        Node::Null => None,
        Node::Boolean(_) | Node::Integer(_) => Some(StorageClass::Integer),
        Node::Real(_) => Some(StorageClass::Real),
        Node::Text(_) | Node::Array(_) | Node::Object(_) => Some(StorageClass::Text),
    }
}

/// The SQL value SQLite gives a scalar, `None` for JSON null and for an object or array.
fn scalar(node: &Node) -> Option<Literal> {
    match node {
        Node::Boolean(boolean) => Some(Literal::Integer(i64::from(*boolean))),
        Node::Integer(integer) => Some(Literal::Integer(*integer)),
        Node::Real(real) => Some(Literal::Real(*real)),
        Node::Text(text) => Some(Literal::Text(text.clone())),
        Node::Null | Node::Array(_) | Node::Object(_) => None,
    }
}

/// Whether a value is an object or an array.
fn container(node: &Node) -> bool {
    matches!(node, Node::Array(_) | Node::Object(_))
}

/// JSON text as an expression: the text SQLite marks with its JSON subtype.
fn json_emitted(sql: String, plain: bool, texts: Option<Vec<Option<String>>>) -> Emitted {
    Emitted {
        json: Some(JsonText { plain, texts }),
        ..Emitted::of(sql, StorageClass::Text)
    }
}

/// A constant JSON text.
fn json_known(text: String) -> Emitted {
    json_emitted(text_sql(&text), true, Some(vec![Some(text)]))
}

/// The SQL value SQLite gives a value, objects and arrays as their JSON text; `None` for NULL; `None` overall where conversion cannot write it.
fn sql_literal(node: Option<&Node>) -> Option<Option<Literal>> {
    match node {
        Some(node) if container(node) => minified(node).map(|text| Some(Literal::Text(text))),
        node => Some(node.and_then(scalar)),
    }
}

/// The SQL values SQLite gives each row's value, read from DuckDB's JSON `json_sql` or its text `text_sql`: one storage class, objects and arrays as their JSON text, with the JSON subtype when `subtype`, as `json_extract` gives it and `->>` does not.
fn sql_values(
    name: &str,
    nodes: &[Option<&Node>],
    (json_sql, text_sql): (String, String),
    subtype: bool,
) -> Result<Emitted, Refusal> {
    let present: Vec<&Node> = nodes
        .iter()
        .flatten()
        .copied()
        .filter(|node| class_of(node).is_some())
        .collect();
    let mut classes = present.iter().filter_map(|node| class_of(node));
    let class = classes.next().unwrap_or(StorageClass::Null);
    if classes.any(|other| other != class) {
        return Err(outside(
            name,
            "the values found are of several storage classes, which no DuckDB column holds",
        ));
    }
    let containers = present.iter().filter(|node| container(node)).count();
    let values: Option<Vec<Option<Literal>>> = match (subtype, containers) {
        (true, 1..) => None,
        _ => nodes.iter().map(|node| sql_literal(*node)).collect(),
    };
    let emitted = match class {
        StorageClass::Null => Emitted::of("NULL".to_owned(), StorageClass::Null),
        StorageClass::Integer => Emitted::of(format!("CAST({json_sql} AS BIGINT)"), class),
        StorageClass::Real => Emitted::of(format!("CAST({json_sql} AS DOUBLE)"), class),
        _ if subtype && containers == present.len() => json_emitted(text_sql, true, None),
        _ => Emitted::of(text_sql, StorageClass::Text),
    };
    Ok(match values {
        Some(values) => emitted.with_values(values),
        None => emitted,
    })
}

/// A constant value's SQL value, as SQLite's `jsonReturnFromBlob` gives it, an object or array with the JSON subtype when `subtype`.
fn folded_value(node: Option<&Node>, subtype: bool) -> Option<Emitted> {
    match node {
        Some(node) if subtype && container(node) => minified(node).map(json_known),
        node => sql_literal(node).map(literal_emitted),
    }
}

/// `sql` in parentheses unless it is one token or call, so an operator after it reads all of it.
fn operand(sql: &str) -> String {
    match sql.contains(' ') {
        true => format!("({sql})"),
        false => sql.to_owned(),
    }
}

/// `sql`, or `null` where it is NULL.
fn or_null(sql: String, nullable: bool) -> String {
    match nullable {
        true => format!("coalesce({sql}, 'null')"),
        false => sql,
    }
}

/// How JSON functions write one SQL value into JSON, as SQLite's `jsonAppendSqlValue` does: NULL as `null`, an integer's digits, a real as SQLite prints it, text as a JSON string unless it has the JSON subtype, which goes in as it is; a blob is refused, as SQLite raises for it.
fn json_value(name: &str, value: &Emitted) -> Result<JsonValue, Refusal> {
    let maybe_null = nullable(value);
    if value.class == StorageClass::Null {
        return Ok(JsonValue {
            text: Piece::Known("null".to_owned()),
            json: Some(text_sql("null")),
            plain: true,
            real: None,
        });
    }
    if value.boolean {
        let integer = format!("CAST({} AS BIGINT)", value.sql);
        return Ok(JsonValue {
            text: Piece::Sql(or_null(format!("CAST({integer} AS VARCHAR)"), true)),
            json: Some(or_null(format!("to_json({integer})"), true)),
            plain: true,
            real: None,
        });
    }
    match value.class {
        StorageClass::Integer | StorageClass::Real => {
            let text = text_value(value, name)?;
            let exponent = value.known().is_none_or(|known| {
                known.into_iter().any(|value| match value {
                    Literal::Real(real) => real_text(*real).is_none_or(|text| text.contains('e')),
                    _ => false,
                })
            }) && value.class == StorageClass::Real;
            let source = match text.sql.contains("+ 0.0") {
                true => format!("{} + 0.0", value.sql),
                false => value.sql.clone(),
            };
            let real = (value.class == StorageClass::Real).then(|| source.clone());
            if let Some(literal) = single(value) {
                let written = match (literal, single(&text)) {
                    (Literal::Integer(integer), _) => integer.to_string(),
                    (_, Some(Literal::Text(written))) => written.clone(),
                    _ => return Err(outside(name, "no rule writes this number as JSON")),
                };
                return Ok(JsonValue {
                    json: (!exponent).then(|| text_sql(&written)),
                    text: Piece::Known(written),
                    plain: !exponent,
                    real,
                });
            }
            Ok(JsonValue {
                text: Piece::Sql(or_null(text.sql, maybe_null)),
                json: (!exponent).then(|| or_null(format!("to_json({source})"), maybe_null)),
                plain: !exponent,
                real,
            })
        }
        StorageClass::Text => match &value.json {
            Some(json) => {
                let known = match json.texts.as_deref() {
                    Some([text]) => Some(text.clone().unwrap_or_else(|| "null".to_owned())),
                    _ => None,
                };
                let maybe_null = json
                    .texts
                    .as_ref()
                    .is_none_or(|texts| texts.iter().any(Option::is_none));
                Ok(match known {
                    Some(text) => JsonValue {
                        json: json.plain.then(|| text_sql(&text)),
                        text: Piece::Known(text),
                        plain: json.plain,
                        real: None,
                    },
                    None => {
                        let sql = or_null(value.sql.clone(), maybe_null);
                        JsonValue {
                            json: json.plain.then(|| sql.clone()),
                            text: Piece::Sql(sql),
                            plain: json.plain,
                            real: None,
                        }
                    }
                })
            }
            None => {
                let texts = known_texts(value).ok_or_else(|| {
                    outside(
                        name,
                        "no rule shows text it does not know holds no JSON subtype and only characters both engines escape alike",
                    )
                })?;
                let strings: Option<Vec<Option<String>>> = texts
                    .iter()
                    .map(|text| match text {
                        None => Some(None),
                        Some(text) => json_string(text).map(Some),
                    })
                    .collect();
                let strings = strings.ok_or_else(|| {
                    outside(
                        name,
                        "no rule writes NUL or a control character SQLite and DuckDB escape with differently cased letters",
                    )
                })?;
                Ok(match (value.constant, strings.as_slice()) {
                    (true, [Some(string)]) => JsonValue {
                        json: Some(text_sql(string)),
                        text: Piece::Known(string.clone()),
                        plain: true,
                        real: None,
                    },
                    _ => {
                        let sql = or_null(format!("to_json({})", value.sql), maybe_null);
                        JsonValue {
                            json: Some(sql.clone()),
                            text: Piece::Sql(sql),
                            plain: true,
                            real: None,
                        }
                    }
                })
            }
        },
        _ => Err(outside(
            name,
            "a blob, which SQLite raises for: JSON cannot hold BLOB values",
        )),
    }
}

/// A label of `json_object` or `json_group_object`: text written as a JSON string, as SQLite writes it whatever its subtype; a NULL label raises as SQLite raises, unless `nulls` allows it, as `json_group_object` leaves its row out.
fn json_label(
    name: &str,
    label: &Emitted,
    nulls: bool,
    log: &ProvenanceLog,
) -> Result<Piece, Refusal> {
    let texts = match (&label.json, label.class) {
        (None, StorageClass::Text) if !label.boolean => known_texts(label),
        (None, StorageClass::Null) => Some(vec![None]),
        _ => None,
    }
    .ok_or_else(|| {
        outside(
            name,
            "no rule converts a label other than text whose every value conversion knows",
        )
    })?;
    let null_label = !nulls && texts.iter().any(Option::is_none);
    if texts
        .iter()
        .flatten()
        .any(|text| json_string(text).is_none())
    {
        return Err(outside(
            name,
            "no rule writes a label holding NUL or a control character SQLite and DuckDB escape with differently cased letters",
        ));
    }
    let raised = format!("error('{ARGUMENT_REJECTED}: {JSON_LABEL_ERROR}')");
    if null_label && !(label.constant && matches!(texts.as_slice(), [Some(_)])) {
        drop(log.rule(JSON_ARGUMENT_RULE));
    }
    Ok(match (label.constant, texts.as_slice(), null_label) {
        (true, [Some(text)], _) => Piece::Known(json_string(text).unwrap_or_default()),
        (_, [None], true) => Piece::Sql(format!("CAST({raised} AS VARCHAR)")),
        (_, _, true) => Piece::Sql(format!("coalesce(to_json({}), {raised})", label.sql)),
        _ => Piece::Sql(format!("to_json({})", label.sql)),
    })
}

/// The pieces as one DuckDB VARCHAR, known pieces joined, and its text when every piece is known.
fn concatenated(pieces: Vec<Piece>) -> (String, Option<String>) {
    let mut parts: Vec<Piece> = Vec::new();
    for piece in pieces {
        match (parts.last_mut(), piece) {
            (Some(Piece::Known(last)), Piece::Known(next)) => last.push_str(&next),
            (_, piece) => parts.push(piece),
        }
    }
    if let [Piece::Known(text)] = parts.as_slice() {
        return (text_sql(text), Some(text.clone()));
    }
    let sql: Vec<String> = parts
        .iter()
        .map(|part| match part {
            Piece::Known(text) => text_sql(text),
            Piece::Sql(sql) => sql.clone(),
        })
        .collect();
    match sql.as_slice() {
        [one] => (one.clone(), None),
        _ => (format!("({})", sql.join(" || ")), None),
    }
}

/// Built JSON text as an expression, a constant when every piece is known.
fn built(pieces: Vec<Piece>, plain: bool) -> Emitted {
    match concatenated(pieces) {
        (_, Some(text)) => json_emitted(text_sql(&text), plain, Some(vec![Some(text)])),
        (sql, None) => json_emitted(sql, plain, None),
    }
}

/// The text one JSON value adds to what a JSON aggregate builds, never NULL, and whether it is plain.
pub(crate) fn json_element(name: &str, value: &Emitted) -> Result<(String, bool), Refusal> {
    let value = json_value(name, value)?;
    let (sql, _) = concatenated(vec![value.text]);
    Ok((sql, value.plain))
}

/// The text a label and value add to what `json_group_object` builds, NULL where the label is, and whether it is plain.
pub(crate) fn json_member(
    name: &str,
    label: &Emitted,
    value: &Emitted,
    log: &ProvenanceLog,
) -> Result<(String, bool), Refusal> {
    let label = json_label(name, label, true, log)?;
    let value = json_value(name, value)?;
    let (sql, _) = concatenated(vec![label, Piece::Known(":".to_owned()), value.text]);
    Ok((sql, value.plain))
}

/// JSON built by an aggregate: `sql` with the subtype, plain when `plain`.
pub(crate) fn json_aggregate(sql: String, plain: bool) -> Emitted {
    json_emitted(sql, plain, None)
}

/// The arguments of a call taking `counts` arguments.
fn arity<'a>(name: &str, args: &'a [Emitted], counts: &[usize]) -> Result<&'a [Emitted], Refusal> {
    match counts.contains(&args.len()) {
        true => Ok(args),
        false => Err(refused_function(
            name,
            format!("no rule converts {name} with {} arguments", args.len()),
        )),
    }
}

/// `json_call`: a JSON function call; `json_pretty`'s text, alone of them, has no JSON subtype.
pub(crate) fn json_call(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(JSON_RULE);
    match name {
        "json" => json(name, &arity(name, args, &[1])?[0]),
        "json_array" => {
            let mut pieces = vec![Piece::Known("[".to_owned())];
            let mut plain = true;
            for (index, arg) in args.iter().enumerate() {
                if index > 0 {
                    pieces.push(Piece::Known(",".to_owned()));
                }
                let value = json_value(name, arg)?;
                plain &= value.plain;
                pieces.push(value.text);
            }
            pieces.push(Piece::Known("]".to_owned()));
            Ok(built(pieces, plain))
        }
        "json_object" => object(name, args, site.log),
        "json_array_insert" => array_insert(name, args, site.log),
        "json_quote" => {
            let value = json_value(name, &arity(name, args, &[1])?[0])?;
            Ok(built(vec![value.text], value.plain))
        }
        "json_extract" => extract(name, args),
        "json_type" => json_type(name, arity(name, args, &[1, 2])?),
        "json_array_length" => array_length(name, arity(name, args, &[1, 2])?),
        "json_valid" => valid(name, &arity(name, args, &[1])?[0]),
        "json_error_position" => error_position(name, &arity(name, args, &[1])?[0]),
        "json_pretty" => {
            let document = &arity(name, args, &[1])?[0];
            match documents(name, document)? {
                Documents::Known(documents) if documents.iter().all(Option::is_none) => {
                    Ok(literal_emitted(None))
                }
                _ => Ok(Emitted::of(
                    format!("json_pretty({})", document.sql),
                    StorageClass::Text,
                )),
            }
        }
        "json_remove" => remove(name, args),
        "json_set" | "json_insert" | "json_replace" => edit(name, args),
        "json_patch" => patch(name, arity(name, args, &[2])?),
        _ => Err(refused_function(
            name,
            "no rule converts this function: DuckDB has none like it".to_owned(),
        )),
    }
}

/// `json(x)`: the document minified.
fn json(name: &str, document: &Emitted) -> Result<Emitted, Refusal> {
    match documents(name, document)? {
        Documents::Known(documents) => match documents.as_slice() {
            [None] => Ok(literal_emitted(None)),
            [Some(node)] if document.constant || document.json.is_some() => minified(node)
                .map(json_known)
                .ok_or_else(|| outside(name, "no rule writes this document")),
            _ => Ok(json_emitted(format!("json({})", document.sql), true, None)),
        },
        Documents::Unknown => Ok(json_emitted(format!("json({})", document.sql), true, None)),
    }
}

/// `json_object(label, value, ...)`: each label a JSON string, each value as JSON functions write it.
fn object(name: &str, args: &[Emitted], log: &ProvenanceLog) -> Result<Emitted, Refusal> {
    if !args.len().is_multiple_of(2) {
        return Err(outside(
            name,
            "an odd number of arguments, which SQLite raises for",
        ));
    }
    let mut pieces = vec![Piece::Known("{".to_owned())];
    let mut plain = true;
    let mut labels: Vec<String> = Vec::new();
    for (index, pair) in args.chunks(2).enumerate() {
        if index > 0 {
            pieces.push(Piece::Known(",".to_owned()));
        }
        let label = json_label(name, &pair[0], false, log)?;
        plain &= match &label {
            Piece::Known(text) => !labels.contains(text),
            Piece::Sql(_) => args.len() == JSON_PAIR,
        };
        if let Piece::Known(text) = &label {
            labels.push(text.clone());
        }
        let value = json_value(name, &pair[1])?;
        plain &= value.plain;
        pieces.extend([label, Piece::Known(":".to_owned()), value.text]);
    }
    pieces.push(Piece::Known("}".to_owned()));
    Ok(built(pieces, plain))
}

/// What `json_array_insert` does in one row, as SQLite decides it from the document and the path.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Insertion {
    /// The document is NULL: NULL.
    NullDocument,
    /// The path is NULL, or a member of an array: the document minified.
    Ignored,
    /// The path is a member of an object, which SQLite raises for.
    Raised,
    /// The path is a top-level index past the array's end, or the document is no array: the document minified.
    PastEnd,
    /// The value goes in before the top-level element at this index, or after the last.
    Inserted,
}

/// Row `row`'s document, and what `json_array_insert` does with it at its path.
fn row_insertion<'a>(
    known: &'a [Option<Node>],
    steps: &[Option<Vec<Step>>],
    row: usize,
) -> Option<(Option<&'a Node>, Insertion)> {
    let node = nth(known, row).as_ref();
    let kind = insertion(node, nth(steps, row).as_deref())?;
    Some((node, kind))
}

/// What `json_array_insert` does with `document` at `steps`, or `None` where no rule says: the root, or a path of more than one step.
fn insertion(document: Option<&Node>, steps: Option<&[Step]>) -> Option<Insertion> {
    let Some(document) = document else {
        return Some(Insertion::NullDocument);
    };
    let Some(steps) = steps else {
        return Some(Insertion::Ignored);
    };
    match (document, steps) {
        (Node::Object(_), [Step::Key(_)]) => Some(Insertion::Raised),
        (_, [Step::Key(_)]) => Some(Insertion::Ignored),
        (Node::Array(items), [Step::Index(index)]) if *index <= items.len() => {
            Some(Insertion::Inserted)
        }
        (_, [Step::Index(_)]) => Some(Insertion::PastEnd),
        _ => None,
    }
}

/// The minified result of inserting the JSON text `value` into the constant `node` at its one path, `None` where it raises or cannot be written.
fn folded_insertion(
    node: &Node,
    kind: Insertion,
    (steps, value): (&[Option<Vec<Step>>], &str),
) -> Option<String> {
    match (kind, node, steps) {
        (Insertion::Inserted, Node::Array(items), [Some(path)]) => {
            let [Step::Index(index)] = path.as_slice() else {
                return None;
            };
            let mut texts: Vec<String> = items.iter().map(minified).collect::<Option<_>>()?;
            texts.insert(*index, value.to_owned());
            Some(format!("[{}]", texts.join(",")))
        }
        (Insertion::Ignored | Insertion::PastEnd, _, _) => minified(node),
        _ => None,
    }
}

/// `json_array_insert(json, path, value)`: the value inserted before the top-level element the path names, or after the last; a member of an object raises, as SQLite raises; a member of an array, a NULL path or an index past the end leaves the document minified.
fn array_insert(name: &str, args: &[Emitted], log: &ProvenanceLog) -> Result<Emitted, Refusal> {
    let [document, path, value] = arity(name, args, &[ARRAY_INSERT_ARGUMENTS])? else {
        return Err(outside(
            name,
            "no rule converts more than one path and value",
        ));
    };
    let Documents::Known(known) = documents(name, document)? else {
        return Err(outside(
            name,
            "no rule reads documents conversion does not know",
        ));
    };
    if known.iter().all(Option::is_none) {
        return Ok(literal_emitted(None));
    }
    let steps = paths(name, path)?;
    let rows = row_count(&[known.len(), steps.len()])
        .ok_or_else(|| outside(name, "no rule pairs the documents with the paths"))?;
    let rows: Vec<(Option<&Node>, Insertion)> = (0..rows)
        .map(|row| row_insertion(&known, &steps, row))
        .collect::<Option<_>>()
        .ok_or_else(|| outside(name, "no rule inserts at the root or below the top level"))?;
    let inserted = json_value(name, value)?;
    if let ([(Some(node), kind)], true, true, Piece::Known(text)) = (
        rows.as_slice(),
        document.constant || document.json.is_some(),
        path.constant,
        &inserted.text,
    ) && let Some(folded) = folded_insertion(node, *kind, (steps.as_slice(), text))
    {
        return Ok(json_known(folded));
    }
    let has = |kind: Insertion| rows.iter().any(|(_, row)| *row == kind);
    let (d, p) = (&document.sql, &path.sql);
    let unchanged = format!("json({d})");
    let member = format!("NOT ends_with({p}, ']')");
    let mut whens: Vec<String> = Vec::new();
    if has(Insertion::Raised) {
        let mut condition: Vec<String> = Vec::new();
        if rows
            .iter()
            .any(|(node, _)| node.is_some_and(|node| !matches!(node, Node::Object(_))))
        {
            condition.push(format!("json_type({d}) = 'OBJECT'"));
        } else if has(Insertion::NullDocument) {
            condition.push(format!("{d} IS NOT NULL"));
        }
        if rows
            .iter()
            .any(|(node, kind)| matches!(node, Some(Node::Object(_))) && *kind != Insertion::Raised)
        {
            condition.push(member.clone());
        }
        let raised = format!("error('{ARGUMENT_REJECTED}: {ARRAY_ELEMENT_ERROR}')");
        drop(log.rule(JSON_ARGUMENT_RULE));
        match condition.is_empty() {
            true => {
                return Ok(json_emitted(
                    format!("CAST({raised} AS VARCHAR)"),
                    true,
                    None,
                ));
            }
            false => whens.push(format!("WHEN {} THEN {raised}", condition.join(" AND "))),
        }
    }
    let indexed = has(Insertion::Inserted) || has(Insertion::PastEnd);
    if has(Insertion::Ignored) && indexed {
        whens.push(format!("WHEN {p} IS NULL OR {member} THEN {unchanged}"));
    }
    let list = format!("CAST(CAST({d} AS JSON[]) AS VARCHAR[])");
    let (index, next) = match (path.constant, steps.as_slice()) {
        (true, [Some(steps)]) => match steps.as_slice() {
            [Step::Index(index)] => (index.to_string(), (index + 1).to_string()),
            _ => (String::new(), String::new()),
        },
        _ => {
            let index = format!("CAST(regexp_extract({p}, '[0-9]+') AS BIGINT)");
            (index.clone(), format!("{index} + 1"))
        }
    };
    if has(Insertion::PastEnd) {
        let past = format!("{index} > len({list})");
        let arrays_alone = rows
            .iter()
            .all(|(node, _)| node.is_none_or(|node| matches!(node, Node::Array(_))));
        whens.push(match arrays_alone {
            true => format!("WHEN {past} THEN {unchanged}"),
            false => format!("WHEN json_type({d}) <> 'ARRAY' OR {past} THEN {unchanged}"),
        });
    }
    let otherwise = match has(Insertion::Inserted) {
        true => {
            let (element, _) = concatenated(vec![inserted.text]);
            format!(
                "('[' || array_to_string({list}[1:{index}] || [{element}] || {list}[{next}:], ',') || ']')"
            )
        }
        false => unchanged,
    };
    let sql = match whens.is_empty() {
        true => otherwise,
        false => format!("CASE {} ELSE {otherwise} END", whens.join(" ")),
    };
    Ok(json_emitted(sql, inserted.plain, None))
}

/// `json_extract(json, path, ...)`: one path's SQL value, or several paths' values as a JSON array.
fn extract(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let [document, path_args @ ..] = args else {
        return Err(refused_function(
            name,
            "no rule converts json_extract without arguments".to_owned(),
        ));
    };
    let documents = documents(name, document)?;
    if let Documents::Known(known) = &documents
        && known.iter().all(Option::is_none)
    {
        return Ok(literal_emitted(None));
    }
    match path_args {
        [] => Err(refused_function(
            name,
            "no rule converts json_extract without a path".to_owned(),
        )),
        [path] => {
            let steps = paths(name, path)?;
            read_at(
                name,
                (document, &documents),
                (path, &steps),
                (
                    format!("json_extract({}, {})", document.sql, path.sql),
                    format!("json_extract_string({}, {})", document.sql, path.sql),
                ),
            )
        }
        several => {
            if let (Documents::Known(known), true) =
                (&documents, document.constant || document.json.is_some())
                && let [Some(node)] = known.as_slice()
            {
                let steps: Vec<Paths> = several
                    .iter()
                    .map(|path| paths(name, path))
                    .collect::<Result<_, _>>()?;
                let folded: Option<Vec<String>> = several
                    .iter()
                    .zip(&steps)
                    .map(|(path, steps)| match (path.constant, steps.as_slice()) {
                        (true, [Some(steps)]) => {
                            lookup(node, steps).map_or(Some("null".to_owned()), minified)
                        }
                        _ => None,
                    })
                    .collect();
                if let Some(folded) = folded {
                    return Ok(json_known(format!("[{}]", folded.join(","))));
                }
            }
            let mut pieces = vec![Piece::Known("[".to_owned())];
            for (index, path) in several.iter().enumerate() {
                if paths(name, path)?.iter().any(Option::is_none) {
                    return Err(outside(name, "no rule converts a NULL among several paths"));
                }
                if index > 0 {
                    pieces.push(Piece::Known(",".to_owned()));
                }
                pieces.push(Piece::Sql(format!(
                    "coalesce(CAST(json_extract({}, {}) AS VARCHAR), 'null')",
                    document.sql, path.sql
                )));
            }
            pieces.push(Piece::Known("]".to_owned()));
            let (sql, _) = concatenated(pieces);
            let sql = match nullable_document(&documents) {
                true => format!("CASE WHEN {} IS NOT NULL THEN {sql} END", document.sql),
                false => sql,
            };
            Ok(json_emitted(sql, true, None))
        }
    }
}

/// Whether a document may be NULL.
fn nullable_document(documents: &Documents) -> bool {
    match documents {
        Documents::Known(known) => known.iter().any(Option::is_none),
        Documents::Unknown => true,
    }
}

/// The SQL value at one path of each document, as `json_extract` gives it, or `->>` without the subtype: `reads` is DuckDB's JSON there and its text.
fn read_at(
    name: &str,
    (document, documents): (&Emitted, &Documents),
    (path, steps): (&Emitted, &[Option<Vec<Step>>]),
    reads: (String, String),
) -> Result<Emitted, Refusal> {
    let subtype = name != JSON_DOUBLE_ARROW_KIND;
    let Documents::Known(known) = documents else {
        return Err(outside(
            name,
            "no rule shows the storage class of values in JSON conversion does not know",
        ));
    };
    let nodes = found(known, steps)
        .ok_or_else(|| outside(name, "no rule pairs the documents with the paths"))?;
    if let (true, true, [node]) = (
        document.constant || document.json.is_some(),
        path.constant,
        nodes.as_slice(),
    ) && let Some(folded) = folded_value(*node, subtype)
    {
        return Ok(folded);
    }
    sql_values(name, &nodes, reads, subtype)
}

/// `json -> path` and `json ->> path`: the value's JSON text, or its SQL value as `json_extract` gives it.
pub(crate) fn arrow(
    kind: &str,
    document: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(JSON_RULE);
    let documents = documents(kind, document)?;
    let (path, steps) = arrow_path(kind, right)?;
    if let Documents::Known(known) = &documents
        && known.iter().all(Option::is_none)
    {
        return Ok(literal_emitted(None));
    }
    let json_sql = format!("{} -> {}", operand(&document.sql), path.sql);
    match kind {
        JSON_DOUBLE_ARROW_KIND => read_at(
            kind,
            (document, &documents),
            (&path, &steps),
            (
                json_sql,
                format!("{} ->> {}", operand(&document.sql), path.sql),
            ),
        ),
        _ => {
            if let (Documents::Known(known), true) = (&documents, path.constant)
                && (document.constant || document.json.is_some())
                && let Some(nodes) = found(known, &steps)
                && let [node] = nodes.as_slice()
            {
                return Ok(match node {
                    None => literal_emitted(None),
                    Some(node) => minified(node)
                        .map(json_known)
                        .ok_or_else(|| outside(kind, "no rule writes this value"))?,
                });
            }
            Ok(json_emitted(json_sql, true, None))
        }
    }
}

/// The path the right operand of `->` or `->>` names: a path as written, an identifier label as the member it names, a non-negative integer as the array element.
fn arrow_path(kind: &str, right: &Emitted) -> Result<(Emitted, Paths), Refusal> {
    let written = match single(right) {
        Some(Literal::Integer(index)) if *index >= 0 => Some(format!("$[{index}]")),
        Some(Literal::Text(label)) if !label.starts_with('$') => {
            let path = format!("$.{label}");
            match path_steps(&path).as_deref() {
                Some([Step::Key(key)]) if key == label => Some(path),
                _ => {
                    return Err(outside(
                        kind,
                        "no rule converts a label other than an identifier",
                    ));
                }
            }
        }
        _ => None,
    };
    let path = match written {
        Some(path) => literal_emitted(Some(Literal::Text(path))),
        None => right.clone(),
    };
    let steps = paths(kind, &path)?;
    Ok((path, steps))
}

/// DuckDB's `json_type` names of the values found.
fn found_types(nodes: &[Option<&Node>]) -> Vec<&'static str> {
    nodes.iter().flatten().copied().map(duckdb_type).collect()
}

/// DuckDB's `json_type` name of a value.
fn duckdb_type(node: &Node) -> &'static str {
    match node {
        Node::Null => "NULL",
        Node::Boolean(_) => "BOOLEAN",
        Node::Integer(_) => "BIGINT",
        Node::Real(_) => "DOUBLE",
        Node::Text(_) => "VARCHAR",
        Node::Array(_) => "ARRAY",
        Node::Object(_) => "OBJECT",
    }
}

/// SQLite's `json_type` name of a value.
fn sqlite_type(node: &Node) -> &'static str {
    match node {
        Node::Null => "null",
        Node::Boolean(true) => "true",
        Node::Boolean(false) => "false",
        Node::Integer(_) => "integer",
        Node::Real(_) => "real",
        Node::Text(_) => "text",
        Node::Array(_) => "array",
        Node::Object(_) => "object",
    }
}

/// SQLite's type name from DuckDB's `type_sql`, a boolean's from its text `boolean_sql`, with arms only for the DuckDB types `found` holds; every type when `found` is `None`.
fn type_name_sql(type_sql: &str, boolean_sql: &str, found: Option<&[&str]>) -> String {
    let lowered = format!("lower({type_sql})");
    let holds = |name: &str| {
        found.is_none_or(|found| {
            found.contains(&name)
                || (name.ends_with("BIGINT") && found.iter().any(|found| found.ends_with("BIGINT")))
        })
    };
    let mut arms: Vec<String> = JSON_TYPE_NAMES
        .iter()
        .filter(|(duckdb, _)| holds(duckdb))
        .map(|(duckdb, sqlite)| format!("WHEN '{duckdb}' THEN '{sqlite}'"))
        .collect();
    if holds("BOOLEAN") {
        arms.push(format!("WHEN 'BOOLEAN' THEN {boolean_sql}"));
    }
    if arms.is_empty() {
        return lowered;
    }
    let otherwise = match JSON_LOWER_TYPES.iter().any(|name| holds(name)) {
        true => format!(" ELSE {lowered}"),
        false => String::new(),
    };
    format!("CASE {type_sql} {}{otherwise} END", arms.join(" "))
}

/// `json_type(json[, path])`: SQLite's name of the value's type.
fn json_type(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let document = &args[0];
    let documents = documents(name, document)?;
    let (steps, path_sql) = match args.get(1) {
        Some(path) => (paths(name, path)?, Some(path)),
        None => (vec![Some(Vec::new())], None),
    };
    let (type_sql, boolean_sql) = match path_sql {
        Some(path) => (
            format!("json_type({}, {})", document.sql, path.sql),
            format!("json_extract_string({}, {})", document.sql, path.sql),
        ),
        None => (
            format!("json_type({})", document.sql),
            format!("json_extract_string({}, '$')", document.sql),
        ),
    };
    let nodes = match &documents {
        Documents::Known(known) => Some(
            found(known, &steps)
                .ok_or_else(|| outside(name, "no rule pairs the documents with the paths"))?,
        ),
        Documents::Unknown => None,
    };
    if let Some(nodes) = &nodes {
        let constant = (document.constant || document.json.is_some())
            && path_sql.is_none_or(|path| path.constant);
        if let (true, [node]) = (constant, nodes.as_slice()) {
            return Ok(literal_emitted(
                node.map(|node| Literal::Text(sqlite_type(node).to_owned())),
            ));
        }
        if nodes.iter().all(Option::is_none) {
            return Ok(literal_emitted(None));
        }
    }
    let names: Option<Vec<&str>> = nodes.as_deref().map(found_types);
    Ok(Emitted::of(
        type_name_sql(&type_sql, &boolean_sql, names.as_deref()),
        StorageClass::Text,
    ))
}

/// `json_array_length(json[, path])`: an array's length, 0 for any other value, NULL where the path finds nothing.
fn array_length(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let document = &args[0];
    let documents = documents(name, document)?;
    let steps = match args.get(1) {
        Some(path) => paths(name, path)?,
        None => vec![Some(Vec::new())],
    };
    if let Documents::Known(known) = &documents {
        let nodes = found(known, &steps)
            .ok_or_else(|| outside(name, "no rule pairs the documents with the paths"))?;
        let constant = (document.constant || document.json.is_some())
            && args.get(1).is_none_or(|path| path.constant);
        if let (true, [node]) = (constant, nodes.as_slice()) {
            return Ok(literal_emitted(node.map(|node| {
                Literal::Integer(match node {
                    Node::Array(items) => items.len() as i64,
                    _ => 0,
                })
            })));
        }
    }
    let call = match args.get(1) {
        Some(path) => format!("json_array_length({}, {})", document.sql, path.sql),
        None => format!("json_array_length({})", document.sql),
    };
    Ok(Emitted::of(
        format!("CAST({call} AS BIGINT)"),
        StorageClass::Integer,
    ))
}

/// Whether DuckDB's `json_valid` gives each known text the answer SQLite's strict `json_valid` gives, and which: `None` where no rule shows they agree.
fn validity(arg: &Emitted) -> Option<Vec<Option<bool>>> {
    if arg.json.is_some() {
        return Some(vec![Some(true)]);
    }
    if arg.class == StorageClass::Null {
        return Some(vec![None]);
    }
    known_texts(arg)?
        .into_iter()
        .map(|text| match text {
            None => Some(None),
            Some(text) => {
                let strict = read(text, false);
                let lenient = read(text, true);
                let agreed = !strict.uncertain
                    && !lenient.uncertain
                    && strict.node.is_some() == lenient.node.is_some();
                agreed.then_some(Some(strict.node.is_some()))
            }
        })
        .collect()
}

/// `json_valid(x)`: 1 for strict JSON text, else 0, as a DuckDB boolean.
fn valid(name: &str, arg: &Emitted) -> Result<Emitted, Refusal> {
    let answers = validity(arg).ok_or_else(|| {
        outside(
            name,
            "no rule shows both engines find each text valid or invalid alike: DuckDB also accepts trailing commas, NaN and infinities",
        )
    })?;
    if let (true, [answer]) = (
        arg.constant || arg.class == StorageClass::Null,
        answers.as_slice(),
    ) {
        return Ok(literal_emitted(
            answer.map(|valid| Literal::Integer(i64::from(valid))),
        ));
    }
    Ok(Emitted {
        boolean: true,
        ..Emitted::of(format!("json_valid({})", arg.sql), StorageClass::Integer)
    })
}

/// `json_error_position(x)`: 0 for valid JSON, NULL for NULL; text that is not strict JSON is refused, as SQLite counts characters to the first error and also accepts JSON5.
fn error_position(name: &str, arg: &Emitted) -> Result<Emitted, Refusal> {
    let answers = validity(arg)
        .filter(|answers| !answers.contains(&Some(false)))
        .ok_or_else(|| {
            outside(
                name,
                "no rule shows each text is strict JSON, of which SQLite's position is 0",
            )
        })?;
    if let (true, [answer]) = (
        arg.constant || arg.class == StorageClass::Null,
        answers.as_slice(),
    ) {
        return Ok(literal_emitted(answer.map(|_| Literal::Integer(0))));
    }
    Ok(Emitted {
        narrow: true,
        ..Emitted::of(
            format!("CASE WHEN json_valid({}) THEN 0 END", arg.sql),
            StorageClass::Integer,
        )
        .bounded(0)
    })
}

/// `json_remove(json, path, ...)`: the document without each path's value in turn.
fn remove(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let [document, removed @ ..] = args else {
        return Err(refused_function(
            name,
            "no rule converts json_remove without arguments".to_owned(),
        ));
    };
    if removed.is_empty() {
        return Err(refused_function(
            name,
            "no rule converts json_remove without a path".to_owned(),
        ));
    }
    if let Documents::Known(known) = documents(name, document)?
        && known.iter().all(Option::is_none)
    {
        return Ok(literal_emitted(None));
    }
    let mut sql = document.sql.clone();
    for path in removed {
        paths(name, path)?;
        sql = format!("json_remove({sql}, {})", path.sql);
    }
    Ok(json_emitted(sql, true, None))
}

/// `json_set`, `json_insert` and `json_replace(json, path, value, ...)`: each value set at its path in turn, as DuckDB's functions of those names set it.
fn edit(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let [document, edits @ ..] = args else {
        return Err(refused_function(
            name,
            format!("no rule converts {name} without arguments"),
        ));
    };
    if edits.is_empty() || !edits.len().is_multiple_of(2) {
        return Err(outside(
            name,
            "no rule converts it without a value for each path",
        ));
    }
    let documents = documents(name, document)?;
    if let Documents::Known(known) = &documents
        && known.iter().all(Option::is_none)
    {
        return Ok(literal_emitted(None));
    }
    let mut sql = document.sql.clone();
    for pair in edits.chunks(2) {
        let steps = paths(name, &pair[0])?;
        if steps.iter().any(Option::is_none) {
            return Err(outside(
                name,
                "a NULL path, where SQLite leaves the document as it is and DuckDB returns NULL",
            ));
        }
        let value = json_value(name, &pair[1])?;
        sql = match (value.json.filter(|_| value.plain), value.real) {
            (Some(json), _) => format!("{name}({sql}, {}, {json})", pair[0].sql),
            (None, Some(real))
                if edits.len() == JSON_PAIR && exponent_alone(&documents, &pair[0], &pair[1]) =>
            {
                let json = or_null(format!("to_json({real})"), nullable(&pair[1]));
                let (written, _) = concatenated(vec![value.text]);
                format!(
                    "replace({name}({sql}, {}, {json}), CAST({json} AS VARCHAR), {written})",
                    pair[0].sql
                )
            }
            _ => {
                return Err(outside(
                    name,
                    "no rule shows DuckDB writes the value back as SQLite writes it",
                ));
            }
        };
    }
    Ok(json_emitted(sql, true, None))
}

/// Whether DuckDB's JSON text of each real `value` written with an exponent has one too, and nothing else in the edited document can match it: the documents known, and neither they nor the path holding a digit before an `e`, as a number with an exponent or text like it would.
fn exponent_alone(documents: &Documents, path: &Emitted, value: &Emitted) -> bool {
    let Documents::Known(known) = documents else {
        return false;
    };
    let reals = value.known().is_some_and(|known| {
        known.into_iter().all(|value| match value {
            Literal::Real(real) => {
                real_text(*real).is_some_and(|text| !text.contains('e'))
                    || !(JSON_FIXED_REALS.0..JSON_FIXED_REALS.1).contains(&real.abs())
            }
            _ => false,
        })
    });
    let texts: Option<Vec<String>> = known
        .iter()
        .flatten()
        .map(minified)
        .chain(
            known_texts(path)
                .into_iter()
                .flatten()
                .flatten()
                .map(|text| Some(text.to_owned())),
        )
        .collect();
    let exponent_free = |text: &String| {
        !text
            .as_bytes()
            .windows(2)
            .any(|pair| pair[0].is_ascii_digit() && matches!(pair[1], b'e' | b'E'))
    };
    reals && texts.is_some_and(|texts| texts.iter().all(exponent_free))
}

/// `patch` merged into `target` by RFC 7396 as SQLite's `jsonMergePatch` merges it: in place, a member it replaces keeping its position, a member it adds at the end with the nulls inside it dropped.
fn sqlite_merged(target: Option<&Node>, patch: &Node) -> Node {
    let Node::Object(patches) = patch else {
        return patch.clone();
    };
    let mut members = match target {
        Some(Node::Object(members)) => members.clone(),
        _ => Vec::new(),
    };
    for (key, value) in patches {
        let at = members.iter().position(|(name, _)| name == key);
        match (at, value) {
            (Some(at), Node::Null) => {
                members.remove(at);
            }
            (Some(at), value) => members[at].1 = sqlite_merged(Some(&members[at].1), value),
            (None, Node::Null) => {}
            (None, value) => members.push((key.clone(), sqlite_merged(None, value))),
        }
    }
    Node::Object(members)
}

/// `patch` merged into `target` as DuckDB's `json_merge_patch` merges it: the patch itself unless both are objects, else by yyjson's `yyjson_mut_merge_patch`, which keeps the members the patch leaves alone and then adds each member it sets, in the patch's order, a member added with the nulls inside an object dropped.
fn duckdb_merged(target: &Node, patch: &Node) -> Node {
    match (target, patch) {
        (Node::Object(_), Node::Object(_)) => yyjson_merged(Some(target), patch),
        _ => patch.clone(),
    }
}

/// yyjson's `yyjson_mut_merge_patch` of `patch` into `target`.
fn yyjson_merged(target: Option<&Node>, patch: &Node) -> Node {
    let Node::Object(patches) = patch else {
        return patch.clone();
    };
    let targets: &[(String, Node)] = match target {
        Some(Node::Object(members)) => members,
        _ => &[],
    };
    let mut members: Vec<(String, Node)> = targets
        .iter()
        .filter(|(key, _)| member(patches, key).is_none())
        .cloned()
        .collect();
    for (key, value) in patches {
        if *value != Node::Null {
            let existing = member(targets, key);
            members.push((key.clone(), yyjson_merged(existing, value)));
        }
    }
    Node::Object(members)
}

/// `json_patch(target, patch)`: DuckDB's `json_merge_patch`, where both merge each row's documents alike; NULL where the target is NULL, where DuckDB returns the patch.
fn patch(name: &str, args: &[Emitted]) -> Result<Emitted, Refusal> {
    let (target, patch) = (&args[0], &args[1]);
    let (Documents::Known(targets), Documents::Known(patches)) =
        (documents(name, target)?, documents(name, patch)?)
    else {
        return Err(outside(
            name,
            "no rule shows documents conversion does not know merge alike",
        ));
    };
    let rows = row_count(&[targets.len(), patches.len()])
        .ok_or_else(|| outside(name, "no rule pairs the two documents"))?;
    let alike = (0..rows).all(|row| match (nth(&targets, row), nth(&patches, row)) {
        (Some(target), Some(patch)) => {
            sqlite_merged(Some(target), patch) == duckdb_merged(target, patch)
        }
        _ => true,
    });
    if !alike {
        return Err(outside(
            name,
            "a patch the engines merge differently: DuckDB moves a member it replaces to the end, and keeps nulls in an object it adds to no object",
        ));
    }
    if targets.iter().all(Option::is_none) || patches.iter().all(Option::is_none) {
        return Ok(literal_emitted(None));
    }
    let merged = format!("json_merge_patch({}, {})", target.sql, patch.sql);
    let sql = match targets.iter().any(Option::is_none) {
        true => format!("CASE WHEN {} IS NOT NULL THEN {merged} END", target.sql),
        false => merged,
    };
    Ok(json_emitted(sql, true, None))
}

/// A `json_each` or `json_tree` column's SQL value from DuckDB's JSON column `column`, of one storage class across `nodes`; `None` where they are of several.
fn table_column(column: &str, nodes: Option<&[&Node]>) -> Option<Emitted> {
    let rows: Vec<Option<&Node>> = nodes?.iter().map(|node| Some(*node)).collect();
    let Ok(mut emitted) = sql_values(
        column,
        &rows,
        (column.to_owned(), format!("{column} ->> '$'")),
        true,
    ) else {
        return None;
    };
    emitted.values = None;
    emitted.bound = None;
    Some(emitted)
}

/// `json_each(json[, path])` or `json_tree(json)` in a `FROM` called `alias`: DuckDB's table function of that name, each column as SQLite gives it, in a subquery reading the relations before it; `id` and `parent`, which SQLite numbers by its binary layout, and a column whose values are of several storage classes are listed twice, so any reference to them, or `*`, is refused.
pub(crate) fn json_table(
    name: &str,
    args: &[Emitted],
    alias: &str,
) -> Result<(String, Columns), Refusal> {
    let (document, path) = match (name, args) {
        (_, [document]) => (document, None),
        ("json_each", [document, path]) => (document, Some(path)),
        _ => {
            return Err(refused_function(
                name,
                format!(
                    "no rule converts {name} with {} arguments: DuckDB's json_tree names the root by its path",
                    args.len()
                ),
            ));
        }
    };
    let documents = documents(name, document)?;
    let steps = match path {
        Some(path) => paths(name, path)?,
        None => vec![Some(Vec::new())],
    };
    let rows: Option<Vec<(Option<Literal>, &Node)>> = match &documents {
        Documents::Known(known) => {
            let nodes = found(known, &steps)
                .ok_or_else(|| outside(name, "no rule pairs the documents with the paths"))?;
            let mut rows: Vec<(Option<Literal>, &Node)> = Vec::new();
            for node in nodes.into_iter().flatten() {
                match name {
                    "json_tree" => rows.extend(walk(None, node)),
                    _ => rows.extend(children(node)),
                }
            }
            Some(rows)
        }
        Documents::Unknown => None,
    };
    let (keys, values): (Option<Vec<Option<Literal>>>, Option<Vec<&Node>>) = match rows {
        Some(rows) => {
            let (keys, values) = rows.into_iter().unzip();
            (Some(keys), Some(values))
        }
        None => (None, None),
    };
    let atoms: Option<Vec<&Node>> = values.as_deref().map(atoms_of);
    let key = keys.and_then(|keys| {
        let classes: Vec<StorageClass> = keys.iter().flatten().map(Literal::class).collect();
        match classes.as_slice() {
            [] => Some(Emitted::of("key".to_owned(), StorageClass::Null)),
            [first, rest @ ..] if rest.iter().all(|class| class == first) => Some(match first {
                StorageClass::Integer => {
                    Emitted::of("CAST(key AS BIGINT)".to_owned(), StorageClass::Integer)
                }
                _ => Emitted::of("key".to_owned(), StorageClass::Text),
            }),
            _ => None,
        }
    });
    let type_names: Option<Vec<&str>> = values.as_deref().map(value_types);
    let mut columns: Vec<(&str, Option<Emitted>)> = vec![
        ("key", key),
        ("value", table_column("value", values.as_deref())),
        (
            "type",
            Some(Emitted::of(
                type_name_sql("type", "CAST(atom AS VARCHAR)", type_names.as_deref()),
                StorageClass::Text,
            )),
        ),
        ("atom", table_column("atom", atoms.as_deref())),
        (
            "fullkey",
            Some(Emitted::of("fullkey".to_owned(), StorageClass::Text)),
        ),
        (
            "path",
            Some(Emitted::of("path".to_owned(), StorageClass::Text)),
        ),
    ];
    columns.extend(JSON_LAYOUT_COLUMNS.iter().map(|column| (*column, None)));
    let mut items: Vec<String> = Vec::new();
    let mut read: Columns = Vec::new();
    for (column, emitted) in columns {
        match emitted {
            Some(emitted) => {
                items.push(format!("{} AS {}", emitted.sql, quoted(column)));
                read.push((
                    column.to_owned(),
                    Emitted {
                        sql: quoted(column),
                        ..emitted
                    },
                ));
            }
            None => {
                let unreadable = Emitted::of(String::new(), StorageClass::Null);
                read.push((column.to_owned(), unreadable.clone()));
                read.push((column.to_owned(), unreadable));
            }
        }
    }
    let call = match path {
        Some(path) => format!("{name}({}, {})", document.sql, path.sql),
        None => format!("{name}({})", document.sql),
    };
    Ok((
        format!(
            "(SELECT {} FROM {call}) AS {}",
            items.join(", "),
            quoted(alias)
        ),
        read,
    ))
}

/// The rows `json_each` gives a value: each element of an array keyed by its index, each member of an object by its key, else the value itself without a key.
fn children(node: &Node) -> Vec<(Option<Literal>, &Node)> {
    match node {
        Node::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| (Some(Literal::Integer(index as i64)), item))
            .collect(),
        Node::Object(members) => members
            .iter()
            .map(|(key, value)| (Some(Literal::Text(key.clone())), value))
            .collect(),
        other => vec![(None, other)],
    }
}

/// The rows `json_tree` gives a value under `key`: the value, then each element or member's rows in turn.
fn walk(key: Option<Literal>, node: &Node) -> Vec<(Option<Literal>, &Node)> {
    let mut rows = vec![(key, node)];
    if container(node) {
        for (key, child) in children(node) {
            rows.extend(walk(key, child));
        }
    }
    rows
}

/// The values that are neither objects nor arrays, whose `atom` is not NULL.
fn atoms_of<'n>(values: &[&'n Node]) -> Vec<&'n Node> {
    values
        .iter()
        .copied()
        .filter(|node| !container(node))
        .collect()
}

/// DuckDB's `json_type` names of the values.
fn value_types(values: &[&Node]) -> Vec<&'static str> {
    values.iter().copied().map(duckdb_type).collect()
}
