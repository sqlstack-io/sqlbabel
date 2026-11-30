//! The units and zone a clock bound reads.

/// The only session zone a clock bound reads, so a naive timestamp, a date or a time of day is the reading's own.
pub const CLOCK_ZONE: &str = "UTC";

/// Microseconds in a day.
pub const MICROS_PER_DAY: i64 = 86_400_000_000;

/// The fractional-second digits a microsecond holds.
pub const MICROSECOND_DIGITS: u8 = 6;
