//! Pair moments share the same order of operations across targets.

use crate::floats::constants::MAX_QUARTER_TOTAL;

/// Complete pairs only. Preserve the recorded order of rounding for each statistic.
pub fn pair_moments(
    (x, x_grid): (&str, Option<String>),
    (y, y_grid): (&str, Option<String>),
    (name, over): (&str, &str),
    error: &str,
) -> String {
    let pair = format!("({x}) IS NOT NULL AND ({y}) IS NOT NULL");
    let aggregate =
        |name: &str, value: &str| format!("{name}(CASE WHEN {pair} THEN {value} END){over}");
    let n = aggregate("count", "1");
    let exact = |v: &str, grid: Option<String>| {
        let units = format!("(4 * ({v}))");
        let on_grid = grid.unwrap_or_else(|| format!("{units} = trunc({units})"));
        let grid = aggregate("bool_and", &on_grid);
        let bound = aggregate("max", &format!("abs({units})"));
        format!("({grid} AND {bound} * {n} <= {MAX_QUARTER_TOTAL})")
    };
    let moment = |a: &str, b: &str, scaled: bool| {
        let products = aggregate("sum", &format!("({a}) * ({b})"));
        let left = aggregate("sum", a);
        let right = aggregate("sum", b);
        if scaled {
            format!("({n} * {products} - {left} * {right})")
        } else {
            format!("({products} - {left} * {right} / {n})")
        }
    };
    let guard = format!(
        "WHEN NOT ({} AND {}) THEN {error}",
        exact(x, x_grid),
        exact(y, y_grid)
    );
    if matches!(name, "REGR_SXX" | "REGR_SXY" | "REGR_SYY") {
        let value = match name {
            "REGR_SXX" => moment(x, x, false),
            "REGR_SYY" => moment(y, y, false),
            _ => moment(x, y, false),
        };
        return format!(
            "(CASE WHEN {n} = 0 THEN NULL WHEN {n} = 1 THEN 0.0 {guard} ELSE {value} END)"
        );
    }
    let xx = moment(x, x, true);
    if matches!(name, "REGR_SLOPE" | "REGR_INTERCEPT") {
        let xy = moment(x, y, false);
        let slope = format!("(({xy} / {n}) / ({xx} / ({n}::DOUBLE * {n})))");
        let result = match name {
            "REGR_SLOPE" => slope,
            _ => format!(
                "({} / {n} - {slope} * ({} / {n}))",
                aggregate("sum", y),
                aggregate("sum", x)
            ),
        };
        return format!(
            "(CASE WHEN {n} < 2 THEN NULL {guard} WHEN {xx} = 0 THEN NULL ELSE {result} END)"
        );
    }
    let yy = moment(y, y, true);
    let xy = moment(x, y, true);
    let corr = format!("({xy} / sqrt({xx} * {yy}))");
    let (constant_y, result) = if matches!(name, "REGR_R2") {
        ("1.0", format!("({corr} * {corr})"))
    } else {
        ("NULL", corr)
    };
    format!(
        "(CASE WHEN {n} < 2 THEN NULL {guard} \
         WHEN {xx} = 0 THEN NULL WHEN {yy} = 0 THEN {constant_y} ELSE {result} END)"
    )
}
