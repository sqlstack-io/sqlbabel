//! Variadic constructors resolve all operands together before introducing any casts.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::TYPED_ARRAY;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{CLICKHOUSE_ARRAY_ID, EMPTY_ARRAYS, ROUND_DOWN_ID};
use crate::steps::models::{ArrayStep, ElementKind, ScalarOperand, Signature, TypedStep};

impl ArrayStep {
    /// Promote the resolved boundaries together with the column, then clamp below the minimum.
    pub fn round_down(
        (x, input): (&str, ScalarOperand),
        (array, element): (&str, ScalarOperand),
        log: &ProvenanceLog,
    ) -> Option<(String, &'static str)> {
        if !matches!(
            input.kind,
            ElementKind::Integer {
                signed: false,
                bits: 8
            } | ElementKind::Integer {
                signed: true,
                bits: 32
            }
        ) || element.nullable
            || !matches!(
                element.kind,
                ElementKind::Integer { .. } | ElementKind::Float64
            )
        {
            return None;
        }
        let Ok(promoted) = Self::resolve(&[input, element]) else {
            return None;
        };
        let target = promoted.target;
        let output = if input.nullable {
            format!("Nullable({})", promoted.element)
        } else {
            promoted.element.to_owned()
        };
        let families = vec![
            format!("roundDown({})->{output}", input.family()),
            format!("finite_nonempty_literal:Array({})", element.family()),
        ];
        let step = TypedStep {
            id: ROUND_DOWN_ID,
            block: crate::blocks::constants::LIST_TRANSFORM,
        };
        let (site, args) = step.open(families, &[x, array], log);
        let sql = format!(
            "list_transform([row({}::{target},{}::{target}[])],lambda p: CASE WHEN p[1] IS NOT NULL THEN coalesce(list_max(list_filter(p[2],lambda b: b<=p[1])),list_min(p[2])) END)[1]",
            args[0], args[1]
        );
        Some((closed(site, &sql, log), promoted.element))
    }

    /// A named empty constructor carries its element domain in the name alone.
    pub fn empty(name: &str, log: &ProvenanceLog) -> Option<(String, &'static str, &'static str)> {
        let suffix = name.strip_prefix("emptyArray")?;
        let &(element, target, id) = EMPTY_ARRAYS.iter().find(|entry| entry.0 == suffix)?;
        let step = TypedStep {
            id,
            block: TYPED_ARRAY,
        };
        let (site, _) = step.open(Vec::new(), &[], log);
        Some((
            closed(site, &format!("CAST([] AS {target} [])"), log),
            element,
            target,
        ))
    }

    /// Resolve the common type across the original domains, avoiding an intermediate Int64 in mixed float arrays.
    pub fn resolve(operands: &[ScalarOperand]) -> Result<Self, String> {
        let unsupported = || {
            let types: Vec<String> = operands.iter().map(|operand| operand.family()).collect();
            format!(
                "{CLICKHOUSE_ARRAY_ID}: no proven common element type for ({})",
                types.join(", ")
            )
        };
        let mut signed = 0;
        let mut unsigned = 0;
        let mut float = 0;
        let mut scalar = None;
        for operand in operands {
            match operand.kind {
                ElementKind::Nothing if operand.nullable => continue,
                ElementKind::String | ElementKind::Bool
                    if scalar.is_none_or(|kind| kind == operand.kind) =>
                {
                    scalar = Some(operand.kind)
                }
                ElementKind::Float32 => float = float.max(32),
                ElementKind::Float64 => float = 64,
                ElementKind::Integer { signed: sign, bits } if matches!(bits, 8 | 16 | 32 | 64) => {
                    let width = if sign { &mut signed } else { &mut unsigned };
                    *width = bits.max(*width);
                }
                _ => return Err(unsupported()),
            }
        }
        let (name, target) = match (scalar, float, signed, unsigned) {
            (Some(ElementKind::Bool), 0, 0, 0) => ("Bool", "BOOLEAN"),
            (Some(ElementKind::String), 0, 0, 0) => ("String", "VARCHAR"),
            (None, 32, ..=16, ..=16) => ("Float32", "FLOAT"),
            (None, 32 | 64, ..=32, ..=32) => ("Float64", "DOUBLE"),
            (None, 0, 0, 8) => ("UInt8", "UTINYINT"),
            (None, 0, 0, 16) => ("UInt16", "USMALLINT"),
            (None, 0, 0, 32) => ("UInt32", "UINTEGER"),
            (None, 0, 0, 64) => ("UInt64", "UBIGINT"),
            (None, 0, 8, 0) => ("Int8", "TINYINT"),
            (None, 0, 1..=16, ..=8) => ("Int16", "SMALLINT"),
            (None, 0, 1..=32, ..=16) => ("Int32", "INTEGER"),
            (None, 0, 1..=64, ..=32) => ("Int64", "BIGINT"),
            _ => return Err(unsupported()),
        };
        Ok(ArrayStep {
            signature: Signature {
                id: CLICKHOUSE_ARRAY_ID,
                block: TYPED_ARRAY,
                operands: operands.to_vec(),
            },
            element: name,
            nullable: operands.iter().any(|operand| operand.nullable),
            target,
        })
    }
}
