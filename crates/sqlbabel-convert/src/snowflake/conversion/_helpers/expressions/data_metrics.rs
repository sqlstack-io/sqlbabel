//! System data metrics take a table projection, not a scalar subquery.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::main::count::count;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::metric_statistics::statistic_metric;
use crate::snowflake::conversion::_helpers::queries::query::convert_query;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted};
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, field, identifier_name, list, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::{COUNT, MIN_MAX};

/// Convert a direct, uncorrelated projection of physical columns.
pub(crate) fn data_metric(
    call: &Payload,
    subquery: &Value,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let refuse = || {
        outside_conditions(
            construct.clone(),
            "a data metric needs a supported type and a direct physical table projection"
                .to_owned(),
        )
    };
    let qualifier = &call["this"]["column"];
    if identifier_name(&qualifier["table"]).as_deref() != Some("SNOWFLAKE")
        || identifier_name(&qualifier["name"]).as_deref() != Some("CORE")
    {
        return Err(refuse());
    }
    let name = identifier_name(&call["method"]).ok_or_else(refuse)?;
    let body = payload_object(subquery, construct)?;
    require_understood(body, &["this"], construct)?;
    let query = field(body, "this", construct)?;
    let select = payload_object(&query["select"], construct)?;
    require_understood(select, &["expressions", "from"], construct)?;
    let projections = list(select, "expressions");
    if !matches!(projections, [_] | [_, _])
        || projections.iter().any(|node| node.get("column").is_none())
    {
        return Err(refuse());
    }
    let from = payload_object(field(select, "from", construct)?, construct)?;
    let [source] = list(from, "expressions") else {
        return Err(refuse());
    };
    let table = payload_object(&source["table"], construct)?;
    require_understood(table, &["name"], construct)?;
    let relation = identifier_name(&table["name"]).ok_or_else(refuse)?;
    if context.ctes.iter().any(|(cte, _)| cte == &relation) {
        return Err(refuse());
    }
    let (sql, columns) = convert_query(query, None, context, true)?;
    if matches!(name.as_str(), "SKEW" | "KURTOSIS") {
        return Err(outside_conditions(
            construct.clone(),
            format!("SNOWFLAKE.CORE.{name} has different rounding and overflow behavior in DuckDB"),
        ));
    }
    if let Some(statistic) = statistic_metric(&name, &sql, &columns, context)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?
    {
        return Ok(statistic);
    }
    let [column] = columns.as_slice() else {
        return Err(refuse());
    };
    let (aggregate, result, rule) = metric(&name, column.data_type, context).ok_or_else(refuse)?;
    let input = metric_input(&name, &sql);
    let _rule = context.log.rule(rule);
    let aggregate = cast(&aggregate, result, context.log)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    Ok(Emitted::new(
        format!("(SELECT {aggregate} FROM {input})"),
        result,
    ))
}

/// Duplicate counts include a repeated NULL group, but both percentages exclude NULL rows.
fn metric_input(name: &str, sql: &str) -> String {
    let input = format!("({sql}) AS metric_input(v)");
    match name {
        "DUPLICATE_COUNT" => format!("(SELECT v FROM {input} GROUP BY v HAVING COUNT(*) > 1)"),
        "DUPLICATE_PERCENT" | "UNIQUE_PERCENT" => {
            format!("(SELECT COUNT(*) OVER (PARTITION BY v) AS n FROM {input} WHERE v IS NOT NULL)")
        }
        _ => input,
    }
}

