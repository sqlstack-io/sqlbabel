//! Guarded estimates over exact, uncompressed observations.

use serde_json::Value;
use sqlbabel_blocks::aggregates::constants::MEDIAN_THOUSANDTHS;
use sqlbabel_blocks::aggregates::main::guarded_percentile::guarded_percentile;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, name, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::moments::{
    matches_formula, partition, qualified,
};
use crate::duckdb::conversion::_helpers::databricks::query::fixture_rows;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, list, outside, understood,
};
use crate::duckdb::conversion::constants::{AGGREGATE_RULE, WINDOW_RULE};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

const MAX_FRACTION: u32 = 1000;
const COMPARISON: &str = "MINHASH similarity requires equal or disjoint nonempty sets";
const OVERFLOW: &str = "Percentile exceeds six uncompressed observations";

fn invalid() -> Refusal {
    outside(
        "list",
        "expected a guarded comparison of complete row sets".to_owned(),
    )
}

fn source(select: &Payload) -> Result<&Value, Refusal> {
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [one] = list(from, "expressions") else {
        return Err(invalid());
    };
    Ok(one)
}

fn predicate(node: &Value, input: &Input) -> Result<String, Refusal> {
    let paren = understood(&node["paren"], "paren", &["this"])?;
    let test = field(paren, "this");
    let text = |node: &Value| {
        let (key, ty) = bound_column(&node["column"], input)?;
        if ty != DuckdbType::Varchar {
            return Err(invalid());
        }
        Ok(format!("`{key}`"))
    };
    if let Some(eq) = test.get("eq") {
        understood(eq, "eq", &["left", "right"])?;
        return Ok(format!(
            "{} = {}",
            text(&eq["left"])?,
            string_literal(literal(&eq["right"])?)
        ));
    }
    let inside = understood(&test["in"], "in", &["this", "expressions"])?;
    let items = list(inside, "expressions")
        .iter()
        .map(|x| literal(x).map(string_literal))
        .collect::<Result<Vec<_>, _>>()?;
    if items.is_empty() {
        return Err(invalid());
    }
    Ok(format!(
        "{} IN ({})",
        text(field(inside, "this"))?,
        items.join(", ")
    ))
}

fn filter(select: &Payload, input: &Input) -> Result<String, Refusal> {
    if field(select, "where_clause").is_null() {
        return Ok(String::new());
    }
    let clause = understood(field(select, "where_clause"), "where_clause", &["this"])?;
    Ok(format!(
        " WHERE {}",
        predicate(field(clause, "this"), input)?
    ))
}

/// Keep the value bounds only for an identity projection of the original columns.
fn observations(node: &Value, input: &Input) -> Result<(String, Input), Refusal> {
    if let Some(table) = node.get("table") {
        understood(table, "table", &["name"])?;
        let key = name(&table["name"])?;
        if !input
            .relation
            .as_ref()
            .is_some_and(|(_, alias)| alias.eq_ignore_ascii_case(&key))
        {
            return Err(invalid());
        }
        return Ok((format!("`{key}`"), input.clone()));
    }
    let sub = understood(
        &node["subquery"],
        "subquery",
        &["this", "alias", "column_aliases"],
    )?;
    let alias = name(field(sub, "alias"))?;
    let nested = understood(
        &field(sub, "this")["select"],
        "select",
        &["expressions", "from", "where_clause"],
    )?;
    let table = source(nested)?;
    if table.get("table").is_none() {
        return Err(invalid());
    }
    let (sql, mut output) = observations(table, input)?;
    output.columns.clear();
    output.relation = Some((alias.clone(), alias.clone()));
    let mut keys: Vec<String> = Vec::new();
    let items = list(nested, "expressions");
    let names = list(sub, "column_aliases");
    if items.len() != names.len() || items.is_empty() {
        return Err(invalid());
    }
    for (item, col) in items.iter().zip(names) {
        let a = understood(&item["alias"], "alias", &["this", "alias"])?;
        let (key, ty) = bound_column(&field(a, "this")["column"], input)?;
        if key != name(col)?
            || key != name(field(a, "alias"))?
            || output.columns.iter().any(|(k, _)| k == &key)
        {
            return Err(invalid());
        }
        keys.push(format!("`{key}`"));
        output.columns.push((key, ty));
    }
    Ok((
        format!(
            "(SELECT {} FROM {sql}{}) AS `{alias}`",
            keys.join(", "),
            filter(nested, input)?
        ),
        output,
    ))
}

