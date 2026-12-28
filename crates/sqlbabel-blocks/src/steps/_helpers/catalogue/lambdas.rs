//! Integer array transforms widen both operands before computing each result.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::LIST_TRANSFORM;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{ARRAY_ADD_ID, ARRAY_IDENTITY_ID, ARRAY_MULTIPLY_ID};
use crate::steps::models::{ArrayLambda, ArrayStep, ElementKind, ScalarOperand, TypedStep};

impl ArrayLambda<'_> {
    /// The original array and scalar determine the exact proof families and result type together.
    pub fn marked(
        self,
        array: &str,
        element: ScalarOperand,
        log: &ProvenanceLog,
    ) -> Result<(String, ArrayStep), String> {
        let (id, capture) = match self {
            Self::Identity => (ARRAY_IDENTITY_ID, None),
            Self::Add(sql, ty) => (ARRAY_ADD_ID, Some(("+", sql, ty))),
            Self::Multiply(sql, ty) => (ARRAY_MULTIPLY_ID, Some(("*", sql, ty))),
        };
        let integer = |operand: ScalarOperand| match operand.kind {
            ElementKind::Integer { signed, bits } if matches!(bits, 8 | 16 | 32) => {
                Ok((signed, bits))
            }
            _ => Err(format!("{id}: expected an 8, 16 or 32 bit integer")),
        };
        let (signed, bits) = integer(element)?;
        let mut families = vec![format!("Array({})", element.family())];
        let mut operands = vec![array];
        let result = match capture {
            None => element,
            Some((_, sql, ty)) => {
                let (other_signed, other_bits) = integer(ty)?;
                families.push(ty.family());
                operands.push(sql);
                ScalarOperand {
                    kind: ElementKind::Integer {
                        signed: signed || other_signed,
                        bits: bits.max(other_bits) * 2,
                    },
                    nullable: element.nullable || ty.nullable,
                }
            }
        };
        let output = ArrayStep::resolve(&[result])?;
        let target = output.target;
        let step = TypedStep {
            id,
            block: LIST_TRANSFORM,
        };
        let (site, marked) = step.open(families, &operands, log);
        let binder = "\"bound element\"";
        let body = match capture {
            None => binder.to_owned(),
            Some((operator, _, _)) => format!(
                "CAST({binder} AS {target}) {operator} CAST({} AS {target})",
                marked[1]
            ),
        };
        let sql = format!("list_transform({}, lambda {binder}: {body})", marked[0]);
        Ok((closed(site, &sql, log), output))
    }
}
