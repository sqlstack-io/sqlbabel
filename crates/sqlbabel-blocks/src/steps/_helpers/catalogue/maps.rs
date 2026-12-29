//! ClickHouse permits repeated keys. DuckDB does not, so prove uniqueness before lowering.

use std::collections::HashSet;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::{LIST_TRANSFORM, TYPED_MAP};
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{CLICKHOUSE_MAP_ID, MAP_PREDICATE_ID};
use crate::steps::models::{ArrayStep, ElementKind, MapStep, ScalarOperand, Signature, TypedStep};

/// Accept only the canonical SQL emitted for a single literal of the declared type.
fn identity(sql: &str, ty: ScalarOperand) -> Option<String> {
    if ty.nullable {
        return None;
    }
    match ty.kind {
        ElementKind::String => {
            let text = sql
                .strip_prefix('\'')?
                .strip_suffix('\'')?
                .replace("''", "'");
            (text.replace('\'', "''") == sql[1..sql.len() - 1] && !text.contains('\0'))
                .then_some(text)
        }
        ElementKind::Integer { signed, bits } => {
            let Ok(step) = ArrayStep::resolve(&[ty]) else {
                return None;
            };
            let target = step.target;
            let digits = sql
                .strip_prefix("CAST(")?
                .strip_suffix(&format!(" AS {target})"))?;
            let Ok(number) = digits.parse::<i128>() else {
                return None;
            };
            let limit = 1_i128 << (bits - u8::from(signed));
            let low = if signed { -limit } else { 0 };
            ((low..limit).contains(&number) && number.to_string() == digits)
                .then(|| digits.to_owned())
        }
        _ => None,
    }
}

impl MapStep {
    /// Filter the original entries in order, counting NULL predicates as false.
    pub fn predicate(
        name: &str,
        (map, family): (&str, &str),
        (capture, ty): (&str, ScalarOperand),
        log: &ProvenanceLog,
    ) -> Option<(String, bool)> {
        let value = family.strip_prefix("Map(String, ")?.strip_suffix(')')?;
        let integer = value
            .strip_prefix("Nullable(")
            .and_then(|s| s.strip_suffix(')'))
            .unwrap_or(value);
        if !matches!(
            integer,
            "UInt8" | "UInt16" | "UInt32" | "Int8" | "Int16" | "Int32"
        ) || ty.nullable
            || !matches!(
                ty.kind,
                ElementKind::Integer {
                    bits: 8 | 16 | 32,
                    ..
                }
            )
        {
            return None;
        }
        let matches = "list_filter(map_entries(p[1]), lambda e: struct_extract(e, 'value')::BIGINT > p[2]::BIGINT)";
        let (body, result) = match name {
            "mapAll" => (
                format!("(len({matches}) = cardinality(p[1]))::UTINYINT"),
                "UInt8",
            ),
            "mapExists" => (format!("(len({matches}) > 0)::UTINYINT"), "UInt8"),
            "mapFilter" => (format!("map_from_entries({matches})"), family),
            _ => return None,
        };
        let step = TypedStep {
            id: MAP_PREDICATE_ID,
            block: LIST_TRANSFORM,
        };
        let families = vec![
            format!("{name}({family},value>capture)->{result}"),
            ty.family(),
        ];
        let (site, inputs) = step.open(families, &[map, capture], log);
        let sql = format!(
            "list_transform([row({}, {})], lambda p: {body})[1]",
            inputs[0], inputs[1]
        );
        Some((closed(site, &sql, log), matches!(name, "mapFilter")))
    }

    /// Resolve alternating pairs, retaining the exact key expressions for revalidation.
    pub fn resolve(operands: &[(&str, ScalarOperand)]) -> Result<Self, String> {
        let refused = || {
            format!(
                "{CLICKHOUSE_MAP_ID}: expected distinct literal keys or one non-null column key and lossless types"
            )
        };
        if operands.is_empty() || !operands.len().is_multiple_of(2) {
            return Err(refused());
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut key_sql: Vec<String> = Vec::new();
        let mut keys: Vec<ScalarOperand> = Vec::new();
        let mut values: Vec<ScalarOperand> = Vec::new();
        for pair in operands.as_chunks::<2>().0 {
            let (sql, ty) = pair[0];
            let column = matches!(operands, [_, _])
                && !ty.nullable
                && matches!(ty.kind, ElementKind::String | ElementKind::Integer { .. })
                && sql
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .is_some_and(|s| {
                        !s.is_empty() && !s.contains('\0') && !s.replace("\"\"", "").contains('"')
                    });
            if (!column && !seen.insert(identity(sql, ty).ok_or_else(refused)?))
                || !matches!(
                    pair[1].1.kind,
                    ElementKind::Integer { .. } | ElementKind::String | ElementKind::Nothing
                )
            {
                return Err(refused());
            }
            key_sql.push(sql.to_owned());
            keys.push(ty);
            values.push(pair[1].1);
        }
        Ok(Self {
            signature: Signature {
                id: CLICKHOUSE_MAP_ID,
                block: TYPED_MAP,
                operands: operands.iter().map(|(_, ty)| *ty).collect(),
            },
            key_sql,
            keys: ArrayStep::resolve(&keys).map_err(|_| refused())?,
            values: ArrayStep::resolve(&values).map_err(|_| refused())?,
        })
    }

    /// The proof follows source order even though DuckDB groups keys and values.
    pub fn key(&self) -> String {
        self.signature.key()
    }

    /// Return the source and target names of the resolved map.
    pub fn result(&self) -> (String, String) {
        let value = match self.values.nullable {
            true => format!("Nullable({})", self.values.element),
            false => self.values.element.to_owned(),
        };
        (
            format!("Map({}, {value})", self.keys.element),
            format!("MAP({}, {})", self.keys.target, self.values.target),
        )
    }

    fn check_keys(&self, operands: &[(&str, ScalarOperand)]) -> Result<(), String> {
        if operands
            .iter()
            .step_by(2)
            .map(|(sql, _)| *sql)
            .ne(self.key_sql.iter().map(String::as_str))
        {
            return Err(format!("{CLICKHOUSE_MAP_ID}: key expression changed"));
        }
        Ok(())
    }

    fn render(&self, operands: &[(&str, ScalarOperand)]) -> Result<String, String> {
        let keys: Vec<_> = operands.iter().step_by(2).copied().collect();
        let values: Vec<_> = operands.iter().skip(1).step_by(2).copied().collect();
        Ok(format!(
            "map({}, {})",
            self.keys.lower(&keys)?,
            self.values.lower(&values)?
        ))
    }

    /// Reject replacement keys even if their declared types have not changed.
    pub fn lower(&self, operands: &[(&str, ScalarOperand)]) -> Result<String, String> {
        self.signature.check(operands)?;
        self.check_keys(operands)?;
        self.render(operands)
    }

    /// Validate the unmarked SQL first, then mark each source position before grouping it.
    pub fn marked(
        &self,
        operands: &[(&str, ScalarOperand)],
        log: &ProvenanceLog,
    ) -> Result<String, String> {
        self.check_keys(operands)?;
        self.signature
            .marked(operands, log, |typed| self.render(typed))
    }
}
