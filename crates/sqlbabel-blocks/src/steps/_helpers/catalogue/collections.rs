//! Integer arrays retain order and duplicates. Only scalar bitmap observations can ignore insertion order.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::LIST_TRANSFORM;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{ARRAY_PROJECT_ID, BITMAP_RESULT_ID};
use crate::steps::models::{ArrayStep, ElementKind, ScalarOperand, TypedStep};

impl ScalarOperand {
    /// Only a single flat integer array is an identity for concat and flatten.
    pub fn project_array(
        self,
        name: &str,
        sql: &str,
        log: &ProvenanceLog,
    ) -> Option<(String, ArrayStep)> {
        if !matches!(
            self.kind,
            ElementKind::Integer {
                bits: 8 | 16 | 32 | 64,
                ..
            }
        ) {
            return None;
        }
        let (before, after) = match name {
            "arrayConcat" | "arrayFlatten" | "flatten" => ("(", ")"),
            "arrayReverse" | "reverse" => ("list_reverse(", ")"),
            "arraySort" => ("list_sort(", ", 'ASC', 'NULLS LAST')"),
            "arrayReverseSort" => ("list_sort(", ", 'DESC', 'NULLS LAST')"),
            "arrayPopBack" => ("list_slice(", ", 1, -2)"),
            "arrayPopFront" => ("list_slice(", ", 2, -1)"),
            "arrayEnumerate" => ("list_transform(", ", lambda v, i: i::UINTEGER)"),
            _ => return None,
        };
        let ty = match name {
            "arrayEnumerate" => ScalarOperand {
                kind: ElementKind::Integer {
                    signed: false,
                    bits: 32,
                },
                nullable: false,
            },
            _ => self,
        };
        let Ok(output) = ArrayStep::resolve(&[ty]) else {
            return None;
        };
        let key = format!("{name}(Array({}))->Array({})", self.family(), ty.family());
        let step = TypedStep {
            id: ARRAY_PROJECT_ID,
            block: LIST_TRANSFORM,
        };
        let (site, marked) = step.open(vec![key], &[sql], log);
        Some((
            closed(site, &format!("{before}{}{after}", marked[0]), log),
            output,
        ))
    }

    /// Fuse the builders and consumer so no ordinary list can stand for a bitmap state.
    pub fn bitmap_result(
        self,
        name: &str,
        left: &str,
        right: Option<(&str, Self)>,
        log: &ProvenanceLog,
    ) -> Option<(String, u8)> {
        let ElementKind::Integer {
            signed: false,
            bits: bits @ (8 | 16 | 32 | 64),
        } = self.kind
        else {
            return None;
        };
        if self.nullable || right.is_some_and(|(_, ty)| ty != self) {
            return None;
        }
        let result = match (name, right.is_some()) {
            ("bitmapMin" | "bitmapMax" | "bitmapCardinality", false) => 64,
            ("bitmapHasAll" | "bitmapHasAny", true) => 8,
            (
                "bitmapAndCardinality"
                | "bitmapOrCardinality"
                | "bitmapAndnotCardinality"
                | "bitmapXorCardinality",
                true,
            ) => 64,
            _ => return None,
        };
        let ty = format!("Array(UInt{bits})");
        let output = format!("UInt{result}");
        let mut families = vec![format!("{name}(bitmapBuild({ty}))->{output}")];
        let mut args = vec![left];
        if let Some((sql, _)) = right {
            args.push(sql);
            families.push(format!("bitmapBuild({ty})"));
        }
        let step = TypedStep {
            id: BITMAP_RESULT_ID,
            block: LIST_TRANSFORM,
        };
        let (site, inputs) = step.open(families, &args, log);
        let a = &inputs[0];
        let minimum = if matches!(bits, 64) {
            u64::MAX
        } else {
            u64::from(u32::MAX)
        };
        let sql = match name {
            "bitmapMin" => format!("coalesce(list_min({a})::UBIGINT, {minimum}::UBIGINT)"),
            "bitmapMax" => format!("coalesce(list_max({a})::UBIGINT, 0::UBIGINT)"),
            "bitmapCardinality" => format!("list_unique({a})::UBIGINT"),
            "bitmapHasAll" => format!("list_has_all({a}, {})::UTINYINT", inputs[1]),
            "bitmapHasAny" => format!("list_has_any({a}, {})::UTINYINT", inputs[1]),
            _ => {
                let b = &inputs[1];
                let set = match name.trim_end_matches("Cardinality") {
                    "bitmapAnd" => format!("list_intersect({a}, {b})"),
                    "bitmapOr" => format!("list_distinct(list_concat({a}, {b}))"),
                    "bitmapAndnot" => format!(
                        "list_transform([row(list_distinct({a}),{b})], lambda p: list_filter(p[1], lambda v: NOT list_contains(p[2], v)))[1]"
                    ),
                    _ => format!(
                        "list_transform([row(list_distinct({a}),list_distinct({b}))], lambda p: list_filter(list_concat(p[1],p[2]), lambda v: list_contains(p[1],v) <> list_contains(p[2],v)))[1]"
                    ),
                };
                format!("len({set})::UBIGINT")
            }
        };
        Some((closed(site, &sql, log), result))
    }
}
