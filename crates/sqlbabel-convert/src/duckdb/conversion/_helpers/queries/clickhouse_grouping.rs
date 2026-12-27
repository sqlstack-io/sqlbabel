//! GROUP BY over input columns, as plain keys or as grouping sets written out from GROUPING SETS, ROLLUP and CUBE, with `grouping` and the order such a result has.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, column_of, literal, predicate, unsupported,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_aggregates::{
    aggregate, is_aggregate,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_orders::positioned;
use crate::duckdb::conversion::_helpers::queries::clickhouse_results::holds_aggregate;
use crate::duckdb::conversion::_helpers::support::guard_tests::group_guard;
use crate::duckdb::conversion::_helpers::support::open_input::input_open;
use crate::duckdb::conversion::_helpers::support::scope::Scope;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, understood,
};
use crate::duckdb::conversion::constants::{
    CLICKHOUSE_GROUPING_CALL, CLICKHOUSE_GROUPING_SETS, CLICKHOUSE_TOTALS_HAVING,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// The most keys a CUBE may name: it groups by every subset of them.
const MAX_CUBE_KEYS: usize = 4;
/// The most arguments a grouping call takes: one bit each within a BIGINT.
const MAX_GROUPING_ARGS: usize = 63;

/// One SELECT's GROUP BY.
pub(crate) struct Grouping {
    /// Every key column, in the order the clause first names it.
    pub(crate) keys: Vec<String>,
    /// Each grouping set as the keys it holds, repeated as often as the clause repeats it.
    sets: Vec<Vec<String>>,
    /// Whether the clause names grouping sets, under which a key its set leaves out reads NULL.
    pub(crate) nested: bool,
}

impl Grouping {
    /// The GROUP BY payload's keys and sets: plain keys, each an input column or the position of a SELECT item naming one, beside at most one GROUPING SETS, ROLLUP or CUBE, whose every set holds the plain keys too.
    pub(crate) fn of(group: &Value, select: &Payload, scope: &Scope) -> Result<Self, Refusal> {
        let group = understood(group, "group_by", &["expressions"])?;
        let name = |node: &Value| -> Result<String, Refusal> {
            let node = node.get("paren").map_or(node, |paren| &paren["this"]);
            let item = positioned(node, select, &scope.columns)?;
            Ok(
                column_of(item.as_ref().unwrap_or(node), scope, unsupported)?
                    .0
                    .clone(),
            )
        };
        let mut plain: Vec<String> = Vec::new();
        let mut sets: Option<Vec<Vec<String>>> = None;
        for expression in list(group, "expressions") {
            match node_kind(expression) {
                Some((kind @ ("grouping_sets" | "rollup" | "cube"), payload)) if sets.is_none() => {
                    sets = Some(expanded(kind, payload, &name)?);
                }
                _ => plain.push(name(expression)?),
            }
        }
        match sets {
            None => Self::new(vec![plain], false),
            Some(sets) => Self::new(
                sets.into_iter()
                    .map(|set| plain.iter().cloned().chain(set).collect())
                    .collect(),
                true,
            ),
        }
    }

    /// The grouping of `sets`, refused when it names no key.
    fn new(sets: Vec<Vec<String>>, nested: bool) -> Result<Self, Refusal> {
        let mut keys: Vec<String> = Vec::new();
        for key in sets.iter().flatten() {
            if !keys.iter().any(|k| k.eq_ignore_ascii_case(key)) {
                keys.push(key.clone());
            }
        }
        if keys.is_empty() {
            return Err(unsupported("group_by"));
        }
        Ok(Self { keys, sets, nested })
    }

    /// Whether `name` is a key.
    pub(crate) fn is_key(&self, name: &str) -> bool {
        self.keys.iter().any(|key| key.eq_ignore_ascii_case(name))
    }

    /// The GROUP BY clause, with every grouping set written out.
    fn clause(&self, input: &Input) -> Result<String, Refusal> {
        let columns = |keys: &[String]| -> Result<String, Refusal> {
            Ok(keys
                .iter()
                .map(|key| input.column_sql(key))
                .collect::<Result<Vec<_>, _>>()?
                .join(", "))
        };
        if !self.nested {
            return Ok(format!(" GROUP BY {}", columns(&self.keys)?));
        }
        let sets = self
            .sets
            .iter()
            .map(|set| Ok(format!("({})", columns(set)?)))
            .collect::<Result<Vec<_>, Refusal>>()?;
        Ok(format!("{CLICKHOUSE_GROUPING_SETS}{})", sets.join(", ")))
    }

    /// Whether a grouping set is empty, which DuckDB answers with a row even over no rows and ClickHouse does not.
    fn totals(&self) -> bool {
        self.sets.iter().any(Vec::is_empty)
    }

    /// Whether every column `node` reads outside its aggregates, `grouping` calls and lambda parameters is a key.
    pub(crate) fn reads_keys(&self, node: &Value, scope: &Scope) -> bool {
        self.keyed(node, scope, &[])
    }

    fn keyed(&self, node: &Value, scope: &Scope, bound: &[String]) -> bool {
        if is_aggregate(node) || grouping_args(node).is_some() {
            return true;
        }
        if let Some(column) = node.get("column") {
            let parameter = column["table"].is_null()
                && identifier(&column["name"])
                    .is_ok_and(|name| bound.iter().any(|b| b.eq_ignore_ascii_case(&name)));
            return parameter
                || column_of(node, scope, unsupported).is_ok_and(|(name, _)| self.is_key(name));
        }
        if let Some(lambda) = node.get("lambda") {
            let mut inner = bound.to_vec();
            for parameter in list_of(&lambda["parameters"]) {
                match identifier(parameter) {
                    Ok(name) => inner.push(name),
                    Err(_) => return false,
                }
            }
            return self.keyed(&lambda["body"], scope, &inner);
        }
        match node {
            Value::Object(fields) => fields.iter().all(|(kind, value)| {
                matches!(kind.as_str(), "span")
                    || (!matches!(kind.as_str(), "subquery" | "select" | "window_function")
                        && self.keyed(value, scope, bound))
            }),
            Value::Array(items) => items.iter().all(|item| self.keyed(item, scope, bound)),
            _ => true,
        }
    }

    /// The keys a HAVING condition keeps only where they are NULL, through `IS NULL` tests joined by AND; each holds one value in every row left, so it orders like an ordered key.
    pub(crate) fn null_keys(&self, having: &Value, scope: &Scope) -> Vec<String> {
        let mut keys: Vec<String> = Vec::new();
        let mut pending: Vec<&Value> = vec![&having["this"]];
        while let Some(node) = pending.pop() {
            if let Some(and) = node.get("and") {
                pending.extend([&and["left"], &and["right"]]);
            } else if let Some(paren) = node.get("paren") {
                pending.push(&paren["this"]);
            } else if let Some(test) = node.get("is_null")
                && !test["not"].as_bool().unwrap_or_default()
                && let Ok((name, _)) = column_of(&test["this"], scope, unsupported)
                && self.is_key(name)
            {
                keys.push(name.clone());
            }
        }
        keys
    }

    /// Whether ordering on the key `columns` and on `marks`, the arguments of each ordered `grouping` call, orders the result fully: each set's keys are all ordered, and any two different sets differ in some ordered `grouping` bit. Repeated sets give identical rows.
    pub(crate) fn ordered(&self, columns: &[String], marks: &[Vec<String>]) -> bool {
        let bits: Vec<&String> = marks.iter().flatten().collect();
        for (i, a) in self.sets.iter().enumerate() {
            if !a.iter().all(|key| holds(columns, key)) {
                return false;
            }
            for b in &self.sets[i + 1..] {
                let same = a.iter().all(|key| holds(b, key)) && b.iter().all(|key| holds(a, key));
                if !same && !bits.iter().any(|key| holds(a, key) != holds(b, key)) {
                    return false;
                }
            }
        }
        true
    }

    /// An empty input can produce a different grand total unless HAVING excludes empty groups.
    pub(crate) fn tail(
        &self,
        (having, filtered): (&Value, bool),
        shadowed: &[String],
        input: &Input,
        log: &ProvenanceLog,
    ) -> Result<String, Refusal> {
        if shadowed.iter().any(|name| self.is_key(name)) {
            return Err(unsupported("shadowed group key"));
        }
        let condition = if having.is_null() {
            None
        } else {
            Some(field(understood(having, "having", &["this"])?, "this"))
        };
        let mut tail = self.clause(input)?;
        if let Some((prefix, residual)) = condition.and_then(group_guard) {
            tail.push_str(prefix);
            if let Some(test) = residual {
                tail.push_str(&having_clause(test, self, input, log)?);
            }
            return Ok(tail);
        }
        if self.totals() && (input_open() || input.rows.is_empty() || filtered) {
            return Err(unsupported("grand total over no rows"));
        }
        let mut conditions: Vec<String> = Vec::new();
        if let Some(test) = condition {
            conditions.push(having_clause(test, self, input, log)?);
        }
        if self.totals() {
            conditions.push(CLICKHOUSE_TOTALS_HAVING.to_owned());
        }
        if !conditions.is_empty() {
            tail.push_str(&format!(" HAVING {}", conditions.join(" AND ")));
        }
        Ok(tail)
    }
}

/// The sets a GROUPING SETS, ROLLUP or CUBE payload groups by, each as the keys it holds.
fn expanded(
    kind: &str,
    payload: &Value,
    name: &dyn Fn(&Value) -> Result<String, Refusal>,
) -> Result<Vec<Vec<String>>, Refusal> {
    let elements = list(understood(payload, kind, &["expressions"])?, "expressions");
    let named = || elements.iter().map(name).collect::<Result<Vec<_>, _>>();
    match kind {
        "grouping_sets" => elements.iter().map(|set| grouping_set(set, name)).collect(),
        "rollup" => {
            let named = named()?;
            Ok((0..=named.len())
                .rev()
                .map(|n| named[..n].to_vec())
                .collect())
        }
        "cube" => subsets(named()?),
        _ => Err(unsupported("group_by")),
    }
}

/// Every subset of up to `MAX_CUBE_KEYS` keys, from all of them down to none, each in the keys' order, as CUBE groups by them.
fn subsets(keys: Vec<String>) -> Result<Vec<Vec<String>>, Refusal> {
    if keys.len() > MAX_CUBE_KEYS {
        return Err(unsupported("group_by"));
    }
    let mut sets: Vec<Vec<String>> = Vec::new();
    for mask in (0..1_usize << keys.len()).rev() {
        let mut set: Vec<String> = Vec::new();
        for (i, key) in keys.iter().enumerate() {
            if mask & (1 << (keys.len() - 1 - i)) != 0 {
                set.push(key.clone());
            }
        }
        sets.push(set);
    }
    Ok(sets)
}

/// Whether `set` holds `key`, matched ignoring case as DuckDB does.
fn holds(set: &[String], key: &str) -> bool {
    set.iter().any(|k| k.eq_ignore_ascii_case(key))
}

/// The items of a JSON array, or none.
fn list_of(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// One element of GROUPING SETS as the keys it holds.
fn grouping_set(
    set: &Value,
    name: &dyn Fn(&Value) -> Result<String, Refusal>,
) -> Result<Vec<String>, Refusal> {
    match set.get("tuple") {
        Some(tuple) => list(understood(tuple, "tuple", &["expressions"])?, "expressions")
            .iter()
            .map(name)
            .collect(),
        None => Ok(vec![name(set)?]),
    }
}

/// The arguments of a `grouping` or `grouping_id` call, possibly under casts; `None` for any other node.
pub(crate) fn grouping_args(node: &Value) -> Option<&[Value]> {
    if let Some(cast) = node.get("cast") {
        return grouping_args(&cast["this"]);
    }
    let call = node.get("function")?;
    let name = call["name"].as_str()?.to_ascii_lowercase();
    matches!(name.as_str(), "grouping" | "grouping_id").then(|| list_of(&call["args"]))
}

/// DuckDB's `grouping` and `grouping_id` of the input columns `args`: one bit per argument, the first the highest, set where the row's grouping set leaves that key out; ClickHouse's `grouping` sets the same bits under its standard compatibility, which the statement sets.
pub(crate) fn grouping_call(
    args: &[Value],
    input: &Input,
) -> Result<(String, DuckdbType), Refusal> {
    if args.is_empty() || args.len() > MAX_GROUPING_ARGS {
        return Err(unsupported("grouping"));
    }
    let mut columns: Vec<String> = Vec::new();
    for arg in args {
        columns.push(input.column_sql(&column_of(arg, &input.scope, unsupported)?.0)?);
    }
    Ok((
        format!("{CLICKHOUSE_GROUPING_CALL}{}))", columns.join(", ")),
        DuckdbType::BIGINT,
    ))
}

/// A HAVING condition: a predicate over the keys alone, or one aggregate above an integer literal.
fn having_clause(
    condition: &Value,
    group: &Grouping,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    if !holds_aggregate(condition) && group.reads_keys(condition, &input.scope) {
        return Ok(format!("({})", predicate(condition, input, log)?));
    }
    let cmp = understood(&condition["gt"], "gt", &["left", "right"])?;
    let (sql, ty) = aggregate(field(cmp, "left"), input, log, "")?;
    let Some(Constant::Int(n)) = literal(field(cmp, "right"), log)?.constant else {
        return Err(unsupported("having"));
    };
    if !matches!(ty, DuckdbType::Signed { .. } | DuckdbType::Hugeint) || i64::try_from(n).is_err() {
        return Err(unsupported("having"));
    }
    Ok(format!("({sql} > {n})"))
}
