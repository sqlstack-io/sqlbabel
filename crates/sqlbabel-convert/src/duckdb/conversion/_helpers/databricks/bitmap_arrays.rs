//! Keep bitmap states as sorted one-based positions, never as portable binary data.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::bitmap_positions::{
    bucket_sql, bucket_target, position_sql, position_target,
};
use crate::duckdb::conversion::_helpers::databricks::expressions::{name, string_literal};
use crate::duckdb::conversion::_helpers::databricks::fixtures::positional_rows;
use crate::duckdb::conversion::_helpers::databricks::query::fixture_rows;
use crate::duckdb::conversion::_helpers::databricks::series::integer;
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::variant_documents::invalid;
use crate::duckdb::conversion::_helpers::support::recognition::same;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{list, understood};
use crate::duckdb::conversion::models::{DatabricksInput, DuckdbType};

const RELATIVE: &str = "to_json(list_transform(list_sort(coalesce(bits,[])), lambda p: p + 1))";
const COUNT: &str = "CAST(coalesce(len(bits),0) AS DECIMAL(9,0))";
const COUNT_TYPE: DuckdbType = DuckdbType::Decimal {
    precision: 9,
    scale: 0,
};

fn matches_query(node: &Value, sql: &str) -> Result<bool, Refusal> {
    let parsed = sqlbabel_parse::duckdb::parse(sql).map_err(|_| invalid())?;
    let [statement] = parsed.statements.as_slice() else {
        return Err(invalid());
    };
    Ok(parsed.gaps.is_empty()
        && same(
            node,
            &serde_json::to_value(statement).map_err(|_| invalid())?,
        ))
}

fn positions(value: &str, result: &str) -> String {
    let bad = raised("Bitmap bit position outside 0 to 32767");
    format!(
        "list_transform([list_distinct(list(CAST({value} AS HUGEINT)))], lambda bits: CASE WHEN list_min(bits) < 0 OR list_max(bits) >= 32768 THEN {bad} ELSE {result} END)[1]"
    )
}

fn expanded(bucket: &str) -> String {
    let bad = raised("Bitmap array requires a positive 32-bit bucket");
    format!(
        "list_transform([CAST({bucket} AS HUGEINT)], lambda b: CASE WHEN b IS NULL THEN NULL WHEN b NOT BETWEEN 1 AND 2147483647 THEN {bad} ELSE to_json(list_transform(list_sort(coalesce(bits,[])), lambda p: (b - 1) * 32768 + p + 1)) END)[1]"
    )
}

fn reduction(node: &Value, out: &str, count: bool) -> Result<(&'static str, bool, bool), Refusal> {
    let mut outer = node.clone();
    let slot = outer
        .pointer_mut("/select/from/expressions/0/subquery/this")
        .ok_or_else(invalid)?;
    let placeholder = sqlbabel_parse::duckdb::parse("SELECT 1").map_err(|_| invalid())?;
    *slot = serde_json::to_value(&placeholder.statements[0]).map_err(|_| invalid())?;
    for (expr, op) in [
        ("list_intersect(a,b)", "ARRAY_INTERSECT"),
        ("list_distinct(list_concat(a,b))", "ARRAY_UNION"),
    ] {
        if count {
            let query = format!(
                r#"SELECT CAST(coalesce(len(list_reduce(list(bits::INTEGER[]),lambda a,b: {expr})),0) AS DECIMAL(9,0)) AS "{out}" FROM (SELECT 1) AS states(bits)"#
            );
            if matches_query(&outer, &query)? {
                return Ok((op, false, true));
            }
            continue;
        }
        for (args, cols, pair) in [
            ("list(bits::INTEGER[])", "bits", false),
            ("[x::INTEGER[],y::INTEGER[]]", "x,y", true),
        ] {
            if matches_query(
                &outer,
                &format!(
                    r#"SELECT to_json(list_sort(list_reduce({args},lambda a,b: {expr}))) AS "{out}" FROM (SELECT 1) AS states({cols})"#
                ),
            )? {
                return Ok((op, pair, false));
            }
        }
    }
    if !count
        && matches_query(
            &outer,
            &format!(
                r#"SELECT to_json(list_sort(NULL::INTEGER[])) AS "{out}" FROM (SELECT 1) AS states(bits)"#
            ),
        )?
    {
        return Ok(("", false, false));
    }
    Err(invalid())
}

