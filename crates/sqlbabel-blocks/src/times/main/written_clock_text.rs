//! `written_clock_text`: show a local timestamp with its original offset.

/// Explicit TZH:TZM uses a colon; the default timestamp format uses compact offsets.
pub fn written_clock_text(wall: &str, text: &str, formatted: bool) -> String {
    let (fraction, offset) = match formatted {
        true => ("%n", "left(tz, 3) || ':' || right(tz, 2)"),
        false => ("%g", "tz"),
    };
    format!(
        "strftime({wall}, '%Y-%m-%d %H:%M:%S.{fraction}') || ' ' || list_transform([replace(split_part({text}, ' ', 3), ':', '')], lambda tz: CASE WHEN tz IN ('+0000','-0000') THEN 'Z' ELSE {offset} END)[1]"
    )
}
