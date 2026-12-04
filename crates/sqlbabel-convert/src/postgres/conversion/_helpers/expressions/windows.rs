//! Window calls: ranking, offset and value functions and aggregates over a window, with PostgreSQL's NULL ordering and frames written out.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::{quoted_text, typed};
use crate::postgres::conversion::_helpers::expressions::strings::literal_integer;
use crate::postgres::conversion::_helpers::functions::aggregates::window_aggregate;
use crate::postgres::conversion::_helpers::functions::calls::argument_families;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside_function, refused_function, understood,
};
use crate::postgres::conversion::constants::{
    AGGREGATE_CALL_KIND, AGGREGATE_NAMES, GROUPS_FRAME, HYPOTHETICAL_AGGREGATES,
    MAX_FRAME_OFFSET_DIGITS, MAX_LAG_OPTIONS, RANGE_FRAME, ROW_ORDER_DIVERGENCE, ROW_ORDER_ERROR,
    ROWS_FRAME, WINDOW_ONLY_FUNCTIONS, WINDOW_RULE,
};
use crate::postgres::conversion::models::{Emitted, PostgresType};

/// A window's keys as DuckDB SQL: `PARTITION BY` and `ORDER BY`, and the order keys alone for the tie test.
struct Keys {
    partition: Vec<String>,
    order: Vec<String>,
    ordered: Vec<String>,
}

impl Keys {
    /// `PARTITION BY ... ORDER BY ...`, either part left out when empty.
    fn spec(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.partition.is_empty() {
            parts.push(format!("PARTITION BY {}", self.partition.join(", ")));
        }
        if !self.order.is_empty() {
            parts.push(format!("ORDER BY {}", self.order.join(", ")));
        }
        parts.join(" ")
    }

    /// SQL true where the row's partition holds rows tied on every order key, whose order neither engine fixes.
    fn ties(&self) -> String {
        let partition = match self.partition.is_empty() {
            true => String::new(),
            false => format!("PARTITION BY {}", self.partition.join(", ")),
        };
        let fields: Vec<String> = self
            .ordered
            .iter()
            .enumerate()
            .map(|(index, key)| format!("'k{index}': {key}"))
            .collect();
        match fields.is_empty() {
            true => format!("count(*) OVER ({partition}) > 1"),
            false => format!(
                "count(*) OVER ({partition}) > count(DISTINCT {{{}}}) OVER ({partition})",
                fields.join(", ")
            ),
        }
    }
}