fn metric(
    name: &str,
    input: SnowflakeType,
    context: &Context<'_>,
) -> Option<(String, SnowflakeType, &'static str)> {
    use SnowflakeType::{Boolean, Date, Float, Number, Varchar};
    let numeric = matches!(input, Number { .. });
    let comparable = numeric || matches!(input, Date | Float | Varchar);
    match (name, input) {
        ("MIN" | "MAX", _) if numeric => return Some((format!("{name}(v)"), input, MIN_MAX)),
        ("STRING_LENGTH_MIN", Varchar) => {
            return Some(("MIN(length(v))".to_owned(), count(context.log), MIN_MAX));
        }
        ("STRING_LENGTH_MAX", Varchar) => {
            return Some(("MAX(length(v))".to_owned(), count(context.log), MIN_MAX));
        }
        ("UNIQUE_COUNT", _) if comparable => {
            return Some(("COUNT(DISTINCT v)".to_owned(), count(context.log), COUNT));
        }
        ("DUPLICATE_COUNT", _) if numeric => {
            return Some(("COUNT(*)".to_owned(), count(context.log), COUNT));
        }
        _ => {}
    }
    let percentage = name.strip_suffix("_PERCENT");
    let measure = percentage.or_else(|| name.strip_suffix("_COUNT"))?;
    let predicate = match (measure, input) {
        ("DUPLICATE", _) if numeric => "n > 1",
        ("UNIQUE", _) if numeric => "n = 1",
        ("NULL", _) if comparable => "v IS NULL",
        ("NOT_NULL", _) if comparable => "v IS NOT NULL",
        ("TRUE", Boolean) => "v",
        ("FALSE", Boolean) => "NOT v",
        ("NAN", Float) => "isnan(v)",
        ("ZERO", _) if numeric => "v = 0",
        ("NEGATIVE", _) if numeric => "v < 0",
        ("INVALID_LATITUDE", _) if numeric => "v NOT BETWEEN -90 AND 90",
        ("INVALID_LONGITUDE", _) if numeric => "v NOT BETWEEN -180 AND 180",
        ("INVALID_PERCENTAGE_RANGE", _) if numeric => "v NOT BETWEEN 0 AND 100",
        ("INVALID_PROBABILITY_RANGE", _) if numeric => "v NOT BETWEEN 0 AND 1",
        ("BLANK", Varchar) => "trim(v, ' ') = ''",
        ("EMPTY_STRING", Varchar) => "v = ''",
        ("ALL_SPACE", Varchar) => r"regexp_full_match(v, '[\x09-\x0d \x{a0}]+')",
        ("UNTRIMMED_STRING", Varchar) => "v <> trim(v, ' ')",
        ("SPECIAL_CHARACTER", Varchar) => "regexp_matches(v, '[^A-Za-z0-9]')",
        ("NULL_KEYWORD", Varchar) => {
            r"regexp_full_match(lower(v), '[\x09-\x0d \x{a0}]*(none|null|nil|nothing|n/a)[\x09-\x0d \x{a0}]*')"
        }
        ("CASE_FORMAT_VIOLATION", Varchar) => {
            r"v <> upper(v) AND v <> lower(v) AND regexp_matches(v, '(^|[^\p{L}])\p{Ll}|\p{L}\p{Lu}')"
        }
        ("CONTAINS_SPACES", Varchar) => {
            "contains(v, ' ') OR contains(v, chr(9)) OR contains(v, chr(160))"
        }
        ("UNIX_ZERO", Date) => "v = DATE '1970-01-01'",
        ("NOT_WEEKDAY", Date) => "isodow(v) > 5",
        ("NOT_MONDAY", Date) => "isodow(v) <> 1",
        ("NOT_TUESDAY", Date) => "isodow(v) <> 2",
        ("NOT_WEDNESDAY", Date) => "isodow(v) <> 3",
        ("NOT_THURSDAY", Date) => "isodow(v) <> 4",
        ("NOT_FRIDAY", Date) => "isodow(v) <> 5",
        ("NOT_SATURDAY", Date) => "isodow(v) <> 6",
        ("NOT_SUNDAY", Date) => "isodow(v) <> 7",
        (_, Varchar) => invalid_format(measure)?,
        _ => return None,
    };
    let hits = format!("COUNT(CASE WHEN {predicate} THEN 1 END)");
    match percentage {
        None => Some((hits, count(context.log), COUNT)),
        Some(measure) => {
            let (sql, result) = percent(measure, &hits);
            Some((sql, result, COUNT))
        }
    }
}

