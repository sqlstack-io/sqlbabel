//! Point literals whose coordinates survive BigQuery's rendering as well-known text.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::casts::float_string;
use crate::bigquery::conversion::_helpers::expressions::dispatch::{
    expression, including_geography,
};
use crate::bigquery::conversion::_helpers::expressions::literals::text_value;
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::outside_function;
use crate::bigquery::conversion::constants::DOUBLE_ZERO;
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// Stay within the unwrapped longitude range and six decimal places of a degree.
fn coordinate(value: &Emitted, limit: i64) -> Option<String> {
    match value.constant {
        Some(Constant::Int(n)) if (-limit..=limit).contains(&n) => Some(n.to_string()),
        Some(Constant::Float(n)) if n.abs() <= limit as f64 => {
            let decimal = format!("{n:.6}");
            (decimal.parse::<f64>() == Ok(n))
                .then(|| float_string(if n == DOUBLE_ZERO { DOUBLE_ZERO } else { n }))
        }
        _ => None,
    }
}

/// Keep GEOGRAPHY distinct from STRING until ST_ASTEXT consumes it.
pub(crate) fn geography(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    match (name, args) {
        ("ST_ASTEXT", [point]) => {
            let point = including_geography(point, site)?;
            if point.data_type == BigqueryType::Geography {
                return Ok(Emitted {
                    data_type: BigqueryType::String,
                    ..point
                });
            }
        }
        ("ST_GEOGPOINT", [longitude, latitude]) => {
            let x = expression(longitude, site)?;
            let y = expression(latitude, site)?;
            if let (Some(x), Some(y)) = (coordinate(&x, 180), coordinate(&y, 90)) {
                return Ok(Emitted {
                    data_type: BigqueryType::Geography,
                    ..text_value(&format!("POINT({x} {y})"))
                });
            }
            if (x.constant == Some(Constant::Null) && coordinate(&y, 90).is_some())
                || (y.constant == Some(Constant::Null) && coordinate(&x, 180).is_some())
            {
                return Ok(null_of(BigqueryType::Geography));
            }
        }
        _ => {}
    }
    Err(outside_function(name, "only literal points within longitude and latitude bounds with at most six decimal places are supported".to_owned()))
}
