//! SQL functions the script creates, renames, moves and drops, each held as a typed DuckDB macro; DuckDB has no `ALTER MACRO`, so an alteration creates the macro again from the body the catalog keeps.

use serde_json::{Map, Value};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::postgres::parse::main::parse::parse;
use sqlbabel_semantics::duckdb::profile::main::duckdb_builtin_function::duckdb_builtin_function;
use sqlbabel_semantics::postgres::profile::main::postgres_builtin_function::postgres_builtin_function;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, Relation, object_name, row_site, written_name,
};
use crate::postgres::conversion::_helpers::effects::session::skipped;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::functions::routine_calls::{impure, returned};
use crate::postgres::conversion::_helpers::support::scope::{
    Columns, Generic, Pseudo, Routine, Scope,
};
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, quoted, refused, refused_syntax, understood,
};
use crate::postgres::conversion::_helpers::support::typing::{CastTarget, cast_target};
use crate::postgres::conversion::constants::{
    EAGER_KINDS, FUNCTION_NODE, IN_MODE, NULL_INPUT_OPTIONS, PUBLIC_SCHEMA, RETURN_NODE,
    ROUTINE_OPTIONS, ROUTINE_RULE, SQL_LANGUAGE, STORED_TYPES, STRICT_OPTION, VOLATILITY_OPTIONS,
};
use crate::postgres::conversion::models::{Emitted, PostgresType};

/// The polymorphic pseudo-types a SQL function's parameter or result may name, as PostgreSQL spells them.
const PSEUDO_TYPES: [(&str, Pseudo); 11] = [
    ("anyelement", Pseudo::Element),
    ("anyenum", Pseudo::Enum),
    ("anyarray", Pseudo::Array),
    ("anynonarray", Pseudo::NonArray),
    ("anyrange", Pseudo::Range),
    ("anymultirange", Pseudo::Multirange),
    ("anycompatible", Pseudo::Compatible),
    ("anycompatiblearray", Pseudo::CompatibleArray),
    ("anycompatiblenonarray", Pseudo::CompatibleNonArray),
    ("anycompatiblerange", Pseudo::CompatibleRange),
    ("anycompatiblemultirange", Pseudo::CompatibleMultirange),
];

