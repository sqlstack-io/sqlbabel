//! Bind physical tables by their full declared path. Unlike inline fixtures, their rows are unknown.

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
use crate::duckdb::conversion::models::DuckdbType;

/// Target SQL, ordered result columns and any warning about a changed label.
type Projection = (String, Columns, Option<String>);
type ColumnsByName = [(String, Columns, Option<String>)];

/// Keep self-contained fixtures and file readers on their original conversion paths.
pub(crate) fn declared_query(
    node: &Value,
    tables: &Payload,
    (log, target): (&ProvenanceLog, Dialect),
) -> Option<Result<Projection, Refusal>> {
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
            #[cfg(feature = "clickhouse")]
            log,
        }
        .query(node, &[]),
    )
}

struct Project<'a> {
    tables: &'a Payload,
    target: Dialect,
    #[cfg(feature = "clickhouse")]
    log: &'a ProvenanceLog,
}

struct Input {
    qualifier: String,
    path: Option<Vec<String>>,
    columns: Columns,
    unique_key: Option<String>,
}

struct BoundColumn {
    key: String,
    ty: DuckdbType,
    spelling: String,
    sql: String,
}

fn plain(name: &str) -> bool {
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

    fn relation(&self, node: &Value, ctes: &ColumnsByName) -> Result<(String, Input), Refusal> {
        if let Some(sub) = node.get("subquery") {
            let fields = understood(sub, "subquery", &["this", "alias"])?;
            let qualifier = name(field(fields, "alias"))?;
            let (sql, columns) = self.nested(field(fields, "this"), ctes)?;
            return Ok((
                format!("({sql}) AS {}", self.quote(&qualifier)?),
                Input {
                    qualifier,
                    columns,
                    path: None,
                    unique_key: None,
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
        let (relation, columns, unique_key) = if let Some((key, columns, unique_key)) = ctes
            .iter()
            .find(|(key, ..)| parts.len() == 1 && key.eq_ignore_ascii_case(&path))
        {
            (self.quote(key)?, columns.clone(), unique_key.clone())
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
            (relation, declared_columns(columns)?, None)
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
                columns,
                unique_key,
            },
        ))
    }

    fn nested(&self, node: &Value, ctes: &ColumnsByName) -> Result<(String, Columns), Refusal> {
        let (sql, columns, warning) = self.query(node, ctes)?;
        if let Some(reason) = warning {
            return Err(outside("alias", reason));
        }
        Ok((sql, columns))
    }

    fn query(&self, node: &Value, inherited: &ColumnsByName) -> Result<Projection, Refusal> {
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
                if ctes
                    .iter()
                    .any(|(prior, ..)| prior.eq_ignore_ascii_case(&key))
                {
                    return Err(outside("cte", format!("repeated CTE `{key}`")));
                }
                let (body, columns) = self.nested(field(cte, "this"), &ctes)?;
                definitions.push(format!("{} AS ({body})", self.quote(&key)?));
                let unique_key = grouped_key(&field(cte, "this")["select"], &columns);
                ctes.push((key, columns, unique_key));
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

    fn project(
        &self,
        items: &[Value],
        (inputs, grouped, relation): (&[Input], bool, &mut String),
    ) -> Result<Projection, Refusal> {
        let target = self.target;
        let mut warning = None;
        let mut sql: Vec<String> = Vec::new();
        let mut output = Columns::new();
        let mut keys: Vec<String> = Vec::new();
        let mut aggregated = false;
        for item in items {
            if let Some(star) = item.get("star") {
                let star = understood(star, "star", &["table"])?;
                let mut found = false;
                for input in inputs {
                    if !field(star, "table").is_null()
                        && !name(field(star, "table"))?.eq_ignore_ascii_case(&input.qualifier)
                    {
                        continue;
                    }
                    found = true;
                    for (key, ty) in &input.columns {
                        sql.push(self.reference(input, key)?);
                        keys.push(sql.len().to_string());
                        output.push((key.clone(), *ty));
                    }
                }
                if !found {
                    return Err(unresolved_node(
                        "star",
                        format!("no input named `{}`", name(field(star, "table"))?),
                    ));
                }
                continue;
            }
            let (expr, alias) = match node_kind(item) {
                Some(("alias", alias)) => {
                    let fields = understood(alias, "alias", &["this", "alias"])?;
                    (field(fields, "this"), Some(name(field(fields, "alias"))?))
                }
                _ => (item, None),
            };
            let function = expr
                .get("function")
                .or_else(|| expr.get("aggregate_function"));
            let (value, key, ty) = if let Some(function) = function.filter(|f| {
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
                    self.aggregate(call, (inputs, grouped))?
                };
                (value, key.clone(), ty)
            } else if let Some(key) = &alias {
                let (sql, ty) = match expr.get("window_function") {
                    Some(window) if !grouped => self.window(window, inputs)?,
                    _ => self.expression(expr, inputs)?,
                };
                if reads_input(expr) {
                    keys.push((output.len() + 1).to_string());
                }
                (sql, key.clone(), ty)
            } else {
                let column = self.column(expr, inputs)?;
                keys.push((output.len() + 1).to_string());
                (column.sql, column.key, column.ty)
            };
            let result = alias.unwrap_or(key);
            sql.push(format!("{value} AS {}", self.quote(&result)?));
            output.push((result, ty));
        }
        unique(&output)?;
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

    fn exact_sum(&self, reference: &str, ty: DuckdbType) -> Result<(String, DuckdbType), Refusal> {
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
        #[cfg(not(feature = "clickhouse"))]
        let _ = grouped;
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
        let ([arg], [partition], [order]) = (
            list(call, "args"),
            list(over, "partition_by"),
            list(over, "order_by"),
        ) else {
            return Err(outside(
                "window",
                "expected one value, partition and ordering key".to_owned(),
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
        if input.unique_key.as_ref() != Some(&key.key) {
            return Err(outside("window", "ordering key is not unique".to_owned()));
        }
        let (partition, _) = self.expression(partition, inputs)?;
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
    fn column(&self, node: &Value, inputs: &[Input]) -> Result<BoundColumn, Refusal> {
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

/// A sole GROUP BY ALL dimension gives the next query a deterministic window order.
fn grouped_key(select: &Value, columns: &Columns) -> Option<String> {
    if select["group_by"]["all"] != true {
        return None;
    }
    let items = select["expressions"].as_array()?;
    let [dimension, measure] = items.as_slice() else {
        return None;
    };
    dimension.get("column")?;
    let expr = &measure["alias"]["this"];
    let function = expr
        .get("function")
        .or_else(|| expr.get("aggregate_function"))?;
    match function["name"].as_str()?.to_ascii_uppercase().as_str() {
        "SUM" | "COUNT" | "AVG" | "MAX" => Some(columns.first()?.0.clone()),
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
