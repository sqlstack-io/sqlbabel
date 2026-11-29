//! The keys of a PostgreSQL effect case's statements: which documented statement form each one is, its serial column types and its schema-qualified names.

use std::collections::BTreeSet;

use sqlbabel_parse::postgres::scan::main::scan::scan;
use sqlbabel_parse::postgres::scan::models::{Token, TokenKind};

use crate::statements::constants::SPELLING;

/// The words a name may follow as an object rather than a column, so a dotted name there is qualified by its schema.
const OBJECT_POSITIONS: &[&str] = &[
    "table", "into", "from", "update", "view", "sequence", "index", "truncate", "exists", "only",
    "join",
];
/// The words between `CREATE` and the kind of object it creates; `MATERIALIZED` is not one, so a materialized view is no view.
const CREATE_MODIFIERS: &[&str] = &[
    "or",
    "replace",
    "temp",
    "temporary",
    "unlogged",
    "global",
    "local",
    "recursive",
    "unique",
];
/// The words that open an `ALTER` action.
const ALTER_ACTIONS: &[&str] = &["rename", "add", "drop", "alter", "set", "validate"];
/// The words that open a table constraint after `ADD`, where anything else is a column.
const CONSTRAINT_STARTS: &[&str] = &[
    "constraint",
    "primary",
    "unique",
    "check",
    "foreign",
    "exclude",
];
/// The serial pseudo-types by spelling, and their keys.
const SERIAL_TYPES: &[(&str, &str)] = &[
    ("serial", "type_serial"),
    ("serial4", "type_serial"),
    ("bigserial", "type_bigserial"),
    ("serial8", "type_bigserial"),
    ("smallserial", "type_smallserial"),
    ("serial2", "type_smallserial"),
];
/// The word `TO` of `ROLLBACK TO`.
const TO_WORD: &str = "to";
/// The word of a `CREATE TABLE` that makes it `AS` a query.
const AS_WORD: &str = "as";
/// The word of a `CREATE TABLE` that makes it `OF` a type.
const OF_WORD: &str = "of";

/// The statement-form keys of an effect case's statements, separated by `;`.
pub(crate) fn postgres_effect_spellings(sql: &str) -> BTreeSet<String> {
    let tokens: Vec<Token> = scan(sql)
        .into_iter()
        .filter(|token| !matches!(token.kind, TokenKind::Fault(_)))
        .collect();
    let mut keys: BTreeSet<&'static str> = BTreeSet::new();
    for statement in tokens.split(|token| token.kind == TokenKind::Char(';')) {
        let (top, all) = words(statement);
        keys.extend(statement_key(&top));
        if matches!(top.as_slice(), ["create" | "alter", "table", ..]) {
            keys.extend(all.iter().filter_map(serial_key));
        }
        keys.extend(qualified_names(statement));
    }
    keys.into_iter()
        .map(|key| format!("{SPELLING}{key}"))
        .collect()
}

/// The statement's words outside parentheses, and all its words.
fn words(tokens: &[Token]) -> (Vec<&str>, Vec<&str>) {
    let mut depth: usize = 0;
    let (mut top, mut all): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    for token in tokens {
        match token.kind {
            TokenKind::Char('(') => depth += 1,
            TokenKind::Char(')') => depth = depth.saturating_sub(1),
            TokenKind::Ident | TokenKind::Keyword(_) => {
                all.push(token.value.as_str());
                if depth == 0 {
                    top.push(token.value.as_str());
                }
            }
            _ => {}
        }
    }
    (top, all)
}