/// `CREATE [OR REPLACE] FUNCTION` of a SQL function whose body is one result expression, as a typed DuckDB macro; `OR REPLACE` only of a function with the same parameters and result, where PostgreSQL replaces its body.
pub(crate) fn create_function(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let created = understood(
        payload,
        "create_function",
        &[
            "name",
            "parameters",
            "return_type",
            "body",
            "or_replace",
            "language",
            "returns_null_on_null_input",
            "options",
            "has_parens",
        ],
    )?;
    let _rule = log.rule(ROUTINE_RULE);
    let name = object_name(field(created, "name"))?;
    let strict = options(created)?;
    let (parameters, kinds) = parameters(list(created, "parameters"))?;
    let (returns, returned_pseudo) = match field(created, "return_type") {
        Value::Null => {
            return Err(refused(
                "create_function",
                "no rule converts a function without RETURNS".to_owned(),
            ));
        }
        data_type => match pseudo(data_type) {
            Some(kind) => (PostgresType::Null, Some(kind)),
            None if named_type(data_type, PostgresType::Void) => (PostgresType::Void, None),
            None if named_type(data_type, PostgresType::Record) => {
                return create_record((name, parameters, strict), created, (catalog, log));
            }
            None => (signature_type(data_type)?, None),
        },
    };
    let body = body_expression(field(created, "body"))?;
    if let Some(reason) = impure(&body) {
        return Err(refused(
            "create_function",
            format!(
                "the body {reason}, so its result could change with more than its arguments, as its declared volatility may not allow"
            ),
        ));
    }
    if returned_pseudo.is_some() || kinds.iter().any(Option::is_some) {
        let generic = Generic {
            body,
            parameters: kinds,
            returns: returned_pseudo,
        };
        generic_creatable(&name, &generic, created, catalog)?;
        let evaluated: Vec<bool> = parameters
            .iter()
            .map(|(parameter, _)| reads(&generic.body, parameter))
            .collect();
        catalog.routines.push(Routine {
            name,
            parameters,
            returns,
            result: String::new(),
            strict,
            evaluated,
            generic: Some(generic),
            record: None,
        });
        return Ok(skipped("CREATE FUNCTION"));
    }
    let scope = Scope {
        columns: parameters.clone(),
        ..Scope::default()
    };
    let value = expression(&body, row_site(&scope, log))?;
    let result = returned(&value, returns, "create_function")?;
    let evaluated: Vec<bool> = parameters
        .iter()
        .map(|(parameter, _)| reads(&body, parameter))
        .collect();
    let routine = Routine {
        name,
        parameters,
        returns,
        result,
        strict,
        evaluated,
        generic: None,
        record: None,
    };
    let replaced = catalog
        .routines
        .iter()
        .position(|existing| existing.name == routine.name);
    match (
        replaced,
        created.get("or_replace") == Some(&Value::Bool(true)),
    ) {
        (Some(index), true) => {
            let existing = &catalog.routines[index];
            let narrowed = (0..existing.parameters.len())
                .any(|parameter| existing.evaluates(parameter) && !routine.evaluates(parameter));
            if narrowed && catalog.relations.iter().any(Relation::reads) {
                return Err(refused(
                    "create_function",
                    format!(
                        "`{}` would leave an argument unevaluated that its body evaluated, while a view of the script may hold a call checked against that body",
                        routine.name
                    ),
                ));
            }
            if existing.parameters != routine.parameters || existing.returns != routine.returns {
                return Err(refused(
                    "create_function",
                    format!(
                        "`{}` exists with other parameters or another result, which PostgreSQL keeps as an overload or refuses to change, and a DuckDB macro would replace",
                        routine.name
                    ),
                ));
            }
            let sql = std::iter::once(macro_sql(&routine, true))
                .chain(aliases_of(&routine.name, catalog).map(|alias| {
                    let kept = Routine {
                        name: alias.to_owned(),
                        ..routine.clone()
                    };
                    macro_sql(&kept, true)
                }))
                .collect::<Vec<_>>()
                .join("; ");
            catalog.routines[index] = routine;
            Ok(sql)
        }
        _ => {
            free_name(&routine.name, catalog)?;
            let sql = macro_sql(&routine, false);
            catalog.routines.push(routine);
            Ok(sql)
        }
    }
}

/// `DROP FUNCTION | ROUTINE [IF EXISTS] name [(argument types)]` of one function the script created, while no view could call it, with the macros an earlier rename kept, and the index of the routine it drops; refused for a list, which DuckDB drops one at a time, and for `CASCADE`.
pub(crate) fn drop_routine(
    object: &Map<String, Value>,
    catalog: &Catalog,
) -> Result<(String, usize), Refusal> {
    let [listed] = list(object, "objects") else {
        return Err(refused(
            "drop_object",
            "no rule drops a list of functions, which DuckDB drops one at a time".to_owned(),
        ));
    };
    if object.get("cascade") == Some(&Value::Bool(true)) {
        return Err(refused(
            "drop_object",
            "no rule converts DROP FUNCTION ... CASCADE".to_owned(),
        ));
    }
    let index = named_routine(listed, catalog)?;
    unviewed(
        catalog,
        (
            &format!("stmt_drop_{}", routine_kind(object)),
            "drop while a view exists: PostgreSQL refuses to drop a function a view calls, which DuckDB's view does not record",
        ),
    )?;
    let routine = &catalog.routines[index];
    let sql = std::iter::once(drop_macro(routine))
        .chain(aliases_of(&routine.name, catalog).map(|alias| {
            drop_macro(&Routine {
                name: alias.to_owned(),
                ..routine.clone()
            })
        }))
        .collect::<Vec<_>>()
        .join("; ");
    Ok((sql, index))
}

