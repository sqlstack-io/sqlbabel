//! jsonb edits at a `text[]` path: `jsonb_set`, `jsonb_set_lax`, `jsonb_insert` and `#-`, walked as PostgreSQL's `setPath` walks the path: each key in an object, each integer in an array, the containers rebuilt from the innermost out.

use crate::postgres::text_formats::constants::SET_LAX_FUNCTION;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::{guarded, rejected};
use crate::postgres::conversion::_helpers::expressions::json::{as_jsonb, is_keys, keys_sql};
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::texts::array_items;
use crate::postgres::conversion::_helpers::support::tree::refused_function;
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};
use crate::postgres::text_formats::constants::JSON_INDEX_STEP;

/// An edit and what it writes: the value's SQL, and the flag `create` or `insert_after` gives.
struct Change<'a> {
    edit: Edit,
    v: &'a str,
    flag: &'a Flag,
}

/// What an edit does at the path's last step.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    /// `jsonb_set`: replace the value there, or add it where `create` holds.
    Set,
    /// `jsonb_insert`: add the value before, or after, an array element; a key already there raises.
    Insert,
    /// `#-`: remove the value there.
    Delete,
}

/// The path's integer at `k` as `strtol` reads a whole key, NULL for any other text.
fn index(k: &str) -> String {
    format!("TRY_CAST(regexp_extract({k}, '{JSON_INDEX_STEP}', 1) AS INTEGER)")
}

/// A literal key's integer as `strtol` reads the whole key, `None` for any other text.
fn literal_index(key: &str) -> Option<i32> {
    let trimmed = key.trim_start_matches([' ', '\t', '\n', '\r', '\x0B', '\x0C']);
    let digits = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    match !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
        true => {
            let Ok(index) = trimmed.parse::<i32>() else {
                return None;
            };
            Some(index)
        }
        false => None,
    }
}

/// One step of the path, as SQL: its key and the integer the key reads as, NULL for none; `known` holds the integer when the key is a literal.
struct Step {
    k: String,
    i: String,
    known: Option<Option<i32>>,
}

/// Whether `jsonb_set` adds a missing key or element, or `jsonb_insert` adds after the element: a literal, or a boolean's SQL.
enum Flag {
    Literal(bool),
    Column(String),
}

impl Flag {
    /// The flag as a condition.
    fn sql(&self) -> String {
        match self {
            Self::Literal(value) => value.to_string(),
            Self::Column(sql) => sql.clone(),
        }
    }
}

/// The 1-based place in `c`'s members or elements that the step names, NULL where none does.
fn slot(c: &str, step: &Step) -> String {
    let (k, i, n) = (
        &step.k,
        &step.i,
        format!("CAST(json_array_length({c}) AS BIGINT)"),
    );
    format!(
        "CASE json_type({c}) WHEN 'OBJECT' THEN list_position(json_keys({c}), {k}) \
         WHEN 'ARRAY' THEN CASE WHEN {i} >= 0 AND {i} < {n} THEN {i} + 1 WHEN {i} < 0 AND -{i} <= {n} THEN {n} + {i} + 1 END END"
    )
}

/// The members' or elements' values of the container `c`, JSON null kept as JSON.
fn children(c: &str) -> String {
    format!(
        "CASE json_type({c}) WHEN 'OBJECT' THEN json_extract({c}, '$.*') WHEN 'ARRAY' THEN json_extract({c}, '$[*]') END"
    )
}

/// The object `c` with `k` set to `v`, its keys in jsonb's order: shorter first, then bytewise.
fn put(c: &str, k: &str, v: &str) -> String {
    format!(
        "to_json(map_from_entries(list_transform(list_sort(list_transform(map_entries(map_concat(\
         CAST({c} AS MAP(VARCHAR, JSON)), map([{k}], [{v}]))), \
         lambda e: {{'n': strlen(e['key']), 'key': e['key'], 'value': e['value']}})), lambda e: {{'key': e['key'], 'value': e['value']}})))"
    )
}

/// The array `c` with the 0-based element `j` replaced by `v`.
fn replaced(c: &str, j: &str, v: &str) -> String {
    let e = format!("json_extract({c}, '$[*]')");
    format!(
        "to_json(list_concat(list_slice({e}, 1, {j}), [{v}], list_slice({e}, {j} + 2, len({e}))))"
    )
}