fn state_window(node: &Value, input: &Input) -> Result<String, Refusal> {
    let w = understood(node, "window_function", &["this", "over"])?;
    let spec = understood(field(w, "over"), "over", &["partition_by"])?;
    let [key] = list(spec, "partition_by") else {
        return Err(invalid());
    };
    let sql = if let Some(column) = key.get("column") {
        let (name, ty) = bound_column(column, input)?;
        if !matches!(
            ty,
            DuckdbType::Varchar
                | DuckdbType::Decimal { scale: 0, .. }
                | DuckdbType::Null
                | DuckdbType::INTEGER
        ) {
            return Err(invalid());
        }
        format!("`{name}`")
    } else if key.get("paren").is_some() {
        predicate(key, input)?
    } else {
        let column = &key["function"]["args"][0]["cast"]["this"]["column"];
        let cast = format!("CAST({} AS DECIMAL(38,0))", qualified(column)?);
        if !matches!(
            bound_column(column, input)?.1,
            DuckdbType::Decimal { scale: 0, .. }
        ) || !matches_formula(key, &format!("NULLIF({cast}, {cast})"))?
        {
            return Err(invalid());
        }
        return Ok(" OVER ()".to_owned());
    };
    Ok(format!(" OVER (PARTITION BY {sql})"))
}

fn unary<'a>(node: &'a Value, expected: &str) -> Result<&'a Value, Refusal> {
    let (op, [arg]) = scalar(&node["function"])? else {
        return Err(invalid());
    };
    if op != expected {
        return Err(invalid());
    }
    Ok(arg)
}

type StateRows = (String, Input, Vec<DuckdbType>);

fn union_states(union: &Value, base: &Input) -> Result<StateRows, Refusal> {
    let u = understood(union, "union", &["left", "right", "all"])?;
    if !flag(u, "all") {
        return Err(invalid());
    }
    let (left, output, types) = states(field(u, "left"), base)?;
    if !output.columns.is_empty() {
        return Err(invalid());
    }
    let right = field(u, "right");
    let sql = if let Ok(s) = understood(&right["select"], "select", &["expressions"])
        && matches!(list(s,"expressions"),[v] if v.get("null").is_some())
    {
        "SELECT NULL".to_owned()
    } else {
        let (sql, other, other_types) = states(right, base)?;
        if !other.columns.is_empty() || other_types != types {
            return Err(invalid());
        }
        sql
    };
    Ok((format!("({left}) UNION ALL ({sql})"), output, types))
}
/// Keep a NULL aggregate over no rows distinct from an empty combined set.
fn state_value(
    value: &Value,
    input: &Input,
    mut types: Vec<DuckdbType>,
    group: &str,
) -> Result<(String, Vec<DuckdbType>), Refusal> {
    let sql = if !types.is_empty() && matches_formula(value, "__mh_state")? && group.is_empty() {
        "__mh_state".to_owned()
    } else {
        let inner = unary(unary(value, "list_sort")?, "list_distinct")?;
        let combine = !types.is_empty();
        let rows = if combine {
            unary(inner, "flatten")?
        } else {
            inner
        };
        let window = rows.get("window_function");
        if window.is_some() && !group.is_empty() {
            return Err(invalid());
        }
        let over = window
            .map(|w| state_window(w, input))
            .transpose()?
            .unwrap_or_default();
        let arg = unary(window.map_or(rows, |w| &w["this"]), "list")?;
        let values = if combine {
            if !matches_formula(arg, "__mh_state")? {
                return Err(invalid());
            }
            format!("IF(COUNT(*){over} = 0, NULL, FLATTEN(COLLECT_LIST(__mh_state){over}))")
        } else {
            let (op, args) = scalar(&arg["function"])?;
            if !matches!(op.as_str(), "row") || args.is_empty() {
                return Err(invalid());
            }
            let mut fields: Vec<String> = Vec::new();
            for (index, arg) in args.iter().enumerate() {
                let (key, ty) = bound_column(&arg["column"], input)?;
                if !matches!(
                    ty,
                    DuckdbType::Varchar | DuckdbType::Decimal { scale: 0, .. }
                ) {
                    return Err(invalid());
                }
                types.push(ty);
                fields.push(format!("'v{index}', `{key}`"));
            }
            format!(
                "IF(COUNT(*){over} = 0, NULL, COLLECT_LIST(NAMED_STRUCT({})){over})",
                fields.join(", ")
            )
        };
        format!("SORT_ARRAY(ARRAY_DISTINCT({values}))")
    };
    Ok((sql, types))
}