/// Match the whole value without trimming it or checking that an identifier was issued.
fn invalid_format(measure: &str) -> Option<&'static str> {
    Some(match measure {
        "INVALID_INTEGER" => "NOT regexp_full_match(v, '[+-]?[0-9]+')",
        "INVALID_UUID" => {
            "NOT regexp_full_match(v, '[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}')"
        }
        "INVALID_EMAIL" => {
            r"NOT regexp_full_match(v, '[a-zA-Z0-9_%+-]+(\.[a-zA-Z0-9_%+-]+)*@([a-zA-Z0-9]([a-zA-Z0-9-]*[a-zA-Z0-9])?\.)+[a-zA-Z]{2,}')"
        }
        "INVALID_ISO8601_FORMAT" => {
            "NOT regexp_full_match(v, '[0-9]{4}-[0-9]{2}-[0-9]{2}((T[0-9]{2}|[T ][0-9]{2}:[0-9]{2}(:[0-9]{2}([.,][0-9]+)?)?)(Z|[+-][0-9]{2}(:?[0-9]{2})?)?)?')"
        }
        "INVALID_USA_PHONE" => {
            r"NOT regexp_full_match(v, '(\+?1[ .-]?)?(\([2-9][0-9]{2}\)|[2-9][0-9]{2})[ .-]?[2-9][0-9]{2}[ .-]?[0-9]{4}')"
        }
        "INVALID_USA_STATE_CODE" => {
            "NOT regexp_full_match(upper(v), 'AL|AK|AZ|AR|CA|CO|CT|DE|DC|FL|GA|HI|ID|IL|IN|IA|KS|KY|LA|ME|MD|MA|MI|MN|MS|MO|MT|NE|NV|NH|NJ|NM|NY|NC|ND|OH|OK|OR|PA|RI|SC|SD|TN|TX|UT|VT|VA|WA|WV|WI|WY')"
        }
        "INVALID_USA_ZIP_CODE" => "NOT regexp_full_match(v, '[0-9]{5}(-[0-9]{4})?')",
        "INVALID_CA_POSTAL_CODE" => {
            "NOT regexp_full_match(upper(v), '[ABCEGHJ-NPRSTVXY][0-9][ABCEGHJ-NPRSTV-Z] ?[0-9][ABCEGHJ-NPRSTV-Z][0-9]')"
        }
        "INVALID_DE_POSTAL_CODE" => "NOT regexp_full_match(v, '(0[1-9]|[1-9][0-9])[0-9]{3}')",
        "INVALID_FR_POSTAL_CODE" => "NOT regexp_full_match(v, '([0-8][0-9]|9[0-578])[0-9]{3}')",
        "INVALID_UK_POSTAL_CODE" => {
            "NOT regexp_full_match(upper(v), 'GIR ?0AA|XM4 ?5HQ|[A-PR-UWYZ]([0-9][0-9A-HJKPSTUW]?|[A-HK-Y][0-9][0-9ABEHMNPRVWXY]?) ?[0-9][ABD-HJLNP-UW-Z]{2}')"
        }
        _ => return invalid_identifier(measure),
    })
}

