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
/// The pseudo-types a function's parameters or result may name, by spelling, and their keys.
const PSEUDO_TYPES: &[(&str, &str)] = &[
    ("anyelement", "type_anyelement"),
    ("anyarray", "type_anyarray"),
    ("anynonarray", "type_anynonarray"),
    ("anyenum", "type_anyenum"),
    ("anyrange", "type_anyrange"),
    ("anymultirange", "type_anymultirange"),
    ("anycompatible", "type_anycompatible"),
    ("anycompatiblearray", "type_anycompatiblearray"),
    ("anycompatiblenonarray", "type_anycompatiblenonarray"),
    ("anycompatiblerange", "type_anycompatiblerange"),
    ("anycompatiblemultirange", "type_anycompatiblemultirange"),
    ("record", "type_record"),
    ("void", "type_void"),
];
/// The word `TO` of `ROLLBACK TO`.
const TO_WORD: &str = "to";
/// The word of a `CREATE TABLE` that makes it `AS` a query.
const AS_WORD: &str = "as";
/// The word of a `CREATE TABLE` that makes it `OF` a type.
const OF_WORD: &str = "of";
/// The word of a `CREATE COLLATION` that copies an existing collation.
const FROM_WORD: &str = "from";
/// The word of a `CREATE FUNCTION` whose body is one `RETURN` expression.
const RETURN_WORD: &str = "return";
/// The word that closes a `BEGIN ATOMIC` body.
const END_WORD: &str = "end";

/// The statement-form keys of an effect case's statements, separated by `;`, with the serial types of a table and the pseudo-types of a function's signature.
pub(crate) fn postgres_effect_spellings(sql: &str) -> BTreeSet<String> {
    let tokens: Vec<Token> = scan(sql)
        .into_iter()
        .filter(|token| !matches!(token.kind, TokenKind::Fault(_)))
        .collect();
    let mut keys: BTreeSet<&'static str> = BTreeSet::new();
    for statement in statements(&tokens) {
        let (top, all) = words(statement);
        keys.extend(statement_key(&top));
        if matches!(top.as_slice(), ["create" | "alter", "table", ..]) {
            keys.extend(all.iter().filter_map(serial_key));
        }
        if matches!(
            top.as_slice(),
            ["create", "function", ..] | ["create", "or", "replace", "function", ..]
        ) {
            keys.extend(all.iter().filter_map(pseudo_key));
        }
        keys.extend(qualified_names(statement));
    }
    keys.into_iter()
        .map(|key| format!("{SPELLING}{key}"))
        .collect()
}

/// The statements of `tokens`, separated by `;`, each `;` inside a `BEGIN ATOMIC` body kept in its `CREATE` up to the `END` that closes the body.
fn statements(tokens: &[Token]) -> Vec<&[Token]> {
    let mut statements: Vec<&[Token]> = Vec::new();
    let mut start: usize = 0;
    for (position, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Char(';') && !atomic_open(&tokens[start..position]) {
            statements.push(&tokens[start..position]);
            start = position + 1;
        }
    }
    statements.push(&tokens[start..]);
    statements
}

/// Whether `statement` has opened a `BEGIN ATOMIC` body that no `END` standing alone after a `;`, or straight after `ATOMIC`, has closed.
fn atomic_open(statement: &[Token]) -> bool {
    let (top, _) = words(statement);
    if !atomic_body(&top) || matches!(top.as_slice(), [.., "begin", "atomic", "end"]) {
        return false;
    }
    let last = statement
        .rsplit(|token| token.kind == TokenKind::Char(';'))
        .next()
        .unwrap_or_default();
    words(last).0 != [END_WORD]
}

/// Whether `words` open a `BEGIN ATOMIC` body.
fn atomic_body(words: &[&str]) -> bool {
    words
        .windows(2)
        .any(|pair| matches!(pair, ["begin", "atomic"]))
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
        ["declare", ..] => Some("stmt_declare"),
        ["fetch", ..] => Some("stmt_fetch"),
        ["move", ..] => Some("stmt_move"),
        ["close", ..] => Some("stmt_close"),
        ["refresh", "materialized", "view", ..] => Some("stmt_refresh_materialized_view"),
        ["discard", ..] => Some("stmt_discard"),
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
        ["transaction", "snapshot", ..] => Some("stmt_set_transaction_snapshot"),
        ["transaction", ..] => Some("stmt_set_transaction"),
        ["characteristics", ..] => Some("stmt_set_session_characteristics"),
        ["constraints" | "role" | "authorization", ..] => None,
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
        ["materialized", "view", ..] => Some("stmt_create_materialized_view"),
        ["domain", ..] => Some("stmt_create_domain"),
        ["collation", rest @ ..] if rest.contains(&FROM_WORD) => Some("stmt_create_collation_from"),
        ["sequence", ..] => Some("stmt_create_sequence"),
        ["schema", "if", ..] => Some("stmt_create_schema_if_not_exists"),
        ["schema", ..] => Some("stmt_create_schema"),
        ["type", _, "as", "enum", ..] => Some("stmt_create_type_enum"),
        ["type", _, "as", "range", ..] => Some("stmt_create_type_range"),
        ["type", _, "as", ..] => Some("stmt_create_type_composite"),
        ["type", _] => Some("stmt_create_type_shell"),
        ["function", rest @ ..] if atomic_body(rest) => Some("stmt_create_function_atomic"),
        ["function", rest @ ..] if rest.contains(&RETURN_WORD) => {
            Some("stmt_create_function_return")
        }
        ["function", ..] => Some("stmt_create_function"),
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
        "function" => Some("stmt_drop_function"),
        "routine" => Some("stmt_drop_routine"),
        "domain" => Some("stmt_drop_domain"),
        "collation" => Some("stmt_drop_collation"),
        "materialized" => Some("stmt_drop_materialized_view"),
        _ => None,
    }
}

