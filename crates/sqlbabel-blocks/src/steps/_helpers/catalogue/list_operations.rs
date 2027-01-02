//! Point operations on unsigned byte lists. A missing scalar result means the list type is unchanged.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::LIST_TRANSFORM;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::ARRAY_PROJECT_ID;
use crate::steps::models::{ElementKind, ScalarOperand, TypedStep};

impl ScalarOperand {
    /// Keep NULL elements distinct from zero, including in the padding of resized arrays.
    pub fn list_operation(
        self,
        name: &str,
        input: &str,
        literal: Option<(&str, u8)>,
        log: &ProvenanceLog,
    ) -> Option<(String, Option<Self>)> {
        if !matches!(
            self.kind,
            ElementKind::Integer {
                signed: false,
                bits: 8
            }
        ) {
            return None;
        }
        let default = if self.nullable {
            "NULL::UTINYINT"
        } else {
            "0::UTINYINT"
        };
        let unsigned = |bits| {
            Some(Self {
                kind: ElementKind::Integer {
                    signed: false,
                    bits,
                },
                nullable: false,
            })
        };
        let (body, output) = match (name, literal.map(|(_, v)| v)) {
            ("arrayCompact", None) => (
                "list_filter(p[1], lambda v,i: i=1 OR v IS DISTINCT FROM p[1][i-1])".to_owned(),
                None,
            ),
            ("emptyArrayToSingle", None) => (
                format!("CASE WHEN len(p[1])=0 THEN [{default}] ELSE p[1] END"),
                None,
            ),
            ("arrayUniq", None) => (
                "(list_unique(p[1]) + (list_count(p[1]) < len(p[1]))::BIGINT)::UINTEGER".to_owned(),
                unsigned(32),
            ),
            ("arrayPushFront", Some(_)) => ("list_prepend(p[2], p[1])".to_owned(), None),
            ("arrayPushBack", Some(_)) => ("list_append(p[1], p[2])".to_owned(), None),
            ("arrayRemove" | "array_remove", Some(_)) => (
                "list_filter(p[1], lambda v: v IS DISTINCT FROM p[2])".to_owned(),
                None,
            ),
            ("arrayResize", Some(_)) => (format!("list_resize(p[1], p[2], {default})"), None),
            ("arraySlice", Some(1..)) => ("list_slice(p[1], p[2], -1)".to_owned(), None),
            ("arrayShiftLeft", Some(_)) => (
                format!("list_resize(list_slice(p[1], p[2]::BIGINT+1, -1), len(p[1]), {default})"),
                None,
            ),
            ("arrayShiftRight", Some(_)) => (
                format!(
                    "list_transform(p[1], lambda v,i: CASE WHEN i>p[2] THEN p[1][i-p[2]] ELSE {default} END)"
                ),
                None,
            ),
            ("arrayRotateLeft" | "arrayRotateRight", Some(_)) => {
                let sign = if matches!(name, "arrayRotateLeft") {
                    "+"
                } else {
                    "-"
                };
                (
                    format!(
                        "list_transform(p[1], lambda v,i: p[1][1 + (i-1 {sign} p[2]::BIGINT % len(p[1]) + len(p[1])) % len(p[1])])"
                    ),
                    None,
                )
            }
            ("arrayElement", Some(1..)) => (format!("coalesce(p[1][p[2]], {default})"), Some(self)),
            ("arrayElementOrNull", Some(1..)) => (
                "p[1][p[2]]".to_owned(),
                Some(Self {
                    nullable: true,
                    ..self
                }),
            ),
            ("indexOf", Some(_)) => (
                "coalesce(list_position(p[1],p[2]),0)::UBIGINT".to_owned(),
                unsigned(64),
            ),
            ("has", Some(_)) => ("list_contains(p[1],p[2])::UTINYINT".to_owned(), unsigned(8)),
            ("countEqual", Some(_)) => (
                "len(list_filter(p[1],lambda v: v=p[2]))::UBIGINT".to_owned(),
                unsigned(64),
            ),
            _ => return None,
        };
        let array = format!("Array({})", self.family());
        let result = output.map_or_else(|| array.clone(), |ty| ty.family());
        let mut families = vec![format!("{name}({array})->{result}")];
        let mut args = vec![input];
        if let Some((sql, _)) = literal {
            args.push(sql);
            families.push("UInt8".to_owned());
        }
        let step = TypedStep {
            id: ARRAY_PROJECT_ID,
            block: LIST_TRANSFORM,
        };
        let (site, inputs) = step.open(families, &args, log);
        let sql = format!(
            "list_transform([row({})], lambda p: {body})[1]",
            inputs.join(", ")
        );
        Some((closed(site, &sql, log), output))
    }
}
