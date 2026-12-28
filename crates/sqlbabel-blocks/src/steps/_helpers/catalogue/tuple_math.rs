//! Integer row arithmetic with a constant unsigned tuple or scalar on the right.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::POSITIONAL_ROW;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::TUPLE_OPERATION_ID;
use crate::steps::models::{ArrayStep, ElementKind, ScalarOperand, TupleStep, TypedStep};

impl TupleStep {
    /// The right shape stays distinct even for a one-field tuple. Division requires a nonzero literal.
    pub fn arithmetic(
        &self,
        name: &str,
        left: &str,
        right: Option<(&str, &[u8], bool)>,
        log: &ProvenanceLog,
    ) -> Option<(String, Vec<ScalarOperand>)> {
        let (operator, scalar) = match name {
            "tuplePlus" | "vectorSum" => ("+", false),
            "tupleMinus" | "vectorDifference" => ("-", false),
            "tupleMultiply" => ("*", false),
            "tupleMultiplyByNumber" => ("*", true),
            "tupleDivide" => ("/", false),
            "tupleDivideByNumber" => ("/", true),
            "tupleIntDiv" | "tupleIntDivOrZero" => ("//", false),
            "tupleIntDivByNumber" | "tupleIntDivOrZeroByNumber" => ("//", true),
            "tupleModulo" => ("%", false),
            "tupleModuloByNumber" => ("%", true),
            "tupleNegate" | "tupleConcat" if right.is_none() => ("", false),
            _ => return None,
        };
        let mut args = vec![left];
        let mut families = vec![String::new()];
        if let Some((sql, values, is_scalar)) = right {
            if is_scalar != scalar
                || values.len() != if scalar { 1 } else { self.result().len() }
                || (matches!(operator, "/" | "//" | "%") && values.contains(&0))
            {
                return None;
            }
            args.push(sql);
            families.push(if scalar {
                "UInt8".to_owned()
            } else {
                format!("Tuple({})", vec!["UInt8"; values.len()].join(","))
            });
        } else if !operator.is_empty() {
            return None;
        }
        let mut output: Vec<ScalarOperand> = Vec::new();
        for field in self.result() {
            let ElementKind::Integer {
                signed: false,
                bits: bits @ (8 | 16 | 32),
            } = field.kind
            else {
                return None;
            };
            let kind = match (name, operator) {
                ("tupleConcat", _) | (_, "//") => field.kind,
                (_, "%") => ElementKind::Integer {
                    signed: false,
                    bits: 8,
                },
                (_, "/") => ElementKind::Float64,
                _ => ElementKind::Integer {
                    signed: matches!(operator, "-" | ""),
                    bits: bits * 2,
                },
            };
            output.push(ScalarOperand {
                kind,
                nullable: field.nullable,
            });
        }
        let types = |fields: &[ScalarOperand]| {
            fields
                .iter()
                .map(|ty| ty.family())
                .collect::<Vec<_>>()
                .join(",")
        };
        families[0] = format!(
            "{name}(Tuple({}))->Tuple({})",
            types(self.result()),
            types(&output)
        );
        let step = TypedStep {
            id: TUPLE_OPERATION_ID,
            block: POSITIONAL_ROW,
        };
        let (site, inputs) = step.open(families, &args, log);
        let mut fields: Vec<String> = Vec::new();
        for (index, ty) in output.iter().enumerate() {
            let Ok(array) = ArrayStep::resolve(&[*ty]) else {
                return None;
            };
            let target = array.target;
            let position = index + 1;
            let x = format!("p[1][{position}]");
            let sql = match name {
                "tupleConcat" => x,
                "tupleNegate" => format!("- CAST({x} AS {target})"),
                _ => {
                    let y = if scalar {
                        "p[2]".to_owned()
                    } else {
                        format!("p[2][{position}]")
                    };
                    let domain = if matches!(operator, "%") {
                        "UBIGINT"
                    } else {
                        target
                    };
                    format!(
                        "CAST(CAST({x} AS {domain}) {operator} CAST({y} AS {domain}) AS {target})"
                    )
                }
            };
            fields.push(sql);
        }
        let sql = format!(
            "list_transform([row({})], lambda p: row({}))[1]",
            inputs.join(", "),
            fields.join(", ")
        );
        Some((closed(site, &sql, log), output))
    }
}
