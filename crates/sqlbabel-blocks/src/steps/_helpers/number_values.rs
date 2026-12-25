//! NUMBER operand values as text, for the inputs of a typed step's proof.

/// The NUMBER whose unscaled integer is `units` (negated with `minus`) at `scale`, as text: `-0.05` for 5, true, 2.
pub(crate) fn number_text(units: u128, minus: bool, scale: u8) -> String {
    let digits = units.to_string();
    let scale = usize::from(scale);
    let padded = format!("{digits:0>width$}", width = scale + 1);
    let (whole, fraction) = padded.split_at(padded.len() - scale);
    let sign = if minus && units != 0 { "-" } else { "" };
    match scale {
        0 => format!("{sign}{whole}"),
        _ => format!("{sign}{whole}.{fraction}"),
    }
}

/// The values a proof gives one NUMBER(precision, scale) operand: zero, the least unit, five units, one and two where whole digits allow, a value of every digit and the greatest, each also negated.
pub(crate) fn operand_values(precision: u8, scale: u8) -> Vec<String> {
    let whole = precision - scale;
    let greatest = 10_u128.pow(u32::from(precision)) - 1;
    let every: u128 = "1234567890"
        .chars()
        .cycle()
        .take(usize::from(precision))
        .collect::<String>()
        .parse()
        .unwrap_or(1);
    let mut units: Vec<u128> = vec![1, 5, every, greatest];
    if whole > 0 {
        units.extend([
            10_u128.pow(u32::from(scale)),
            2 * 10_u128.pow(u32::from(scale)),
        ]);
    }
    let mut values: Vec<String> = vec![number_text(0, false, scale)];
    for unit in units {
        for minus in [false, true] {
            let text = number_text(unit, minus, scale);
            if !values.contains(&text) {
                values.push(text);
            }
        }
    }
    values
}
