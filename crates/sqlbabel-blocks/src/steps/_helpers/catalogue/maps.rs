//! ClickHouse permits repeated keys. DuckDB does not, so prove uniqueness before lowering.

use std::collections::HashSet;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::{LIST_TRANSFORM, TYPED_MAP};
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{
    CLICKHOUSE_MAP_ID, MAP_ACCESS_ID, MAP_APPLY_ID, MAP_ARRAYS_ID, MAP_PREDICATE_ID,
};
use crate::steps::models::{
    ArrayLambda, ArrayStep, ElementKind, MapComparison, MapStep, ScalarOperand, Signature,
    TypedStep,
};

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
    /// The key binder is returned unchanged, so no two entries can merge.
    pub fn apply(
        map: &str,
        [key, value]: [ScalarOperand; 2],
        transform: ArrayLambda<'_>,
        log: &ProvenanceLog,
    ) -> Result<(String, (String, String)), String> {
        let keys = ArrayStep::resolve(&[key])?;
        if key.nullable {
            return Err(format!("{MAP_APPLY_ID}: nullable key"));
        }
        let operation = match transform {
            ArrayLambda::Identity => "value".to_owned(),
            ArrayLambda::Add(_, ty) => format!("value+{}", ty.family()),
            ArrayLambda::Multiply(_, ty) => format!("value*{}", ty.family()),
        };
        let (values, output) = transform.marked("map_values(m)", value, log)?;
        let result = if output.nullable {
            format!("Nullable({})", output.element)
        } else {
            output.element.to_owned()
        };
        let types = (
            format!("Map({}, {result})", keys.element),
            format!("MAP({}, {})", keys.target, output.target),
        );
        let step = TypedStep {
            id: MAP_APPLY_ID,
            block: LIST_TRANSFORM,
        };
        let proof = format!(
            "Map({}, {}),(key,{operation})->{}",
            key.family(),
            value.family(),
            types.0
        );
        let (site, args) = step.open(vec![proof], &[map], log);
        let sql = format!(
            "list_transform([{}],lambda m: map(map_keys(m),{values}))[1]",
            args[0]
        );
        Ok((closed(site, &sql, log), types))
    }

    /// Literal lists carry one operand per item; typed empties carry their element types.
    pub fn from_arrays(
        keys: &[(&str, ScalarOperand)],
        values: &[(&str, ScalarOperand)],
        empty: Option<[(&str, ScalarOperand); 2]>,
        log: &ProvenanceLog,
    ) -> Result<(String, (String, String)), String> {
        let invalid =
            || format!("{MAP_ARRAYS_ID}: expected equal-length lists and distinct literal keys");
        if keys.len() != values.len() {
            return Err(invalid());
        }
        let (keys_sql, values_sql, keys_ty, values_ty) = match empty {
            Some([(k, kt), (v, vt)])
                if keys.is_empty()
                    && [kt, vt].iter().all(|t| {
                        !t.nullable
                            && matches!(t.kind, ElementKind::String | ElementKind::Integer { .. })
                    }) =>
            {
                (
                    k.to_owned(),
                    v.to_owned(),
                    ArrayStep::resolve(&[kt])?,
                    ArrayStep::resolve(&[vt])?,
                )
            }
            None if !keys.is_empty() => {
                let pairs: Vec<_> = keys
                    .iter()
                    .zip(values)
                    .flat_map(|(&k, &v)| [k, v])
                    .collect();
                let step = Self::resolve(&pairs)?;
                (
                    step.keys.marked(keys, log)?,
                    step.values.marked(values, log)?,
                    step.keys,
                    step.values,
                )
            }
            _ => return Err(invalid()),
        };
        let value = if values_ty.nullable {
            format!("Nullable({})", values_ty.element)
        } else {
            values_ty.element.to_owned()
        };
        let result = (
            format!("Map({}, {value})", keys_ty.element),
            format!("MAP({}, {})", keys_ty.target, values_ty.target),
        );
        let step = TypedStep {
            id: MAP_ARRAYS_ID,
            block: TYPED_MAP,
        };
        let families = vec![
            format!(
                "Array({}),length={} -> {}",
                keys_ty.element,
                keys.len(),
                result.0
            ),
            format!("Array({value})"),
        ];
        let (site, args) = step.open(families, &[&keys_sql, &values_sql], log);
        Ok((
            closed(site, &format!("map({}, {})", args[0], args[1]), log),
            result,
        ))
    }

    /// Bind the map and key once. An absent key and a present NULL need different handling.
    pub fn access<'a>(
        name: &str,
        (map, family): (&str, &'a str),
        lookup: Option<(&str, ScalarOperand)>,
        log: &ProvenanceLog,
    ) -> Option<(String, &'a str, bool)> {
        let (key, value) = family
            .strip_prefix("Map(")?
            .strip_suffix(')')?
            .split_once(", ")?;
        let mut operands = vec![map];
        let mut families = vec![String::new()];
        if let Some((sql, ty)) = lookup {
            if ty.nullable || ty.family() != key {
                return None;
            }
            families.push(ty.family());
            operands.push(sql);
        }
        let (body, result, list) = match (name, lookup) {
            ("mapKeys", None) => ("map_keys(p[1])".to_owned(), key, true),
            ("mapValues", None) => ("map_values(p[1])".to_owned(), value, true),
            ("mapContains", Some(_)) => (
                "map_contains(p[1],p[2])::UTINYINT".to_owned(),
                "UInt8",
                false,
            ),
            ("subscript", Some(_)) => {
                let default = match value {
                    "String" => "''",
                    v if v.starts_with("Nullable(") => "NULL",
                    _ => "0",
                };
                (
                    format!(
                        "CASE WHEN map_contains(p[1],p[2]) THEN map_extract_value(p[1],p[2]) ELSE {default} END"
                    ),
                    value,
                    false,
                )
            }
            _ => return None,
        };
        let output = if list {
            format!("Array({result})")
        } else {
            result.to_owned()
        };
        families[0] = format!("{name}({family})->{output}");
        let step = TypedStep {
            id: MAP_ACCESS_ID,
            block: TYPED_MAP,
        };
        let (site, inputs) = step.open(families, &operands, log);
        let sql = format!(
            "list_transform([row({})], lambda p: {body})[1]",
            inputs.join(", ")
        );
        Some((closed(site, &sql, log), result, list))
    }

    /// Filter the original entries in order, counting NULL predicates as false.
    pub fn predicate(
        name: &str,
        (map, family): (&str, &str),
        (comparisons, connective): (&[MapComparison<'_>], Option<&str>),
        log: &ProvenanceLog,
    ) -> Option<(String, bool)> {
        let (key, value) = family
            .strip_prefix("Map(")?
            .strip_suffix(')')?
            .split_once(", ")?;
        let join = match (comparisons, connective) {
            ([_], None) => "",
            ([_, _], Some("and")) => " AND ",
            ([_, _], Some("or")) => " OR ",
            _ => return None,
        };
        let mut families = vec![String::new()];
        let mut operands = vec![map];
        let mut conditions: Vec<String> = Vec::new();
        let mut proof: Vec<String> = Vec::new();
        for cmp in comparisons {
            let (field, ty) = if cmp.value {
                ("value", value)
            } else {
                ("key", key)
            };
            let ty = ty
                .strip_prefix("Nullable(")
                .and_then(|s| s.strip_suffix(')'))
                .unwrap_or(ty);
            let cast = match (ty, cmp.capture.1.kind) {
                ("String", ElementKind::String) => "",
                (
                    "UInt8" | "UInt16" | "UInt32" | "UInt64" | "Int8" | "Int16" | "Int32" | "Int64",
                    ElementKind::Integer {
                        bits: 8 | 16 | 32 | 64,
                        ..
                    },
                ) => "::HUGEINT",
                _ => return None,
            };
            let op = match cmp.operator {
                "gt" => ">",
                "gte" => ">=",
                "lt" => "<",
                "lte" => "<=",
                "eq" => "=",
                "neq" => "!=",
                _ => return None,
            };
            operands.push(cmp.capture.0.as_str());
            families.push(cmp.capture.1.family());
            let compare = |a: &str, b: &str| {
                if cmp.reversed {
                    format!("{b}{op}{a}")
                } else {
                    format!("{a}{op}{b}")
                }
            };
            proof.push(compare(field, "capture"));
            conditions.push(compare(
                &format!("struct_extract(e, '{field}'){cast}"),
                &format!("p[{}]{cast}", operands.len()),
            ));
        }
        let matches = format!(
            "list_filter(map_entries(p[1]), lambda e: {})",
            conditions.join(join)
        );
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
        families[0] = format!("{name}({family},{})->{result}", proof.join(join));
        let (site, inputs) = step.open(families, &operands, log);
        let sql = format!(
            "list_transform([row({})], lambda p: {body})[1]",
            inputs.join(", ")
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
