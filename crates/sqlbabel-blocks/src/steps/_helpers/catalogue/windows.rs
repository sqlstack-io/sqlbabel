//! ClickHouse treats each row as a separate peer in a ROWS frame, unlike DuckDB.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::WINDOW_FRAME;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::INTEGER_WINDOW_ID;
use crate::steps::models::{
    ArrayStep, ElementKind, IntegerWindow, ScalarOperand, TypedStep, WindowFrame,
};

impl WindowFrame {
    fn clause(self) -> String {
        let bound = |n, side: &str| match n {
            None => format!("UNBOUNDED {side}"),
            Some(0) => "CURRENT ROW".to_owned(),
            Some(n) => format!("{n} {side}"),
        };
        format!(
            " {} BETWEEN {} AND {}",
            if self.range { "RANGE" } else { "ROWS" },
            bound(self.preceding, "PRECEDING"),
            bound(self.following, "FOLLOWING")
        )
    }
}

impl IntegerWindow<'_> {
    /// Resolve arity, frame and output together, before creating any marker.
    pub fn marked(&self, log: &ProvenanceLog) -> Option<(String, ScalarOperand)> {
        let (key, key_type, unique) = self.key;
        let rank = matches!(
            self.name,
            "rank" | "dense_rank" | "cume_dist" | "percent_rank"
        );
        let aggregate = matches!(self.name, "sum" | "min" | "max" | "count");
        let range = self.frame.is_some_and(|f| f.range);
        if !(rank || unique || (aggregate && (range || self.frame.is_none()))) {
            return None;
        }
        if let Some(frame) = self.frame {
            let offset_limit_exclusive = match (range, key_type.kind) {
                (false, _) => i32::MAX as u64,
                (
                    true,
                    ElementKind::Integer {
                        signed,
                        bits: bits @ (8 | 16 | 32),
                    },
                ) if aggregate && !key_type.nullable => {
                    (1_u64 << (bits - u8::from(signed))).min(i32::MAX as u64)
                }
                _ => return None,
            };
            if [frame.preceding, frame.following]
                .into_iter()
                .flatten()
                .any(|n| u64::from(n) >= offset_limit_exclusive)
            {
                return None;
            }
        }
        if let Some((_, default)) = self.fallback {
            let (_, ty) = self.value?;
            let (Ok(common), Ok(original)) = (
                ArrayStep::resolve(&[ty, default]),
                ArrayStep::resolve(&[ty]),
            ) else {
                return None;
            };
            if !matches!(self.name, "lead" | "lag" | "leadInFrame" | "lagInFrame")
                || common.result().0 != original.result().0
            {
                return None;
            }
        }
        let mut operands = vec![key];
        let mut families = vec![key_type.family()];
        for (sql, ty) in [self.partition, self.value, self.fallback]
            .into_iter()
            .flatten()
        {
            families.push(ty.family());
            operands.push(sql);
        }
        if [
            Some(key_type),
            self.partition
                .map(|x| x.1)
                .filter(|ty| !matches!(ty.kind, ElementKind::String)),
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
        let output = match (self.name, self.value, self.position, self.frame.is_some()) {
            ("cume_dist" | "percent_rank", None, None, false) => ScalarOperand {
                kind: ElementKind::Float64,
                nullable: false,
            },
            ("ntile", None, Some(1..), _)
                if self
                    .frame
                    .is_none_or(|f| f.preceding.is_none() && f.following.is_none()) =>
            {
                ScalarOperand {
                    kind: ElementKind::Integer {
                        signed: false,
                        bits: 64,
                    },
                    nullable: false,
                }
            }
            ("rank" | "dense_rank", None, None, false)
            | ("row_number", None, None, _)
            | ("count", Some(_), None, _) => ScalarOperand {
                kind: ElementKind::Integer {
                    signed: false,
                    bits: 64,
                },
                nullable: false,
            },
            ("sum", Some((_, ty)), None, _) => {
                let ElementKind::Integer {
                    signed,
                    bits: 8 | 16 | 32,
                } = ty.kind
                else {
                    return None;
                };
                ScalarOperand {
                    kind: ElementKind::Integer { signed, bits: 64 },
                    nullable: ty.nullable,
                }
            }
            ("first_value" | "last_value" | "min" | "max", Some((_, ty)), None, _)
            | ("nth_value", Some((_, ty)), Some(1..), _)
            | ("lagInFrame" | "leadInFrame", Some((_, ty)), _, _)
            | ("lag" | "lead", Some((_, ty)), _, false) => ty,
            _ => return None,
        };
        let Ok(array) = ArrayStep::resolve(&[output]) else {
            return None;
        };
        let target = array.target;
        let frame = self.frame.map(WindowFrame::clause).unwrap_or_default();
        let position = self
            .position
            .map_or_else(|| "omitted".to_owned(), |n| n.to_string());
        let partitioned = self.partition.is_some();
        families[0] = format!(
            "Window({},{}{},partition={partitioned},position={position},default={})->{}",
            self.name,
            self.order.term(&families[0]),
            frame,
            self.fallback
                .map_or_else(|| "omitted".to_owned(), |(_, ty)| ty.family()),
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
        let key = if range {
            format!("CAST({} AS BIGINT)", marked[0])
        } else {
            marked[0].clone()
        };
        let over = format!(
            "OVER ({partition}ORDER BY {}{frame})",
            self.order.term(&key)
        );
        let value = &marked[usize::from(partitioned) + usize::from(self.value.is_some())];
        let sql = match self.name {
            "sum" | "min" | "max" | "count" => format!("{}({value}) {over}", self.name),
            "ntile" => format!("ntile({position}) {over}"),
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
                let default = if self.fallback.is_some() {
                    marked.last()?.as_str()
                } else if output.nullable {
                    "NULL"
                } else {
                    "0"
                };
                let n = self.position.unwrap_or(1);
                let extent = if matches!(name, "lag") {
                    self.frame.and_then(|f| f.preceding)
                } else {
                    self.frame.map_or(Some(0), |f| f.following)
                };
                if self.name.ends_with("InFrame") && extent.is_some_and(|limit| limit < n) {
                    format!("CASE WHEN FALSE THEN {name}({value}, {n}) {over} ELSE {default} END")
                } else {
                    format!("{name}({value}, {n}, {default}) {over}")
                }
            }
            name => format!("{name}() {over}"),
        };
        Some((
            closed(site, &format!("CAST({sql} AS {target})"), log),
            output,
        ))
    }
}
