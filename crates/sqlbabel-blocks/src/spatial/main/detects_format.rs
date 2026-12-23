//! Constructors with automatic format detection.

pub fn detects_format(name: &str) -> bool {
    matches!(
        name,
        "TO_GEOMETRY" | "TRY_TO_GEOMETRY" | "TO_GEOGRAPHY" | "TRY_TO_GEOGRAPHY"
    )
}