fn states(node: &Value, base: &Input) -> Result<StateRows, Refusal> {
    if let Some(union) = node.get("union") {
        return union_states(union, base);
    }
    let s = understood(
        &node["select"],
        "select",
        &["expressions", "from", "group_by", "where_clause"],
    )?;
    let table = source(s)?;
    let (from, input, types) = if table["subquery"]["column_aliases"]
        .as_array()
        .is_some_and(|v| !v.is_empty())
        || table.get("table").is_some()
    {
        let (sql, input) = observations(table, base)?;
        (sql, input, Vec::new())
    } else {
        let sub = understood(&table["subquery"], "subquery", &["this", "alias"])?;
        let alias = name(field(sub, "alias"))?;
        let (sql, mut input, types) = states(field(sub, "this"), base)?;
        input.relation = Some((alias.clone(), alias.clone()));
        (format!("({sql}) AS `{alias}`"), input, types)
    };
    let mut output = Input::default();
    let mut keys = String::new();
    let [prefix @ .., state] = list(s, "expressions") else {
        return Err(invalid());
    };
    if let [item] = prefix {
        let a = understood(&item["alias"], "alias", &["this", "alias"])?;
        let key = name(field(a, "alias"))?;
        if key.eq_ignore_ascii_case("__mh_state") {
            return Err(invalid());
        }
        let value = field(a, "this");
        let (sql, ty) = if value.get("null").is_some() {
            ("NULL".to_owned(), DuckdbType::Null)
        } else if matches_formula(value, "CAST(1 AS DECIMAL(1,0))")? {
            ("1".to_owned(), DuckdbType::INTEGER)
        } else {
            let (col, ty) = bound_column(&value["column"], &input)?;
            if !matches!(
                ty,
                DuckdbType::Varchar | DuckdbType::Decimal { scale: 0, .. }
            ) {
                return Err(invalid());
            }
            (format!("`{col}`"), ty)
        };
        keys = format!("{sql} AS `{key}`, ");
        output.columns.push((key, ty));
    } else if !prefix.is_empty() {
        return Err(invalid());
    }
    let a = understood(&state["alias"], "alias", &["this", "alias"])?;
    if !matches!(name(field(a, "alias"))?.as_str(), "__mh_state") {
        return Err(invalid());
    }
    let value = field(a, "this");
    let mut group = "";
    if !field(s, "group_by").is_null() {
        let by = understood(field(s, "group_by"), "group_by", &["expressions"])?;
        if keys.is_empty() || !matches!(list(by,"expressions"),[v] if matches_formula(v,"1")?) {
            return Err(invalid());
        }
        group = " GROUP BY 1";
    }
    let (sql, types) = state_value(value, &input, types, group)?;
    Ok((
        format!(
            "SELECT {keys}{sql} AS __mh_state FROM {from}{}{group}",
            filter(s, &input)?
        ),
        output,
        types,
    ))
}