/// `ALTER FUNCTION | ROUTINE name [(argument types)]` of a function the script created: `RENAME TO`, `SET SCHEMA` into `public` or a schema the script created, or its NULL-input behaviour; DuckDB has no `ALTER MACRO`, so each creates the macro again. While a view exists, a rename or move keeps the old macro too, since PostgreSQL's view calls the function itself and DuckDB's calls it by name; a later NULL-input change replaces every macro kept for it. Also the index of the routine it alters and the routine it becomes.
pub(crate) fn alter_routine(
    alter: &Map<String, Value>,
    catalog: &Catalog,
) -> Result<(String, (usize, Routine)), Refusal> {
    let operands = list(alter, "operands");
    let Some((signature, changes)) = operands.split_first() else {
        return Err(refused(
            "alter_object",
            "the ALTER names no function".to_owned(),
        ));
    };
    let index = named_routine(signature, catalog)?;
    let routine = catalog.routines[index].clone();
    let schema = routine
        .name
        .rsplit_once('.')
        .map(|(schema, _)| schema.to_owned());
    let bare = routine
        .name
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_owned();
    let new_name = match (field(alter, "action").as_str(), changes) {
        (Some("RENAME"), [new]) => {
            let new = identifier(node_kind(new).map_or(new, |(_, payload)| payload))?;
            schema.map_or_else(|| new.clone(), |schema| format!("{schema}.{new}"))
        }
        (Some("SET SCHEMA"), [new]) => {
            match identifier(node_kind(new).map_or(new, |(_, payload)| payload))?.as_str() {
                PUBLIC_SCHEMA => bare,
                schema if catalog.schemas.iter().any(|known| known == schema) => {
                    format!("{schema}.{bare}")
                }
                schema => {
                    return Err(refused(
                        "alter_object",
                        format!("this script doesn't create schema `{schema}`"),
                    ));
                }
            }
        }
        (None, changes) => {
            let strict = null_input(changes)?;
            let altered = Routine { strict, ..routine };
            let sql = std::iter::once(macro_sql(&altered, true))
                .chain(aliases_of(&altered.name, catalog).map(|alias| {
                    let kept = Routine {
                        name: alias.to_owned(),
                        ..altered.clone()
                    };
                    macro_sql(&kept, true)
                }))
                .collect::<Vec<_>>()
                .join("; ");
            return Ok((sql, (index, altered)));
        }
        _ => {
            return Err(refused(
                "alter_object",
                "no rule converts this ALTER FUNCTION".to_owned(),
            ));
        }
    };
    if new_name == routine.name {
        return Err(refused(
            "alter_object",
            format!("`{new_name}` already has that name, which PostgreSQL refuses"),
        ));
    }
    let others = Catalog {
        routines: catalog
            .routines
            .iter()
            .filter(|existing| existing.name != routine.name)
            .cloned()
            .collect(),
        aliases: catalog.aliases.clone(),
        schemas: catalog.schemas.clone(),
        ..Catalog::default()
    };
    free_name(&new_name, &others)?;
    let moved = Routine {
        name: new_name,
        ..routine
    };
    let sql = match catalog.relations.iter().any(Relation::reads) {
        true => macro_sql(&moved, false),
        false => format!(
            "{}; {}",
            drop_macro(&catalog.routines[index]),
            macro_sql(&moved, false)
        ),
    };
    Ok((sql, (index, moved)))
}

/// The catalog's aliases after a function is renamed or moved from `old` to `new`: each alias of it follows the new name, and while a view exists, `old` becomes one, since DuckDB keeps its macro for the view.
pub(crate) fn kept_aliases((old, new): (&str, &str), catalog: &Catalog) -> Vec<(String, String)> {
    let mut aliases: Vec<(String, String)> = catalog
        .aliases
        .iter()
        .map(|(alias, current)| match current == old {
            true => (alias.clone(), new.to_owned()),
            false => (alias.clone(), current.clone()),
        })
        .collect();
    if old != new && catalog.relations.iter().any(Relation::reads) {
        aliases.push((old.to_owned(), new.to_owned()));
    }
    aliases
}

