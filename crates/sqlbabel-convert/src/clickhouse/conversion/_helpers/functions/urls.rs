//! URL components use byte delimiters. Host and path readers require an unambiguous HTTP authority.

use crate::clickhouse::conversion::_helpers::expressions::literals::raise;
use crate::clickhouse::conversion::constants::{HTTP_URL, UNREAD_TEXT_ERROR};
use crate::clickhouse::conversion::models::{ClickHouseType, Emitted};

/// Read URL text, guarding the host spellings where the RFC and default parsers may disagree.
pub(crate) fn url_call(name: &str, value: &Emitted) -> Option<Emitted> {
    let x = &value.sql;
    let text = |sql| Emitted::typed(sql, ClickHouseType::String, value.nullable);
    let sql = match name {
        "encodeURLComponent" => format!("url_encode({x})"),
        "encodeURLFormComponent" => format!("replace(url_encode({x}), '%20', '+')"),
        "decodeURLComponent" | "decodeURLFormComponent" => {
            let encoded = match name {
                "decodeURLFormComponent" => format!("replace({x}, '+', ' ')"),
                _ => x.clone(),
            };
            let failure = raise(UNREAD_TEXT_ERROR, &ClickHouseType::String);
            format!(
                "CASE WHEN {x} IS NULL THEN NULL WHEN regexp_full_match({x}, '([^%]|%[0-9a-fA-F]{{2}})*') THEN url_decode({encoded}) ELSE {failure} END"
            )
        }
        "fragment" => format!("regexp_extract({x}, '[#](.*)', 1, 's')"),
        "queryString" => format!("regexp_extract({x}, '[?]([^#]*)', 1)"),
        "queryStringAndFragment" => format!(
            "CASE WHEN contains({x}, '?') THEN regexp_extract({x}, '[?](.*)', 1, 's') ELSE regexp_extract({x}, '#.*', 0, 's') END"
        ),
        "cutFragment" => format!("split_part({x}, '#', 1)"),
        "cutQueryString" => format!("regexp_replace({x}, '[?][^#]*', '')"),
        "cutQueryStringAndFragment" => format!(
            "CASE WHEN contains({x}, '?') THEN split_part({x}, '?', 1) ELSE split_part({x}, '#', 1) END"
        ),
        _ => return http_component(name, value),
    };
    Some(text(sql))
}

/// An empty input gives the absent component, including port zero. A NULL stays NULL.
fn http_component(name: &str, value: &Emitted) -> Option<Emitted> {
    let x = &value.sql;
    let host = format!("regexp_extract({x}, 'https?://([^:/?#]+)', 1)");
    let mut result = ClickHouseType::String;
    let sql = match name {
        "protocol" => format!("regexp_extract({x}, '^https?')"),
        "domain" | "domainRFC" => host,
        "domainWithoutWWW" | "domainWithoutWWWRFC" => {
            format!("regexp_replace({host}, '^www[.]', '')")
        }
        "topLevelDomain" | "topLevelDomainRFC" => format!("regexp_extract({host}, '[a-z]+$')"),
        "cutWWW" => format!(r"regexp_replace({x}, '^(https?://)www[.]', '\1')"),
        "path" => format!("regexp_extract({x}, 'https?://[^/?#]+(/[^?#]*)', 1)"),
        "pathFull" => format!("regexp_extract({x}, 'https?://[^/?#]+(/.*)', 1)"),
        "port" | "portRFC" => {
            result = ClickHouseType::integer(false, 16);
            format!(
                "coalesce(TRY_CAST(regexp_extract({x}, ':([0-9]+)(/|$)', 1) AS USMALLINT), 0::USMALLINT)"
            )
        }
        _ => return None,
    };
    let failure = raise(UNREAD_TEXT_ERROR, &result);
    Some(Emitted::typed(
        format!(
            "CASE WHEN {x} IS NULL THEN NULL WHEN {x} = '' OR regexp_full_match({x}, '{HTTP_URL}') THEN {sql} ELSE {failure} END"
        ),
        result,
        value.nullable,
    ))
}
