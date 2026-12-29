//! ClickHouse treats each row as a separate peer in a ROWS frame, unlike DuckDB.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::WINDOW_FRAME;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::INTEGER_WINDOW_ID;
use crate::steps::models::{ArrayStep, ElementKind, IntegerWindow, ScalarOperand, TypedStep};

impl IntegerWindow<'_> {
    /// Resolve arity, frame and output together, before creating any marker.
    pub fn marked(&self, log: &ProvenanceLog) -> Option<(String, ScalarOperand)> {
        let (key, key_type, unique) = self.key;
        let rank = matches!(
            self.name,
            "rank" | "dense_rank" | "cume_dist" | "percent_rank"
        );
        if !rank && !unique {
            return None;
        }
        let mut operands = vec![key];
        let mut families = vec![key_type.family()];
        for (sql, ty) in [self.partition, self.value].into_iter().flatten() {
            families.push(ty.family());
            operands.push(sql);
        }
        if [
            Some(key_type),
            self.partition.map(|x| x.1),
            self.value.map(|x| x.1),
        ]
        .into_iter()
        .flatten()
        .any(|ty| {
            !matches!(
                ty.kind,
                ElementKind::Integer {
                    bits: 8 | 16 | 32 | 64,
                    ..
                }
            )
        }) {
            return None;
        }
        let output = match (self.name, self.value, self.position, self.full_rows) {
            ("cume_dist" | "percent_rank", None, None, false) => ScalarOperand {
                kind: ElementKind::Float64,
                nullable: false,
            },
            ("rank" | "dense_rank", None, None, false) | ("row_number", None, None, _) => {
                ScalarOperand {
                    kind: ElementKind::Integer {
                        signed: false,
                        bits: 64,
                    },
                    nullable: false,
                }
            }
            ("first_value" | "last_value", Some((_, ty)), None, true)
            | ("nth_value", Some((_, ty)), Some(1..), true)
            | ("lagInFrame" | "leadInFrame", Some((_, ty)), _, true)
            | ("lag" | "lead", Some((_, ty)), _, false) => ty,
            _ => return None,
        };
        let Ok(array) = ArrayStep::resolve(&[output]) else {
            return None;
        };
        let target = array.target;
        let frame = if self.full_rows {
            " ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING"
        } else {
            ""
        };
        let position = self
            .position
            .map_or_else(|| "omitted".to_owned(), |n| n.to_string());
        let partitioned = self.partition.is_some();
        families[0] = format!(
            "Window({},{}{},partition={partitioned},position={position},default=omitted)->{}",
            self.name,
            self.order.term(&families[0]),
            frame,
            output.family()
        );
        let step = TypedStep {
            id: INTEGER_WINDOW_ID,
            block: WINDOW_FRAME,
        };
        let (site, marked) = step.open(families, &operands, log);
        let partition = if partitioned {
            format!("PARTITION BY {} ", marked[1])
        } else {
            String::new()
        };
        let over = format!(
            "OVER ({partition}ORDER BY {}{frame})",
            self.order.term(&marked[0])
        );
        let value = marked.last()?;
        let sql = match self.name {
            "first_value" | "last_value" => format!("{}({value} IGNORE NULLS) {over}", self.name),
            "nth_value" => {
                let nth = format!("nth_value({value}, {position}) {over}");
                if output.nullable {
                    nth
                } else {
                    format!("coalesce({nth}, 0::{target})")
                }
            }
            "lag" | "lead" | "lagInFrame" | "leadInFrame" => {
                let name = self.name.trim_end_matches("InFrame");
                let default = if output.nullable { "NULL" } else { "0" };
                format!(
                    "{name}({value}, {}, {default}) {over}",
                    self.position.unwrap_or(1)
                )
            }
            name => format!("{name}() {over}"),
        };
        Some((
            closed(site, &format!("CAST({sql} AS {target})"), log),
            output,
        ))
    }
}
