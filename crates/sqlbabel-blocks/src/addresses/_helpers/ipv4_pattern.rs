//! `ipv4_pattern`: dotted IPv4 text with octets in range and without leading zeros.

/// Four octets from 0 to 255, separated by points.
pub(crate) fn ipv4_pattern() -> String {
    let octet = "(0|[1-9][0-9]?|1[0-9]{2}|2[0-4][0-9]|25[0-5])";
    format!("{octet}(\\.{octet}){{3}}")
}
