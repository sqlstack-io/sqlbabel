//! Fixed-point terms used to interpolate ranked decimals without converting to double.

use crate::duckdb::conversion::_helpers::support::tree::{
    field, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::constants::MAX_DECIMAL_PRECISION;
use crate::duckdb::conversion::models::{
    DeclaredInput as Input, DeclaredProject as Project, DuckdbType,
};
use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Term {
    Integer,
    Decimal(u8),
    Predicate,
}

impl Term {
    fn scale(self) -> Result<u8, Refusal> {
        match self {
            Self::Integer => Ok(0),
            Self::Decimal(scale) => Ok(scale),
            Self::Predicate => Err(outside(
                "decimal",
                "expected a numeric interpolation term".to_owned(),
            )),
        }
    }
}

impl Project<'_> {
    /// Keep the whole cents and fractional cents separate until after summation.
    pub(super) fn weighted_decimal(
        &self,
        body: &Value,
        inputs: &[Input],
    ) -> Result<(String, DuckdbType), Refusal> {
        let product = understood(body, "mul", &["left", "right"])?;
        let left = field(product, "left");
        let weight = field(product, "right");
        if !weight["paren"]["this"]["case"].is_object() {
            return Err(outside(
                "mul",
                "expected a conditional integer weight".to_owned(),
            ));
        }
        let (value, scale) = self.exact_term(left, (inputs, false))?;
        let (factor, places) = self.exact_term(weight, (inputs, false))?;
        let scale = scale.scale()?;
        if !matches!(scale, 2 | 3) || places.scale()? != 0 {
            return Err(outside(
                "mul",
                "expected cents or tenths of cents and an integer weight".to_owned(),
            ));
        }
        Ok((
            format!("({value} * {factor})"),
            DuckdbType::Decimal {
                precision: 38,
                scale,
            },
        ))
    }

    pub(super) fn interpolation(
        &self,
        node: &Value,
        inputs: &[Input],
    ) -> Result<(String, DuckdbType), Refusal> {
        let cast = understood(&node["cast"], "cast", &["this", "to"])?;
        let to = understood(
            field(cast, "to"),
            "data_type",
            &["data_type", "precision", "scale"],
        )?;
        let arg = field(cast, "this");
        if !matches!(field(to, "data_type").as_str(), Some("decimal"))
            || !matches!(
                (field(to, "precision").as_u64(), field(to, "scale").as_u64()),
                (Some(12), Some(2))
            )
            || !arg["add"]["left"]["add"]["left"]["function"]["name"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("sum"))
        {
            return Err(outside(
                "cast",
                "expected a weighted decimal sum returning DECIMAL(12,2)".to_owned(),
            ));
        }
        let (sql, scale) = self.exact_term(arg, (inputs, true))?;
        if !matches!(scale, Term::Decimal(2)) {
            return Err(outside(
                "cast",
                "round the fractional sum to cents".to_owned(),
            ));
        }
        let result = match self.target {
            Dialect::ClickHouse => format!(
                "CAST(if(throwIf(ifNull(abs({sql}) >= 10000000000, 0), 'Overflow in DECIMAL(12,2)'), NULL, {sql}) AS Nullable(Decimal(12,2)))"
            ),
            Dialect::BigQuery => format!(
                "IF(ABS({sql}) >= BIGNUMERIC '1e10', ERROR('Overflow in DECIMAL(12,2)'), {sql})"
            ),
            _ => format!("CAST({sql} AS DECIMAL(12,2))"),
        };
        Ok((
            result,
            DuckdbType::Decimal {
                precision: 12,
                scale: 2,
            },
        ))
    }

    /// Bind decimal arithmetic without passing through floating point or rounding a rank product.
    fn exact_term(
        &self,
        node: &Value,
        context: (&[Input], bool),
    ) -> Result<(String, Term), Refusal> {
        let (inputs, aggregate) = context;
        let invalid = || {
            outside(
                "decimal",
                "unsupported fixed-point interpolation term".to_owned(),
            )
        };
        let (kind, body) = node_kind(node).ok_or_else(invalid)?;
        match kind {
            "column" if !aggregate => {
                let col = self.column(node, inputs)?;
                match col.ty {
                    DuckdbType::Decimal {
                        precision: 12,
                        scale: 2,
                    } => Ok((col.sql, Term::Decimal(2))),
                    _ => Err(invalid()),
                }
            }
            "literal" if matches!(body["literal_type"].as_str(), Some("number")) => {
                let value = body["value"].as_str().ok_or_else(invalid)?;
                match value.parse::<u8>() {
                    Ok(n) => Ok((n.to_string(), Term::Integer)),
                    Err(_) => Err(invalid()),
                }
            }
            "paren" | "neg" => {
                let fields = understood(body, kind, &["this"])?;
                let (value, scale) = self.exact_term(field(fields, "this"), context)?;
                let sign = if matches!(kind, "neg") {
                    scale.scale()?;
                    "-"
                } else {
                    ""
                };
                Ok((format!("({sign}{value})"), scale))
            }
            "cast" => {
                let cast = understood(body, kind, &["this", "to"])?;
                let to = understood(
                    field(cast, "to"),
                    "data_type",
                    &["data_type", "precision", "scale"],
                )?;
                let arg = field(cast, "this");
                if !matches!(field(to, "data_type").as_str(), Some("decimal")) {
                    return Err(invalid());
                }
                let (value, width, scale) =
                    match (field(to, "precision").as_u64(), field(to, "scale").as_u64()) {
                        (Some(38), Some(0)) if !aggregate => {
                            let col = self.column(arg, inputs)?;
                            if col.ty != DuckdbType::BIGINT {
                                return Err(invalid());
                            }
                            (col.sql, 38, 0)
                        }
                        (Some(1), Some(1))
                            if matches!(arg["literal"]["value"].as_str(), Some("0.1")) =>
                        {
                            ("0.1".to_owned(), 1, 1)
                        }
                        (Some(2), Some(2))
                            if matches!(arg["literal"]["value"].as_str(), Some("0.01")) =>
                        {
                            ("0.01".to_owned(), 2, 2)
                        }
                        _ => return Err(invalid()),
                    };
                let sql = match self.target {
                    Dialect::ClickHouse if scale == 0 => {
                        format!("CAST({value} AS Nullable(Decimal(38,0)))")
                    }
                    Dialect::ClickHouse => format!("toDecimal128('{value}', {scale})"),
                    Dialect::BigQuery if scale == 0 => format!("CAST({value} AS BIGNUMERIC)"),
                    Dialect::BigQuery => format!("BIGNUMERIC '{value}'"),
                    _ => format!("CAST({value} AS DECIMAL({width},{scale}))"),
                };
                Ok((sql, Term::Decimal(scale)))
            }
            "function" => {
                let call = understood(body, kind, &["name", "args", "set_quantifier"])?;
                if !matches!(field(call, "set_quantifier").as_str(), Some("none")) {
                    return Err(invalid());
                }
                let op = field(call, "name")
                    .as_str()
                    .ok_or_else(invalid)?
                    .to_ascii_uppercase();
                match (op.as_str(), list(call, "args")) {
                    ("SUM", [arg]) if aggregate => {
                        let col = self.column(arg, inputs)?;
                        let DuckdbType::Decimal {
                            precision: 38,
                            scale: scale @ (2 | 3),
                        } = col.ty
                        else {
                            return Err(invalid());
                        };
                        Ok((self.exact_sum(&col.sql, col.ty)?.0, Term::Decimal(scale)))
                    }
                    ("ABS", [arg]) => {
                        let (sql, scale) = self.exact_term(arg, context)?;
                        scale.scale()?;
                        Ok((format!("ABS({sql})"), scale))
                    }
                    ("ROUND" | "TRUNC", [arg, digits])
                        if matches!(digits["literal"]["value"].as_str(), Some("2")) =>
                    {
                        let (sql, scale) = self.exact_term(arg, context)?;
                        if !matches!(scale, Term::Decimal(3)) {
                            return Err(invalid());
                        }
                        let value = if self.target == Dialect::ClickHouse {
                            format!("CAST({op}({sql}, 2) AS Nullable(Decimal(38,2)))")
                        } else if self.target == Dialect::Databricks
                            && matches!(op.as_str(), "TRUNC")
                        {
                            format!("CAST(({sql} - ({sql} % 0.01)) AS DECIMAL(38,2))")
                        } else {
                            format!("{op}({sql}, 2)")
                        };
                        Ok((value, Term::Decimal(2)))
                    }
                    _ => Err(invalid()),
                }
            }
            "case" => {
                let fields = understood(body, kind, &["whens", "else_"])?;
                let (other, mut scale) = self.exact_term(field(fields, "else_"), context)?;
                let mut sql = String::from("CASE");
                for pair in list(fields, "whens") {
                    let (condition, predicate) = self.exact_term(&pair[0], context)?;
                    if predicate != Term::Predicate {
                        return Err(outside(
                            "case",
                            "expected a Boolean interpolation condition".to_owned(),
                        ));
                    }
                    let (value, places) = self.exact_term(&pair[1], context)?;
                    if places != Term::Integer || scale != Term::Integer {
                        scale = Term::Decimal(scale.scale()?.max(places.scale()?));
                    }
                    sql.push_str(&format!(" WHEN {condition} THEN {value}"));
                }
                Ok((format!("{sql} ELSE {other} END"), scale))
            }
            _ => {
                let op = match kind {
                    "mul" => "*",
                    "add" => "+",
                    "sub" => "-",
                    "and" => "AND",
                    "eq" => "=",
                    "lt" => "<",
                    "gt" => ">",
                    "lte" => "<=",
                    "gte" => ">=",
                    _ => return Err(invalid()),
                };
                let fields = understood(body, kind, &["left", "right"])?;
                let (left, a) = self.exact_term(field(fields, "left"), context)?;
                let (right, b) = self.exact_term(field(fields, "right"), context)?;
                let scale = binary_term(kind, a, b)?;
                Ok((format!("({left} {op} {right})"), scale))
            }
        }
    }
}

/// DuckDB evaluates two integer operands at their original width before decimal promotion.
fn binary_term(kind: &str, left: Term, right: Term) -> Result<Term, Refusal> {
    if matches!(kind, "and") {
        return if left == Term::Predicate && right == Term::Predicate {
            Ok(Term::Predicate)
        } else {
            Err(outside(
                "and",
                "expected two Boolean interpolation conditions".to_owned(),
            ))
        };
    }
    let (a, b) = (left.scale()?, right.scale()?);
    match kind {
        "mul" | "add" | "sub" if left == Term::Integer && right == Term::Integer => Err(outside(
            kind,
            "integer interpolation arithmetic can overflow before promotion".to_owned(),
        )),
        "mul" => a
            .checked_add(b)
            .filter(|&s| s <= MAX_DECIMAL_PRECISION)
            .map(Term::Decimal)
            .ok_or_else(|| outside(kind, "decimal interpolation scale exceeds 38".to_owned())),
        "add" | "sub" => Ok(Term::Decimal(a.max(b))),
        _ => Ok(Term::Predicate),
    }
}
