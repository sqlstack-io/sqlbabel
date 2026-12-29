//! Bind outer query clauses to their projected positions before renaming result columns.

use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, bare_column, field, list, outside, understood,
};
use crate::duckdb::conversion::models::{
    DeclaredInput as Input, DeclaredOutput as Output, DeclaredProject as Project, DuckdbType,
};
use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

fn count(node: &Value) -> Option<i64> {
    let literal = &node["literal"];
    if !matches!(literal["literal_type"].as_str(), Some("number")) {
        return None;
    }
    let Ok(n) = literal["value"].as_str()?.parse() else {
        return None;
    };
    (n >= 0).then_some(n)
}

impl Project<'_> {
    pub(super) fn substring(
        &self,
        body: &Value,
        inputs: &[Input],
    ) -> Result<(String, DuckdbType), Refusal> {
        let call = understood(body, "function", &["name", "set_quantifier", "args"])?;
        let invalid = || {
            outside(
                "substring",
                "expected text, a positive start and a nonnegative length".to_owned(),
            )
        };
        let [arg, start, length] = list(call, "args") else {
            return Err(invalid());
        };
        let (sql, ty) = self.expression(arg, inputs)?;
        let start = i32::try_from(count(start).ok_or_else(invalid)?).map_err(|_| invalid())?;
        let length = i32::try_from(count(length).ok_or_else(invalid)?).map_err(|_| invalid())?;
        if start == 0
            || ty != DuckdbType::Varchar
            || !matches!(field(call, "set_quantifier").as_str(), Some("none"))
        {
            return Err(invalid());
        }
        Ok((format!("SUBSTR({sql}, {start}, {length})"), ty))
    }

    fn position(
        &self,
        node: &Value,
        (select, inputs): (&Payload, &[Input]),
        output: Option<&Output>,
    ) -> Result<usize, Refusal> {
        let items = list(select, "expressions");
        let width = output.map_or(items.len(), |o| o.columns.len());
        let invalid = || outside("column", "expected an unambiguous projected key".to_owned());
        if let Some(n) = count(node) {
            let p = usize::try_from(n).map_err(|_| invalid())?;
            return (p > 0 && p <= width).then_some(p).ok_or_else(invalid);
        }
        if let Some(out) = output
            && let Some(name) = bare_column(node)
            && let Some(i) = out
                .columns
                .iter()
                .position(|(k, _)| k.eq_ignore_ascii_case(&name))
        {
            return Ok(i + 1);
        }
        let value = self.column(node, inputs)?.sql;
        let mut position = None;
        for (i, item) in items.iter().enumerate() {
            if item.get("star").is_some() {
                return Err(invalid());
            }
            let expr = item.get("alias").map_or(item, |a| &a["this"]);
            if expr.get("column").is_some() && self.column(expr, inputs)?.sql == value {
                if position.is_some() {
                    return Err(invalid());
                }
                position = Some(i + 1);
            }
        }
        position.ok_or_else(invalid)
    }

    pub(super) fn grouping(
        &self,
        select: &Payload,
        inputs: &[Input],
        (keys, aggregated): (&[String], bool),
    ) -> Result<String, Refusal> {
        if field(select, "group_by").is_null() {
            if aggregated && !keys.is_empty() {
                return Err(outside(
                    "group_by",
                    "expected grouped keys or a scalar aggregate".to_owned(),
                ));
            }
            return Ok(String::new());
        }
        let group = understood(
            field(select, "group_by"),
            "group_by",
            &["all", "expressions"],
        )?;
        let terms = list(group, "expressions");
        let clause = format!(" GROUP BY {}", keys.join(", "));
        if field(group, "all") == true && terms.is_empty() {
            return Ok(if keys.is_empty() {
                String::new()
            } else {
                clause
            });
        }
        let mut positions = terms
            .iter()
            .map(|term| self.position(term, (select, inputs), None))
            .collect::<Result<Vec<_>, _>>()?;
        positions.sort_unstable();
        if positions.is_empty()
            || !positions
                .iter()
                .map(usize::to_string)
                .eq(keys.iter().cloned())
        {
            return Err(outside(
                "group_by",
                "expected exactly the projected grouping keys".to_owned(),
            ));
        }
        Ok(clause)
    }

    pub(super) fn having(select: &Payload) -> Result<&'static str, Refusal> {
        if !field(select, "having").is_null() {
            let having = understood(field(select, "having"), "having", &["this"])?;
            let mut test = field(having, "this");
            while let Some(paren) = test.get("paren") {
                test = field(understood(paren, "paren", &["this"])?, "this");
            }
            let gt = understood(&test["gt"], "gt", &["left", "right"])?;
            let call = understood(
                &field(gt, "left")["function"],
                "function",
                &["name", "args", "set_quantifier"],
            )?;
            if !field(call, "name")
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("count"))
                || !matches!(field(call, "set_quantifier").as_str(), Some("none"))
                || !matches!(list(call,"args"),[arg] if count(arg)==Some(1))
                || count(field(gt, "right")) != Some(0)
            {
                return Err(outside("having", "expected COUNT(1) > 0".to_owned()));
            }
            return Ok(" HAVING COUNT(1) > 0");
        }
        Ok("")
    }

    pub(super) fn row_clauses(
        &self,
        select: &Payload,
        inputs: &[Input],
        output: &Output,
    ) -> Result<String, Refusal> {
        let mut sql = String::new();
        if !field(select, "order_by").is_null() {
            let order = understood(field(select, "order_by"), "order_by", &["expressions"])?;
            let mut keys: Vec<String> = Vec::new();
            for item in list(order, "expressions") {
                let key = understood(
                    item,
                    "order_by",
                    &["this", "desc", "nulls_first", "explicit_asc"],
                )?;
                let position = self.position(field(key, "this"), (select, inputs), Some(output))?;
                if output
                    .rounding
                    .contains_key(&output.columns[position - 1].0)
                {
                    return Err(outside(
                        "order_by",
                        "cannot sort by a rounded average".to_owned(),
                    ));
                }
                let direction = if field(key, "desc") == true {
                    "DESC"
                } else {
                    "ASC"
                };
                let nulls = if field(key, "nulls_first") == true {
                    "FIRST"
                } else {
                    "LAST"
                };
                keys.push(format!("{position} {direction} NULLS {nulls}"));
            }
            sql.push_str(&format!(" ORDER BY {}", keys.join(", ")));
        }
        for clause in ["limit", "offset"] {
            let node = field(select, clause);
            if node.is_null() {
                continue;
            }
            let fields = understood(node, clause, &["this"])?;
            let n = count(field(fields, "this")).ok_or_else(|| {
                outside(clause, "expected a nonnegative integer count".to_owned())
            })?;
            if matches!(clause, "offset") && field(select, "limit").is_null() {
                return Err(outside(clause, "OFFSET requires LIMIT".to_owned()));
            }
            sql.push_str(&format!(" {} {n}", clause.to_ascii_uppercase()));
        }
        Ok(sql)
    }
}