/// The names a function's macro is also kept under, for the views that call it by an earlier name.
fn aliases_of<'a>(name: &'a str, catalog: &'a Catalog) -> impl Iterator<Item = &'a str> {
    catalog
        .aliases
        .iter()
        .filter(move |(_, current)| current == name)
        .map(|(alias, _)| alias.as_str())
}

/// The macro holding `routine`: its typed parameters and its result, guarded so a NULL argument returns NULL without evaluating the body where `STRICT` declares it.
fn macro_sql(routine: &Routine, replace: bool) -> String {
    let parameters: Vec<String> = routine
        .parameters
        .iter()
        .map(|(name, data_type)| format!("{} {}", quoted(name), data_type.duckdb_name()))
        .collect();
    let guarded = |result: &str| match (routine.strict, routine.parameters.is_empty()) {
        (true, false) => {
            let nulls: Vec<String> = routine
                .parameters
                .iter()
                .map(|(name, _)| format!("{} IS NULL", quoted(name)))
                .collect();
            format!(
                "CASE WHEN {} THEN NULL ELSE {result} END",
                nulls.join(" OR ")
            )
        }
        _ => result.to_owned(),
    };
    let body = match &routine.record {
        None => guarded(&routine.result),
        Some(columns) => {
            let columns: Vec<String> = columns
                .iter()
                .enumerate()
                .map(|(index, column)| {
                    format!("{} AS {}", guarded(&column.sql), record_column(index))
                })
                .collect();
            format!("TABLE SELECT {}", columns.join(", "))
        }
    };
    format!(
        "CREATE {}MACRO {}({}) AS {body}",
        ["", "OR REPLACE "][usize::from(replace)],
        written_name(&routine.name),
        parameters.join(", ")
    )
}

/// The statement dropping the macro holding `routine`: a table macro for a function returning `record`.
fn drop_macro(routine: &Routine) -> String {
    let table = ["", "TABLE "][usize::from(routine.record.is_some())];
    format!("DROP MACRO {table}{}", written_name(&routine.name))
}

/// The name of a `record` function's table macro column `index`, counted from 0.
pub(crate) fn record_column(index: usize) -> String {
    quoted(&format!("c{}", index + 1))
}

/// `CREATE FUNCTION ... RETURNS record` of a SQL function whose body selects one or more expressions without FROM, as a DuckDB table macro of one row; a call reads it only in `FROM` with a column definition list, which PostgreSQL requires. `OR REPLACE` is refused, since a call already converted holds the columns' types.
fn create_record(
    (name, parameters, strict): (String, Vec<(String, PostgresType)>, bool),
    created: &Map<String, Value>,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    if created.get("or_replace") == Some(&Value::Bool(true)) {
        return Err(refused(
            "create_function",
            "no rule converts CREATE OR REPLACE of a function returning record".to_owned(),
        ));
    }
    let body = body_columns(field(created, "body"))?;
    for column in &body {
        if let Some(reason) = impure(column) {
            return Err(refused(
                "create_function",
                format!(
                    "the body {reason}, so its result could change with more than its arguments, as its declared volatility may not allow"
                ),
            ));
        }
    }
    let scope = Scope {
        columns: parameters.clone(),
        ..Scope::default()
    };
    let mut columns: Vec<Emitted> = Vec::new();
    for column in &body {
        let value = expression(column, row_site(&scope, log))?;
        if !STORED_TYPES.contains(&value.data_type) {
            return Err(refused(
                "create_function",
                format!(
                    "no rule converts a record column of {}",
                    value.data_type.name()
                ),
            ));
        }
        columns.push(value);
    }
    let evaluated: Vec<bool> = parameters
        .iter()
        .map(|(parameter, _)| read_by_any(&body, parameter))
        .collect();
    free_name(&name, catalog)?;
    let routine = Routine {
        name,
        parameters,
        returns: PostgresType::Record,
        result: String::new(),
        strict,
        evaluated,
        generic: None,
        record: Some(columns),
    };
    let sql = macro_sql(&routine, false);
    catalog.routines.push(routine);
    Ok(sql)
}

