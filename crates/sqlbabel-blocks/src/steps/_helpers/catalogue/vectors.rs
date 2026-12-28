//! Two unsigned bytes keep every square, dot product and product of squared norms exact in DOUBLE.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::LIST_TRANSFORM;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::VECTOR_METRIC_ID;
use crate::steps::models::{ElementKind, ScalarOperand, TupleStep, TypedStep};

const BYTE: ElementKind = ElementKind::Integer {
    signed: false,
    bits: 8,
};
const VECTOR: TypedStep = TypedStep {
    id: VECTOR_METRIC_ID,
    block: LIST_TRANSFORM,
};

impl ScalarOperand {
    /// A two-element array yields Float64, unlike a positional tuple with the same values.
    pub fn vector_metric(
        self,
        name: &str,
        left: &str,
        right: Option<(&str, Self)>,
        log: &ProvenanceLog,
    ) -> Option<String> {
        if self.kind != BYTE || self.nullable || right.is_some_and(|(_, ty)| ty != self) {
            return None;
        }
        let (metric, formula) = match (name, right.is_some()) {
            ("L1Norm" | "normL1", false) => ("L1Norm", "p[1]+p[2]"),
            ("L2Norm" | "normL2", false) => ("L2Norm", "sqrt(p[1]*p[1]+p[2]*p[2])"),
            ("L2SquaredNorm" | "normL2Squared", false) => ("L2SquaredNorm", "p[1]*p[1]+p[2]*p[2]"),
            ("LinfNorm" | "normLinf", false) => ("LinfNorm", "greatest(p[1],p[2])"),
            ("L1Distance" | "distanceL1", true) => ("L1Distance", "abs(p[1]-p[3])+abs(p[2]-p[4])"),
            ("L2Distance" | "distanceL2", true) => (
                "L2Distance",
                "sqrt((p[1]-p[3])*(p[1]-p[3])+(p[2]-p[4])*(p[2]-p[4]))",
            ),
            ("L2SquaredDistance" | "distanceL2Squared", true) => (
                "L2SquaredDistance",
                "(p[1]-p[3])*(p[1]-p[3])+(p[2]-p[4])*(p[2]-p[4])",
            ),
            ("LinfDistance" | "distanceLinf", true) => {
                ("LinfDistance", "greatest(abs(p[1]-p[3]),abs(p[2]-p[4]))")
            }
            ("cosineDistance", true) => (
                "cosineDistance",
                "1-(p[1]*p[3]+p[2]*p[4])/sqrt((p[1]*p[1]+p[2]*p[2])*(p[3]*p[3]+p[4]*p[4]))",
            ),
            _ => return None,
        };
        let mut families = vec![format!("{metric}(Array(UInt8;2))->Float64")];
        let mut args = vec![left];
        if let Some((sql, _)) = right {
            families.push("Array(UInt8;2)".to_owned());
            args.push(sql);
        }
        let (site, inputs) = VECTOR.open(families, &args, log);
        let coordinates = format!("list_concat({})::DOUBLE[]", inputs.join(", "));
        let sql = format!("list_transform([{coordinates}], lambda p: {formula})[1]");
        Some(closed(site, &sql, log))
    }
}

impl TupleStep {
    /// NULL in either field invalidates the denominator for both fields, including for Linf.
    pub fn normalize(
        &self,
        name: &str,
        left: &str,
        log: &ProvenanceLog,
    ) -> Option<(String, Vec<ScalarOperand>)> {
        let [x, y] = self.result() else {
            return None;
        };
        if x.kind != BYTE || y.kind != BYTE {
            return None;
        }
        let (metric, denominator) = match name {
            "L1Normalize" | "normalizeL1" => ("L1Normalize", "p[1]+p[2]"),
            "L2Normalize" | "normalizeL2" => ("L2Normalize", "sqrt(p[1]*p[1]+p[2]*p[2])"),
            "LinfNormalize" | "normalizeLinf" => (
                "LinfNormalize",
                "CASE WHEN p[1] IS NOT NULL AND p[2] IS NOT NULL THEN greatest(p[1],p[2]) END",
            ),
            _ => return None,
        };
        let field = ScalarOperand {
            kind: ElementKind::Float64,
            nullable: x.nullable || y.nullable,
        };
        let result = field.family();
        let family = format!(
            "{metric}(Tuple({},{}))->Tuple({result},{result})",
            x.family(),
            y.family()
        );
        let (site, inputs) = VECTOR.open(vec![family], &[left], log);
        let sql = format!(
            "list_transform([{}], lambda t: list_transform([row(t[1]::DOUBLE,t[2]::DOUBLE)], lambda p: list_transform([{denominator}], lambda d: row(p[1]/d,p[2]/d))[1])[1])[1]",
            inputs[0]
        );
        Some((closed(site, &sql, log), vec![field; 2]))
    }
}