/// The key of the documented statement form the words outside parentheses spell, for the statements the tree names no form of.
fn statement_key(words: &[&str]) -> Option<&'static str> {
    match words {
        ["begin", ..] => Some("stmt_begin"),
        ["start", "transaction", ..] => Some("stmt_start_transaction"),
        ["commit", ..] => Some("stmt_commit"),
        ["end", ..] => Some("stmt_end"),
        ["abort", ..] => Some("stmt_abort"),
        ["rollback", rest @ ..] if rest.contains(&TO_WORD) => Some("stmt_rollback_to_savepoint"),
        ["rollback", ..] => Some("stmt_rollback"),
        ["savepoint", ..] => Some("stmt_savepoint"),
        ["release", ..] => Some("stmt_release_savepoint"),
        ["set", rest @ ..] => set_key(rest),
        ["reset", "all"] => Some("stmt_reset_all"),
        ["reset", _] => Some("stmt_reset_parameter"),
        ["show", "all"] => Some("stmt_show_all"),
        ["show", _] => Some("stmt_show_name"),
        ["deallocate", ..] => Some("stmt_deallocate"),
        ["create", rest @ ..] => create_key(rest),
        ["drop", kind, ..] => drop_key(kind),
        ["alter", kind, rest @ ..] => alter_key(kind, rest),
        _ => None,
    }
}

/// The key of `SET` with these words after it; none for the transaction, constraint, role and authorization forms.
fn set_key(words: &[&str]) -> Option<&'static str> {
    let words = match words {
        ["session" | "local", rest @ ..] => rest,
        rest => rest,
    };
    match words {
        ["time", "zone", ..] => Some("stmt_set_time_zone"),
        ["names", ..] => Some("stmt_set_names"),
        ["schema", ..] => Some("stmt_set_schema"),
        [
            "transaction" | "constraints" | "role" | "authorization" | "characteristics",
            ..,
        ] => None,
        [_, ..] => Some("stmt_set_parameter"),
        [] => None,
    }
}

/// The key of `CREATE` with these words after it.
fn create_key(words: &[&str]) -> Option<&'static str> {
    let modifiers = words
        .iter()
        .take_while(|word| CREATE_MODIFIERS.contains(word))
        .count();
    match &words[modifiers..] {
        ["table", rest @ ..] if rest.contains(&AS_WORD) => Some("stmt_create_table_as"),
        ["table", rest @ ..] if rest.contains(&OF_WORD) => Some("stmt_create_table_of"),
        ["table", ..] => Some("stmt_create_table"),
        ["index", ..] => Some("stmt_create_index"),
        ["sequence", ..] => Some("stmt_create_sequence"),
        ["schema", "if", ..] => Some("stmt_create_schema_if_not_exists"),
        ["schema", ..] => Some("stmt_create_schema"),
        ["type", _, "as", "enum", ..] => Some("stmt_create_type_enum"),
        ["type", _, "as", ..] => Some("stmt_create_type_composite"),
        ["type", _] => Some("stmt_create_type_shell"),
        _ => None,
    }
}

/// The key of `DROP` of `kind`.
fn drop_key(kind: &str) -> Option<&'static str> {
    match kind {
        "table" => Some("stmt_drop_table"),
        "view" => Some("stmt_drop_view"),
        "index" => Some("stmt_drop_index"),
        "schema" => Some("stmt_drop_schema"),
        "sequence" => Some("stmt_drop_sequence"),
        "type" => Some("stmt_drop_type"),
        _ => None,
    }
}