fn similarity(select: &Payload, base: &Input) -> Result<(String, Columns), Refusal> {
    let relation = source(select)?;
    let sub = understood(&relation["subquery"], "subquery", &["this"])?;
    let summary = understood(
        &field(sub, "this")["select"],
        "select",
        &["expressions", "from", "where_clause"],
    )?;
    let expressions = list(summary, "expressions");
    let expected = [
        "count(__mh_state) AS n",
        "bool_or(__mh_state IS NULL) AS has_null",
        "bool_or(len(__mh_state)=0) AS empty",
        "list(DISTINCT __mh_state) AS sets",
    ];
    if expressions.len() != expected.len() {
        return Err(invalid());
    }
    for (item, sql) in expressions.iter().zip(expected) {
        if !matches_formula(item, sql)? {
            return Err(invalid());
        }
    }
    let sub = understood(
        &source(summary)?["subquery"],
        "subquery",
        &["alias", "this"],
    )?;
    let alias = name(field(sub, "alias"))?;
    let (rows, mut input, _) = states(field(sub, "this"), base)?;
    input.relation = Some((alias.clone(), alias.clone()));
    let [first, rest @ ..] = list(select, "expressions") else {
        return Err(invalid());
    };
    let a = understood(&first["alias"], "alias", &["this", "alias"])?;
    let key = name(field(a, "alias"))?;
    let message = COMPARISON;
    let error = sqlbabel_blocks::raises::main::raised::raised(message);
    if !matches_formula(
        field(a, "this"),
        &format!(
            "CASE WHEN n < 2 OR empty THEN {error} WHEN has_null THEN 0.0::DOUBLE WHEN len(sets)=1 THEN 1.0::DOUBLE WHEN len(sets)=2 AND NOT list_has_any(sets[1],sets[2]) THEN 0.0::DOUBLE ELSE {error} END"
        ),
    )? {
        return Err(invalid());
    }
    let mut columns = vec![(key.clone(), DuckdbType::Double)];
    let mut more = String::new();
    if let [extra] = rest {
        let a = understood(&extra["alias"], "alias", &["this", "alias"])?;
        let label = name(field(a, "alias"))?;
        if label.eq_ignore_ascii_case(&key) {
            return Err(invalid());
        }
        let value = field(a, "this");
        if matches_formula(value, "CAST(n AS DECIMAL(18,0))")? {
            more = format!(", CAST(n AS DECIMAL(18,0)) AS `{label}`");
            columns.push((
                label,
                DuckdbType::Decimal {
                    precision: 18,
                    scale: 0,
                },
            ));
        } else {
            let sub = understood(&value["subquery"], "subquery", &["this"])?;
            let nested = understood(
                &field(sub, "this")["select"],
                "select",
                &["expressions", "from"],
            )?;
            if list(nested, "expressions").len() != 1 {
                return Err(invalid());
            }
            let (sql, _) = similarity(nested, base)?;
            more = format!(", ({sql}) AS `{label}`");
            columns.push((label, DuckdbType::Double));
        }
    } else if !rest.is_empty() {
        return Err(invalid());
    }
    Ok((
        format!(
            "SELECT CASE WHEN n < 2 OR has_empty THEN RAISE_ERROR('{message}') \
        WHEN has_null THEN 0D WHEN SIZE(sets)=1 THEN 1D WHEN SIZE(sets)=2 AND NOT ARRAYS_OVERLAP(GET(sets,0),GET(sets,1)) THEN 0D \
        ELSE RAISE_ERROR('{message}') END AS `{key}`{more} FROM (SELECT COUNT(__mh_state) AS n, \
        BOOL_OR(__mh_state IS NULL) AS has_null, BOOL_OR(SIZE(__mh_state)=0) AS has_empty, \
        ARRAY_DISTINCT(COLLECT_LIST(__mh_state)) AS sets FROM ({rows}) AS `{alias}`{}) AS summary",
            filter(summary, &input)?
        ),
        columns,
    ))
}

