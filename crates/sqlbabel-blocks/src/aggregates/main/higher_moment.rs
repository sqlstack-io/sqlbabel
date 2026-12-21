//! Centered third and fourth moments over bounded observations.

use crate::raises::main::raised::raised;
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

/// Center in half units, so neither the mean nor the powers depend on row order.
pub fn higher_moment(name: &str, input: &str, fixed: bool) -> (String, SnowflakeType) {
    let skew = matches!(name, "SKEW");
    let minimum = if skew { 3 } else { 4 };
    let guard = raised("Expected bounded half-unit observations and mean with nonzero variance");
    let factor = if skew { "n" } else { "n * (n + 1)" };
    let divisor = if skew {
        "(n - 1) * (n - 2)"
    } else {
        "(n - 1) * (n - 2) * (n - 3)"
    };
    let weight = format!("(({factor} * 1000000000000 + ({divisor}) // 2) // ({divisor}))");
    let power = if skew { "z * z * z" } else { "z * z * z * z" };
    let variance = if fixed {
        "((ss * 250000 + (n - 1) // 2) // (n - 1))"
    } else {
        "(ss / (4 * (n - 1)))"
    };
    let (result, kind) = if skew {
        let v = if fixed { "v / 1000000" } else { "v" };
        (
            format!("(m * w / 8000000000000) / pow(sqrt({v}),3)"),
            SnowflakeType::Float,
        )
    } else if fixed {
        (
            "list_transform([row(m * w,16 * v * v,(n - 2) * (n - 3))], lambda q: \
          CAST((q[1] // q[2]) * 1000000000000 + ((q[1] % q[2]) * 1000000000000 + q[2] // 2) // q[2] - \
          (3000000000000 * (n - 1) * (n - 1) + q[3] // 2) // q[3] AS DECIMAL(38,0)) * 0.000000000001)[1]"
                .to_owned(),
            SnowflakeType::Number {
                precision: MAX_PRECISION,
                scale: 12,
            },
        )
    } else {
        (
            "(m * w / 16000000000000) / (v * v) - 3 * (n - 1) * (n - 1) / ((n - 2) * (n - 3))"
                .to_owned(),
            SnowflakeType::Float,
        )
    };
    let sql = format!(
        "list_transform([list_filter(list({input}), lambda x: x IS NOT NULL)], lambda xs: \
         CASE WHEN xs IS NULL OR len(xs)<{minimum} THEN NULL WHEN len(xs)>1024 THEN {guard} ELSE \
         list_transform([list_transform(xs, lambda x: CASE WHEN abs(x)<=256 AND 2 * x=trunc(2 * x) THEN (2 * x)::HUGEINT ELSE {guard} END)], lambda u: \
         list_transform([len(u)::HUGEINT], lambda n: CASE WHEN list_sum(u) % n<>0 THEN {guard} ELSE \
         list_transform([list_transform(u,lambda x: x - list_sum(u) // n)], lambda d: \
         list_transform([list_sum(list_transform(d,lambda z: z * z))], lambda ss: CASE WHEN ss=0 THEN {guard} ELSE \
         list_transform([{variance}],lambda v: list_transform([{weight}],lambda w: \
         list_transform([list_sum(list_transform(d,lambda z: {power}))],lambda m: {result})[1])[1])[1] END)[1])[1] END)[1])[1] END)[1]"
    );
    (sql, kind)
}
