//! Isolated, single-definition scripts. Never execute handler text or resolve a pre-existing overload.

use crate::analysis::_helpers::snowflake_conversion::{
    routine_calls, routine_comment, routine_definition, routine_identifier, routine_integer,
    routine_words,
};
use crate::analysis::constants::{MACRO_KIND, TERMINATOR, TYPE_KIND};

/// Match complete token sequences, keeping string bodies and comments case sensitive.
pub(crate) fn routine_script(sql: &str, count: usize) -> Option<Vec<String>> {
    let words = routine_words(sql)?;
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let mut statements = words
        .strip_suffix(&[";"])
        .unwrap_or(&words)
        .split(|word| *word == TERMINATOR);
    let first = statements.next()?;
    let mut name = routine_identifier(first.get(2)?)?;
    let (signature, definition, column) = routine_definition(first)?;
    let kind = match (signature, column) {
        ("", _) => TYPE_KIND,
        (_, Some(_)) => "MACRO TABLE",
        _ => MACRO_KIND,
    };
    let create = |id: &str| {
        format!(
            "CREATE {} \"{id}\"{definition}",
            if column.is_some() { "MACRO" } else { kind }
        )
    };
    let mut output = vec![create(name)];
    let mut comment = None;
    for statement in statements {
        let next = match statement {
            [
                "SELECT",
                col,
                "FROM",
                "TABLE",
                "(",
                func,
                "(",
                value,
                ")",
                ")",
                "ORDER",
                "BY",
                order,
            ] if Some(*col) == column && col == order && *func == name => {
                format!(
                    "SELECT \"{col}\" FROM \"{name}\"({}) ORDER BY \"{col}\"",
                    routine_integer(value)?
                )
            }
            ["SELECT", args @ ..] if kind == MACRO_KIND => routine_calls(args, name, signature)?,
            ["DROP", "TYPE", id]
                if *id == name && kind == TYPE_KIND && output.len() + 1 == count =>
            {
                format!("DROP TYPE \"{name}\"")
            }
            ["DROP", "FUNCTION", id, "(", ty, ")"]
                if *id == name && *ty == signature && output.len() + 1 == count =>
            {
                format!("DROP {kind} \"{name}\"")
            }
            ["ALTER", "FUNCTION", id, "(", ty, ")", "RENAME", "TO", new]
                if *id == name && *ty == signature && *new != name =>
            {
                let old = name;
                name = routine_identifier(new)?;
                let mut rename = create(name);
                if let Some(text) = comment {
                    rename.push_str(&format!("; COMMENT ON {kind} \"{name}\" IS {text}"));
                }
                format!("{rename}; DROP {kind} \"{old}\"")
            }
            _ => {
                let action = match statement {
                    ["ALTER", "TYPE", id, tail @ ..] if *id == name && kind == TYPE_KIND => tail,
                    ["ALTER", "FUNCTION", id, "(", ty, ")", tail @ ..]
                        if *id == name && *ty == signature && kind == MACRO_KIND =>
                    {
                        tail
                    }
                    _ => return None,
                };
                comment = match action {
                    ["SET", "COMMENT", "=", text] if routine_comment(text) => Some(*text),
                    ["UNSET", "COMMENT"] => None,
                    _ => return None,
                };
                format!(
                    "COMMENT ON {kind} \"{name}\" IS {}",
                    comment.unwrap_or("NULL")
                )
            }
        };
        output.push(next);
    }
    (output.len() == count).then_some(output)
}
