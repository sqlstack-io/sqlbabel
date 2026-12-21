//! Read one coordinate from interleaved longitude and latitude bits.

/// Each successive bit halves the remaining interval.
pub fn geohash_axis(start: u8, span: u16, offset: &str) -> String {
    format!(
        "list_transform([range({start},length(bits) + 1,2)], lambda idx: {span} * (list_sum(list_transform(idx, lambda i,j: bits[i]::DOUBLE / pow(2,j))) + {offset} / pow(2,len(idx)) - 0.5))[1]"
    )
}