pub(super) fn sketch_query(
    node: &Value,
    log: &ProvenanceLog,
) -> Result<Option<(String, Columns)>, Refusal> {
    let value = &node["expressions"][0]["alias"]["this"];
    let comparison =
        value["case"]["else_"]["cast"]["this"]["cast"]["this"]["literal"]["value"] == COMPARISON;
    if !(comparison
        || (node["from"]["expressions"][0]["subquery"]["alias"].is_object()
            && matches!(
                value["subscript"]["this"]["function"]["name"].as_str(),
                Some("list_transform")
            )))
    {
        return Ok(None);
    }
    let _rule = log.rule(AGGREGATE_RULE);
    let s = understood(node, "select", &["with", "expressions", "from"])?;
    let (alias, body, mut base) = fixture_rows(field(s, "with"), log)?;
    base.relation = Some((alias.clone(), alias.clone()));
    let (sql, columns) = if comparison {
        similarity(s, &base)?
    } else {
        let [item] = list(s, "expressions") else {
            return Err(invalid());
        };
        let a = understood(&item["alias"], "alias", &["this", "alias"])?;
        let key = name(field(a, "alias"))?;
        let (from, input) = observations(source(s)?, &base)?;
        let sql = percentile(value, &input, log)?.ok_or_else(invalid)?;
        (
            format!("SELECT {sql} AS `{key}` FROM {from}"),
            vec![(key, DuckdbType::Double)],
        )
    };
    Ok(Some((format!("WITH `{alias}` AS ({body}) {sql}"), columns)))
}

/// COLLECT_LIST drops NULLs and returns an empty array even for no input. Keep the integer position until the final division.
pub(super) fn percentile(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    let args = &node["subscript"]["this"]["function"]["args"];
    let case = &args[1]["lambda"]["body"]["case"];
    if case["whens"][0][1]["cast"]["this"]["cast"]["this"]["literal"]["value"] != OVERFLOW {
        return Ok(None);
    }
    let invalid = || {
        outside(
            "list",
            "expected a guarded percentile over exact observations".to_owned(),
        )
    };
    let list = &args[0]["array"]["expressions"][0]["function"]["args"][0];
    let window = list.get("window_function");
    let _rule = log.rule(if window.is_some() {
        WINDOW_RULE
    } else {
        AGGREGATE_RULE
    });
    let (over, target) = partition(window, input)?;
    let column =
        &window.map_or(list, |w| &w["this"])["function"]["args"][0]["cast"]["this"]["column"];
    let (key, ty) = bound_column(column, input)?;
    match ty {
        DuckdbType::Decimal { scale: 0, .. } if input.small_decimals.contains(&key) => (),
        DuckdbType::Double
            if input
                .numeric_values
                .iter()
                .find(|(k, _)| k == &key)
                .is_some_and(|(_, values)| values.iter().flatten().all(|v| v.is_finite())) => {}
        _ => return Err(invalid()),
    }
    let body = &case["else_"]["subscript"]["this"]["function"]["args"][1]["lambda"]["body"];
    let position = &body["subscript"]["this"]["function"]["args"][0]["array"]["expressions"][0];
    let fraction = match position["mul"]["right"]["literal"]["value"].as_str() {
        Some(n) => n.parse::<u32>().map_err(|_| invalid())?,
        None => MEDIAN_THOUSANDTHS,
    };
    if fraction > MAX_FRACTION
        || !matches_formula(
            node,
            &guarded_percentile(
                &format!("CAST({} AS DOUBLE)", qualified(column)?),
                &over,
                fraction,
            ),
        )?
    {
        return Err(invalid());
    }
    let values = format!("SORT_ARRAY(COLLECT_LIST(CAST(`{key}` AS DOUBLE)){target})");
    let estimate = if fraction == MEDIAN_THOUSANDTHS {
        "(xs[(SIZE(xs) - 1) DIV 2] + xs[SIZE(xs) DIV 2]) / 2D".to_owned()
    } else {
        format!(
            "TRANSFORM(ARRAY((SIZE(xs) - 1) * {fraction}), pos -> \
            xs[pos DIV 1000] + (xs[(pos + 999) DIV 1000] - xs[pos DIV 1000]) * (pos % 1000) / 1000D)[0]"
        )
    };
    Ok(Some(format!(
        "TRANSFORM(ARRAY({values}), xs -> CASE WHEN SIZE(xs) = 0 THEN NULL \
         WHEN SIZE(xs) > 6 THEN RAISE_ERROR('Percentile exceeds six uncompressed observations') \
         WHEN EXISTS(xs, x -> ABS(x) > 1125899906842624D OR x * 4D <> FLOOR(x * 4D)) \
         THEN RAISE_ERROR('Percentile requires exactly representable quarter steps within 2^50') \
         ELSE {estimate} END)[0]"
    )))
}
