//! Type properties whose exact spelling and physical representation are known.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::TYPE_PROPERTY;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{DYNAMIC_VALUE_ID, TYPE_PROPERTY_ID};
use crate::steps::models::{ElementKind, ScalarOperand, TypedStep};

const PROPERTY: TypedStep = TypedStep {
    id: TYPE_PROPERTY_ID,
    block: TYPE_PROPERTY,
};

impl ScalarOperand {
    /// A fresh Dynamic cast from a single byte type has no shared-data alternatives, even at NULL.
    pub fn dynamic_value(
        self,
        name: &str,
        sql: &str,
        requested: Option<&str>,
        log: &ProvenanceLog,
    ) -> Option<String> {
        if !matches!(
            self.kind,
            ElementKind::Integer {
                signed: false,
                bits: 8
            }
        ) {
            return None;
        }
        let (option, output) = match (name, requested) {
            ("dynamicElement", Some("UInt8")) => (",'UInt8'", "Nullable(UInt8)"),
            ("dynamicType", None) => ("", "LowCardinality(String)"),
            ("isDynamicElementInSharedData", None) => ("", "Bool"),
            _ => return None,
        };
        let key = format!(
            "{name}(cast(column:{} AS Dynamic){option})->{output}",
            self.family()
        );
        let step = TypedStep {
            id: DYNAMIC_VALUE_ID,
            block: TYPE_PROPERTY,
        };
        let (site, args) = step.open(vec![key], &[sql], log);
        let x = &args[0];
        let value = match name {
            "dynamicElement" => format!("CAST({x} AS UTINYINT)"),
            "dynamicType" => format!("CASE WHEN {x} IS NULL THEN 'None' ELSE 'UInt8' END"),
            _ => format!("({x} IS NOT NULL AND FALSE)"),
        };
        Some(closed(site, &value, log))
    }

    /// The type name must be a literal, never a computed string.
    pub fn type_default(literal: &str, log: &ProvenanceLog) -> Option<String> {
        let "UInt32" = literal else {
            return None;
        };
        let (site, _) = PROPERTY.open(
            vec!["defaultValueOfTypeName('UInt32')->UInt32".to_owned()],
            &[],
            log,
        );
        Some(closed(site, "0::UINTEGER", log))
    }

    /// Only direct values columns have a known physical representation. A byte scaled by 100 fits Decimal32.
    pub fn type_property(self, name: &str, sql: &str, log: &ProvenanceLog) -> Option<String> {
        if !matches!(
            self.kind,
            ElementKind::Integer {
                signed: false,
                bits: 8
            }
        ) {
            return None;
        }
        let family = self.family();
        match name {
            "toTypeName" | "toColumnTypeName" => {
                let key = format!("{name}(column:{family})->String");
                let (site, _) = PROPERTY.open(vec![key], &[], log);
                Some(closed(site, &format!("'{family}'"), log))
            }
            "isDecimalOverflow" => {
                let key = format!("{name}(toDecimal32(column:{family},2))->{family}");
                let (site, args) = PROPERTY.open(vec![key], &[sql], log);
                let value = format!("CASE WHEN {} IS NOT NULL THEN 0::UTINYINT END", args[0]);
                Some(closed(site, &value, log))
            }
            _ => None,
        }
    }
}