/// The key of `ALTER kind` with these words after it, by its first action; a sequence with no action word changes its options.
fn alter_key(kind: &str, words: &[&str]) -> Option<&'static str> {
    let Some(action) = words.iter().position(|word| ALTER_ACTIONS.contains(word)) else {
        return match kind {
            "sequence" => Some("stmt_alter_sequence_options"),
            _ => None,
        };
    };
    let after = &words[action + 1..];
    match (kind, words[action], after) {
        ("table", "rename", ["to", ..]) => Some("stmt_alter_table_rename_to"),
        ("view", "rename", ["to", ..]) => Some("stmt_alter_view_rename_to"),
        ("index", "rename", ["to", ..]) => Some("stmt_alter_index_rename_to"),
        ("sequence", "rename", ["to", ..]) => Some("stmt_alter_sequence_rename_to"),
        ("table", "rename", ["constraint", ..]) => Some("stmt_alter_table_rename_constraint"),
        ("table", "rename", _) => Some("stmt_alter_table_rename_column"),
        ("view", "rename", _) => Some("stmt_alter_view_rename_column"),
        ("table", "add", [first, ..]) if CONSTRAINT_STARTS.contains(first) => {
            Some("stmt_alter_table_add_constraint")
        }
        ("table", "add", _) => Some("stmt_alter_table_add_column"),
        ("table", "drop", ["constraint", ..]) => Some("stmt_alter_table_drop_constraint"),
        ("table", "drop", _) => Some("stmt_alter_table_drop_column"),
        ("table" | "view", "alter", after) => column_change_key(kind, after),
        ("table", "set", ["schema", ..]) => Some("stmt_alter_table_set_schema"),
        ("view", "set", ["schema", ..]) => Some("stmt_alter_view_set_schema"),
        ("sequence", "set", ["schema", ..]) => Some("stmt_alter_sequence_set_schema"),
        ("sequence", "set", ["logged" | "unlogged", ..]) => Some("stmt_alter_sequence_set_logged"),
        ("table", "validate", _) => Some("stmt_alter_table_validate_constraint"),
        _ => None,
    }
}

/// The key of `ALTER [COLUMN] name` with these words after `ALTER`, in `ALTER TABLE` or `ALTER VIEW`.
fn column_change_key(kind: &str, words: &[&str]) -> Option<&'static str> {
    let words = match words {
        ["column", rest @ ..] => rest,
        rest => rest,
    };
    match (kind, words.get(1..)?) {
        ("table", ["set", "default", ..]) => Some("stmt_alter_table_set_default"),
        ("view", ["set", "default", ..]) => Some("stmt_alter_view_set_default"),
        ("table", ["drop", "default", ..]) => Some("stmt_alter_table_drop_default"),
        ("view", ["drop", "default", ..]) => Some("stmt_alter_view_drop_default"),
        ("table", ["set" | "drop", "not", "null", ..]) => Some("stmt_alter_table_not_null"),
        ("table", ["type", ..] | ["set", "data", "type", ..]) => Some("stmt_alter_table_type"),
        ("table", ["drop", "expression", ..]) => Some("stmt_alter_table_drop_expression"),
        ("table", ["drop", "identity", ..]) => Some("stmt_alter_table_drop_identity"),
        ("table", ["set", "expression", ..]) => Some("stmt_alter_table_set_expression"),
        ("table", ["add", "generated", ..]) => Some("stmt_alter_table_add_generated"),
        _ => None,
    }
}

/// The key of a serial pseudo-type word.
fn serial_key(word: &&str) -> Option<&'static str> {
    SERIAL_TYPES
        .iter()
        .find(|(spelled, _)| spelled == word)
        .map(|(_, key)| *key)
}

/// The keys of the dotted names written where an object is named: `schema.name`, or `database.schema.name`.
fn qualified_names(tokens: &[Token]) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    for (position, pair) in tokens.windows(2).enumerate() {
        let [before, first] = pair else {
            continue;
        };
        if !is_word(before) || !OBJECT_POSITIONS.contains(&before.value.as_str()) || !is_word(first)
        {
            continue;
        }
        let parts = tokens[position + 2..]
            .chunks(2)
            .take_while(|dotted| {
                matches!(dotted, [dot, name] if dot.kind == TokenKind::Char('.') && is_word(name))
            })
            .count();
        match parts {
            1 => keys.push("schema_qualified_name"),
            2 => keys.push("database_qualified_name"),
            _ => {}
        }
    }
    keys
}

/// Whether the token is a keyword or an unquoted identifier.
fn is_word(token: &Token) -> bool {
    matches!(token.kind, TokenKind::Ident | TokenKind::Keyword(_))
}
