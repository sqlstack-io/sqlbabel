//! The reader's guarded reads, `CASE WHEN <test> THEN x ... ELSE <raise> END` over one value `x`, shared by the writers that convert them. A guard's tests are decided on a known value only where DuckDB's answer is certain: NULL tests, AND, OR and NOT, and a regular-expression test of the value against a literal pattern of the syntax RE2 and the regex crate read alike, on ASCII text. Any other test is unknown, and the value is kept as read.

use serde_json::{Map, Value};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, understood,
};
use crate::duckdb::conversion::constants::RAISE_ID_DIGITS;
use crate::duckdb::conversion::models::Constant;
use crate::patterns::main::re2_subset::re2_subset;

/// Separate a leading nonempty-group guard from its optional parenthesized filter.
pub(crate) fn group_guard(test: &Value) -> Option<(&'static str, Option<&Value>)> {
    if nonempty_groups(test) {
        return Some((" HAVING COUNT(*) > 0", None));
    }
    let Ok(both) = understood(&test["and"], "and", &["left", "right"]) else {
        return None;
    };
    let Ok(right) = understood(&field(both, "right")["paren"], "paren", &["this"]) else {
        return None;
    };
    nonempty_groups(field(both, "left"))
        .then(|| (" HAVING COUNT(*) > 0 AND ", Some(field(right, "this"))))
}

/// The unfiltered COUNT(*) > 0, not COUNT(column) or a filtered count.
fn nonempty_groups(test: &Value) -> bool {
    let Ok(gt) = understood(&test["gt"], "gt", &["left", "right"]) else {
        return false;
    };
    let Ok(count) = understood(
        &field(gt, "left")["function"],
        "function",
        &["name", "args", "set_quantifier"],
    ) else {
        return false;
    };
    let zero = &field(gt, "right")["literal"];
    field(count, "name")
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("count"))
        && matches!(field(count, "set_quantifier").as_str(), Some("none"))
        && matches!(list(count, "args"), [arg] if understood(&arg["star"], "star", &[]).is_ok())
        && matches!(zero["literal_type"].as_str(), Some("number"))
        && matches!(zero["value"].as_str(), Some("0"))
}

/// A test's value under SQL's three-valued logic.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Truth {
    True,
    False,
    Null,
}

impl Truth {
    fn of(value: bool) -> Self {
        match value {
            true => Self::True,
            false => Self::False,
        }
    }

    fn not(self) -> Self {
        match self {
            Self::True => Self::False,
            Self::False => Self::True,
            Self::Null => Self::Null,
        }
    }

    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::False, _) | (_, Self::False) => Self::False,
            (Self::True, Self::True) => Self::True,
            _ => Self::Null,
        }
    }

    fn or(self, other: Self) -> Self {
        self.not().and(other.not()).not()
    }
}

