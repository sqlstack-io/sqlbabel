//! A positional tuple preserves each original scalar domain.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::POSITIONAL_ROW;
use crate::steps::constants::CLICKHOUSE_TUPLE_ID;
use crate::steps::models::{ElementKind, ScalarOperand, Signature, TupleStep};

impl TupleStep {
    /// The exact proof key of this ordered signature.
    pub fn key(&self) -> String {
        self.0.key()
    }

    /// Resolve a nonempty row of concrete, unnamed scalar fields.
    pub fn resolve(fields: &[ScalarOperand]) -> Result<Self, String> {
        let unsupported = |field: &ScalarOperand| match field.kind {
            ElementKind::Nothing => true,
            ElementKind::Integer { bits, .. } => !matches!(bits, 8 | 16 | 32 | 64),
            _ => false,
        };
        if fields.is_empty() || fields.iter().any(unsupported) {
            return Err(format!(
                "{CLICKHOUSE_TUPLE_ID}: expected nonempty positional fields of proven scalar types"
            ));
        }
        Ok(Self(Signature {
            id: CLICKHOUSE_TUPLE_ID,
            block: POSITIONAL_ROW,
            operands: fields.to_vec(),
        }))
    }

    /// The result's field types in source order.
    pub fn result(&self) -> &[ScalarOperand] {
        &self.0.operands
    }

    /// DuckDB's unnamed row retains each typed operand independently.
    pub fn lower(&self, operands: &[(&str, ScalarOperand)]) -> Result<String, String> {
        self.0.check(operands)?;
        let fields: Vec<&str> = operands.iter().map(|(sql, _)| *sql).collect();
        Ok(format!("row({})", fields.join(", ")))
    }

    /// Mark the ordered fields, including singletons.
    pub fn marked(
        &self,
        operands: &[(&str, ScalarOperand)],
        log: &ProvenanceLog,
    ) -> Result<String, String> {
        self.0.marked(operands, log, |typed| self.lower(typed))
    }
}
