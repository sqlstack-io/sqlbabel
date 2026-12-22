//! Great-circle distance in metres.

/// A radius of 6371010 m reproduces Snowflake’s documented equatorial degree (111195.101177484 m) and square degree (12364036567.0764 m²).
pub fn distance(a: &str, b: &str) -> String {
    format!(
        "12742020 * asin(sqrt(least(1.0, pow(sin(radians({b}[2] - {a}[2])/2),2) + cos(radians({a}[2])) * cos(radians({b}[2])) * pow(sin(radians({b}[1] - {a}[1])/2),2))))"
    )
}
