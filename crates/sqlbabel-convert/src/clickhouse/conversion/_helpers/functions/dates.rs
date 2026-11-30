//! `toUnixTimestamp64Second`, `Milli`, `Micro` and `Nano`: a `DateTime64`'s ticks since 1970 in the unit, truncated toward zero.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::clickhouse::conversion::_helpers::functions::numbers::exactly;
use crate::clickhouse::conversion::_helpers::support::scope::Site;
use crate::clickhouse::conversion::_helpers::support::tree::outside_function;
use crate::clickhouse::conversion::constants::{CONVERSION_RULE, MILLISECOND_DIGITS};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

/// A date function by name, `None` for a name no rule here converts.
pub(crate) fn date_call(
    name: &str,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let digits = match name {
        "toUnixTimestamp64Second" => 0,
        "toUnixTimestamp64Milli" => 3,
        "toUnixTimestamp64Micro" => 6,
        "toUnixTimestamp64Nano" => 9,
        _ => return None,
    };
    Some(unix_timestamp(name, digits, arguments, site))
}

/// The ticks of `10^-digits` seconds since 1970 an `Int64` holds, truncated toward zero as ClickHouse divides; nanoseconds past `Int64` raise in both engines.
fn unix_timestamp(
    name: &str,
    digits: u8,
    arguments: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [value] = exactly(name, arguments)?;
    let ClickHouseType::DateTime64 { precision } = value.data_type else {
        return Err(outside_function(
            name,
            format!("no rule takes {name} of {}", value.data_type.written()),
        ));
    };
    let _rule = site.log.rule(CONVERSION_RULE);
    let x = &value.sql;
    let sql = match digits {
        9 => format!("(epoch_us({x}) * 1000)"),
        6 => format!("epoch_us({x})"),
        3 if precision <= MILLISECOND_DIGITS => format!("epoch_ms({x})"),
        3 => format!("(epoch_us({x}) // 1000)"),
        _ => format!("(epoch_us({x}) // 1000000)"),
    };
    Ok(Emitted::typed(
        sql,
        ClickHouseType::integer(true, 64),
        value.nullable,
    ))
}
