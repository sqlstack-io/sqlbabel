//! Bind physical tables by their full declared path. Unlike inline fixtures, their rows are unknown.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

use crate::duckdb::conversion::_helpers::expressions::temporal::calendar_date;
#[cfg(feature = "clickhouse")]
use crate::duckdb::conversion::_helpers::queries::clickhouse_declared;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, outside, refused, understood, unresolved_node,
};
use crate::duckdb::conversion::constants::{
    DOUBLE_DECIMAL_DIGITS, INT64_DECIMAL_WIDTH, MAX_DECIMAL_PRECISION, MIN_ADJUSTED_SCALE,
    QUERY_RULE,
};
use crate::duckdb::conversion::models::{
    DeclaredInput as Input, DeclaredOutput as Output, DeclaredProject as Project, DuckdbType,
};

/// Target SQL, ordered result columns and any warning about a changed label.
type Projection<T = Output> = (String, T, Option<String>);
type ColumnsByName = [Cte];

#[derive(Clone)]
struct Cte {
    key: String,
    physical: String,
    output: Output,
    unique_key: Option<Vec<String>>,
}

/// Keep self-contained fixtures and file readers on their original conversion paths.
pub(crate) fn declared_query(
    node: &Value,
    tables: &Payload,
    (log, target): (&ProvenanceLog, Dialect),
) -> Option<Result<Projection<Columns>, Refusal>> {
    let mut first = node.get("select")?;
    loop {
        if !first["with"].is_null() {
            first = first["with"]["ctes"][0]["this"].get("select")?;
        } else if let Some(inner) =
            first["from"]["expressions"][0]["subquery"]["this"].get("select")
        {
            first = inner;
        } else {
            break;
        }
    }
    let table = &first["from"]["expressions"][0]["table"]["name"];
    if !plain(table["name"].as_str()?) && table["quoted"] != true {
        return None;
    }
    let _rule = log.rule(QUERY_RULE);
    #[cfg(feature = "clickhouse")]
    if target == Dialect::ClickHouse
        && let Err(error) = clickhouse_declared::bindings(tables)
    {
        return Some(Err(error));
    }
    Some(
        Project {
            tables,
            target,
            log,
            reserved: BTreeSet::new(),
        }
        .query(node, &[])
        .map(|(sql, output, warning)| {
            for (column, (name, _)) in output.columns.iter().enumerate() {
                if let Some(&mark) = output.rounding.get(name) {
                    log.column_divergences(mark..mark + 1, column);
                }
            }
            (sql, output.columns, warning)
        }),
    )
}

pub(super) struct BoundColumn {
    key: String,
    pub(super) ty: DuckdbType,
    spelling: String,
    rounding: Option<usize>,
    pub(super) sql: String,
}

