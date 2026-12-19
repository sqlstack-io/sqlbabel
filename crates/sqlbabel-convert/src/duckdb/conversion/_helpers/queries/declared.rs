//! Bind physical tables by their full declared path. Unlike inline fixtures, their rows are unknown.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, outside, refused, understood, unresolved_node,
};
use crate::duckdb::conversion::constants::QUERY_RULE;
use crate::duckdb::conversion::models::DuckdbType;

/// Target SQL, ordered result columns and any warning about a changed label.
type Projection = (String, Columns, Option<String>);
type ColumnsByName = [(String, Columns)];

/// Keep self-contained fixtures and file readers on their original conversion paths.
pub(crate) fn declared_query(
    node: &Value,
    tables: &Payload,
    (log, target): (&ProvenanceLog, Dialect),
) -> Option<Result<Projection, Refusal>> {
    let mut first = node.get("select")?;
    while let Some(inner) = first["with"]["ctes"][0]["this"]
        .get("select")
        .or_else(|| first["from"]["expressions"][0]["subquery"]["this"].get("select"))
    {
        first = inner;
    }
    if !first["with"].is_null()
        || !plain(first["from"]["expressions"][0]["table"]["name"]["name"].as_str()?)
    {
        return None;
    }
    let _rule = log.rule(QUERY_RULE);
    Some(Project { tables, target }.query(node, &[]))
}

struct Project<'a> {
    tables: &'a Payload,
    target: Dialect,
}

