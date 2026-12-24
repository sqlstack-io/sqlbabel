//! H3 hierarchy reads by bit arithmetic, without a spatial extension.

/// The ancestor of `cell` at `level`: its resolution field set and every finer digit unused.
pub fn h3_ancestor(cell: &str, level: &str) -> String {
    format!(
        "(({cell} & ~(15::BIGINT << 52)) | ({level}::BIGINT << 52) | ((1::BIGINT << (45 - 3*{level})) - 1))"
    )
}
