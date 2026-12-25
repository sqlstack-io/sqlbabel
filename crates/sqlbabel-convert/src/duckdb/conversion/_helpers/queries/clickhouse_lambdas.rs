//! DuckDB's lambdas and list comprehensions over a ClickHouse input, as `arrayMap`, `arrayFilter` and `arrayFold`. Each lambda body converts against the known elements of its list, one row per element, so the checks a conversion makes on known values hold for every element the lambda sees.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, column_of, predicate, scalar, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_raises::{raises, reads_column};
use crate::duckdb::conversion::_helpers::support::scope::Scope;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, understood,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Element, Emitted};

/// What a lambda does with each element.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Apply {
    Transform,
    Filter,
    Reduce,
}

/// A call of `name` whose second argument is a lambda written `lambda x: ...`, the only form DuckDB 2 accepts; `None` where no argument is a lambda.
pub(crate) fn lambda_call(
    name: &str,
    args: &[Value],
    input: &Input,
    log: &ProvenanceLog,
) -> Option<Result<(String, DuckdbType), Refusal>> {
    let lambda = args
        .iter()
        .position(|arg| matches!(node_kind(arg), Some(("lambda", _))))?;
    let apply = match name {
        "list_transform" | "array_transform" | "apply" | "list_apply" | "array_apply" => {
            Apply::Transform
        }
        "list_filter" | "array_filter" | "filter" => Apply::Filter,
        "list_reduce" | "array_reduce" | "reduce" => Apply::Reduce,
        _ => return Some(Err(unsupported(name))),
    };
    Some(match (lambda, args) {
        (1, [items, function]) => applied(apply, (items, function, None), input, log),
        (1, [items, function, seed]) if apply == Apply::Reduce => {
            applied(apply, (items, function, Some(seed)), input, log)
        }
        _ => Err(unsupported(name)),
    })
}

/// `[body FOR x[, i] IN list IF condition]`, where a condition comes without an index; the body converts against every element, those the condition drops included, which can only refuse more.
pub(crate) fn comprehension(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let node = understood(
        payload,
        "comprehension",
        &["this", "expression", "position", "iterator", "condition"],
    )?;
    let variable = |value: &Value| match node_kind(value) {
        Some(("column", column)) => {
            identifier(field(understood(column, "column", &["name"])?, "name"))
        }
        _ => Err(unsupported("comprehension")),
    };
    let mut names = vec![variable(field(node, "expression"))?];
    if !field(node, "position").is_null() {
        names.push(variable(field(node, "position"))?);
    }
    let condition = match field(node, "condition") {
        Value::Null => None,
        condition if names.len() == 1 => Some(condition),
        _ => return Err(unsupported("comprehension index with a condition")),
    };
    let lists = Elements::of(field(node, "iterator"), &names, input, log)?;
    let mut array = lists.array.clone();
    if let Some(condition) = condition {
        let test = predicate(condition, &lists.input, log)?;
        array = format!(
            "arrayFilter({} -> ifNull({test}, 0), {array})",
            lists.parameters
        );
    }
    let (body, ty) = scalar(field(node, "this"), &lists.input, log)?;
    let mapped = format!(
        "arrayMap({} -> {body}, {})",
        lists.parameters,
        lists.arguments(&array)
    );
    let ty = DuckdbType::list_of(ty);
    Ok((typed(&mapped, ty)?, ty))
}

/// A lambda over each element of its list, the list materialized where it reads no column and the body raises, since ClickHouse folds a lambda over a constant list once and would raise in a query no row reaches.
fn applied(
    apply: Apply,
    (items, function, seed): (&Value, &Value, Option<&Value>),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let Some(("lambda", lambda)) = node_kind(function) else {
        return Err(unsupported("lambda"));
    };
    let lambda = understood(
        lambda,
        "lambda",
        &["body", "parameters", "parameter_types", "colon"],
    )?;
    if list(lambda, "parameter_types").iter().any(|t| !t.is_null()) {
        return Err(unsupported("typed lambda parameter"));
    }
    if !flag(lambda, "colon") {
        return Err(unsupported("arrow lambda"));
    }
    let names: Vec<String> = list(lambda, "parameters")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let body = field(lambda, "body");
    if apply == Apply::Reduce {
        return reduce((items, seed), (&names, body), input, log);
    }
    let lists = Elements::of(items, &names, input, log)?;
    let array = match raises(body) && !reads_column(items) {
        true => lists.arguments(&format!("materialize({})", lists.array)),
        false => lists.arguments(&lists.array),
    };
    Ok(match apply {
        Apply::Transform => {
            let (sql, ty) = scalar(body, &lists.input, log)?;
            let ty = DuckdbType::list_of(ty);
            let mapped = format!("arrayMap({} -> {sql}, {array})", lists.parameters);
            (typed(&mapped, ty)?, ty)
        }
        _ => {
            let test = predicate(body, &lists.input, log)?;
            let filtered = format!(
                "arrayFilter({} -> ifNull({test}, 0), {array})",
                lists.parameters
            );
            (filtered, lists.list_type)
        }
    })
}