struct Input {
    qualifier: String,
    path: Option<String>,
    columns: Columns,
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
    if !plain(&value) {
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
            Dialect::Snowflake => super::snowflake::quoted(key),
            _ => Ok(format!("`{key}`")),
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
                },
            ));
        }
        let table = understood(
            &node["table"],
            "table",
            &["name", "schema", "catalog", "alias"],
        )?;
        let path = ["catalog", "schema", "name"]
            .into_iter()
            .map(|key| field(table, key))
            .filter(|part| !part.is_null())
            .map(name)
            .collect::<Result<Vec<_>, _>>()?
            .join(".");
        let (declared, columns) = if let Some((key, columns)) =
            ctes.iter().find(|(key, _)| key.eq_ignore_ascii_case(&path))
        {
            (key, columns.clone())
        } else {
            let (declared, columns) = self
                .tables
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(&path))
                .ok_or_else(|| {
                    unresolved_node(
                        "table",
                        format!("`{path}` is not declared in the project's sources"),
                    )
                })?;
            (declared, declared_columns(columns)?)
        };
        let qualifier = match field(table, "alias") {
            Value::Null => name(field(table, "name"))?,
            alias => name(alias)?,
        };
        let relation = declared
            .split('.')
            .map(|key| self.quote(key))
            .collect::<Result<Vec<_>, _>>()?
            .join(".");
        let sql = format!("{relation} AS {}", self.quote(&qualifier)?);
        Ok((
            sql,
            Input {
                qualifier,
                path: field(table, "alias").is_null().then_some(path),
                columns,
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
            &["expressions", "from", "with", "joins", "where_clause"],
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
                    .any(|(prior, _)| prior.eq_ignore_ascii_case(&key))
                {
                    return Err(outside("cte", format!("repeated CTE `{key}`")));
                }
                let (body, columns) = self.nested(field(cte, "this"), &ctes)?;
                definitions.push(format!("{} AS ({body})", self.quote(&key)?));
                ctes.push((key, columns));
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
        let (values, output, warning) = self.project(list(select, "expressions"), &inputs)?;
        Ok((
            format!("{prefix}SELECT {values} FROM {relation}"),
            output,
            warning,
        ))
    }

    fn project(&self, items: &[Value], inputs: &[Input]) -> Result<Projection, Refusal> {
        let target = self.target;
        let mut warning = None;
        let mut sql: Vec<String> = Vec::new();
        let mut output = Columns::new();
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
            let (value, key, ty) = if let Some(function) = expr.get("function").filter(|f| {
                f["name"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("sum"))
            }) {
                let call = understood(function, "function", &["name", "args", "set_quantifier"])?;
                let [arg] = list(call, "args") else {
                    return Err(refused("function", "expected one SUM input".to_owned()));
                };
                if items.len() != 1
                    || !matches!(field(call, "set_quantifier").as_str(), None | Some("none"))
                {
                    return Err(refused(
                        "function",
                        "expected a single ordinary SUM".to_owned(),
                    ));
                }
                let BoundColumn {
                    key,
                    ty,
                    spelling,
                    sql: reference,
                } = self.column(arg, inputs)?;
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
                    Dialect::BigQuery => "BIGNUMERIC".to_owned(),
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
                let label = sum_label(&spelling);
                if alias.is_none() && target == Dialect::BigQuery {
                    warning = Some(format!(
                        "BigQuery cannot use parentheses in column names. Renamed `{label}` to `sum_{key}`. Supply an explicit alias to choose the result name."
                    ));
                    (sum, format!("sum_{key}"), result)
                } else {
                    (sum, label, result)
                }
            } else if let Some(key) = &alias {
                let (sql, ty) = self.expression(expr, inputs)?;
                (sql, key.clone(), ty)
            } else {
                let column = self.column(expr, inputs)?;
                (column.sql, column.key, column.ty)
            };
            let result = alias.unwrap_or(key);
            sql.push(format!("{value} AS {}", self.quote(&result)?));
            output.push((result, ty));
        }
        unique(&output)?;
        Ok((sql.join(", "), output, warning))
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

    fn expression(&self, node: &Value, inputs: &[Input]) -> Result<(String, DuckdbType), Refusal> {
        let Some((kind, body)) = node_kind(node) else {
            return Err(refused("expression", "missing expression".to_owned()));
        };
        match kind {
            "column" | "name_path" => {
                let column = self.column(node, inputs)?;
                Ok((column.sql, column.ty))
            }
            "paren" => self.expression(field(understood(body, kind, &["this"])?, "this"), inputs),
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
            _ => {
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
                let (left, ty) = self.expression(field(fields, "left"), inputs)?;
                let (right, other) = self.expression(field(fields, "right"), inputs)?;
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
                        DuckdbType::Signed { .. }
                        | DuckdbType::Decimal { .. }
                        | DuckdbType::Hugeint => "0",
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
        }
    }

    fn column(&self, node: &Value, inputs: &[Input]) -> Result<BoundColumn, Refusal> {
        let (key, prefix) = if let Some(full) = node.get("name_path") {
            let fields = understood(full, "name_path", &["parts"])?;
            let Some((last, parts)) = list(fields, "parts").split_last() else {
                return Err(refused("column", "empty column path".to_owned()));
            };
            let prefix = parts
                .iter()
                .map(name)
                .collect::<Result<Vec<_>, _>>()?
                .join(".");
            (name(last)?, Some(prefix))
        } else {
            let fields = understood(&node["column"], "column", &["name", "table"])?;
            let key = name(field(fields, "name"))?;
            let prefix = match field(fields, "table") {
                Value::Null => None,
                table => Some(name(table)?),
            };
            (key, prefix)
        };
        let spelling = prefix
            .as_ref()
            .map_or_else(|| key.clone(), |p| format!("{p}.{key}"));
        let mut found = None;
        for input in inputs {
            if let Some(p) = &prefix
                && !input.qualifier.eq_ignore_ascii_case(p)
                && !input
                    .path
                    .as_ref()
                    .is_some_and(|path| path.eq_ignore_ascii_case(p))
            {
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
        let Some(key) = entry[0].as_str().filter(|key| plain(key)) else {
            return Err(outside(
                "column",
                "expected a plain source column".to_owned(),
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
fn sum_label(spelling: &str) -> String {
    let parts = spelling.split('.').map(|part| {
        if sqlbabel_parse::duckdb::classify(part) == Default::default() {
            part.to_owned()
        } else {
            format!("\"{part}\"")
        }
    });
    format!("sum({})", parts.collect::<Vec<_>>().join("."))
}
