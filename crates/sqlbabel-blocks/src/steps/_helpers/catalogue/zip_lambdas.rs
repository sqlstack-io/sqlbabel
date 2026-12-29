//! Selection always returns elements from the first array. Up to five sums of bytes have an exact product in binary64.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::LIST_TRANSFORM;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::ZIP_LAMBDA_ID;
use crate::steps::models::{ArrayStep, ElementKind, ScalarOperand, TypedStep, ZipLambda};

impl ZipLambda<'_> {
    /// A missing scalar output means the first array retains its type.
    pub fn marked(&self, log: &ProvenanceLog) -> Option<(String, Option<ScalarOperand>)> {
        let [(a, first), (b, second)] = self.inputs;
        let integer = |ty: ScalarOperand| match ty.kind {
            ElementKind::Integer {
                signed,
                bits: bits @ (8 | 16 | 32),
            } => Some((signed, bits)),
            _ => None,
        };
        let (s1, w1) = integer(first)?;
        let (s2, w2) = integer(second)?;
        let (l, r) = if self.reversed { (2, 1) } else { (1, 2) };
        let op = match self.operator {
            "gt" => ">",
            "gte" => ">=",
            "lt" => "<",
            "lte" => "<=",
            "eq" => "=",
            "neq" => "!=",
            "add" => "+",
            _ => return None,
        };
        let addition = matches!(self.operator, "add");
        let intermediate = ScalarOperand {
            kind: ElementKind::Integer {
                signed: addition && (s1 || s2),
                bits: if addition { w1.max(w2) * 2 } else { 8 },
            },
            nullable: first.nullable || second.nullable,
        };
        let (body, result) = if addition {
            let Ok(array) = ArrayStep::resolve(&[intermediate]) else {
                return None;
            };
            let target = array.target;
            let mapped = format!(
                "list_transform(list_zip(p[{l}],p[{r}]),lambda v: v[1]::{target}+v[2]::{target})"
            );
            let float = ScalarOperand {
                kind: ElementKind::Float64,
                nullable: false,
            };
            match self.name {
                "arrayMin" if self.length > 0 => {
                    (format!("list_min({mapped})"), Some(intermediate))
                }
                "arrayMax" if self.length > 0 => {
                    (format!("list_max({mapped})"), Some(intermediate))
                }
                "arrayAvg" | "arrayProduct"
                    if !intermediate.nullable
                        && w1.max(w2) == u8::BITS as u8
                        && self.length == 0 =>
                {
                    ("0.0::DOUBLE".to_owned(), Some(float))
                }
                "arrayAvg" | "arrayProduct"
                    if !intermediate.nullable
                        && w1.max(w2) == u8::BITS as u8
                        && (1..=5).contains(&self.length) =>
                {
                    let agg = if matches!(self.name, "arrayAvg") {
                        "avg"
                    } else {
                        "product"
                    };
                    (format!("list_{agg}({mapped})"), Some(float))
                }
                _ => return None,
            }
        } else {
            let indices = format!(
                "list_filter(range(1,len(p[1])+1),lambda i: p[{l}][i]::BIGINT {op} p[{r}][i]::BIGINT)"
            );
            let (consumer, output) = self.select(first)?;
            (
                format!("list_transform([{indices}], lambda hits: {consumer})[1]"),
                output,
            )
        };
        let array = format!("Array({})", first.family());
        let output = result.map_or_else(|| array.clone(), |ty| ty.family());
        let families = vec![
            format!(
                "{}({array},{l}{op}{r}:{},length={})->{output}",
                self.name,
                intermediate.family(),
                self.length
            ),
            format!("Array({})", second.family()),
        ];
        let step = TypedStep {
            id: ZIP_LAMBDA_ID,
            block: LIST_TRANSFORM,
        };
        let (site, inputs) = step.open(families, &[a, b], log);
        let sql = format!(
            "list_transform([row({}, {})],lambda p: {body})[1]",
            inputs[0], inputs[1]
        );
        Some((closed(site, &sql, log), result))
    }

    fn select(&self, first: ScalarOperand) -> Option<(String, Option<ScalarOperand>)> {
        let unsigned = |bits| {
            Some(ScalarOperand {
                kind: ElementKind::Integer {
                    signed: false,
                    bits,
                },
                nullable: false,
            })
        };
        let index = if self.name.starts_with("arrayLast") {
            "hits[-1]"
        } else {
            "hits[1]"
        };
        Some(match self.name {
            "arrayAll" => ("(len(hits)=len(p[1]))::UTINYINT".to_owned(), unsigned(8)),
            "arrayExists" => ("(len(hits)>0)::UTINYINT".to_owned(), unsigned(8)),
            "arrayFirstIndex" | "arrayLastIndex" => {
                (format!("coalesce({index},0)::UINTEGER"), unsigned(32))
            }
            "arrayFirst" | "arrayLast" | "arrayFirstOrNull" | "arrayLastOrNull" => {
                let nullable = first.nullable || self.name.ends_with("OrNull");
                let Ok(array) = ArrayStep::resolve(&[first]) else {
                    return None;
                };
                let target = array.target;
                let value = format!("p[1][{index}]");
                let sql = if nullable {
                    value
                } else {
                    format!("coalesce({value},0::{target})")
                };
                (sql, Some(ScalarOperand { nullable, ..first }))
            }
            "arrayFilter" => ("list_select(p[1],hits)".to_owned(), None),
            "arrayFill" | "arrayReverseFill" => {
                let previous = if matches!(self.name, "arrayFill") {
                    "coalesce(list_max(list_filter(hits, lambda j: j <= i)), 1)"
                } else {
                    "coalesce(list_min(list_filter(hits, lambda j: j >= i)), len(p[1]))"
                };
                (
                    format!("list_transform(p[1], lambda v, i: p[1][{previous}])"),
                    None,
                )
            }
            _ => return None,
        })
    }
}