/// The known lists of a list column and their elements bound to a lambda's parameters: the element, then its index from 1.
struct Elements {
    /// The list's SQL.
    array: String,
    list_type: DuckdbType,
    /// The parameters as ClickHouse writes them, `(x, i)`.
    parameters: String,
    /// Whether the lambda takes the index.
    indexed: bool,
    /// One row per known element, its value and index.
    input: Input,
}

impl Elements {
    fn of(
        node: &Value,
        names: &[String],
        input: &Input,
        log: &ProvenanceLog,
    ) -> Result<Self, Refusal> {
        if !matches!(names, [_] | [_, _]) {
            return Err(unsupported("lambda list"));
        }
        let (array, list_type, lists) = match node_kind(node) {
            Some(("array", payload)) => listed(payload, input, log)?,
            _ if node.get("column").is_some() => {
                let (column, list_type) = column_of(node, &input.scope, unsupported)?;
                (
                    input.column_sql(column)?,
                    *list_type,
                    input.values(node, log)?,
                )
            }
            _ => return Err(unsupported("lambda list")),
        };
        let DuckdbType::List(element) = list_type else {
            return Err(unsupported("lambda list"));
        };
        let mut rows: Vec<Vec<Emitted>> = Vec::new();
        for value in lists {
            let Constant::List(items) = value else {
                return Err(unsupported("NULL list"));
            };
            for (i, item) in items.into_iter().enumerate() {
                let index = Constant::Int(i128::try_from(i).map_or(i128::MAX, |i| i + 1));
                rows.push(vec![
                    known(item, element.get()),
                    known(index, DuckdbType::BIGINT),
                ]);
            }
        }
        let mut columns = vec![(names[0].clone(), element.get())];
        if let Some(index) = names.get(1) {
            if index.eq_ignore_ascii_case(&names[0]) {
                return Err(unsupported("lambda parameters"));
            }
            columns.push((index.clone(), DuckdbType::BIGINT));
        }
        let inner = Input {
            scope: Scope {
                columns,
                ..Scope::default()
            },
            rows: rows
                .into_iter()
                .map(|row| row[..names.len()].to_vec())
                .collect(),
            records: Vec::new(),
            bare: true,
        };
        let quoted = names
            .iter()
            .map(|name| inner.column_sql(name))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            array,
            list_type,
            parameters: format!("({})", quoted.join(", ")),
            indexed: names.get(1).is_some(),
            input: inner,
        })
    }

    /// The arrays a lambda over these elements takes: the list, then its indexes when the lambda takes them.
    fn arguments(&self, array: &str) -> String {
        match self.indexed {
            true => format!("{array}, arrayMap(n -> toInt64(n), arrayEnumerate({array}))"),
            false => array.to_owned(),
        }
    }
}

/// A list written of input columns and literals of one type: its SQL, its type and each row's list, known as its items are.
fn listed(
    payload: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType, Vec<Constant>), Refusal> {
    let items = list(
        understood(payload, "array", &["expressions"])?,
        "expressions",
    );
    let mut element: Option<DuckdbType> = None;
    let mut sqls: Vec<String> = Vec::with_capacity(items.len());
    let mut values: Vec<Vec<Constant>> = Vec::with_capacity(items.len());
    for item in items {
        values.push(
            input
                .values(item, log)
                .map_err(|_| unsupported("lambda list"))?,
        );
        let (sql, ty) = scalar(item, input, log)?;
        if element.is_some_and(|known| known != ty) {
            return Err(unsupported("lambda list"));
        }
        element = Some(ty);
        sqls.push(sql);
    }
    let element = element.ok_or_else(|| unsupported("lambda list"))?;
    let mut rows: Vec<Constant> = Vec::new();
    for i in 0..input.rows.len().max(1) {
        let mut row: Vec<Constant> = Vec::with_capacity(values.len());
        for item in &values {
            row.push(
                item.get(i)
                    .cloned()
                    .ok_or_else(|| unsupported("lambda list"))?,
            );
        }
        rows.push(Constant::List(row));
    }
    Ok((
        format!("[{}]", sqls.join(", ")),
        DuckdbType::List(Element::of(element).ok_or_else(|| unsupported("lambda list"))?),
        rows,
    ))
}