/// `function(...) OVER (...)` as DuckDB SQL with its PostgreSQL type.
pub(crate) fn window(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let window = understood(payload, "window_function", &["this", "over"])?;
    let (kind, call) = node_kind(field(window, "this")).unwrap_or(("function", &Value::Null));
    let name = call
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !site.windows {
        return Err(outside_function(
            &name,
            format!(
                "PostgreSQL rejects {name} OVER here: window calls may appear only in the select list and ORDER BY, outside other window calls"
            ),
        ));
    }
    let _rule = site.log.rule(WINDOW_RULE);
    let inner = Site {
        windows: false,
        outputs: false,
        ..site
    };
    let over = definition(field(window, "over"), site)?;
    let keys = keys(over, inner, &name)?;
    let frame = frame(field(over, "frame"), &keys, &name)?;
    let written = format!(
        " OVER ({})",
        [keys.spec(), frame.0.clone()].join(" ").trim()
    );
    let ranked = HYPOTHETICAL_AGGREGATES.contains(&name.as_str());
    if kind == AGGREGATE_CALL_KIND || (AGGREGATE_NAMES.contains(&name.as_str()) && !ranked) {
        let value = window_aggregate(call, inner, &written)?;
        return Ok(match frame.1 {
            true => guarded(value, &keys, site),
            false => value,
        });
    }
    let call = understood(
        call,
        "function",
        &[
            "name",
            "args",
            "set_quantifier",
            "use_bracket_syntax",
            "no_parens",
            "quoted",
        ],
    )?;
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Err(outside_function(
            &name,
            format!("PostgreSQL rejects DISTINCT in the window function {name}"),
        ));
    }
    let args: Vec<Emitted> = list(call, "args")
        .iter()
        .map(|argument| expression(argument, inner))
        .collect::<Result<_, _>>()?;
    site.log.call(&name, argument_families(&args));
    let ranking = matches!(
        name.as_str(),
        "rank" | "dense_rank" | "percent_rank" | "cume_dist" | "row_number" | "ntile"
    );
    if ranking && !frame.0.is_empty() {
        return Err(refused_function(
            &name,
            format!("no rule converts {name} over a written frame, which it ignores"),
        ));
    }
    let spec = format!(" OVER ({})", keys.spec().trim());
    use PostgresType as T;
    let value = match (name.as_str(), args.as_slice()) {
        ("rank" | "dense_rank", []) => {
            return Ok(typed(format!("{name}(){spec}"), T::BigInt));
        }
        ("percent_rank" | "cume_dist", []) => {
            return Ok(typed(format!("{name}(){spec}"), T::Double));
        }
        ("row_number", []) => typed(format!("row_number(){spec}"), T::BigInt),
        ("ntile", [buckets]) => match literal_integer(buckets) {
            Some(count) if (1..=i64::from(i32::MAX)).contains(&count) => {
                typed(format!("CAST(ntile({count}){spec} AS INTEGER)"), T::Integer)
            }
            Some(count) if (i64::from(i32::MIN)..=0).contains(&count) => {
                return Ok(typed(
                    format!(
                        "CAST(error({}) AS INTEGER)",
                        rejected("argument of ntile must be greater than zero")
                    ),
                    T::Integer,
                ));
            }
            _ => {
                return Err(refused_function(
                    &name,
                    "no rule converts ntile of anything but a positive integer literal".to_owned(),
                ));
            }
        },
        ("lag" | "lead", [input, rest @ ..]) if rest.len() <= MAX_LAG_OPTIONS => {
            let mut sql = vec![input.sql.clone()];
            if let Some(offset) = rest.first() {
                match literal_integer(offset) {
                    Some(count) if (0..=i64::from(i32::MAX)).contains(&count) => {
                        sql.push(count.to_string());
                    }
                    _ => {
                        return Err(refused_function(
                            &name,
                            format!(
                                "no rule converts {name} with an offset other than a non-negative integer literal"
                            ),
                        ));
                    }
                }
            }
            if let Some(default) = rest.get(1) {
                if default.data_type != input.data_type || default.literal.is_none() {
                    return Err(refused_function(
                        &name,
                        format!(
                            "no rule converts {name} with a default other than a literal of its value's type"
                        ),
                    ));
                }
                sql.push(default.sql.clone());
            }
            Emitted {
                sql: format!("{name}({}){spec}", sql.join(", ")),
                literal: None,
                data_type: input.data_type.passed_through(),
            }
        }
        ("first_value" | "last_value", [input]) => Emitted {
            sql: format!("{name}({}){written}", input.sql),
            literal: None,
            data_type: input.data_type.passed_through(),
        },
        ("nth_value", [input, position]) => match literal_integer(position) {
            Some(count) if (1..=i64::from(i32::MAX)).contains(&count) => Emitted {
                sql: format!("nth_value({}, {count}){written}", input.sql),
                literal: None,
                data_type: input.data_type.passed_through(),
            },
            Some(count) if (i64::from(i32::MIN)..=0).contains(&count) => {
                return Ok(Emitted {
                    sql: format!(
                        "CAST(error({}) AS {})",
                        rejected("argument of nth_value must be greater than zero"),
                        input.data_type.duckdb_name()
                    ),
                    literal: None,
                    ..input.clone()
                });
            }
            _ => {
                return Err(refused_function(
                    &name,
                    "no rule converts nth_value of anything but a positive integer literal"
                        .to_owned(),
                ));
            }
        },
        _ if WINDOW_ONLY_FUNCTIONS.contains(&name.as_str()) => {
            return Err(outside_function(
                &name,
                format!("PostgreSQL has no {name} of these arguments"),
            ));
        }
        _ => {
            return Err(refused_function(
                &name,
                format!("no rule converts {name} as a window function"),
            ));
        }
    };
    if value.data_type == T::Null {
        return Err(refused_function(
            &name,
            format!("no rule types {name} of a bare NULL as PostgreSQL does"),
        ));
    }
    Ok(guarded(value, &keys, site))
}

/// `value` behind the tie test of its window: it reads rows in an order that rows tied on every key leave open.
fn guarded(value: Emitted, keys: &Keys, site: Site<'_>) -> Emitted {
    site.log.divergence(ROW_ORDER_DIVERGENCE, "node:window");
    Emitted {
        sql: format!(
            "(CASE WHEN {} THEN CAST(error({}) AS {}) ELSE {} END)",
            keys.ties(),
            quoted_text(&format!("{ROW_ORDER_DIVERGENCE}: {ROW_ORDER_ERROR}")),
            value.data_type.duckdb_name(),
            value.sql
        ),
        literal: None,
        ..value
    }
}

/// The window definition `OVER` names: written out, or the block's named window it refers to whole.
fn definition<'a>(
    over: &'a Value,
    site: Site<'a>,
) -> Result<&'a serde_json::Map<String, Value>, Refusal> {
    let written = understood(
        over,
        "over",
        &["window_name", "partition_by", "order_by", "frame", "alias"],
    )?;
    let Value::Null = field(written, "window_name") else {
        let name = identifier(field(written, "window_name"))?;
        let bare = ["partition_by", "order_by"]
            .iter()
            .all(|part| list(written, part).is_empty())
            && field(written, "frame").is_null();
        let found = site
            .scope
            .windows
            .iter()
            .find(|(window, _)| *window == name);
        return match (bare, found) {
            (true, Some((_, spec))) => understood(
                spec,
                "window",
                &["window_name", "partition_by", "order_by", "frame", "alias"],
            ),
            (false, _) => Err(refused_function(
                "window",
                "no rule converts a window that extends a named window".to_owned(),
            )),
            (true, None) => Err(outside_function(
                "window",
                format!("PostgreSQL rejects OVER `{name}`, which names no window of the query"),
            )),
        };
    };
    Ok(written)
}