/// Refuses a name a call could reach another function by: one `pg_catalog` holds, which PostgreSQL resolves first, one DuckDB holds, which the macro would hide from every later call, one a function of the script already has in any case, which DuckDB folds, one a renamed function's macro is still kept under, or one in a schema the script did not create or moved a view into.
fn free_name(name: &str, catalog: &Catalog) -> Result<(), Refusal> {
    catalog.unshadowing(name)?;
    let (schema, bare) = match name.rsplit_once('.') {
        Some((schema, bare)) => (Some(schema), bare),
        None => (None, name),
    };
    if let Some(schema) = schema
        && !catalog.schemas.iter().any(|known| known == schema)
    {
        return Err(refused(
            "create_function",
            format!("this script doesn't create schema `{schema}`"),
        ));
    }
    if postgres_builtin_function(bare) || duckdb_builtin_function(bare) {
        return Err(refused(
            "create_function",
            format!(
                "`{bare}` names a built-in function, which PostgreSQL resolves first or a DuckDB macro would hide"
            ),
        ));
    }
    let taken = catalog
        .routines
        .iter()
        .map(|existing| &existing.name)
        .chain(catalog.aliases.iter().map(|(alias, _)| alias))
        .any(|existing| {
            existing
                .rsplit('.')
                .next()
                .is_some_and(|other| other.eq_ignore_ascii_case(bare))
        });
    match taken {
        true => Err(refused(
            "create_function",
            format!(
                "the script already has a function named like `{bare}`, which PostgreSQL may keep as an overload and DuckDB's macros, folding names, cannot"
            ),
        )),
        false => Ok(()),
    }
}

/// Refuses the statement whose spelling is `syntax`, as the statement reader keys it, of a function while a view exists, saying `why`: PostgreSQL binds a view to the function itself, and DuckDB looks its macro up by name each time the view is read.
fn unviewed(catalog: &Catalog, (syntax, why): (&str, &str)) -> Result<(), Refusal> {
    match catalog.relations.iter().any(Relation::reads) {
        true => Err(refused_syntax(
            syntax,
            format!("no rule converts a function {why}"),
        )),
        false => Ok(()),
    }
}