fn known(value: Constant, data_type: DuckdbType) -> Emitted {
    Emitted {
        constant: Some(value),
        ..computed(String::new(), data_type, true)
    }
}

/// `reduce(list, (a, b) -> a op b[, seed])` for `+`, `-` and `*` over INTEGER and DOUBLE lists, folded from the left with the seed or the first element; each running value is known, so the operation's checks see every pair.
fn reduce(
    (items, seed): (&Value, Option<&Value>),
    (names, body): (&[String], &Value),
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let invalid = || unsupported("list_reduce");
    let [a, b] = names else {
        return Err(invalid());
    };
    let Some((op @ ("add" | "sub" | "mul"), pair)) = node_kind(body) else {
        return Err(invalid());
    };
    let pair = understood(pair, op, &["left", "right"])?;
    let reads = |key, name: &str| matches!(node_kind(field(pair, key)), Some(("column", c)) if identifier(&c["name"]).is_ok_and(|n| n.eq_ignore_ascii_case(name)));
    if a.eq_ignore_ascii_case(b)
        || !reads("left", a)
        || !reads("right", b)
        || items.get("column").is_none()
    {
        return Err(invalid());
    }
    let (column, list_type) = column_of(items, &input.scope, unsupported)?;
    let DuckdbType::List(element) = *list_type else {
        return Err(invalid());
    };
    let element = element.get();
    if !matches!(element, DuckdbType::INTEGER | DuckdbType::Double) {
        return Err(invalid());
    }
    let seed = match seed {
        Some(node) => {
            let values = input.values(node, log)?;
            let Some(Constant::Int(n)) = values.first().cloned() else {
                return Err(invalid());
            };
            if !matches!(node_kind(node), Some(("literal", _))) {
                return Err(invalid());
            }
            Some(match element {
                DuckdbType::Double => Constant::Double(n as f64),
                _ => Constant::Int(n),
            })
        }
        None => None,
    };
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    for value in input.values(items, log)? {
        let Constant::List(list) = value else {
            return Err(unsupported("NULL list"));
        };
        let (mut running, rest) = match (&seed, list.split_first()) {
            (Some(start), _) => (start.clone(), list.as_slice()),
            (None, Some((first, rest))) => (first.clone(), rest),
            (None, None) => return Err(unsupported("list_reduce of an empty list")),
        };
        for item in rest {
            rows.push(vec![
                known(running.clone(), element),
                known(item.clone(), element),
            ]);
            running = step(op, &running, item).ok_or_else(invalid)?;
        }
    }
    let inner = Input {
        scope: Scope {
            columns: vec![(a.clone(), element), (b.clone(), element)],
            ..Scope::default()
        },
        rows,
        records: Vec::new(),
        bare: true,
    };
    let (sql, ty) = scalar(body, &inner, log)?;
    if ty != element {
        return Err(invalid());
    }
    let array = input.column_sql(column)?;
    let lambda = format!(
        "({}, {}) -> {}",
        inner.column_sql(a)?,
        inner.column_sql(b)?,
        typed(&sql, element)?
    );
    let folded = match &seed {
        Some(start) => {
            let start = match start {
                Constant::Double(x) => format!("{x:?}"),
                Constant::Int(n) => n.to_string(),
                _ => return Err(invalid()),
            };
            format!("arrayFold({lambda}, {array}, {})", typed(&start, element)?)
        }
        None => format!("arrayFold({lambda}, arraySlice({array}, 2), {array}[1])"),
    };
    Ok((typed(&folded, element)?, element))
}

/// The running value after one step, NULL staying NULL; `None` where the step leaves the type's range, which the conversion of the body refuses anyway.
fn step(op: &str, left: &Constant, right: &Constant) -> Option<Constant> {
    Some(match (left, right) {
        (Constant::Null, _) | (_, Constant::Null) => Constant::Null,
        (Constant::Int(x), Constant::Int(y)) => Constant::Int(match op {
            "add" => x.checked_add(*y)?,
            "sub" => x.checked_sub(*y)?,
            _ => x.checked_mul(*y)?,
        }),
        (Constant::Double(x), Constant::Double(y)) => Constant::Double(match op {
            "add" => x + y,
            "sub" => x - y,
            _ => x * y,
        }),
        _ => return None,
    })
}