/// The partition and order keys, each order key with PostgreSQL's NULL ordering written out.
fn keys(
    over: &serde_json::Map<String, Value>,
    site: Site<'_>,
    name: &str,
) -> Result<Keys, Refusal> {
    let sortable = |key: &Emitted| {
        let data_type = key.data_type;
        let fits = data_type.is_integral()
            || matches!(data_type, PostgresType::Numeric { declared: true, .. })
            || matches!(
                data_type,
                PostgresType::Text
                    | PostgresType::Varchar
                    | PostgresType::Name
                    | PostgresType::Boolean
                    | PostgresType::Date
            );
        match fits && key.literal.is_none() {
            true => Ok(()),
            false => Err(refused_function(
                name,
                format!(
                    "no rule converts a window keyed by {}, whose equal values or order PostgreSQL may read otherwise",
                    data_type.name()
                ),
            )),
        }
    };
    let mut keys = Keys {
        partition: Vec::new(),
        order: Vec::new(),
        ordered: Vec::new(),
    };
    for node in list(over, "partition_by") {
        let key = expression(node, site)?;
        sortable(&key)?;
        keys.partition.push(key.sql);
    }
    for ordered in list(over, "order_by") {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let key = expression(field(ordered, "this"), site)?;
        sortable(&key)?;
        let desc = flag(ordered, "desc");
        let nulls_first = field(ordered, "nulls_first").as_bool().unwrap_or(desc);
        keys.order.push(format!(
            "{} {} NULLS {}",
            key.sql,
            if desc { "DESC" } else { "ASC" },
            if nulls_first { "FIRST" } else { "LAST" }
        ));
        keys.ordered.push(key.sql);
    }
    Ok(keys)
}

/// A written frame as DuckDB SQL, empty for the default, and whether its rows depend on the order of rows tied on every key.
fn frame(node: &Value, keys: &Keys, name: &str) -> Result<(String, bool), Refusal> {
    if node.is_null() {
        return Ok((String::new(), false));
    }
    let frame = understood(
        node,
        "frame",
        &["kind", "start", "end", "exclude", "kind_text"],
    )?;
    let refusal = |why: &str| refused_function(name, format!("no rule converts a frame {why}"));
    let kind = field(frame, "kind").as_str().unwrap_or_default();
    let offset_kind = match kind {
        "Rows" => ROWS_FRAME,
        "Range" => RANGE_FRAME,
        "Groups" => GROUPS_FRAME,
        _ => return Err(refusal("of this kind")),
    };
    let bound = |node: &Value, start: bool| -> Result<(String, bool), Refusal> {
        if let Some(word) = node.as_str() {
            return match (word, start) {
                ("UnboundedPreceding", true) => Ok(("UNBOUNDED PRECEDING".to_owned(), false)),
                ("UnboundedFollowing", false) => Ok(("UNBOUNDED FOLLOWING".to_owned(), false)),
                ("CurrentRow", _) => Ok(("CURRENT ROW".to_owned(), false)),
                _ => Err(refusal("with this bound")),
            };
        }
        let (side, offset) = match node_kind(node) {
            Some(("Preceding", offset)) => ("PRECEDING", offset),
            Some(("Following", offset)) => ("FOLLOWING", offset),
            _ => return Err(refusal("with this bound")),
        };
        let Some(("literal", literal)) = node_kind(offset) else {
            return Err(refusal("whose offset is not an integer literal"));
        };
        let digits = literal
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let valid = literal.get("literal_type").and_then(Value::as_str) == Some("number")
            && !digits.is_empty()
            && digits.len() <= MAX_FRAME_OFFSET_DIGITS
            && digits.bytes().all(|byte| byte.is_ascii_digit());
        if !valid {
            return Err(refusal(
                "whose offset is not a non-negative integer literal below 10^9",
            ));
        }
        Ok((format!("{digits} {side}"), true))
    };
    let (start, start_offset) = bound(field(frame, "start"), true)?;
    let (end, end_offset) = match field(frame, "end") {
        Value::Null => ("CURRENT ROW".to_owned(), false),
        end => bound(end, false)?,
    };
    if offset_kind == RANGE_FRAME && (start_offset || end_offset) {
        return Err(refusal("of RANGE with an offset"));
    }
    if offset_kind != ROWS_FRAME && keys.order.is_empty() && (start_offset || end_offset) {
        return Err(refusal("with an offset over a window without ORDER BY"));
    }
    let exclude = match field(frame, "exclude").as_str() {
        None | Some("NoOthers") => "",
        Some("CurrentRow") => " EXCLUDE CURRENT ROW",
        Some("Group") => " EXCLUDE GROUP",
        Some("Ties") => " EXCLUDE TIES",
        Some(_) => return Err(refusal("with this EXCLUDE")),
    };
    let order_dependent = offset_kind == ROWS_FRAME;
    Ok((
        format!("{offset_kind} BETWEEN {start} AND {end}{exclude}"),
        order_dependent,
    ))
}