fn bucket_literal(value: &Value) -> Result<i64, Refusal> {
    integer(&value["cast"]["this"])
        .filter(|n| (0..=9).contains(n))
        .ok_or_else(invalid)
}

fn label(node: &Value) -> Result<&str, Refusal> {
    let text = literal(&node["paren"]["this"]["eq"]["right"])?;
    if text.contains(['\'', '\\']) {
        return Err(invalid());
    }
    Ok(text)
}

fn combine(
    node: &Value,
    (source, target): (&str, &str),
    (op, pair, count): (&str, bool, bool),
    [g, bk, bm, out]: [&str; 4],
) -> Result<String, Refusal> {
    let tables = &node["select"]["from"]["expressions"];
    let a = name(&tables[0]["subquery"]["alias"])?;
    let filter = &node["select"]["where_clause"]["this"];
    let (query, sql) = if pair {
        let b = name(&tables[1]["subquery"]["alias"])?;
        if a.eq_ignore_ascii_case(&b) {
            return Err(invalid());
        }
        let both = &filter["paren"]["this"]["and"];
        let groups = &both["left"]["paren"]["this"]["and"];
        let buckets = &both["right"]["paren"]["this"]["and"];
        let x = label(&groups["left"])?;
        let y = label(&groups["right"])?;
        let i = bucket_literal(&buckets["left"]["paren"]["this"]["eq"]["right"])?;
        let j = bucket_literal(&buckets["right"]["paren"]["this"]["eq"]["right"])?;
        (
            format!(
                r#"SELECT "{a}"."{bm}" AS "{a}", "{b}"."{bm}" AS "{b}" FROM ({source}) AS "{a}"("{g}","{bk}","{bm}"), ({source}) AS "{b}"("{g}","{bk}","{bm}") WHERE ((("{a}"."{g}" = '{x}') AND ("{b}"."{g}" = '{y}')) AND (("{a}"."{bk}" = CAST({i} AS DECIMAL(1,0))) AND ("{b}"."{bk}" = CAST({j} AS DECIMAL(1,0)))))"#
            ),
            format!(
                "SELECT TO_JSON(ARRAY_SORT({op}(l.bm, r.bm))) AS `{out}` FROM ({target}) AS l CROSS JOIN ({target}) AS r WHERE l.g = {} AND r.g = {} AND l.bk = {i} AND r.bk = {j}",
                string_literal(x),
                string_literal(y)
            ),
        )
    } else {
        let base = format!(
            r#"SELECT "{a}"."{bm}" AS "{out}" FROM ({source}) AS "{a}"("{g}","{bk}","{bm}")"#
        );
        if op.is_empty() {
            let x = label(filter)?;
            (
                format!(r#"{base} WHERE ("{a}"."{g}" = '{x}')"#),
                format!(
                    "SELECT CAST(NULL AS STRING) AS `{out}` FROM ({target}) AS s WHERE s.g = {}",
                    string_literal(x)
                ),
            )
        } else {
            let i = integer(&filter["paren"]["this"]["eq"]["right"]["cast"]["this"])
                .filter(|v| *v >= 0)
                .ok_or_else(invalid)?;
            let digits = i.to_string().len();
            let reduce = format!("AGGREGATE(xs, xs[0], (a,b) -> {op}(a,b))");
            let value = if count {
                format!(
                    "CAST(CASE WHEN SIZE(xs) > 0 THEN SIZE({reduce}) ELSE 0 END AS DECIMAL(9,0))"
                )
            } else {
                format!("CASE WHEN SIZE(xs) > 0 THEN TO_JSON(ARRAY_SORT({reduce})) END")
            };
            (
                format!(r#"{base} WHERE ("{a}"."{bk}" = CAST({i} AS DECIMAL({digits},0)))"#),
                format!(
                    "SELECT TRANSFORM(ARRAY(COLLECT_LIST(s.bm)), xs -> {value})[0] AS `{out}` FROM ({target}) AS s WHERE s.bk = {i}"
                ),
            )
        }
    };
    matches_query(node, &query)?
        .then_some(sql)
        .ok_or_else(invalid)
}

fn direct_positions(
    node: &Value,
    table: &str,
    input: &DatabricksInput,
    (out, count): (&str, bool),
) -> Result<String, Refusal> {
    let mut predicate = String::new();
    let mut filter = String::new();
    if !node["select"]["where_clause"].is_null() {
        let lt = &node["select"]["where_clause"]["this"]["paren"]["this"]["lt"];
        let ord = name(&lt["left"]["column"]["name"])?;
        let n = integer(&lt["right"]["cast"]["this"])
            .filter(|v| *v >= 0)
            .ok_or_else(invalid)?;
        let digits = n.to_string().len();
        if !input
            .columns
            .iter()
            .any(|(key, ty)| key == &ord && matches!(ty, DuckdbType::Decimal { scale: 0, .. }))
        {
            return Err(invalid());
        }
        predicate = format!(r#" WHERE ("{table}"."{ord}" < CAST({n} AS DECIMAL({digits},0)))"#);
        filter = format!(" WHERE `{ord}` < {n}");
    }
    let result = if count {
        "CAST(SIZE(xs) AS DECIMAL(9,0))"
    } else {
        "TO_JSON(TRANSFORM(ARRAY_SORT(xs), p -> p + 1))"
    };
    for key in &input.int_decimals {
        let value = positions(
            &format!(r#""{table}"."{key}""#),
            if count { COUNT } else { RELATIVE },
        );
        if matches_query(
            node,
            &format!(r#"SELECT {value} AS "{out}" FROM "{table}"{predicate}"#),
        )? {
            return Ok(format!(
                "SELECT TRANSFORM(ARRAY(COLLECT_SET(CAST(`{key}` AS BIGINT))), xs -> CASE WHEN ARRAY_MIN(xs) < 0 OR ARRAY_MAX(xs) >= 32768 THEN RAISE_ERROR('Bitmap bit position outside 0 to 32767') ELSE {result} END)[0] AS `{out}` FROM `{table}`{filter}"
            ));
        }
    }
    Err(invalid())
}

pub(super) fn bitmap_arrays(
    inner: &Value,
    out: &str,
    count: bool,
    log: &ProvenanceLog,
) -> Result<(String, Columns), Refusal> {
    let combined = inner["select"]["with"].is_null();
    let mut node = if combined {
        inner["select"]["from"]["expressions"][0]["subquery"]["this"].clone()
    } else {
        inner.clone()
    };
    let mut with = node.pointer_mut("/select/with").ok_or_else(invalid)?.take();
    let fields = understood(&with, "with", &["ctes"])?;
    let [cte] = list(fields, "ctes") else {
        return Err(invalid());
    };
    if let Some(rows) = positional_rows(&cte["this"])? {
        with["ctes"][0]["this"] = rows;
    }
    let (table, body, input) = fixture_rows(&with, log)?;
    let prefix = format!("WITH `{table}` AS ({body}) ");
    let ty = if count { COUNT_TYPE } else { DuckdbType::Json };
    let output = vec![(out.to_owned(), ty)];
    let sub = &node["select"]["from"]["expressions"][0]["subquery"];
    let builder = if sub.is_null() { &node } else { &sub["this"] };
    let items = &builder["select"]["expressions"];
    if items.as_array().is_some_and(|xs| xs.len() == 1) && !combined {
        let sql = direct_positions(&node, &table, &input, (out, count))?;
        return Ok((format!("{prefix}{sql}"), output));
    }
    let col = items[1]
        .pointer(concat!(
            "/alias/this/cast/this/subscript/this/function/args/0/",
            "array/expressions/0/cast/this/column/name"
        ))
        .ok_or_else(invalid)?;
    let key = name(col)?;
    let g = name(&items[0]["alias"]["alias"])?;
    let group = name(&items[1]["alias"]["alias"])?;
    let state = name(&items[2]["alias"]["alias"])?;
    let names = [g.as_str(), group.as_str(), state.as_str(), out];
    if !input.int_decimals.contains(&key)
        || !input.columns.contains(&(g.clone(), DuckdbType::Varchar))
        || g.eq_ignore_ascii_case(&group)
        || g.eq_ignore_ascii_case(&state)
        || group.eq_ignore_ascii_case(&state)
    {
        return Err(invalid());
    }
    let x = format!(r#"CAST("{table}"."{key}" AS HUGEINT)"#);
    let bucket = bucket_sql(&x, 38);
    let pos = position_sql(&x);
    let start = format!(r#"SELECT "{table}"."{g}" AS "{g}", {bucket} AS "{group}""#);
    let end = format!(r#"FROM "{table}" GROUP BY "{table}"."{g}", 2"#);
    let n = format!("CAST(`{key}` AS BIGINT)");
    let bk = bucket_target(&n, 38);
    let bits = format!("ARRAY_SORT(COLLECT_SET({} + 1))", position_target(&n));
    let target = format!(
        "SELECT `{g}` AS `G`, {bk} AS `BK`, {bits} AS `BM` FROM `{table}` GROUP BY `{g}`, {bk}"
    );
    let source =
        |result: &str| format!(r#"{start}, {} AS "{state}" {end}"#, positions(&pos, result));
    if combined {
        let sql = combine(
            &node,
            (&source(RELATIVE), &target),
            reduction(inner, out, count)?,
            names,
        )?;
        return Ok((format!("{prefix}{sql}"), output));
    }
    if sub.is_null() {
        if count {
            return Err(invalid());
        }
        let count = positions(&pos, COUNT);
        let array = positions(&pos, RELATIVE);
        let query = format!(
            r#"{start}, {count} AS "{state}", {array} AS "{out}" {end} ORDER BY "{table}"."{g}" ASC NULLS LAST, {bucket} ASC NULLS LAST"#
        );
        if names[..3].iter().any(|k| k.eq_ignore_ascii_case(out)) || !matches_query(&node, &query)?
        {
            return Err(invalid());
        }
        let sql = format!(
            "{prefix}SELECT s.g AS `{g}`, s.bk AS `{group}`, CAST(SIZE(s.bm) AS DECIMAL(9,0)) AS `{state}`, TO_JSON(s.bm) AS `{out}` FROM ({target}) AS s ORDER BY s.g ASC NULLS LAST, s.bk ASC NULLS LAST"
        );
        return Ok((
            sql,
            vec![
                (g, DuckdbType::Varchar),
                (
                    group,
                    DuckdbType::Decimal {
                        precision: 38,
                        scale: 0,
                    },
                ),
                (
                    state,
                    DuckdbType::Decimal {
                        precision: 9,
                        scale: 0,
                    },
                ),
                (out.to_owned(), DuckdbType::Json),
            ],
        ));
    }
    let alias = name(&sub["alias"])?;
    for (result, array) in [
        (COUNT.to_owned(), "CAST(SIZE(s.bm) AS DECIMAL(9,0))"),
        (RELATIVE.to_owned(), "TO_JSON(s.bm)"),
        (
            expanded(&bucket),
            "CASE WHEN s.bk IS NULL THEN NULL WHEN s.bk < 1 THEN RAISE_ERROR('Bitmap array requires a positive 32-bit bucket') ELSE TO_JSON(TRANSFORM(s.bm, p -> (CAST(s.bk AS BIGINT) - 1) * 32768 + p)) END",
        ),
    ] {
        if count != (result == COUNT) {
            continue;
        }
        let query = format!(
            r#"SELECT "{alias}"."{g}" AS "{g}", "{alias}"."{group}" AS "{group}", "{alias}"."{state}" AS "{out}" FROM ({}) AS "{alias}"("{g}","{group}","{state}") ORDER BY "{alias}"."{g}" ASC NULLS LAST, "{alias}"."{group}" ASC NULLS LAST"#,
            source(&result)
        );
        if matches_query(&node, &query)? && !names[..2].iter().any(|k| k.eq_ignore_ascii_case(out))
        {
            return Ok((
                format!(
                    "{prefix}SELECT s.g AS `{g}`, s.bk AS `{group}`, {array} AS `{out}` FROM ({target}) AS s ORDER BY s.g ASC NULLS LAST, s.bk ASC NULLS LAST"
                ),
                vec![
                    (g, DuckdbType::Varchar),
                    (
                        group,
                        DuckdbType::Decimal {
                            precision: 38,
                            scale: 0,
                        },
                    ),
                    (out.to_owned(), ty),
                ],
            ));
        }
    }
    if count {
        return Err(invalid());
    }
    let sql = combine(
        &node,
        (&source(&expanded("NULL")), &target),
        ("", false, false),
        names,
    )?;
    Ok((format!("{prefix}{sql}"), output))
}