/// The key of `ALTER kind` with these words after it, by its first action; a sequence with no action word changes its options.
fn alter_key(kind: &str, words: &[&str]) -> Option<&'static str> {
    let Some(action) = words.iter().position(|word| ALTER_ACTIONS.contains(word)) else {
        return match (kind, words) {
            ("sequence", _) => Some("stmt_alter_sequence_options"),
            ("function", [.., "input" | "strict"] | [.., "input" | "strict", "restrict"]) => {
                Some("stmt_alter_function_null_input")
            }
            ("table", [.., "not", "of"]) => Some("stmt_alter_table_not_of"),
            ("table", [.., "of", _]) => Some("stmt_alter_table_of"),
            ("table", [.., "disable", "row", "level", "security"]) => {
                Some("stmt_alter_table_disable_row_level_security")
            }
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
            let using_index = after
                .windows(3)
                .any(|three| matches!(three, ["using", "index", next] if *next != "tablespace"))
                || after.ends_with(&["using", "index"]);
            match using_index {
                true => Some("stmt_alter_table_add_constraint_using_index"),
                false => Some("stmt_alter_table_add_constraint"),
            }
        }
        ("table", "add", _) => Some("stmt_alter_table_add_column"),
        ("table", "drop", ["constraint", ..]) => Some("stmt_alter_table_drop_constraint"),
        ("table", "drop", _) => Some("stmt_alter_table_drop_column"),
        ("table" | "view", "alter", after) => column_change_key(kind, after),
        ("table", "set", ["schema", ..]) => Some("stmt_alter_table_set_schema"),
        ("view", "set", ["schema", ..]) => Some("stmt_alter_view_set_schema"),
        ("sequence", "set", ["schema", ..]) => Some("stmt_alter_sequence_set_schema"),
        ("function", "rename", ["to", ..]) => Some("stmt_alter_function_rename_to"),
        ("routine", "rename", ["to", ..]) => Some("stmt_alter_routine_rename_to"),
        ("function", "set", ["schema", ..]) => Some("stmt_alter_function_set_schema"),
        ("routine", "set", ["schema", ..]) => Some("stmt_alter_routine_set_schema"),
        ("sequence", "set", ["logged" | "unlogged", ..]) => Some("stmt_alter_sequence_set_logged"),
        ("table", "validate", _) => Some("stmt_alter_table_validate_constraint"),
        ("materialized", "rename", ["to", ..]) => Some("stmt_alter_materialized_view_rename_to"),
        ("materialized", "rename", _) => Some("stmt_alter_materialized_view_rename_column"),
        ("materialized", "set", ["schema", ..]) => Some("stmt_alter_materialized_view_set_schema"),
        ("domain", "rename", ["to", ..]) => Some("stmt_alter_domain_rename_to"),
        ("domain", "set", ["schema", ..]) => Some("stmt_alter_domain_set_schema"),
        ("collation", "rename", ["to", ..]) => Some("stmt_alter_collation_rename_to"),
        ("collation", "set", ["schema", ..]) => Some("stmt_alter_collation_set_schema"),
        ("type", "rename", ["to", ..]) => Some("stmt_alter_type_rename_to"),
        ("type", "rename", ["attribute", ..]) => Some("stmt_alter_type_rename_attribute"),
        ("type", "rename", ["value", ..]) => Some("stmt_alter_type_rename_value"),
        ("type", "set", ["schema", ..]) => Some("stmt_alter_type_set_schema"),
        ("type", "add", ["attribute", ..]) => Some("stmt_alter_type_add_attribute"),
        ("type", "add", ["value", ..]) => Some("stmt_alter_type_add_value"),
        ("type", "drop", ["attribute", ..]) => Some("stmt_alter_type_drop_attribute"),
        ("type", "alter", ["attribute", ..]) => Some("stmt_alter_type_alter_attribute"),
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

/// The key of a pseudo-type a function's signature names.
fn pseudo_key(word: &&str) -> Option<&'static str> {
    PSEUDO_TYPES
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
