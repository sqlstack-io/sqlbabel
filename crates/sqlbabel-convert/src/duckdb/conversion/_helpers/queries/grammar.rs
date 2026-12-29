//! Bind grammar before choosing a writer. Only the final tree owns the emitted bytes and labels.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_syntax::tokens::models::Dialect;

use crate::duckdb::conversion::_helpers::expressions::literals::number;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Limits};
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, understood,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType};

/// The SQL type is physical. The expression's DuckDB type remains INTEGER.
#[derive(Clone, Copy)]
enum IntegerRow {
    Int64,
    Int,
    NullableInt32,
    Number10,
}

impl IntegerRow {
    fn for_target(target: Dialect) -> Result<Self, Refusal> {
        match target {
            Dialect::BigQuery => Ok(Self::Int64),
            Dialect::Databricks => Ok(Self::Int),
            Dialect::ClickHouse => Ok(Self::NullableInt32),
            Dialect::Snowflake => Ok(Self::Number10),
            _ => Err(outside("literal", "no INTEGER row for this target".into())),
        }
    }

    fn physical_type(self) -> &'static str {
        match self {
            Self::Int64 => "INT64",
            Self::Int => "INT",
            Self::NullableInt32 => "Nullable(Int32)",
            Self::Number10 => "NUMBER(10,0)",
        }
    }

    fn literal(self, value: i32) -> String {
        let ty = self.physical_type();
        match self {
            Self::Int64 => value.to_string(),
            Self::Int => format!("CAST('{value}' AS {ty})"),
            Self::NullableInt32 => format!("CAST({value} AS {ty})"),
            Self::Number10 => format!("CAST(CAST({value} AS {ty}) AS {ty})"),
        }
    }

    fn name(self, name: &str) -> Result<String, Refusal> {
        if name.trim().is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b' '))
        {
            return Err(outside("identifier", "expected a simple result name".into()));
        }
        match self {
            Self::Int64 => Ok(quoted(name)),
            Self::Int | Self::NullableInt32 => Ok(format!("`{name}`")),
            Self::Number10 => super::snowflake::quoted(name),
        }
    }
}

/// The node variant selects its own operation. No caller supplies an ID or pre-rendered SQL.
enum Entry {
    Projection(Vec<Entry>),
    Alias(Box<Entry>, Box<Entry>),
    Identifier(String),
    Integer(i32),
}

impl Entry {
    fn write(&self, row: IntegerRow, out: &mut Statement) -> Result<(), Refusal> {
        match self {
            Self::Projection(items) => {
                out.entries.push("duckdb.projection");
                out.sql.push_str("SELECT ");
                for (index, item) in items.iter().enumerate() {
                    if index != 0 {
                        out.sql.push_str(", ");
                    }
                    item.write(row, out)?;
                }
            }
            Self::Alias(value, name) => {
                out.entries.push("duckdb.alias");
                value.write(row, out)?;
                out.sql.push_str(" AS ");
                name.write(row, out)?;
            }
            Self::Identifier(name) => {
                out.entries.push("duckdb.identifier");
                out.sql.push_str(&row.name(name)?);
                out.columns.push((name.clone(), DuckdbType::INTEGER));
            }
            Self::Integer(value) => {
                out.entries.push("duckdb.literal.integer");
                out.sql.push_str(&row.literal(*value));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Statement {
    pub(crate) sql: String,
    pub(crate) columns: Columns,
    pub(crate) entries: Vec<&'static str>,
}

fn bind_integer(value: &Value) -> Option<i32> {
    let (kind, payload) = node_kind(value)?;
    let negative = kind == "neg";
    let literal = if negative {
        let neg = understood(payload, kind, &["this"]).ok()?;
        let ("literal", inner) = node_kind(field(neg, "this"))? else { return None };
        inner
    } else if kind == "literal" {
        payload
    } else {
        return None;
    };
    let fields = understood(literal, "literal", &["literal_type", "value"]).ok()?;
    if field(fields, "literal_type") != "number" {
        return None;
    }
    let bound = number(field(fields, "value").as_str()?, negative, Limits::default()).ok()?;
    match (bound.data_type, bound.constant) {
        (DuckdbType::INTEGER, Some(Constant::Int(n))) => i32::try_from(n).ok(),
        _ => None,
    }
}

/// A nonempty ordered list of explicitly named INTEGER constants, with no other clauses.
pub(crate) fn projection(node: &Value) -> Option<Projection> {
    let ("select", body) = node_kind(node)? else { return None };
    let select = understood(body, "select", &["expressions"]).ok()?;
    let mut items = Vec::new();
    for item in list(select, "expressions") {
        let ("alias", body) = node_kind(item)? else { return None };
        let alias = understood(body, "alias", &["this", "alias"]).ok()?;
        let name = identifier(field(alias, "alias")).ok()?;
        let value = bind_integer(field(alias, "this"))?;
        items.push(Entry::Alias(Box::new(Entry::Integer(value)), Box::new(Entry::Identifier(name))));
    }
    (!items.is_empty()).then_some(Projection(Entry::Projection(items)))
}

pub(crate) struct Projection(Entry);

impl Projection {
    pub(crate) fn candidate(&self, target: Dialect) -> Result<Statement, Refusal> {
        let row = IntegerRow::for_target(target)?;
        let mut statement = Statement::default();
        self.0.write(row, &mut statement)?;
        for (index, (name, _)) in statement.columns.iter().enumerate() {
            if statement.columns[..index].iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
                return Err(outside("alias", "duplicate result name".into()));
            }
        }
        Ok(statement)
    }
}
