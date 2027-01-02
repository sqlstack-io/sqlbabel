//! Fixed-duration arithmetic wraps the counter before converting back to a temporal value.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::DATE_ADD;
use crate::steps::_helpers::sites::marking::{closed, typed_key};
use crate::steps::constants::{SHIFT_DAYS_ID, SHIFT_SECONDS_ID};
use crate::steps::models::{ShiftClock, ShiftStep, TypedStep};

impl ShiftStep {
    /// Normalize only proven fixed units. A calendar day on DateTime is not 24 hours at the bounds.
    pub fn resolve(
        clock: ShiftClock,
        nullable: bool,
        unit: &str,
        count: i64,
    ) -> Result<Self, String> {
        let scale = match (clock, unit) {
            (ShiftClock::Date, "Day") | (ShiftClock::DateTime, "Second") => 1,
            (ShiftClock::Date, "Week") => 7,
            (ShiftClock::DateTime, "Minute") => 60,
            (ShiftClock::DateTime, "Hour") => 3600,
            _ => return Err(format!("{}: unproved interval unit {unit}", clock.id())),
        };
        let amount = count
            .checked_mul(scale)
            .ok_or_else(|| format!("{}: normalized interval exceeds Int64", clock.id()))?;
        Ok(Self {
            clock,
            nullable,
            amount,
        })
    }

    fn families(self) -> Vec<String> {
        let name = match self.clock {
            ShiftClock::Date => "Date",
            ShiftClock::DateTime => "DateTime",
        };
        let temporal = match self.nullable {
            true => format!("Nullable({name})"),
            false => name.to_owned(),
        };
        vec![temporal, "Int64".to_owned()]
    }

    /// Proof identity includes the temporal operand's nullability.
    pub fn key(self) -> String {
        typed_key(self.clock.id(), &self.families())
    }

    /// Reduce before adding to avoid BIGINT overflow at the Int64 endpoints.
    pub fn marked(self, sql: &str, log: &ProvenanceLog) -> String {
        let amount = format!("CAST({} AS BIGINT)", self.amount);
        let step = TypedStep {
            id: self.clock.id(),
            block: DATE_ADD,
        };
        let (site, operands) = step.open(self.families(), &[sql, &amount], log);
        let value = &operands[0];
        let offset = &operands[1];
        let shifted = match self.clock {
            ShiftClock::Date => format!(
                "(DATE '1970-01-01' + CAST((({value} - DATE '1970-01-01') + ({offset} % 65536) + 65536) % 65536 AS INTEGER))"
            ),
            ShiftClock::DateTime => format!(
                "make_timestamp(((date_diff('second', TIMESTAMP '1970-01-01', {value}) + ({offset} % 4294967296) + 4294967296) % 4294967296) * 1000000)"
            ),
        };
        closed(site, &shifted, log)
    }
}

impl ShiftClock {
    /// The base step name before binding the temporal type.
    pub fn id(self) -> &'static str {
        match self {
            Self::Date => SHIFT_DAYS_ID,
            Self::DateTime => SHIFT_SECONDS_ID,
        }
    }
}
