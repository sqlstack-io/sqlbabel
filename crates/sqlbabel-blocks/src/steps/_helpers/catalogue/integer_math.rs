//! Real-valued functions over integers. The integer domain fixes the gamma poles and signed-zero cases.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::INTEGER_MATH;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::INTEGER_MATH_ID;
use crate::steps::models::{ElementKind, ScalarOperand, TypedStep};

impl ScalarOperand {
    /// Cast before testing the domain, so even the minimum signed integer has a magnitude.
    pub fn integer_math(
        name: &str,
        operands: &[(&str, Self)],
        log: &ProvenanceLog,
    ) -> Option<(String, bool)> {
        if operands.iter().any(|(_, ty)| {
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
        let body = match (name, operands) {
            ("atan2", [_, _]) => "atan2(p[1],p[2])".to_owned(),
            ("acos" | "asin", [_]) => format!("CASE WHEN abs(p[1])>1 THEN 'NaN'::DOUBLE ELSE {name}(p[1]) END"),
            ("acosh", [_]) => "CASE WHEN p[1]<1 THEN 'NaN'::DOUBLE ELSE acosh(p[1]) END".to_owned(),
            ("atanh", [_]) => "CASE WHEN abs(p[1])>1 THEN 'NaN'::DOUBLE WHEN abs(p[1])=1 THEN p[1]*'Inf'::DOUBLE ELSE atanh(p[1]) END".to_owned(),
            ("log10", [_]) => "CASE WHEN p[1]<0 THEN 'NaN'::DOUBLE WHEN p[1]=0 THEN '-Inf'::DOUBLE ELSE log10(p[1]) END".to_owned(),
            ("tgamma", [_]) => "CASE WHEN p[1]<0 THEN 'NaN'::DOUBLE WHEN p[1]=0 THEN 'Inf'::DOUBLE ELSE gamma(p[1]) END".to_owned(),
            ("exp2", [_]) => "pow(2::DOUBLE,p[1])".to_owned(),
            ("asinh" | "atan" | "cos" | "cosh" | "degrees" | "radians" | "sin" | "sinh" | "tan", [_]) => format!("{name}(p[1])"),
            _ => return None,
        };
        let nullable = operands.iter().any(|(_, ty)| ty.nullable);
        let result = Self {
            kind: ElementKind::Float64,
            nullable,
        };
        let mut families: Vec<String> = operands.iter().map(|(_, ty)| ty.family()).collect();
        families[0] = format!("{name}({})->{}", families[0], result.family());
        let args: Vec<&str> = operands.iter().map(|(sql, _)| *sql).collect();
        let step = TypedStep {
            id: INTEGER_MATH_ID,
            block: INTEGER_MATH,
        };
        let (site, inputs) = step.open(families, &args, log);
        let values: Vec<String> = inputs
            .iter()
            .map(|sql| format!("CAST({sql} AS DOUBLE)"))
            .collect();
        let sql = format!(
            "list_transform([row({})], lambda p: {body})[1]",
            values.join(", ")
        );
        Some((closed(site, &sql, log), nullable))
    }
}
