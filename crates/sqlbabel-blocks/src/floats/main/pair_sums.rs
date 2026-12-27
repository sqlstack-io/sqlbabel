//! `pair_sums`: covariance and coordinate means from exact sums over complete pairs.

/// Apply the same pair filter and order of rounding to each engine's exact FLOAT sum.
pub fn pair_sums(
    name: &str,
    ((x, y), (raw_x, raw_y), over): ((&str, &str), (&str, &str), &str),
    (double, arithmetic): (&str, impl Fn(&str, char, &str) -> String),
    sum: impl Fn(&str) -> String,
) -> String {
    let coordinate = match name {
        "REGR_AVGX" => Some((x, y)),
        "REGR_AVGY" => Some((y, x)),
        _ => None,
    };
    if let Some((value, partner)) = coordinate {
        let paired = format!("CASE WHEN {partner} IS NOT NULL THEN {value} END");
        return format!("({} / count({paired}){over})", sum(&paired));
    }
    let complete = format!("{raw_y} IS NOT NULL AND {raw_x} IS NOT NULL");
    let kept = |sql: &str| format!("CASE WHEN {complete} THEN {sql} END");
    let count = format!("count({}){over}", kept("1"));
    let values = format!("CAST({count} AS {double})");
    let (fewest, divisor) = match name {
        "COVAR_POP" => (1, values.clone()),
        _ => (2, format!("({values} - 1)")),
    };
    let product = arithmetic(&format!("({y})"), '*', &format!("({x})"));
    let totals = arithmetic(&sum(&kept(x)), '*', &sum(&kept(y)));
    let centered = arithmetic(&sum(&kept(&product)), '-', &format!("{totals} / {values}"));
    format!("(CASE WHEN {count} < {fewest} THEN NULL ELSE ({centered}) / {divisor} END)")
}