/// The message of a reader raise, `CAST(CAST('<tag>#<id>: <message>' AS INTEGER) AS "NULL")`, a text with a site id that no integer cast reads; `None` for any other node.
pub(crate) fn raise_message(node: &Value) -> Option<&str> {
    let Some(("cast", outer)) = node_kind(node) else {
        return None;
    };
    let Some(("cast", inner)) = node_kind(&outer["this"]) else {
        return None;
    };
    let types = (
        outer["to"]["data_type"].as_str(),
        outer["to"]["name"].as_str(),
        inner["to"]["data_type"].as_str(),
        inner["this"]["literal"]["literal_type"].as_str(),
    );
    if !matches!(
        types,
        (Some("custom"), Some("NULL"), Some("int"), Some("string"))
    ) {
        return None;
    }
    let message = inner["this"]["literal"]["value"].as_str()?;
    let (_, rest) = message.split_once('#')?;
    let (id, _) = rest.split_once(':')?;
    (id.len() == RAISE_ID_DIGITS && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(message)
}

/// Whether a node reads the lambda parameter `name` itself, unqualified.
pub(crate) fn is_parameter(node: &Value, name: &str) -> bool {
    node.get("column").is_some_and(|column| {
        column["table"].is_null()
            && identifier(&column["name"]).is_ok_and(|own| own.eq_ignore_ascii_case(name))
    })
}

/// What a guarded read of `value` gives: the value where the CASE returns it, and NULL in place of one it raises on, where the query fails on both engines and no other value is computed. A CASE whose branch a test leaves unknown keeps the value, as every check of the value then applies.
pub(crate) fn guarded_value(
    case: &Map<String, Value>,
    name: &str,
    value: Constant,
) -> Result<Constant, Refusal> {
    for when in list(case, "whens") {
        let Some([condition, result]) = when.as_array().map(Vec::as_slice) else {
            return Ok(value);
        };
        match truth(condition, name, &value)? {
            Some(Truth::True) if raise_message(result).is_some() => return Ok(Constant::Null),
            Some(Truth::True) | None => return Ok(value),
            Some(Truth::False | Truth::Null) => {}
        }
    }
    Ok(match raise_message(field(case, "else_")) {
        Some(_) => Constant::Null,
        None => value,
    })
}

/// A test of the parameter `name` decided for its known `value`; `None` where DuckDB's answer is not certain.
fn truth(node: &Value, name: &str, value: &Constant) -> Result<Option<Truth>, Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return Ok(None);
    };
    Ok(match kind {
        "paren" => truth(
            field(understood(payload, kind, &["this"])?, "this"),
            name,
            value,
        )?,
        "not" => truth(
            field(understood(payload, kind, &["this"])?, "this"),
            name,
            value,
        )?
        .map(Truth::not),
        "and" | "or" => {
            let pair = understood(payload, kind, &["left", "right"])?;
            let left = truth(field(pair, "left"), name, value)?;
            let right = truth(field(pair, "right"), name, value)?;
            match (left, right, kind) {
                (Some(left), Some(right), "and") => Some(left.and(right)),
                (Some(left), Some(right), _) => Some(left.or(right)),
                _ => None,
            }
        }
        "is_null" => {
            let test = understood(payload, kind, &["this", "not"])?;
            is_parameter(field(test, "this"), name)
                .then(|| Truth::of(matches!(value, Constant::Null) != flag(test, "not")))
        }
        "function" => matched(
            understood(payload, kind, &["name", "args", "set_quantifier"])?,
            name,
            value,
        ),
        _ => None,
    })
}

/// `regexp_full_match` or `regexp_matches` of the parameter against a literal pattern, decided where RE2 and the regex crate read the pattern alike on the value's text: the pattern within their shared syntax, and both pattern and text ASCII without a vertical tab, which RE2's `\s` leaves out.
fn matched(call: &Map<String, Value>, name: &str, value: &Constant) -> Option<Truth> {
    let [text, pattern] = list(call, "args") else {
        return None;
    };
    let plain_call = match field(call, "set_quantifier") {
        Value::Null => true,
        quantifier => matches!(quantifier.as_str(), Some("none")),
    };
    if !plain_call || !is_parameter(text, name) {
        return None;
    }
    let ("literal", literal) = node_kind(pattern)? else {
        return None;
    };
    let ("string", pattern) = (
        literal["literal_type"].as_str()?,
        literal["value"].as_str()?,
    ) else {
        return None;
    };
    let whole = match call["name"].as_str()? {
        "regexp_full_match" => true,
        "regexp_matches" => false,
        _ => return None,
    };
    let text = match value {
        Constant::Null => return Some(Truth::Null),
        Constant::Text(text) => text,
        _ => return None,
    };
    let plain = |s: &str| s.is_ascii() && !s.contains('\u{b}');
    if !plain(text) || !plain(pattern) || !re2_subset(pattern) {
        return None;
    }
    let anchored = match whole {
        true => format!(r"\A(?:{pattern})\z"),
        false => pattern.to_owned(),
    };
    match regex::bytes::RegexBuilder::new(&anchored)
        .unicode(false)
        .build()
    {
        Ok(regex) => Some(Truth::of(regex.is_match(text.as_bytes()))),
        Err(_) => None,
    }
}