/// The last step's edit of the container `c`: of an object by its key, of an array by its index, counted from the end when negative; a literal key that is no integer edits only an object, as an array raises first.
fn last_step(change: &Change<'_>, c: &str, step: &Step) -> String {
    let Change { edit, v, flag } = *change;
    let (k, i) = (&step.k, &step.i);
    let e = format!("json_extract({c}, '$[*]')");
    let n = format!("len({e})");
    let j = format!("CASE WHEN {i} < 0 THEN {n} + {i} ELSE least({i}, {n}) END");
    let front = format!("({i} < -{n} OR {n} = 0)");
    let found = format!("list_contains(json_keys({c}), {k})");
    let within = format!("{i} >= -{n} AND {j} < {n}");
    let (object, array) = match edit {
        Edit::Set => (
            match flag {
                Flag::Literal(true) => put(c, k, v),
                _ => format!(
                    "CASE WHEN {found} OR {} THEN {} ELSE {c} END",
                    flag.sql(),
                    put(c, k, v)
                ),
            },
            format!(
                "CASE WHEN {} AND {front} THEN to_json(list_prepend({v}, {e})) WHEN {within} THEN {} \
                 WHEN {} THEN to_json(list_append({e}, {v})) ELSE {c} END",
                flag.sql(),
                replaced(c, &j, v),
                flag.sql()
            ),
        ),
        Edit::Insert => {
            let (keep, rest) = match flag {
                Flag::Literal(true) => ("1".to_owned(), "2".to_owned()),
                Flag::Literal(false) => ("0".to_owned(), "1".to_owned()),
                Flag::Column(after) => (
                    format!("CASE WHEN {after} THEN 1 ELSE 0 END"),
                    format!("CASE WHEN {after} THEN 2 ELSE 1 END"),
                ),
            };
            (
                format!(
                    "CASE WHEN {found} THEN CAST(error({}) AS JSON) ELSE {} END",
                    rejected("cannot replace existing key"),
                    put(c, k, v)
                ),
                format!(
                    "CASE WHEN {front} THEN to_json(list_prepend({v}, {e})) WHEN {j} < {n} THEN \
                     to_json(list_concat(list_slice({e}, 1, {j} + {keep}), [{v}], list_slice({e}, {j} + {rest}, {n}))) \
                     ELSE to_json(list_append({e}, {v})) END"
                ),
            )
        }
        Edit::Delete => (
            format!(
                "to_json(map_from_entries(list_filter(map_entries(CAST({c} AS MAP(VARCHAR, JSON))), lambda e: e['key'] <> {k})))"
            ),
            format!(
                "CASE WHEN {within} THEN to_json(list_concat(list_slice({e}, 1, {j}), list_slice({e}, {j} + 2, {n}))) ELSE {c} END"
            ),
        ),
    };
    match step.known {
        Some(None) => object,
        _ => format!("CASE json_type({c}) WHEN 'OBJECT' THEN {object} ELSE {array} END"),
    }
}