/// `function` or `routine`, the kind a `DROP` or `ALTER` names, as the statement reader's keys spell it.
fn routine_kind(statement: &Map<String, Value>) -> String {
    field(statement, "kind")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Whether the function is `STRICT`, from its options: its language must be SQL, and each other option the body, the NULL-input behaviour or the volatility, each at most once.
fn options(created: &Map<String, Value>) -> Result<bool, Refusal> {
    let refusal = |reason: String| refused("create_function", reason);
    let words: Vec<&str> = list(created, "options")
        .iter()
        .map(|option| option_word(option).unwrap_or_default())
        .collect();
    for word in &words {
        let known = ROUTINE_OPTIONS.contains(word)
            || NULL_INPUT_OPTIONS.contains(word)
            || VOLATILITY_OPTIONS.contains(word);
        if !known {
            return Err(refusal(format!(
                "no rule converts a function with `{word}`"
            )));
        }
    }
    let count = |set: &[&str]| words.iter().filter(|word| set.contains(word)).count();
    if count(NULL_INPUT_OPTIONS) > 1
        || count(VOLATILITY_OPTIONS) > 1
        || ROUTINE_OPTIONS.iter().any(|option| count(&[option]) > 1)
    {
        return Err(outside_options());
    }
    let sql_body = field(created, "body")
        .as_object()
        .is_some_and(|body| body.contains_key("Return") || body.contains_key("Statements"));
    match field(created, "language").as_str() {
        Some(SQL_LANGUAGE) => {}
        None if sql_body => {}
        language => {
            return Err(refusal(format!(
                "no rule converts a function in language `{}`",
                language.unwrap_or_default()
            )));
        }
    }
    Ok(words.contains(&STRICT_OPTION))
}

/// The refusal of options PostgreSQL rejects as conflicting or redundant.
fn outside_options() -> Refusal {
    refused(
        "create_function",
        "PostgreSQL rejects a function option given twice or with a conflicting one".to_owned(),
    )
}

/// The NULL-input behaviour `ALTER FUNCTION` sets: exactly one `STRICT` or `CALLED ON NULL INPUT`.
fn null_input(changes: &[Value]) -> Result<bool, Refusal> {
    let words: Vec<&str> = changes
        .iter()
        .map(|change| option_word(change).unwrap_or_default())
        .collect();
    match words.as_slice() {
        [word] if NULL_INPUT_OPTIONS.contains(word) => Ok(*word == STRICT_OPTION),
        _ => Err(refused(
            "alter_object",
            "no rule converts this ALTER FUNCTION: only one NULL-input behaviour".to_owned(),
        )),
    }
}

/// The keyword of an option written as a tuple, as `(STRICT)` or `(LANGUAGE 'sql')` are.
fn option_word(option: &Value) -> Option<&str> {
    option
        .get("tuple")?
        .get("expressions")?
        .get(0)?
        .get("var")?
        .get("this")?
        .as_str()
}

/// The parameters, each named, `IN` and of a type DuckDB holds as PostgreSQL does; names distinct, as PostgreSQL requires.
fn parameters(nodes: &[Value]) -> Result<(Columns, Vec<Option<Pseudo>>), Refusal> {
    let mut parameters: Columns = Vec::new();
    let mut kinds: Vec<Option<Pseudo>> = Vec::new();
    for node in nodes {
        let parameter = understood(node, "parameter", &["name", "data_type", "mode"])?;
        if !matches!(field(parameter, "mode").as_str(), None | Some("In")) {
            return Err(refused(
                "parameter",
                "no rule converts an OUT, INOUT or VARIADIC parameter".to_owned(),
            ));
        }
        let name = match field(parameter, "name") {
            Value::Null => {
                return Err(refused(
                    "parameter",
                    "no rule converts an unnamed parameter, which the body reads as $n".to_owned(),
                ));
            }
            name => identifier(name)?,
        };
        if parameters.iter().any(|(existing, _)| *existing == name) {
            return Err(refused(
                "parameter",
                format!("PostgreSQL rejects a second parameter named `{name}`"),
            ));
        }
        let data_type = field(parameter, "data_type");
        let kind = pseudo(data_type);
        let declared = match kind {
            Some(_) => PostgresType::Null,
            None => signature_type(data_type)?,
        };
        parameters.push((name, declared));
        kinds.push(kind);
    }
    Ok((parameters, kinds))
}

/// Whether a polymorphic SQL function can be created: the catalog keeps its body, which each call converts inline with the types its arguments resolve, so the statement itself has nothing to run. Refused where the result's pseudo-type has no parameter of its family to resolve it, which PostgreSQL rejects, and for `OR REPLACE`, whose earlier calls a view may hold.
fn generic_creatable(
    name: &str,
    generic: &Generic,
    created: &Map<String, Value>,
    catalog: &Catalog,
) -> Result<(), Refusal> {
    if let Some(kind) = generic.returns
        && !generic.parameters.iter().flatten().any(|parameter| {
            parameter.compatible() == kind.compatible() && (!kind.ranged() || parameter.ranged())
        })
    {
        return Err(outside(
            "create_function",
            "PostgreSQL rejects a polymorphic result no argument of its family resolves".to_owned(),
        ));
    }
    if created.get("or_replace") == Some(&Value::Bool(true)) {
        return Err(refused(
            "create_function",
            "no rule converts CREATE OR REPLACE of a polymorphic function".to_owned(),
        ));
    }
    free_name(name, catalog)
}

/// The polymorphic pseudo-type a parameter or result type names, `None` for any other type.
fn pseudo(node: &Value) -> Option<Pseudo> {
    if node.get("data_type").and_then(Value::as_str) != Some("custom") {
        return None;
    }
    let name = node.get("name").and_then(Value::as_str)?;
    PSEUDO_TYPES
        .iter()
        .find(|(pseudo, _)| pseudo.eq_ignore_ascii_case(name))
        .map(|(_, kind)| *kind)
}

/// Whether a result type names `named`, a pseudo-type the parser reads as a custom type: `void`, whose function evaluates its body and returns NULL, or `record`.
fn named_type(node: &Value, named: PostgresType) -> bool {
    node.get("data_type").and_then(Value::as_str) == Some("custom")
        && node
            .get("name")
            .and_then(Value::as_str)
            .zip(named.regtype())
            .is_some_and(|(name, named)| name.eq_ignore_ascii_case(named))
}

/// A parameter or result type DuckDB holds, orders and returns as PostgreSQL does.
fn signature_type(node: &Value) -> Result<PostgresType, Refusal> {
    match cast_target(node)? {
        CastTarget::Exact(data_type) if STORED_TYPES.contains(&data_type) => Ok(data_type),
        target => Err(refused(
            "data_type",
            format!(
                "no rule converts a function taking or returning {}",
                target.name()
            ),
        )),
    }
}

/// The one expression a SQL body returns: `RETURN expression`, a string holding `SELECT expression`, or `BEGIN ATOMIC` holding one such `SELECT` or `RETURN`.
fn body_expression(body: &Value) -> Result<Value, Refusal> {
    match body_columns(body)?.as_slice() {
        [expression] => Ok(expression.clone()),
        _ => Err(body_refusal()),
    }
}

/// Why a body is refused: it is no `RETURN` or lone `SELECT` without FROM.
fn body_refusal() -> Refusal {
    refused(
        "create_function",
        "no rule converts a body other than one result expression: RETURN, or a lone SELECT without FROM".to_owned(),
    )
}

/// The expressions a SQL body returns: `RETURN expression`, a string holding a `SELECT` of expressions without FROM, or `BEGIN ATOMIC` holding one such `SELECT` or `RETURN`.
fn body_columns(body: &Value) -> Result<Vec<Value>, Refusal> {
    let refusal = body_refusal;
    let body = body.as_object().ok_or_else(refusal)?;
    let statement = match (
        body.get("Return"),
        body.get("StringLiteral"),
        body.get("Statements"),
    ) {
        (Some(expression), _, _) => return Ok(vec![expression.clone()]),
        (_, Some(Value::String(text)), _) => {
            let parsed = parse(text).map_err(|_| refusal())?;
            match (parsed.gaps.is_empty(), parsed.statements.as_slice()) {
                (true, [statement]) => serde_json::to_value(statement).map_err(|_| refusal())?,
                _ => return Err(refusal()),
            }
        }
        (_, _, Some(Value::Array(statements))) => match statements.as_slice() {
            [statement] => statement.clone(),
            _ => return Err(refusal()),
        },
        _ => return Err(refusal()),
    };
    match node_kind(&statement) {
        Some((RETURN_NODE, expression)) => Ok(vec![expression.clone()]),
        Some(("select", select)) => {
            let select = understood(select, "select", &["expressions"]).map_err(|_| refusal())?;
            let items = list(select, "expressions");
            if items.is_empty() {
                return Err(refusal());
            }
            items
                .iter()
                .map(|item| match node_kind(item) {
                    Some(("alias", alias)) => alias.get("this").cloned().ok_or_else(refusal),
                    _ => Ok(item.clone()),
                })
                .collect()
        }
        _ => Err(refusal()),
    }
}

/// The index of the function a signature names, `name` or `name(argument types)`, among the script's; refused for any other, so a built-in is never touched.
fn named_routine(node: &Value, catalog: &Catalog) -> Result<usize, Refusal> {
    let (kind, payload) = node_kind(node).unwrap_or(("", node));
    let dotted = match kind {
        "dot" => {
            let schema = payload.get("this").and_then(|this| this.get("identifier"));
            schema
                .and_then(|schema| schema.get("name")?.as_str())
                .zip(
                    payload
                        .get("field")
                        .and_then(|field| field.get("name")?.as_str()),
                )
                .map(|(schema, name)| format!("{schema}.{name}"))
        }
        _ => None,
    };
    let name = dotted.unwrap_or_else(|| {
        payload
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    });
    let name = name
        .strip_prefix(&format!("{PUBLIC_SCHEMA}."))
        .unwrap_or(&name);
    let Some(index) = catalog
        .routines
        .iter()
        .position(|routine| routine.name == name)
    else {
        return Err(refused(
            "function",
            format!("this script doesn't define function `{name}`"),
        ));
    };
    if catalog.routines[index].generic.is_some() {
        return Err(refused(
            "function",
            format!(
                "no rule alters or drops the polymorphic function `{name}`, whose calls convert inline"
            ),
        ));
    }
    if kind == FUNCTION_NODE && payload.get("args").is_some() {
        let types: Vec<PostgresType> = payload
            .get("args")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(argument_type)
            .collect::<Result<_, _>>()?;
        let declared: Vec<PostgresType> = catalog.routines[index]
            .parameters
            .iter()
            .map(|(_, data_type)| *data_type)
            .collect();
        if types != declared {
            return Err(refused(
                "function",
                format!("`{name}` takes other argument types than the signature names"),
            ));
        }
    }
    Ok(index)
}

/// The type of one argument of a signature: `type`, `name type` or `IN [name] type`.
fn argument_type(node: &Value) -> Result<PostgresType, Refusal> {
    match node_kind(node) {
        Some(("data_type", data_type)) => signature_type(data_type),
        Some(("column_def", column)) => {
            signature_type(column.get("data_type").unwrap_or(&Value::Null))
        }
        Some(("tuple", tuple)) => match tuple
            .get("expressions")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
        {
            [mode, argument]
                if mode
                    .get("var")
                    .and_then(|var| var.get("this"))
                    .and_then(Value::as_str)
                    == Some(IN_MODE) =>
            {
                argument_type(argument)
            }
            _ => Err(refused(
                "function",
                "no rule reads an OUT, INOUT or VARIADIC argument in a signature".to_owned(),
            )),
        },
        _ => Err(refused(
            "function",
            "no rule reads this argument of a signature".to_owned(),
        )),
    }
}

/// Whether any of `nodes` reads the column `name` on every evaluation, as `reads` judges each.
fn read_by_any(nodes: &[Value], name: &str) -> bool {
    nodes.iter().any(|node| reads(node, name))
}

/// Whether `node` reads the column `name` on every evaluation: as itself, through operators that evaluate each operand, or as the array a subscript reads, which PostgreSQL evaluates before its subscripts.
fn reads(node: &Value, name: &str) -> bool {
    match node_kind(node) {
        Some(("column", column)) => column.as_object().is_some_and(|column| {
            field(column, "table").is_null()
                && identifier(field(column, "name")).is_ok_and(|read| read == name)
        }),
        Some((kind, payload)) if EAGER_KINDS.contains(&kind) => reads_within(payload, name),
        Some(("subscript", payload)) => reads(field_of(payload, "this"), name),
        _ => false,
    }
}

/// The field `key` of a node's payload, or JSON null.
fn field_of<'a>(payload: &'a Value, key: &str) -> &'a Value {
    payload.get(key).unwrap_or(&Value::Null)
}

/// Whether some expression within `payload`, an eager node's fields, reads `name` on every evaluation.
fn reads_within(payload: &Value, name: &str) -> bool {
    match payload {
        Value::Array(items) => items.iter().any(|item| reads_within(item, name)),
        Value::Object(_) if node_kind(payload).is_some() => reads(payload, name),
        Value::Object(fields) => fields.values().any(|value| reads_within(value, name)),
        _ => false,
    }
}