/// These metrics check the shape of the identifier, not its checksum.
fn invalid_identifier(measure: &str) -> Option<&'static str> {
    Some(match measure {
        "INVALID_CUSIP" => "NOT regexp_full_match(v, '[A-Z0-9*@#]{8}[0-9]')",
        "INVALID_FIGI" => "NOT regexp_full_match(v, 'BBG[A-Z0-9]{8}[0-9]')",
        "INVALID_ISIN" => "NOT regexp_full_match(v, '[A-Z]{2}[A-Z0-9]{9}[0-9]')",
        "INVALID_LEI" => "NOT regexp_full_match(v, '[A-Z0-9]{18}[0-9]{2}')",
        "INVALID_PERM_ID" => "NOT regexp_full_match(v, '1-[0-9]{1,15}')",
        "INVALID_SEDOL" => "NOT regexp_full_match(v, '[B-DF-HJ-NP-TV-Z0-9]{6}[0-9]')",
        "INVALID_CA_SIN" => "NOT regexp_full_match(v, '[0-9]{3}([ -]?[0-9]{3}){2}')",
        "INVALID_CH_OASI" => r"NOT regexp_full_match(v, '756(\.?[0-9]{4}){2}\.?[0-9]{2}')",
        "INVALID_DE_TAX_ID" | "INVALID_TR_ID_NO" => "NOT regexp_full_match(v, '[1-9][0-9]{10}')",
        "INVALID_ES_DNI" => "NOT regexp_full_match(upper(v), '[0-9]{8}[A-HJ-NP-TV-Z]')",
        "INVALID_FR_INSEE_CODE" => {
            "NOT regexp_full_match(upper(v), '(0[1-9]|1[0-9]|2[AB1-9]|[3-8][0-9]|9[0-5])[0-9]{3}|(97[1-8]|98[6-8])[0-9]{2}')"
        }
        "INVALID_IT_FISCAL_CODE" => {
            "NOT regexp_full_match(upper(v), '[A-Z]{6}[0-9L-NP-V]{2}[ABCDEHLMPRST]([04LQ][1-9MNP-V]|[1256MNRS][0-9L-NP-V]|[37PT][01LM])[A-Z][0-9L-NP-V]{3}[A-Z]')"
        }
        "INVALID_NL_BSN" => "NOT regexp_full_match(v, '[0-9]{8,9}')",
        "INVALID_PL_PESEL" => {
            "NOT regexp_full_match(v, '[0-9]{2}([02468][1-9]|[13579][0-2])(0[1-9]|[12][0-9]|3[01])[0-9]{5}')"
        }
        "INVALID_UK_NINO" => {
            "NOT regexp_full_match(upper(v), '[A-CEGHJ-PR-TW-Z][A-CEGHJ-NPR-TW-Z]([0-9]{6}|( [0-9]{2}){3} )[A-D]') OR left(upper(v), 2) IN ('BG','GB','KN','NK','NT','TN','ZZ')"
        }
        _ => return None,
    })
}

/// Divide by all rows, rounding either the fraction or the percentage where required.
fn percent(measure: &str, hits: &str) -> (String, SnowflakeType) {
    let rounded = |factor: &str, unit: &str| {
        format!(
            "CAST(((CAST({hits} AS HUGEINT) * {factor} + COUNT(*) // 2) // NULLIF(COUNT(*), 0)) AS DECIMAL(12,0)) * {unit}"
        )
    };
    let fixed = |precision| {
        (
            rounded("1000000", "0.0001"),
            SnowflakeType::Number {
                precision,
                scale: 6,
            },
        )
    };
    match measure {
        "BLANK" => fixed(22),
        "NULL" => fixed(27),
        "DUPLICATE" | "UNIQUE" => (
            format!("COALESCE({}, 0)", rounded("100000000000", "0.000000001")),
            SnowflakeType::Float,
        ),
        "TRUE"
        | "FALSE"
        | "EMPTY_STRING"
        | "UNIX_ZERO"
        | "NOT_WEEKDAY"
        | "NOT_MONDAY"
        | "NOT_TUESDAY"
        | "NOT_WEDNESDAY"
        | "NOT_THURSDAY"
        | "NOT_FRIDAY"
        | "NOT_SATURDAY"
        | "NOT_SUNDAY"
        | "INVALID_CA_SIN"
        | "INVALID_CH_OASI"
        | "INVALID_DE_TAX_ID"
        | "INVALID_ES_DNI"
        | "INVALID_FR_INSEE_CODE"
        | "INVALID_IT_FISCAL_CODE"
        | "INVALID_NL_BSN"
        | "INVALID_PL_PESEL"
        | "INVALID_TR_ID_NO"
        | "INVALID_UK_NINO"
        | "INVALID_CA_POSTAL_CODE"
        | "INVALID_DE_POSTAL_CODE"
        | "INVALID_FR_POSTAL_CODE"
        | "INVALID_UK_POSTAL_CODE" => {
            (rounded("100000000000", "0.000000001"), SnowflakeType::Float)
        }
        _ => (
            format!("{hits} / NULLIF(COUNT(*), 0) * 100"),
            SnowflakeType::Float,
        ),
    }
}