/// The edit of `x` at the path, with the checks that raise before it: a NULL key, or a key no integer, where the walk reaches it. A literal path of one key edits `x` itself; any other path finds each step's container by descending from `x`, leaves `x` unchanged where the path leaves the containers before its last step, and rebuilds the containers around the last step's edit.
fn walked(
    change: &Change<'_>,
    x: &str,
    p: &str,
    keys: Option<&[Option<String>]>,
) -> (Vec<(String, String)>, String) {
    let null_key = rejected("path element is null");
    let not_integer = rejected("path element is not an integer");
    if let Some(keys) = keys {
        match keys {
            [] => return (Vec::new(), x.to_owned()),
            [Some(key)] => {
                let known = literal_index(key);
                let step = Step {
                    k: quoted_text(key),
                    i: known.map_or("NULL".to_owned(), |index| index.to_string()),
                    known: Some(known),
                };
                let checks = match known {
                    Some(_) => Vec::new(),
                    None => vec![(format!("json_type({x}) = 'ARRAY'"), not_integer)],
                };
                return (checks, last_step(change, x, &step));
            }
            _ => {}
        }
    }
    let q = match keys {
        Some(keys) => {
            let items: Vec<String> = keys
                .iter()
                .map(|key| match key {
                    Some(key) => format!(
                        "{{'k': {}, 'i': {}}}",
                        quoted_text(key),
                        literal_index(key).map_or("NULL".to_owned(), |index| index.to_string())
                    ),
                    None => "{'k': NULL, 'i': NULL}".to_owned(),
                })
                .collect();
            format!(
                "CAST([{}] AS STRUCT(k VARCHAR, i INTEGER)[])",
                items.join(", ")
            )
        }
        None => format!(
            "list_transform({p}, lambda k: {{'k': k, 'i': {}}})",
            index("k")
        ),
    };
    let at = |name: &str| Step {
        k: format!("{name}['k']"),
        i: format!("{name}['i']"),
        known: None,
    };
    let descend = format!(
        "list_reduce(q, lambda cs, s: list_append(cs, ({})[{}]), [{x}])",
        children("cs[-1]"),
        slot("cs[-1]", &at("s"))
    );
    let mut checks: Vec<(String, String)> = Vec::new();
    if keys.is_none_or(|keys| keys.iter().any(Option::is_none)) {
        checks.push((
            "list_bool_or(list_transform(range(1, len(q) + 1), lambda j: cs[j] IS NOT NULL AND q[j]['k'] IS NULL))".to_owned(),
            null_key,
        ));
    }
    if keys.is_none_or(|keys| {
        keys.iter()
            .flatten()
            .any(|key| literal_index(key).is_none())
    }) {
        checks.push((
            "list_bool_or(list_transform(range(1, len(q) + 1), lambda j: json_type(cs[j]) = 'ARRAY' AND q[j]['i'] IS NULL AND q[j]['k'] IS NOT NULL))".to_owned(),
            not_integer,
        ));
    }
    let up = format!(
        "list_reduce(list_reverse(range(1, len(q))), lambda r, l: CASE json_type(cs[l]) WHEN 'OBJECT' THEN {} ELSE {} END, {})",
        put("cs[l]", "q[l]['k']", "r"),
        replaced(
            "cs[l]",
            &format!("({}) - 1", slot("cs[l]", &at("q[l]"))),
            "r"
        ),
        last_step(change, "cs[len(q)]", &at("q[len(q)]"))
    );
    let body = format!(
        "CASE WHEN len(q) = 0 OR NOT list_bool_and(list_transform(cs[1:len(q)], lambda c: coalesce(json_type(c) IN ('OBJECT', 'ARRAY'), false))) THEN {x} ELSE {up} END"
    );
    let inner = guarded(&[], &checks, &body, "JSON");
    (
        Vec::new(),
        format!(
            "list_transform([{q}], lambda q: list_transform([{descend}], lambda cs: {inner})[1])[1]"
        ),
    )
}

/// `jsonb_set`, `jsonb_set_lax` or `jsonb_insert` of converted arguments; `None` for other names.
pub(crate) fn json_path_call(name: &str, values: &[&Emitted]) -> Option<Result<Emitted, Refusal>> {
    let edit = match name {
        "jsonb_set" | "jsonb_set_lax" => Edit::Set,
        "jsonb_insert" => Edit::Insert,
        _ => return None,
    };
    Some(path_call(name, edit, values))
}

/// `x #- path`: `x` without the value at the path.
pub(crate) fn json_delete_path(x: &Emitted, path: &Emitted) -> Result<Emitted, Refusal> {
    path_edit("#-", Edit::Delete, (x, path, None), &Flag::Literal(false))
}