pub(crate) fn plain(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn name(node: &Value) -> Result<String, Refusal> {
    let value = identifier(node)?;
    if !plain(&value) && node["quoted"] != true {
        return Err(outside(
            "identifier",
            format!("unsupported identifier `{value}`"),
        ));
    }
    Ok(value)
}

impl Project<'_> {
    fn quote(&self, key: &str) -> Result<String, Refusal> {
        match self.target {
            #[cfg(feature = "clickhouse")]
            Dialect::ClickHouse => clickhouse_declared::quote(key),
            Dialect::Snowflake => super::snowflake::quoted(key),
            Dialect::BigQuery if !plain(key) => Ok(super::super::support::text::quoted(key)),
            _ => Ok(format!("`{}`", key.replace('`', "``"))),
        }
    }

    fn relation(&mut self, node: &Value, ctes: &ColumnsByName) -> Result<(String, Input), Refusal> {
        if let Some(sub) = node.get("subquery") {
            let fields = understood(sub, "subquery", &["this", "alias"])?;
            let qualifier = name(field(fields, "alias"))?;
            let (sql, output) = self.nested(field(fields, "this"), ctes)?;
            return Ok((
                format!("({sql}) AS {}", self.quote(&qualifier)?),
                Input {
                    qualifier,
                    output,
                    path: None,
                    unique_key: spine_key(&field(fields, "this")["select"], ctes),
                },
            ));
        }
        let table = understood(
            &node["table"],
            "table",
            &["name", "schema", "catalog", "alias"],
        )?;
        let parts = ["catalog", "schema", "name"]
            .into_iter()
            .map(|key| field(table, key))
            .filter(|part| !part.is_null())
            .map(name)
            .collect::<Result<Vec<_>, _>>()?;
        let path = parts.join(".");
        let (relation, output, unique_key) = if let Some(cte) = ctes
            .iter()
            .rev()
            .find(|cte| parts.len() == 1 && cte.key.eq_ignore_ascii_case(&path))
        {
            if cte.output.columns.is_empty() {
                return Err(outside(
                    "cte",
                    format!("ambiguous reference to shadowed CTE `{}`", cte.key),
                ));
            }
            (
                self.quote(&cte.physical)?,
                cte.output.clone(),
                cte.unique_key.clone(),
            )
        } else {
            let (declared, columns) = self
                .tables
                .iter()
                .find(|(key, _)| {
                    key.eq_ignore_ascii_case(&path) && key.split('.').count() == parts.len()
                })
                .ok_or_else(|| {
                    unresolved_node(
                        "table",
                        format!("`{path}` is not declared in the project's sources"),
                    )
                })?;
            let (relation, columns) = match self.target {
                #[cfg(feature = "clickhouse")]
                Dialect::ClickHouse => clickhouse_declared::binding(&path, declared, columns)?,
                _ => (
                    declared
                        .split('.')
                        .map(|key| self.quote(key))
                        .collect::<Result<Vec<_>, _>>()?
                        .join("."),
                    columns,
                ),
            };
            (
                relation,
                Output {
                    columns: declared_columns(columns)?,
                    ..Output::default()
                },
                None,
            )
        };
        let qualifier = match field(table, "alias") {
            Value::Null => name(field(table, "name"))?,
            alias => name(alias)?,
        };
        let sql = format!("{relation} AS {}", self.quote(&qualifier)?);
        Ok((
            sql,
            Input {
                qualifier,
                path: field(table, "alias").is_null().then_some(parts),
                output,
                unique_key,
            },
        ))
    }

    fn nested(&mut self, node: &Value, ctes: &ColumnsByName) -> Result<(String, Output), Refusal> {
        let (sql, columns, warning) = self.query(node, ctes)?;
        if let Some(reason) = warning {
            return Err(outside("alias", reason));
        }
        Ok((sql, columns))
    }

    fn query(&mut self, node: &Value, inherited: &ColumnsByName) -> Result<Projection, Refusal> {
        if !node["select"]["qualify"].is_null() {
            return self.latest(&node["select"], inherited);
        }
        let select = understood(
            &node["select"],
            "select",
            &[
                "expressions",
                "from",
                "with",
                "joins",
                "where_clause",
                "group_by",
                "distinct",
            ],
        )?;
        let mut ctes = inherited.to_vec();
        let mut definitions: Vec<String> = Vec::new();
        if !field(select, "with").is_null() {
            let with = understood(field(select, "with"), "with", &["ctes"])?;
            for entry in list(with, "ctes") {
                let cte = understood(entry, "cte", &["alias", "this"])?;
                let key = name(field(cte, "alias"))?;
                if ctes[inherited.len()..]
                    .iter()
                    .any(|prior| prior.key.eq_ignore_ascii_case(&key))
                {
                    return Err(outside("cte", format!("repeated CTE `{key}`")));
                }
                let mut physical = key.clone();
                if self.target == Dialect::Snowflake {
                    let mut suffix = 0;
                    while self
                        .tables
                        .keys()
                        .any(|table| table.eq_ignore_ascii_case(&physical))
                        || !self.reserved.insert(physical.to_ascii_lowercase())
                    {
                        suffix += 1;
                        physical = format!("_cte_{suffix}");
                    }
                }
                let shadows = inherited
                    .iter()
                    .any(|prior| prior.key.eq_ignore_ascii_case(&key));
                if shadows {
                    ctes.push(Cte {
                        key: key.clone(),
                        physical: physical.clone(),
                        output: Output::default(),
                        unique_key: None,
                    });
                }
                let (body, output) = self.nested(field(cte, "this"), &ctes)?;
                if shadows {
                    ctes.pop();
                }
                definitions.push(format!("{} AS ({body})", self.quote(&physical)?));
                let unique_key = grouped_key(&field(cte, "this")["select"], &output.columns);
                ctes.push(Cte {
                    key,
                    physical,
                    output,
                    unique_key,
                });
            }
        }
        let prefix = if definitions.is_empty() {
            String::new()
        } else {
            format!("WITH {} ", definitions.join(", "))
        };
        let from = understood(field(select, "from"), "from", &["expressions"])?;
        let [first] = list(from, "expressions") else {
            return Err(refused(
                "from",
                "use an explicit join between inputs".to_owned(),
            ));
        };
        let (mut relation, first) = self.relation(first, &ctes)?;
        let mut inputs = vec![first];
        for join in list(select, "joins") {
            let join = understood(
                join,
                "join",
                &[
                    "kind",
                    "this",
                    "on",
                    "use_outer_keyword",
                    "use_inner_keyword",
                ],
            )?;
            let kind = match field(join, "kind").as_str() {
                Some("Cross") if field(join, "on").is_null() => "CROSS",
                Some("Left") => "LEFT OUTER",
                Some("Full") => "FULL OUTER",
                Some("Inner") => "INNER",
                _ => {
                    return Err(refused(
                        "join",
                        "unsupported join between declared sources".to_owned(),
                    ));
                }
            };
            let (right, input) = self.relation(field(join, "this"), &ctes)?;
            if inputs
                .iter()
                .any(|other| other.qualifier.eq_ignore_ascii_case(&input.qualifier))
            {
                return Err(outside(
                    "join",
                    format!("repeated input `{}`", input.qualifier),
                ));
            }
            inputs.push(input);
            relation.push_str(&format!(" {kind} JOIN {right}"));
            if !matches!(kind, "CROSS") {
                let on = field(join, "on");
                let predicate = self.condition(on, &inputs)?;
                if matches!(kind, "FULL OUTER")
                    && self.target == Dialect::BigQuery
                    && !Self::has_join_key(on, &inputs)
                {
                    return Err(outside(
                        "join",
                        "BigQuery FULL JOIN needs an equality key between the two sides".to_owned(),
                    ));
                }
                relation.push_str(&format!(" ON {predicate}"));
            }
        }
        if !field(select, "where_clause").is_null() {
            let filter = understood(field(select, "where_clause"), "where", &["this"])?;
            relation.push_str(&format!(
                " WHERE {}",
                self.condition(field(filter, "this"), &inputs)?
            ));
        }
        let group = field(select, "group_by");
        if !group.is_null() {
            understood(group, "group_by", &["all"])?;
            if group["all"] != true {
                return Err(refused("group_by", "expected GROUP BY ALL".to_owned()));
            }
        }
        let (values, output, warning) = self.project(
            list(select, "expressions"),
            (&inputs, !group.is_null(), &mut relation),
        )?;
        let distinct = if field(select, "distinct") == true {
            if !output.rounding.is_empty() {
                return Err(outside(
                    "distinct",
                    "cannot deduplicate a rounded average".to_owned(),
                ));
            }
            "DISTINCT "
        } else {
            ""
        };
        Ok((
            format!("{prefix}SELECT {distinct}{values} FROM {relation}"),
            output,
            warning,
        ))
    }

    /// The arbitrary row number only partitions matches. It cannot be selected, filtered or used in a join.
    fn latest(&mut self, node: &Value, ctes: &ColumnsByName) -> Result<Projection, Refusal> {
        let select = understood(node, "select", &["expressions", "from", "joins", "qualify"])?;
        let from = understood(field(select, "from"), "from", &["expressions"])?;
        let ([source], [join]) = (list(from, "expressions"), list(select, "joins")) else {
            return Err(outside(
                "qualify",
                "expected a single inner join".to_owned(),
            ));
        };
        let join = understood(join, "join", &["kind", "this", "on", "use_inner_keyword"])?;
        let (left, first) = self.relation(source, ctes)?;
        let (right, second, id) = self.numbered(field(join, "this"), ctes)?;
        if !matches!(field(join, "kind").as_str(), Some("Inner"))
            || first.qualifier.eq_ignore_ascii_case(&second.qualifier)
            || first
                .output
                .columns
                .iter()
                .any(|(key, _)| key.eq_ignore_ascii_case(&id))
        {
            return Err(outside(
                "qualify",
                "expected distinct inputs and a private row identifier".to_owned(),
            ));
        }
        let inputs = [first, second];
        let on = self.condition(field(join, "on"), &inputs)?;
        let qualify = understood(field(select, "qualify"), "qualify", &["this"])?;
        let eq = understood(&field(qualify, "this")["eq"], "eq", &["left", "right"])?;
        let over = row_number(field(eq, "left"))?;
        let [partition] = list(over, "partition_by") else {
            return Err(outside(
                "qualify",
                "partition by the joined row identifier".to_owned(),
            ));
        };
        let column = understood(&partition["column"], "column", &["table", "name"])?;
        if !name(field(column, "table"))?.eq_ignore_ascii_case(&inputs[1].qualifier)
            || !name(field(column, "name"))?.eq_ignore_ascii_case(&id)
            || !matches!(field(eq, "right")["literal"]["value"].as_str(), Some("1"))
            || !matches!(
                field(eq, "right")["literal"]["literal_type"].as_str(),
                Some("number")
            )
        {
            return Err(outside(
                "qualify",
                "expected row number one per joined row".to_owned(),
            ));
        }
        let mut order: Vec<String> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        for sort in list(over, "order_by") {
            let fields = understood(sort, "order_by", &["this", "desc", "explicit_asc"])?;
            let col = self.column(field(fields, "this"), &inputs)?;
            if !field(fields, "nulls_first").is_null()
                || !matches!(col.ty, DuckdbType::Timestamp | DuckdbType::Date)
            {
                return Err(outside(
                    "qualify",
                    "expected date or timestamp ordering with default NULL placement".to_owned(),
                ));
            }
            let direction = if field(fields, "desc") == true {
                "DESC"
            } else {
                "ASC"
            };
            order.push(format!("{} {direction} NULLS LAST", col.sql));
            keys.push(col.sql);
        }
        let items = list(select, "expressions");
        for item in items {
            let expr = item.get("alias").map_or(item, |alias| &alias["this"]);
            let col = self.column(expr, &inputs)?;
            if order.is_empty()
                || (!keys.contains(&col.sql) && col.sql != self.reference(&inputs[1], &col.key)?)
            {
                return Err(outside(
                    "qualify",
                    "ties could change a projected value".to_owned(),
                ));
            }
        }
        let mut relation = format!("{left} INNER JOIN {right} ON {on}");
        let (values, columns, warning) = self.project(items, (&inputs, false, &mut relation))?;
        let key = self.reference(&inputs[1], &id)?;
        let order = order.join(", ");
        Ok((
            format!(
                "SELECT {values} FROM {relation} QUALIFY ROW_NUMBER() OVER (PARTITION BY {key} ORDER BY {order}) = 1"
            ),
            columns,
            warning,
        ))
    }

    fn numbered(
        &mut self,
        node: &Value,
        ctes: &ColumnsByName,
    ) -> Result<(String, Input, String), Refusal> {
        let sub = understood(&node["subquery"], "subquery", &["this", "alias"])?;
        let qualifier = name(field(sub, "alias"))?;
        let mut inner = field(sub, "this").clone();
        let select = understood(&inner["select"], "select", &["expressions", "from"])?;
        let Some((last, rest)) = list(select, "expressions").split_last() else {
            return Err(outside("qualify", "expected a numbered input".to_owned()));
        };
        let alias = understood(&last["alias"], "alias", &["this", "alias"])?;
        let id = name(field(alias, "alias"))?;
        let over = row_number(field(alias, "this"))?;
        if !list(over, "order_by").is_empty()
            || !list(over, "partition_by").is_empty()
            || rest.is_empty()
        {
            return Err(outside(
                "qualify",
                "expected ROW_NUMBER() OVER ()".to_owned(),
            ));
        }
        inner["select"]["expressions"] = Value::Array(rest.to_vec());
        let (sql, output) = self.nested(&inner, ctes)?;
        if output
            .columns
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case(&id))
        {
            return Err(outside("qualify", "repeated row identifier".to_owned()));
        }
        let relation = format!(
            "(SELECT q.*, ROW_NUMBER() OVER (ORDER BY NULL) AS {} FROM ({sql}) AS q) AS {}",
            self.quote(&id)?,
            self.quote(&qualifier)?
        );
        Ok((
            relation,
            Input {
                qualifier,
                path: None,
                output,
                unique_key: None,
            },
            id,
        ))
    }

    fn expand_star(
        &self,
        star: &Value,
        (inputs, grouped): (&[Input], bool),
        (sql, keys, output): (&mut Vec<String>, &mut Vec<String>, &mut Output),
    ) -> Result<(), Refusal> {
        let star = understood(star, "star", &["table"])?;
        let mut found = false;
        for input in inputs {
            if !field(star, "table").is_null()
                && !name(field(star, "table"))?.eq_ignore_ascii_case(&input.qualifier)
            {
                continue;
            }
            found = true;
            if grouped && !input.output.rounding.is_empty() {
                return Err(outside(
                    "group_by",
                    "cannot group by a rounded average".to_owned(),
                ));
            }
            for (key, ty) in &input.output.columns {
                sql.push(self.reference(input, key)?);
                keys.push(sql.len().to_string());
                if let Some(&mark) = input.output.rounding.get(key) {
                    output.rounding.insert(key.clone(), mark);
                }
                output.columns.push((key.clone(), *ty));
            }
        }
        if !found {
            return Err(unresolved_node(
                "star",
                format!("no input named `{}`", name(field(star, "table"))?),
            ));
        }
        Ok(())
    }

    fn project(
        &self,
        items: &[Value],
        (inputs, grouped, relation): (&[Input], bool, &mut String),
    ) -> Result<Projection, Refusal> {
        let target = self.target;
        let mut warning = None;
        let mut sql: Vec<String> = Vec::new();
        let mut output = Output::default();
        let mut keys: Vec<String> = Vec::new();
        let mut aggregated = false;
        for item in items {
            if let Some(star) = item.get("star") {
                self.expand_star(star, (inputs, grouped), (&mut sql, &mut keys, &mut output))?;
                continue;
            }
            let (expr, alias) = projected_value(item)?;
            let mut rounding = None;
            let function = expr
                .get("function")
                .or_else(|| expr.get("aggregate_function"));
            let (value, key, ty) = if expr["cast"]["this"]["add"].is_object() && alias.is_some() {
                let (value, ty) = self.interpolation(expr, inputs)?;
                aggregated = true;
                (value, String::new(), ty)
            } else if let Some(function) = function.filter(|f| {
                f["name"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("sum"))
            }) {
                let call = understood(function, "function", &["name", "args", "set_quantifier"])?;
                let [arg] = list(call, "args") else {
                    return Err(refused("function", "expected one SUM input".to_owned()));
                };
                aggregated = true;
                if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
                    return Err(refused(
                        "function",
                        "expected a single ordinary SUM".to_owned(),
                    ));
                }
                let (reference, ty, source) = if alias.is_some() {
                    let (sql, ty) = self.expression(arg, inputs)?;
                    (sql, ty, None)
                } else {
                    let col = self.column(arg, inputs)?;
                    (col.sql, col.ty, Some((col.key, col.spelling)))
                };
                let (sum, result) = self.exact_sum(&reference, ty)?;
                if let Some((key, spelling)) = source {
                    let label = format!("sum({spelling})");
                    if target == Dialect::BigQuery {
                        if warning.is_some() {
                            return Err(outside(
                                "sum",
                                "give multiple sums explicit aliases".to_owned(),
                            ));
                        }
                        warning = Some(format!(
                            "BigQuery cannot use parentheses in column names. Renamed `{label}` to `sum_{key}`. Supply an explicit alias to choose the result name."
                        ));
                        (sum, format!("sum_{key}"), result)
                    } else {
                        (sum, label, result)
                    }
                } else {
                    (sum, String::new(), result)
                }
            } else if let Some(call) = expr.get("within_group").or_else(|| {
                function.filter(|f| {
                    matches!(
                        f["name"]
                            .as_str()
                            .unwrap_or_default()
                            .to_ascii_lowercase()
                            .as_str(),
                        "count" | "max" | "avg"
                    )
                })
            }) {
                aggregated = true;
                let Some(key) = &alias else {
                    return Err(outside(
                        "aggregate",
                        "provide an aggregate alias".to_owned(),
                    ));
                };
                let (value, ty) = if expr.get("within_group").is_some() {
                    self.percentile(call, inputs)?
                } else {
                    let mark = self.log.divergence_mark();
                    let aggregate = self.aggregate(call, (inputs, grouped))?;
                    if self.log.divergence_mark() != mark {
                        rounding = Some(mark);
                    }
                    aggregate
                };
                (value, key.clone(), ty)
            } else if expr.get("column").is_some() || expr.get("name_path").is_some() {
                let column = self.projected_column(expr, inputs)?;
                rounding = column.rounding;
                keys.push((output.columns.len() + 1).to_string());
                (column.sql, column.key, column.ty)
            } else if let Some(key) = &alias {
                let (sql, ty) = match expr.get("window_function") {
                    Some(window) if !grouped => self.window(window, inputs)?,
                    _ => self.expression(expr, inputs)?,
                };
                if reads_input(expr) {
                    keys.push((output.columns.len() + 1).to_string());
                }
                (sql, key.clone(), ty)
            } else {
                return Err(outside("alias", "provide a result alias".to_owned()));
            };
            let result = alias.unwrap_or(key);
            sql.push(format!("{value} AS {}", self.quote(&result)?));
            if let Some(mark) = rounding {
                if grouped && function.is_none() {
                    return Err(outside(
                        "group_by",
                        "cannot group by a rounded average".to_owned(),
                    ));
                }
                output.rounding.insert(result.clone(), mark);
            }
            output.columns.push((result, ty));
        }
        unique(&output.columns)?;
        if grouped && !keys.is_empty() {
            relation.push_str(&format!(" GROUP BY {}", keys.join(", ")));
        } else if aggregated && !keys.is_empty() {
            return Err(outside(
                "group_by",
                "expected grouped keys or a scalar aggregate".to_owned(),
            ));
        }
        Ok((sql.join(", "), output, warning))
    }

    pub(super) fn exact_sum(
        &self,
        reference: &str,
        ty: DuckdbType,
    ) -> Result<(String, DuckdbType), Refusal> {
        let target = self.target;
        let (scale, result) = match ty {
            DuckdbType::Decimal { scale, .. } => (
                scale,
                DuckdbType::Decimal {
                    precision: 38,
                    scale,
                },
            ),
            DuckdbType::Signed { .. } => (0, DuckdbType::Hugeint),
            _ => {
                return Err(outside(
                    "sum",
                    format!("SUM needs an exact number, got {}", ty.name()),
                ));
            }
        };
        let wide = match target {
            #[cfg(feature = "clickhouse")]
            Dialect::ClickHouse => {
                return Ok((clickhouse_declared::sum(reference, result)?, result));
            }
            Dialect::BigQuery => "BIGNUMERIC".to_owned(),
            Dialect::Snowflake if scale == MAX_DECIMAL_PRECISION => {
                return Err(outside(
                    "sum",
                    "Snowflake NUMBER supports at most 37 fractional digits".to_owned(),
                ));
            }
            Dialect::Snowflake => format!("NUMBER(38, {scale})"),
            _ => format!("DECIMAL(38, {scale})"),
        };
        let sum = format!("SUM(CAST({reference} AS {wide}))");
        let sum = match (target, result) {
            (Dialect::BigQuery, DuckdbType::Decimal { scale, .. }) => format!(
                "IF(ABS({sum}) >= BIGNUMERIC '1e{}', ERROR('Overflow in SUM of DECIMAL'), {sum})",
                38 - scale
            ),
            (Dialect::BigQuery, DuckdbType::Hugeint) => format!(
                "IF({sum} < BIGNUMERIC '{}' OR {sum} > BIGNUMERIC '{}', ERROR('Overflow in SUM of integers'), {sum})",
                i128::MIN,
                i128::MAX
            ),
            _ => sum,
        };
        Ok((sum, result))
    }

    fn aggregate(
        &self,
        call: &Value,
        (inputs, grouped): (&[Input], bool),
    ) -> Result<(String, DuckdbType), Refusal> {
        let fields = understood(call, "aggregate", &["name", "args", "set_quantifier"])?;
        let [arg] = list(fields, "args") else {
            return Err(refused("aggregate", "expected one argument".to_owned()));
        };
        let op = call["name"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_uppercase();
        let quantifier = call["set_quantifier"].as_str();
        if matches!((op.as_str(), quantifier), ("COUNT", Some("none")))
            && let Some(star) = arg.get("star")
        {
            understood(star, "star", &[])?;
            if self.target == Dialect::ClickHouse {
                return Ok(("toInt64(count())".to_owned(), DuckdbType::BIGINT));
            }
            return Ok(("COUNT(*)".to_owned(), DuckdbType::BIGINT));
        }
        let (sql, ty) = self.expression(arg, inputs)?;
        #[cfg(feature = "clickhouse")]
        if self.target == Dialect::ClickHouse {
            return clickhouse_declared::aggregate(
                (&op, quantifier, grouped),
                (&sql, ty),
                self.log,
            );
        }
        match (op.as_str(), quantifier) {
            ("COUNT", Some("distinct")) => {
                Ok((format!("COUNT(DISTINCT {sql})"), DuckdbType::BIGINT))
            }
            ("COUNT", Some("none")) => Ok((format!("COUNT({sql})"), DuckdbType::BIGINT)),
            ("MAX", Some("none")) if ty != DuckdbType::Boolean => Ok((format!("MAX({sql})"), ty)),
            ("AVG", Some("none"))
                if matches!(
                    ty,
                    DuckdbType::Decimal {
                        precision: 38,
                        scale: 2
                    }
                ) =>
            {
                let (sum, _) = self.exact_sum(&sql, ty)?;
                let cents = match self.target {
                    Dialect::BigQuery => format!("CAST(({sum}) * 100 AS FLOAT64)"),
                    Dialect::Snowflake => format!("TO_DOUBLE(REPLACE(TO_VARCHAR({sum}), '.', ''))"),
                    _ => format!("CAST(REPLACE(CAST({sum} AS STRING), '.', '') AS DOUBLE)"),
                };
                let count = format!("NULLIF(COUNT({sql}), 0)");
                let value = if grouped {
                    format!("{cents} / ({count} * 100)")
                } else {
                    format!("{cents} / 100 / {count}")
                };
                self.log.divergence("decimal_avg_rounding", "fn:avg");
                Ok((value, DuckdbType::Double))
            }
            ("AVG", Some("none")) if matches!(ty, DuckdbType::Signed { .. }) => {
                let (sum, _) = self.exact_sum(&sql, ty)?;
                let float = match self.target {
                    Dialect::BigQuery => "FLOAT64",
                    _ => "DOUBLE",
                };
                Ok((
                    format!("CAST({sum} AS {float}) / NULLIF(COUNT({sql}), 0)"),
                    DuckdbType::Double,
                ))
            }
            _ => Err(outside("aggregate", format!("unsupported {op} input"))),
        }
    }

    fn percentile(&self, body: &Value, inputs: &[Input]) -> Result<(String, DuckdbType), Refusal> {
        if self.target == Dialect::ClickHouse {
            return Err(outside(
                "within_group",
                "unproved ClickHouse percentile interpolation".to_owned(),
            ));
        }
        let fields = understood(body, "within_group", &["this", "order_by"])?;
        let call = understood(
            &body["this"]["function"],
            "function",
            &["name", "args", "set_quantifier"],
        )?;
        let ([arg], [order]) = (list(call, "args"), list(fields, "order_by")) else {
            return Err(outside(
                "within_group",
                "expected one percentile and ordering key".to_owned(),
            ));
        };
        let sort = understood(order, "order_by", &["this"])?;
        let fraction = arg["literal"]["value"].as_str().unwrap_or_default();
        if !field(call, "name")
            .as_str()
            .is_some_and(|n| n.eq_ignore_ascii_case("percentile_cont"))
            || !matches!(field(call, "set_quantifier").as_str(), Some("none"))
            || !matches!(arg["literal"]["literal_type"].as_str(), Some("number"))
        {
            return Err(outside(
                "within_group",
                "expected a continuous percentile between zero and one".to_owned(),
            ));
        }
        let col = self.column(field(sort, "this"), inputs)?;
        let DuckdbType::Decimal { precision, scale } = col.ty else {
            return Err(outside(
                "within_group",
                "expected a decimal ordering key".to_owned(),
            ));
        };
        if precision > DOUBLE_DECIMAL_DIGITS
            || !matches!(fraction.trim_end_matches('0'), "0.5" | ".5")
        {
            return Err(outside(
                "within_group",
                format!(
                    "{:?} cannot guarantee DuckDB 2.0.0 decimal PERCENTILE_CONT rounding for this fraction or precision. For a median, use PERCENTILE_CONT(0.5) on a DECIMAL with at most 15 digits.",
                    self.target
                ),
            ));
        }
        let sql = decimal_median(self.target, &col.sql, scale);
        Ok((sql, col.ty))
    }

    fn window(&self, body: &Value, inputs: &[Input]) -> Result<(String, DuckdbType), Refusal> {
        let [input] = inputs else {
            return Err(outside("window", "expected one grouped input".to_owned()));
        };
        understood(body, "window_function", &["this", "over"])?;
        let call = understood(
            &body["this"]["function"],
            "function",
            &["name", "args", "set_quantifier"],
        )?;
        let over = understood(
            &body["over"],
            "over",
            &["partition_by", "order_by", "frame"],
        )?;
        let frame = field(over, "frame");
        if frame.is_null() {
            return self.ranked(call, over, input);
        }
        understood(frame, "frame", &["kind", "kind_text", "start", "end"])?;
        if !matches!(
            (
                frame["kind"].as_str(),
                frame["start"].as_str(),
                frame["end"].as_str()
            ),
            (
                Some("Rows"),
                Some("UnboundedPreceding"),
                Some("UnboundedFollowing")
            )
        ) || !matches!(field(call, "set_quantifier").as_str(), Some("none"))
        {
            return Err(outside(
                "window",
                "expected an explicit full-partition ROWS frame".to_owned(),
            ));
        }
        let ([arg], partitions, [order]) = (
            list(call, "args"),
            list(over, "partition_by"),
            list(over, "order_by"),
        ) else {
            return Err(outside(
                "window",
                "expected one value and one ordering key".to_owned(),
            ));
        };
        let sort = understood(order, "order_by", &["this"])?;
        if !field(sort, "nulls_first").is_null() {
            return Err(outside(
                "window",
                "expected default null ordering".to_owned(),
            ));
        }
        let key = self.column(field(sort, "this"), inputs)?;
        let mut keys = vec![key.key];
        let mut parts: Vec<String> = Vec::new();
        for part in partitions {
            if part.get("column").is_some() {
                keys.push(self.column(part, inputs)?.key);
            }
            parts.push(self.expression(part, inputs)?.0);
        }
        if parts.is_empty()
            || !input
                .unique_key
                .as_ref()
                .is_some_and(|required| required.iter().all(|k| keys.contains(k)))
        {
            return Err(outside("window", "ordering key is not unique".to_owned()));
        }
        let partition = parts.join(", ");
        let value = self.column(arg, inputs)?;
        let spec = format!(
            "OVER (PARTITION BY {partition} ORDER BY {} ASC NULLS LAST ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING)",
            key.sql
        );
        let name = field(call, "name")
            .as_str()
            .unwrap_or_default()
            .to_ascii_uppercase();
        match name.as_str() {
            #[cfg(feature = "clickhouse")]
            _ if self.target == Dialect::ClickHouse => {
                clickhouse_declared::window(&name, (&value.sql, value.ty), &spec)
            }
            "FIRST_VALUE" => Ok((format!("FIRST_VALUE({}) {spec}", value.sql), value.ty)),
            "AVG" if matches!(value.ty, DuckdbType::Signed { .. }) => {
                let (wide, float) = match self.target {
                    Dialect::BigQuery => ("BIGNUMERIC", "FLOAT64"),
                    Dialect::Snowflake => ("NUMBER(38,0)", "DOUBLE"),
                    _ => ("DECIMAL(38,0)", "DOUBLE"),
                };
                Ok((
                    format!(
                        "CAST(SUM(CAST({0} AS {wide})) {spec} AS {float}) / NULLIF(COUNT({0}) {spec}, 0)",
                        value.sql
                    ),
                    DuckdbType::Double,
                ))
            }
            _ => Err(outside("window", format!("unsupported window {name}"))),
        }
    }

    /// Tied ranks can be exchanged only when their entire input rows agree.
    fn ranked(
        &self,
        call: &Payload,
        over: &Payload,
        input: &Input,
    ) -> Result<(String, DuckdbType), Refusal> {
        let inputs = std::slice::from_ref(input);
        let mut parts: Vec<String> = Vec::new();
        for item in list(over, "partition_by") {
            parts.push(self.column(item, inputs)?.sql);
        }
        let partition = if parts.is_empty() {
            String::new()
        } else {
            format!("PARTITION BY {}", parts.join(", "))
        };
        let op = field(call, "name")
            .as_str()
            .unwrap_or_default()
            .to_ascii_uppercase();
        if !matches!(field(call, "set_quantifier").as_str(), Some("none")) {
            return Err(outside(
                "window",
                "expected ordinary ranking or count".to_owned(),
            ));
        }
        let sql = match (op.as_str(), list(call, "args"), list(over, "order_by")) {
            ("COUNT", [arg], []) => format!(
                "COUNT({}) OVER ({partition})",
                self.column(arg, inputs)?.sql
            ),
            ("ROW_NUMBER", [], [order]) => {
                let sort = understood(order, "order_by", &["this", "explicit_asc"])?;
                let value = self.column(field(sort, "this"), inputs)?;
                if field(sort, "nulls_first") == true
                    || !matches!(value.ty, DuckdbType::Decimal { .. })
                {
                    return Err(outside(
                        "window",
                        "expected ascending decimal order with NULLs last".to_owned(),
                    ));
                }
                for (key, _) in &input.output.columns {
                    if *key != value.key && !parts.contains(&self.reference(input, key)?) {
                        return Err(outside(
                            "window",
                            "a rank tie could change another column".to_owned(),
                        ));
                    }
                }
                format!(
                    "ROW_NUMBER() OVER ({partition} ORDER BY {} ASC NULLS LAST)",
                    value.sql
                )
            }
            _ => {
                return Err(outside(
                    "window",
                    "expected a full-partition COUNT or an ordered ROW_NUMBER".to_owned(),
                ));
            }
        };
        if self.target == Dialect::ClickHouse {
            return Ok((format!("accurateCast({sql}, 'Int64')"), DuckdbType::BIGINT));
        }
        Ok((sql, DuckdbType::BIGINT))
    }

    fn reference(&self, input: &Input, key: &str) -> Result<String, Refusal> {
        Ok(format!(
            "{}.{}",
            self.quote(&input.qualifier)?,
            self.quote(key)?
        ))
    }

    fn has_join_key(node: &Value, inputs: &[Input]) -> bool {
        let Some((kind, body)) = node_kind(node) else {
            return false;
        };
        match kind {
            "paren" => Self::has_join_key(&body["this"], inputs),
            "and" => {
                Self::has_join_key(&body["left"], inputs)
                    || Self::has_join_key(&body["right"], inputs)
            }
            "eq" | "null_safe_eq" => {
                let (left, right) = inputs.split_at(inputs.len() - 1);
                (key_on_side(&body["left"], left) && key_on_side(&body["right"], right))
                    || (key_on_side(&body["left"], right) && key_on_side(&body["right"], left))
            }
            _ => false,
        }
    }

    fn condition(&self, node: &Value, inputs: &[Input]) -> Result<String, Refusal> {
        let (sql, ty) = self.expression(node, inputs)?;
        if ty != DuckdbType::Boolean {
            return Err(outside(
                "condition",
                "expected a boolean predicate".to_owned(),
            ));
        }
        Ok(sql)
    }

    fn midnight(&self, value: &str) -> String {
        let ty = match self.target {
            Dialect::ClickHouse => "Nullable(DateTime64(6, 'UTC'))",
            Dialect::BigQuery => "DATETIME",
            _ => "TIMESTAMP_NTZ",
        };
        format!("CAST({value} AS {ty})")
    }

    fn truncate(&self, body: &Value, inputs: &[Input]) -> Result<(String, DuckdbType), Refusal> {
        let call = understood(body, "function", &["name", "args", "set_quantifier"])?;
        let [unit, arg] = list(call, "args") else {
            return Err(refused(
                "date_trunc",
                "expected a calendar unit and value".to_owned(),
            ));
        };
        let unit = unit["literal"]["value"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_uppercase();
        if !matches!(unit.as_str(), "YEAR" | "QUARTER" | "MONTH" | "WEEK" | "DAY") {
            return Err(outside("date_trunc", "expected a calendar unit".to_owned()));
        }
        let (value, ty) = self.expression(arg, inputs)?;
        let time = match ty {
            DuckdbType::Date => self.midnight(&value),
            DuckdbType::Timestamp => value,
            _ => {
                return Err(outside(
                    "date_trunc",
                    "expected a date or timestamp".to_owned(),
                ));
            }
        };
        let sql = match (self.target, unit.as_str()) {
            (Dialect::ClickHouse, _) => {
                self.midnight(&format!("dateTrunc('{unit}', {time}, 'UTC')"))
            }
            (Dialect::BigQuery, "WEEK") => format!("DATETIME_TRUNC({time}, ISOWEEK)"),
            (Dialect::BigQuery, _) => format!("DATETIME_TRUNC({time}, {unit})"),
            (Dialect::Snowflake, "WEEK") => {
                format!("DATEADD(day, 1 - DAYOFWEEKISO({time}), DATE_TRUNC('DAY', {time}))")
            }
            (Dialect::Databricks, _) => {
                format!("CAST(DATE_TRUNC('{unit}', {time}) AS TIMESTAMP_NTZ)")
            }
            _ => format!("DATE_TRUNC('{unit}', {time})"),
        };
        Ok((sql, DuckdbType::Timestamp))
    }

    fn cast(&self, body: &Value, inputs: &[Input]) -> Result<(String, DuckdbType), Refusal> {
        let fields = understood(body, "cast", &["this", "to"])?;
        let to = field(fields, "to");
        understood(to, "data_type", &["data_type"])?;
        if !to["precision"].is_null() {
            return Err(outside(
                "cast",
                "timestamp precision is not supported".to_owned(),
            ));
        }
        let arg = field(fields, "this");
        let (value, ty) = self.expression(arg, inputs)?;
        match (to["data_type"].as_str(), ty) {
            (Some("timestamp"), DuckdbType::Date) => {
                Ok((self.midnight(&value), DuckdbType::Timestamp))
            }
            (Some("timestamp"), DuckdbType::Timestamp) => Ok((value, ty)),
            (Some("timestamp"), DuckdbType::Varchar) if calendar_literal(arg) => Ok((
                self.midnight(&format!("DATE {value}")),
                DuckdbType::Timestamp,
            )),
            (
                Some("double"),
                DuckdbType::Signed { .. } | DuckdbType::Hugeint | DuckdbType::Decimal { .. },
            ) => {
                if self.target == Dialect::ClickHouse {
                    return Ok((format!("toFloat64({value})"), DuckdbType::Double));
                }
                let float = if self.target == Dialect::BigQuery {
                    "FLOAT64"
                } else {
                    "DOUBLE"
                };
                Ok((format!("CAST({value} AS {float})"), DuckdbType::Double))
            }
            _ => Err(outside("cast", "unsupported metric cast".to_owned())),
        }
    }

    fn arithmetic(
        &self,
        body: &Value,
        inputs: &[Input],
        subtract: bool,
    ) -> Result<(String, DuckdbType), Refusal> {
        let fields = understood(body, "arithmetic", &["left", "right"])?;
        let (left, ty) = self.expression(field(fields, "left"), inputs)?;
        let rhs = field(fields, "right");
        if let Some(span) = rhs.get("interval")
            && ty == DuckdbType::Timestamp
        {
            understood(span, "interval", &["this", "unit"])?;
            let unit = match span["unit"]["unit"].as_str() {
                Some("Day") => "DAY",
                Some("Month") => "MONTH",
                Some("Week") => "WEEK",
                Some("Year") => "YEAR",
                _ => {
                    return Err(outside(
                        "interval",
                        "unsupported calendar interval".to_owned(),
                    ));
                }
            };
            let (count, kind) = self.expression(&span["this"], inputs)?;
            if kind != DuckdbType::INTEGER || span["this"].get("literal").is_none() {
                return Err(outside(
                    "interval",
                    "expected a literal interval".to_owned(),
                ));
            }
            let sql = match self.target {
                Dialect::ClickHouse => {
                    let op = if subtract { "-" } else { "+" };
                    format!("({left} {op} INTERVAL {count} {unit})")
                }
                Dialect::BigQuery => {
                    let op = if subtract {
                        "DATETIME_SUB"
                    } else {
                        "DATETIME_ADD"
                    };
                    format!("{op}({left}, INTERVAL {count} {unit})")
                }
                _ => {
                    let sign = if subtract { "-" } else { "" };
                    let shifted = format!("DATEADD({unit}, {sign}{count}, {left})");
                    if self.target == Dialect::Databricks {
                        format!("CAST({shifted} AS TIMESTAMP_NTZ)")
                    } else {
                        shifted
                    }
                }
            };
            return Ok((sql, ty));
        }
        let (right, other) = self.expression(rhs, inputs)?;
        if subtract && ty == DuckdbType::INTEGER && other == DuckdbType::Double {
            return Ok((format!("({left} - {right})"), DuckdbType::Double));
        }
        let DuckdbType::Decimal { precision, scale } = ty else {
            return Err(outside(
                "arithmetic",
                "expected decimal operands".to_owned(),
            ));
        };
        if ty != other
            || precision == INT64_DECIMAL_WIDTH
            || (precision == MAX_DECIMAL_PRECISION && scale > MIN_ADJUSTED_SCALE)
        {
            return Err(outside(
                "arithmetic",
                "unsupported decimal promotion".to_owned(),
            ));
        }
        let op = if subtract { "-" } else { "+" };
        let mut sql = format!("({left} {op} {right})");
        #[cfg(feature = "clickhouse")]
        if precision == MAX_DECIMAL_PRECISION && self.target == Dialect::ClickHouse {
            sql = clickhouse_declared::checked_decimal(
                &format!("(toDecimal256({left},{scale}) {op} toDecimal256({right},{scale}))"),
                scale,
            );
        }
        if precision == MAX_DECIMAL_PRECISION && self.target == Dialect::BigQuery {
            sql = format!(
                "IF(ABS({sql}) >= BIGNUMERIC '1e{}', ERROR('Decimal overflow'), {sql})",
                38 - scale
            );
        }
        Ok((
            sql,
            DuckdbType::Decimal {
                precision: (precision + 1).min(MAX_DECIMAL_PRECISION),
                scale,
            },
        ))
    }

    /// Exact inputs have no negative zero. A floating divisor also needs its sign bit.
    fn ratio(&self, body: &Value, inputs: &[Input]) -> Result<(String, DuckdbType), Refusal> {
        let fields = understood(body, "div", &["left", "right"])?;
        let denominator = field(fields, "right");
        let (left, lty) = self.expression(field(fields, "left"), inputs)?;
        let (right, rty) = self.expression(denominator, inputs)?;
        if lty == DuckdbType::Double
            && rty == DuckdbType::Double
            && null_if_zero(&denominator["cast"]["this"])
        {
            return Ok((format!("({left} / {right})"), DuckdbType::Double));
        }
        if lty.as_decimal().is_none() || rty.as_decimal().is_none() {
            return Err(outside(
                "div",
                "expected exact inputs or a guarded floating ratio".to_owned(),
            ));
        }
        let sql = if self.target == Dialect::ClickHouse {
            format!("(toFloat64({left}) / toFloat64({right}))")
        } else if self.target == Dialect::BigQuery {
            format!("IEEE_DIVIDE(CAST({left} AS FLOAT64), CAST({right} AS FLOAT64))")
        } else {
            let infinity = if self.target == Dialect::Snowflake {
                "inf"
            } else {
                "Infinity"
            };
            format!(
                "CASE WHEN {right} = 0 THEN CASE WHEN {left} IS NULL THEN NULL \
                 WHEN {left} = 0 THEN CAST('NaN' AS DOUBLE) \
                 WHEN {left} < 0 THEN CAST('-{infinity}' AS DOUBLE) ELSE CAST('{infinity}' AS DOUBLE) END \
                 ELSE CAST({left} AS DOUBLE) / CAST(NULLIF({right}, 0) AS DOUBLE) END"
            )
        };
        Ok((sql, DuckdbType::Double))
    }

    fn expression(&self, node: &Value, inputs: &[Input]) -> Result<(String, DuckdbType), Refusal> {
        let Some((kind, body)) = node_kind(node) else {
            return Err(refused("expression", "missing expression".to_owned()));
        };
        match kind {
            "concat" if self.target == Dialect::ClickHouse => {
                let fields = understood(body, kind, &["left", "right"])?;
                let (left, a) = self.expression(field(fields, "left"), inputs)?;
                let (right, b) = self.expression(field(fields, "right"), inputs)?;
                if ![a, b]
                    .iter()
                    .all(|ty| matches!(ty, DuckdbType::Varchar | DuckdbType::Signed { .. }))
                {
                    return Err(outside(
                        kind,
                        "expected integer or text operands".to_owned(),
                    ));
                }
                Ok((
                    format!("concat(toString({left}),toString({right}))"),
                    DuckdbType::Varchar,
                ))
            }
            "column" | "name_path" => {
                let column = self.column(node, inputs)?;
                Ok((column.sql, column.ty))
            }
            "paren" => self.expression(field(understood(body, kind, &["this"])?, "this"), inputs),
            "extract" => self.calendar_part(body, inputs),
            "in" => self.integer_list(body, inputs),
            "concat" => self.concatenate(body, inputs),
            "mul" => self.weighted_decimal(body, inputs),
            _ => self.computed(node, (kind, body), inputs),
        }
    }

    fn concatenate(&self, body: &Value, inputs: &[Input]) -> Result<(String, DuckdbType), Refusal> {
        let fields = understood(body, "concat", &["left", "right"])?;
        let text = if self.target == Dialect::Snowflake {
            "VARCHAR"
        } else {
            "STRING"
        };
        let operand = |key| {
            let (sql, ty) = self.expression(field(fields, key), inputs)?;
            match ty {
                DuckdbType::Varchar => Ok(sql),
                DuckdbType::Signed { .. } => Ok(format!("CAST({sql} AS {text})")),
                _ => Err(outside(
                    "concat",
                    "expected text or a signed integer".to_owned(),
                )),
            }
        };
        Ok((
            format!("CONCAT({}, {})", operand("left")?, operand("right")?),
            DuckdbType::Varchar,
        ))
    }

    fn calendar_part(
        &self,
        body: &Value,
        inputs: &[Input],
    ) -> Result<(String, DuckdbType), Refusal> {
        let kind = "extract";
        let fields = understood(body, kind, &["field", "this"])?;
        let unit = field(fields, "field");
        let part = unit
            .as_str()
            .or_else(|| unit["Custom"].as_str())
            .unwrap_or_default();
        let (value, ty) = self.expression(field(fields, "this"), inputs)?;
        if !matches!(ty, DuckdbType::Date | DuckdbType::Timestamp) {
            return Err(outside(kind, "expected a date or timestamp".to_owned()));
        }
        let sql = match part.to_ascii_lowercase().as_str() {
            "month" => format!("EXTRACT(MONTH FROM {value})"),
            "isodow" => match self.target {
                Dialect::Snowflake => format!("DAYOFWEEKISO({value})"),
                Dialect::BigQuery => {
                    format!("(MOD(EXTRACT(DAYOFWEEK FROM {value}) + 5, 7) + 1)")
                }
                Dialect::ClickHouse => format!("toInt64(toDayOfWeek({value},0))"),
                _ => format!("(WEEKDAY({value}) + 1)"),
            },
            _ => return Err(outside(kind, format!("unsupported calendar part {part}"))),
        };
        Ok((sql, DuckdbType::BIGINT))
    }

    fn integer_list(
        &self,
        body: &Value,
        inputs: &[Input],
    ) -> Result<(String, DuckdbType), Refusal> {
        let kind = "in";
        let fields = understood(body, kind, &["this", "expressions", "not"])?;
        let (value, ty) = self.expression(field(fields, "this"), inputs)?;
        let mut values: Vec<String> = Vec::new();
        for item in list(fields, "expressions") {
            let (literal, other) = self.expression(item, inputs)?;
            if item.get("literal").is_none() || other != DuckdbType::INTEGER {
                return Err(outside(kind, "expected integer literals".to_owned()));
            }
            values.push(literal);
        }
        if values.is_empty() || ty != DuckdbType::BIGINT {
            return Err(outside(
                kind,
                "expected an integer and a nonempty list".to_owned(),
            ));
        }
        let op = if body["not"] == true { "NOT IN" } else { "IN" };
        Ok((
            format!("({value} {op} ({}))", values.join(", ")),
            DuckdbType::Boolean,
        ))
    }

    fn computed(
        &self,
        node: &Value,
        (kind, body): (&str, &Value),
        inputs: &[Input],
    ) -> Result<(String, DuckdbType), Refusal> {
        match kind {
            "function"
                if body["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case("date_trunc"))
                    && matches!(body["set_quantifier"].as_str(), Some("none")) =>
            {
                self.truncate(body, inputs)
            }
            "cast" => self.cast(body, inputs),
            "add" | "sub" => self.arithmetic(body, inputs, matches!(kind, "sub")),
            "div" => self.ratio(body, inputs),
            "function" if null_if_zero(node) => {
                let call = understood(body, kind, &["name", "args", "set_quantifier"])?;
                let (value, ty) = self.expression(&field(call, "args")[0], inputs)?;
                if !matches!(
                    ty,
                    DuckdbType::Signed { .. } | DuckdbType::Hugeint | DuckdbType::Decimal { .. }
                ) {
                    return Err(outside(kind, "expected a numeric input".to_owned()));
                }
                Ok((format!("NULLIF({value}, 0)"), ty))
            }
            "case" => {
                let fields = understood(body, kind, &["whens", "else_"])?;
                let [pair] = list(fields, "whens") else {
                    return Err(refused(kind, "expected one searched condition".to_owned()));
                };
                let predicate = self.condition(&pair[0], inputs)?;
                let (value, ty) = self.expression(&pair[1], inputs)?;
                let otherwise = match field(fields, "else_") {
                    Value::Null => String::new(),
                    node => {
                        let (alternate, other) = self.expression(node, inputs)?;
                        if ty != other {
                            return Err(outside(kind, "CASE needs matching branches".to_owned()));
                        }
                        format!(" ELSE {alternate}")
                    }
                };
                Ok((
                    format!("CASE WHEN {predicate} THEN {value}{otherwise} END"),
                    ty,
                ))
            }
            "literal" if matches!(body["literal_type"].as_str(), Some("number")) => {
                let value = body["value"]
                    .as_str()
                    .unwrap_or_default()
                    .parse::<i32>()
                    .map_err(|_| outside(kind, "expected an integer literal".to_owned()))?;
                Ok((value.to_string(), DuckdbType::INTEGER))
            }
            "boolean" => Ok((
                if body["value"] == true {
                    "TRUE"
                } else {
                    "FALSE"
                }
                .to_owned(),
                DuckdbType::Boolean,
            )),
            "literal" if matches!(body["literal_type"].as_str(), Some("string")) => {
                let text = body["value"].as_str().unwrap_or_default();
                if text.contains(['\\', '\'', '$']) || text.chars().any(char::is_control) {
                    return Err(outside(kind, "unsupported string escape".to_owned()));
                }
                Ok((format!("'{text}'"), DuckdbType::Varchar))
            }
            "function"
                if body["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case("coalesce"))
                    && matches!(body["set_quantifier"].as_str(), Some("none")) =>
            {
                let call = understood(body, kind, &["name", "args", "set_quantifier"])?;
                let [first, rest @ ..] = list(call, "args") else {
                    return Err(refused(kind, "empty COALESCE".to_owned()));
                };
                let (sql, ty) = self.expression(first, inputs)?;
                let mut args = vec![sql];
                for arg in rest {
                    let (value, other) = self.expression(arg, inputs)?;
                    if matches!(ty,DuckdbType::Decimal{precision:MAX_DECIMAL_PRECISION,scale} if scale < MAX_DECIMAL_PRECISION)
                        && matches!(arg["literal"]["value"].as_str(), Some("0"))
                        && other == DuckdbType::INTEGER
                    {
                        args.push(value);
                        continue;
                    }
                    if ty != other {
                        return Err(outside(kind, "COALESCE needs matching types".to_owned()));
                    }
                    args.push(value);
                }
                Ok((format!("COALESCE({})", args.join(", ")), ty))
            }
            "is_null" => {
                let fields = understood(body, kind, &["this", "not"])?;
                let (value, _) = self.expression(field(fields, "this"), inputs)?;
                let test = if body["not"] == true {
                    "IS NOT NULL"
                } else {
                    "IS NULL"
                };
                Ok((format!("({value} {test})"), DuckdbType::Boolean))
            }
            _ => self.predicate((kind, body), inputs),
        }
    }

    fn predicate(
        &self,
        (kind, body): (&str, &Value),
        inputs: &[Input],
    ) -> Result<(String, DuckdbType), Refusal> {
        let op = match kind {
            "eq" => "=",
            "neq" => "<>",
            "lt" => "<",
            "gt" => ">",
            "lte" => "<=",
            "gte" => ">=",
            "and" => "AND",
            "or" => "OR",
            "null_safe_eq" if self.target == Dialect::Databricks => "<=>",
            "null_safe_eq" => "IS NOT DISTINCT FROM",
            _ => {
                return Err(refused(
                    kind,
                    format!("unsupported declared expression `{kind}`"),
                ));
            }
        };
        let fields = understood(body, kind, &["left", "right"])?;
        let (mut left, mut ty) = self.expression(field(fields, "left"), inputs)?;
        let (mut right, mut other) = self.expression(field(fields, "right"), inputs)?;
        match (ty, other) {
            (DuckdbType::INTEGER, DuckdbType::BIGINT | DuckdbType::Hugeint) => ty = other,
            (DuckdbType::BIGINT | DuckdbType::Hugeint, DuckdbType::INTEGER) => other = ty,
            (DuckdbType::Timestamp, DuckdbType::Varchar)
                if calendar_literal(field(fields, "right")) =>
            {
                right = self.midnight(&format!("DATE {right}"));
                other = ty;
            }
            (DuckdbType::Timestamp, DuckdbType::Date) => {
                right = self.midnight(&right);
                other = ty;
            }
            (DuckdbType::Date, DuckdbType::Timestamp) => {
                left = self.midnight(&left);
                ty = other;
            }
            _ => {}
        }
        if ty != other || (matches!(kind, "and" | "or") && ty != DuckdbType::Boolean) {
            return Err(outside(
                kind,
                "predicate needs matching operand types".to_owned(),
            ));
        }
        if matches!(kind, "null_safe_eq") && self.target == Dialect::BigQuery {
            let fallback = match ty {
                DuckdbType::Varchar => "''",
                DuckdbType::Boolean => "FALSE",
                DuckdbType::Date => "DATE '1970-01-01'",
                DuckdbType::Timestamp => "DATETIME '1970-01-01 00:00:00'",
                DuckdbType::Signed { .. } | DuckdbType::Decimal { .. } | DuckdbType::Hugeint => "0",
                _ => return Err(outside(kind, "unsupported null-safe key".to_owned())),
            };
            return Ok((
                format!(
                    "(({left} IS NULL) = ({right} IS NULL) AND IFNULL({left}, {fallback}) = IFNULL({right}, {fallback}))"
                ),
                DuckdbType::Boolean,
            ));
        }
        Ok((format!("({left} {op} {right})"), DuckdbType::Boolean))
    }
    pub(super) fn column(&self, node: &Value, inputs: &[Input]) -> Result<BoundColumn, Refusal> {
        let column = self.projected_column(node, inputs)?;
        if column.rounding.is_some() {
            return Err(outside(
                "column",
                "a rounded average requires a direct projection".to_owned(),
            ));
        }
        Ok(column)
    }

    fn projected_column(&self, node: &Value, inputs: &[Input]) -> Result<BoundColumn, Refusal> {
        let (key, prefix) = if let Some(full) = node.get("name_path") {
            let fields = understood(full, "name_path", &["parts"])?;
            let Some((last, parts)) = list(fields, "parts").split_last() else {
                return Err(refused("column", "empty column path".to_owned()));
            };
            (
                name(last)?,
                parts.iter().map(name).collect::<Result<Vec<_>, _>>()?,
            )
        } else {
            let fields = understood(&node["column"], "column", &["name", "table"])?;
            let key = name(field(fields, "name"))?;
            let prefix = match field(fields, "table") {
                Value::Null => Vec::new(),
                table => vec![name(table)?],
            };
            (key, prefix)
        };
        let spelling = prefix
            .iter()
            .chain([&key])
            .map(|part| label_part(part))
            .collect::<Vec<_>>()
            .join(".");
        let mut found = None;
        for input in inputs {
            let matches = match prefix.as_slice() {
                [] => true,
                [table] => input.qualifier.eq_ignore_ascii_case(table),
                parts => input.path.as_ref().is_some_and(|path| {
                    path.len() == parts.len()
                        && path
                            .iter()
                            .zip(parts)
                            .all(|(a, b)| a.eq_ignore_ascii_case(b))
                }),
            };
            if !matches {
                continue;
            }
            if let Some((column, ty)) = input
                .output
                .columns
                .iter()
                .find(|(column, _)| column.eq_ignore_ascii_case(&key))
            {
                if found.is_some() {
                    return Err(unresolved_node(
                        "column",
                        format!("ambiguous column `{spelling}`"),
                    ));
                }
                found = Some(BoundColumn {
                    key: column.clone(),
                    ty: *ty,
                    spelling: spelling.clone(),
                    rounding: input.output.rounding.get(column).copied(),
                    sql: self.reference(input, column)?,
                });
            }
        }
        found.ok_or_else(|| unresolved_node("column", format!("no declared column `{spelling}`")))
    }
}

/// At half rank DuckDB 2.0.0’s fused interpolation is exact for 15-digit scaled integers before truncation.
fn decimal_median(target: Dialect, value: &str, scale: u8) -> String {
    let (integer, half) = if target == Dialect::BigQuery {
        ("BIGNUMERIC", "NUMERIC '0.5'")
    } else {
        ("DECIMAL(15, 0)", "0.5")
    };
    let rank = format!("(GREATEST(COUNT({value}) - 1, 0) * {half})");
    let factor = 10_u64.pow(u32::from(scale));
    let unit = if scale == 0 {
        "1".to_owned()
    } else {
        format!("0.{}1", "0".repeat(usize::from(scale - 1)))
    };
    let at = |round: &str| {
        let index = format!("{round}({rank})");
        let item = match target {
            Dialect::BigQuery => format!(
                "ARRAY_AGG({value} * {factor} IGNORE NULLS ORDER BY {value})[SAFE_OFFSET(CAST({index} AS INT64))]"
            ),
            Dialect::Snowflake => format!(
                "GET(ARRAY_AGG({value} * {factor}) WITHIN GROUP (ORDER BY {value}), CAST({index} AS INTEGER))"
            ),
            _ => format!("GET(SORT_ARRAY(COLLECT_LIST({value} * {factor})), CAST({index} AS INT))"),
        };
        format!("CAST({item} AS {integer})")
    };
    let low = at("FLOOR");
    let high = at("CEIL");
    let raw = format!("(({low} + {high}) * {half})");
    match target {
        Dialect::BigQuery => format!("(CAST(TRUNC({raw}) AS BIGNUMERIC) * BIGNUMERIC '{unit}')"),
        Dialect::Snowflake => format!("(CAST(TRUNC({raw}) AS NUMBER(15, 0)) * {unit})"),
        _ => format!("(CAST({raw} AS BIGINT) * {unit})"),
    }
}

/// GROUP BY ALL excludes expressions that read no input, even inside a function.
fn reads_input(node: &Value) -> bool {
    match node {
        Value::Object(fields) => {
            matches!(node_kind(node), Some(("column" | "name_path", _)))
                || fields.values().any(reads_input)
        }
        Value::Array(items) => items.iter().any(reads_input),
        _ => false,
    }
}

fn projected_value(item: &Value) -> Result<(&Value, Option<String>), Refusal> {
    match node_kind(item) {
        Some(("alias", alias)) => {
            let fields = understood(alias, "alias", &["this", "alias"])?;
            Ok((field(fields, "this"), Some(name(field(fields, "alias"))?)))
        }
        _ => Ok((item, None)),
    }
}

fn row_number(node: &Value) -> Result<&Payload, Refusal> {
    let window = understood(
        &node["window_function"],
        "window_function",
        &["this", "over"],
    )?;
    let call = understood(
        &field(window, "this")["function"],
        "function",
        &["name", "set_quantifier"],
    )?;
    if !field(call, "name")
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("row_number"))
        || !matches!(field(call, "set_quantifier").as_str(), Some("none"))
    {
        return Err(outside("qualify", "expected ROW_NUMBER()".to_owned()));
    }
    understood(field(window, "over"), "over", &["partition_by", "order_by"])
}

/// A distinct spine joined on the first grouping key retains one row per spine value and remaining dimensions.
fn spine_key(select: &Value, ctes: &ColumnsByName) -> Option<Vec<String>> {
    if !select["with"].is_null() {
        return None;
    }
    let [join] = select["joins"].as_array()?.as_slice() else {
        return None;
    };
    if !matches!(join["kind"].as_str(), Some("Left")) {
        return None;
    }
    let binding = |node: &Value| {
        let table = &node["table"];
        if !table["schema"].is_null() || !table["catalog"].is_null() {
            return None;
        }
        let key = table["name"]["name"].as_str()?;
        let cte = ctes
            .iter()
            .rev()
            .find(|cte| cte.key.eq_ignore_ascii_case(key))?;
        Some((
            table["alias"]["name"].as_str()?.to_owned(),
            cte.unique_key.as_ref()?,
        ))
    };
    let (left, spine) = binding(&select["from"]["expressions"][0])?;
    let (right, grouped) = binding(&join["this"])?;
    let [day] = spine.as_slice() else {
        return None;
    };
    let (date, rest) = grouped.split_first()?;
    let matches = |node: &Value, alias: &str, key: &str| {
        let col = &node["column"];
        col["table"]["name"] == alias && col["name"]["name"] == key
    };
    let eq = &join["on"]["eq"];
    let items = select["expressions"].as_array()?;
    if !matches(&eq["left"], &right, date)
        || !matches(&eq["right"], &left, day)
        || !matches(items.first()?, &left, day)
    {
        return None;
    }
    for key in rest {
        if !items.iter().any(|item| matches(item, &right, key)) {
            return None;
        }
    }
    Some(
        std::iter::once(day.clone())
            .chain(rest.iter().cloned())
            .collect(),
    )
}

/// Direct dimensions of GROUP BY ALL and single-column DISTINCT projections identify unique rows.
fn grouped_key(select: &Value, columns: &Columns) -> Option<Vec<String>> {
    if select["distinct"] == true && columns.len() == 1 {
        return Some(vec![columns.first()?.0.clone()]);
    }
    if select["group_by"]["all"] != true {
        return None;
    }
    let items = select["expressions"].as_array()?;
    let (measure, dimensions) = items.split_last()?;
    if dimensions.is_empty() || !dimensions.iter().all(|item| item.get("column").is_some()) {
        return None;
    }
    let expr = &measure["alias"]["this"];
    let function = expr
        .get("function")
        .or_else(|| expr.get("aggregate_function"))?;
    match function["name"].as_str()?.to_ascii_uppercase().as_str() {
        "SUM" | "COUNT" | "AVG" | "MAX" => Some(
            columns
                .iter()
                .take(dimensions.len())
                .map(|(key, _)| key.clone())
                .collect(),
        ),
        _ => None,
    }
}

fn null_if_zero(node: &Value) -> bool {
    let call = &node["function"];
    call["name"]
        .as_str()
        .is_some_and(|name| name.eq_ignore_ascii_case("nullif"))
        && matches!(call["set_quantifier"].as_str(), Some("none"))
        && matches!(call["args"].as_array().map(Vec::as_slice), Some([_,zero]) if matches!(zero["literal"]["literal_type"].as_str(),Some("number")) && matches!(zero["literal"]["value"].as_str(),Some("0")))
}

fn calendar_literal(node: &Value) -> bool {
    let Some(text) = node["literal"]["value"].as_str() else {
        return false;
    };
    text.len() == "YYYY-MM-DD".len() && matches!(calendar_date(text), Some((1.., _, _)))
}

/// A BigQuery FULL JOIN needs an equality between keys from opposite sides.
fn key_on_side(node: &Value, inputs: &[Input]) -> bool {
    match node_kind(node) {
        Some(("paren", body)) => key_on_side(&body["this"], inputs),
        Some(("column", body)) => {
            let Some(alias) = body["table"]["name"].as_str() else {
                return false;
            };
            inputs
                .iter()
                .any(|input| input.qualifier.eq_ignore_ascii_case(alias))
        }
        Some(("function", body)) => body["args"].as_array().is_some_and(|args| {
            !args.is_empty() && args.iter().all(|arg| key_on_side(arg, inputs))
        }),
        _ => false,
    }
}

fn unique(columns: &Columns) -> Result<(), Refusal> {
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (key, _) in columns {
        if !seen.insert(key.to_ascii_lowercase()) {
            return Err(outside("column", format!("repeated column `{key}`")));
        }
    }
    Ok(())
}

fn declared_columns(columns: &Value) -> Result<Columns, Refusal> {
    let mut input = Columns::new();
    for entry in columns.as_array().into_iter().flatten() {
        let Some(key) = entry[0].as_str().filter(|key| !key.is_empty()) else {
            return Err(outside(
                "column",
                "expected a nonempty source column".to_owned(),
            ));
        };
        let spelling = entry[1].as_str().unwrap_or_default();
        let ty = source_type(spelling).ok_or_else(|| {
            outside(
                "column",
                format!("unsupported DuckDB type `{spelling}` for `{key}`"),
            )
        })?;
        input.push((key.to_owned(), ty));
    }
    unique(&input)?;
    Ok(input)
}

fn source_type(spelling: &str) -> Option<DuckdbType> {
    Some(match spelling.trim().to_ascii_uppercase().as_str() {
        "INTEGER" | "INT" => DuckdbType::INTEGER,
        "BIGINT" => DuckdbType::BIGINT,
        "VARCHAR" | "TEXT" => DuckdbType::Varchar,
        "BOOLEAN" | "BOOL" => DuckdbType::Boolean,
        "DATE" => DuckdbType::Date,
        "TIMESTAMP" => DuckdbType::Timestamp,
        decimal => {
            let params = decimal
                .strip_prefix("DECIMAL")?
                .trim()
                .strip_prefix('(')?
                .strip_suffix(')')?;
            let (precision, scale) = params.split_once(',')?;
            let (Ok(precision), Ok(scale)) =
                (precision.trim().parse::<u8>(), scale.trim().parse::<u8>())
            else {
                return None;
            };
            if !(1..=38).contains(&precision) || scale > precision {
                return None;
            }
            DuckdbType::Decimal { precision, scale }
        }
    })
}

/// DuckDB quotes every keyword class in implicit result names, even unreserved words.
fn label_part(part: &str) -> String {
    if plain(part) && sqlbabel_parse::duckdb::classify(part) == Default::default() {
        part.to_owned()
    } else {
        format!("\"{}\"", part.replace('"', "\"\""))
    }
}