/// One of the three functions, its optional arguments read: `create` or `insert_after`, a boolean, and `jsonb_set_lax`'s literal `null_value_treatment`. A `jsonb_set_lax` value held in a column is NULL on some rows only: those rows take the treatment, the rest the edit.
fn path_call(name: &str, edit: Edit, values: &[&Emitted]) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let unsupported = || {
        refused_function(
            name,
            format!(
                "no rule converts {name} of {}",
                values
                    .iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    };
    let lax = name == SET_LAX_FUNCTION;
    let (x, path, value, flag, treatment) = match values {
        [x, path, value] => (*x, *path, *value, None, None),
        [x, path, value, flag] => (*x, *path, *value, Some(*flag), None),
        [x, path, value, flag, treatment] if lax => {
            (*x, *path, *value, Some(*flag), Some(*treatment))
        }
        _ => return Err(unsupported()),
    };
    let flag_sql = match flag {
        None => Flag::Literal(edit == Edit::Set),
        Some(flag) if flag.data_type != T::Boolean => return Err(unsupported()),
        Some(flag) => match flag.sql.as_str() {
            "TRUE" => Flag::Literal(true),
            "FALSE" => Flag::Literal(false),
            _ => Flag::Column(flag.sql.clone()),
        },
    };
    let treatment = match treatment.map(|treatment| &treatment.literal) {
        None => "use_json_null",
        Some(Some(Literal::Text(text))) => text.as_str(),
        Some(_) => {
            return Err(refused_function(
                name,
                "no rule reads a null_value_treatment that is no string literal".to_owned(),
            ));
        }
    };
    let null = typed("CAST('null' AS JSON)".to_owned(), T::Jsonb);
    let edited = || path_edit(name, edit, (x, path, Some(value)), &flag_sql).map(|e| e.sql);
    if !lax || (value.data_type != T::Null && value.literal.is_some()) {
        let sql = edited()?;
        return Ok(typed(
            guarded(&flags_of(flag, &flag_sql), &[], &sql, "JSON"),
            T::Jsonb,
        ));
    }
    let treated = match treatment {
        "use_json_null" => path_edit(name, edit, (x, path, Some(&null)), &flag_sql)?.sql,
        "delete_key" => path_edit(name, Edit::Delete, (x, path, None), &Flag::Literal(false))?.sql,
        "return_target" => guarded(&[x.clone(), path.clone()], &[], &x.sql, "JSON"),
        "raise_exception" => guarded(
            &[x.clone(), path.clone()],
            &[],
            &format!(
                "CAST(error({}) AS JSON)",
                rejected("JSON value must not be null")
            ),
            "JSON",
        ),
        _ => return Err(unsupported()),
    };
    let sql = if value.data_type == T::Null {
        treated
    } else {
        format!(
            "CASE WHEN {} IS NULL THEN {treated} ELSE {} END",
            value.sql,
            edited()?
        )
    };
    Ok(typed(
        guarded(&flags_of(flag, &flag_sql), &[], &sql, "JSON"),
        T::Jsonb,
    ))
}

/// The flag argument a guard must hold back NULL for: a flag held in a column, else none.
fn flags_of(flag: Option<&Emitted>, flag_sql: &Flag) -> Vec<Emitted> {
    match flag_sql {
        Flag::Column(_) => flag.into_iter().cloned().collect(),
        Flag::Literal(_) => Vec::new(),
    }
}

/// The edit of the jsonb `x` at the `text[]` path, strict in both and in `value`; a scalar `x` raises as PostgreSQL does, and an empty `x` is returned before its path is read where the edit can add nothing.
fn path_edit(
    name: &str,
    edit: Edit,
    (x, path, value): (&Emitted, &Emitted, Option<&Emitted>),
    flag: &Flag,
) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let unsupported = || {
        refused_function(
            name,
            format!(
                "no rule converts {name} of {} and {}",
                x.data_type.name(),
                path.data_type.name()
            ),
        )
    };
    let held = as_jsonb(x).ok_or_else(unsupported)??;
    let new = match value {
        Some(value) => Some(as_jsonb(value).ok_or_else(unsupported)??),
        None => None,
    };
    if !is_keys(path) {
        return Err(unsupported());
    }
    let keys = match &path.literal {
        Some(Literal::Text(text)) => array_items(text),
        _ => None,
    };
    let p = typed(keys_sql(path)?, T::TextArray);
    let v = new
        .as_ref()
        .map_or("NULL".to_owned(), |value| value.sql.clone());
    let change = Change { edit, v: &v, flag };
    let (checks, body) = walked(&change, &held.sql, &p.sql, keys.as_deref());
    let mut body = guarded(&[], &checks, &body, "JSON");
    let empty = format!("CAST({} AS VARCHAR) IN ('[]', '{{}}')", held.sql);
    let unchanged = match (edit, flag) {
        (Edit::Insert, _) | (Edit::Set, Flag::Literal(true)) => None,
        (Edit::Set, Flag::Column(create)) => Some(format!("NOT {create} AND {empty}")),
        _ => Some(empty),
    };
    if let Some(unchanged) = unchanged {
        body = format!("(CASE WHEN {unchanged} THEN {} ELSE {body} END)", held.sql);
    }
    let mut args = vec![x.clone(), path.clone()];
    args.extend(value.cloned());
    let scalar = (
        format!("json_type({}) NOT IN ('OBJECT', 'ARRAY')", held.sql),
        rejected("cannot edit a path in a scalar"),
    );
    Ok(typed(guarded(&args, &[scalar], &body, "JSON"), T::Jsonb))
}
