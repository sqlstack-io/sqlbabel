//! Unescaped HTTP URLs with a DNS authority and distinct, named query fields.

use std::collections::BTreeSet;

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::constants::URL_COMPONENT;
use crate::steps::_helpers::sites::marking::closed;
use crate::steps::constants::{DNS_LABEL_BYTES, DNS_NAME_BYTES, URL_COMPONENT_ID};
use crate::steps::models::{ElementKind, ScalarOperand, TextColumn, TypedStep};

impl ScalarOperand {
    /// Return the marked expression and whether its result is an ordered array of strings.
    pub fn url_component(
        self,
        name: &str,
        input: TextColumn<'_>,
        parameter: Option<&str>,
        log: &ProvenanceLog,
    ) -> Option<(String, bool)> {
        let array = matches!(name, "extractURLParameterNames" | "extractURLParameters");
        let suffix = name.starts_with("cutToFirstSignificantSubdomain");
        let keyed = matches!(name, "cutURLParameter" | "extractURLParameter");
        if self.kind != ElementKind::String
            || array && self.nullable
            || input.rows == 0
            || input.rows != input.values.len()
            || keyed != parameter.is_some()
            || parameter.is_some_and(|key| !valid_key(key))
            || !input.values.iter().all(|value| match value {
                Some(text) => simple_url(text, suffix),
                None => self.nullable,
            })
        {
            return None;
        }
        let family = self.family();
        let result = if array { "Array(String)" } else { &family };
        let mode = parameter.map_or_else(
            || "omitted".to_owned(),
            |key| format!("key={:02x?}", key.as_bytes()),
        );
        let step = TypedStep {
            id: URL_COMPONENT_ID,
            block: URL_COMPONENT,
        };
        let (site, args) = step.open(
            vec![format!("{name}({family},simple-http,{mode})->{result}")],
            &[input.sql],
            log,
        );
        let x = &args[0];
        let sql = match (name, parameter) {
            ("netloc", None) => {
                format!("regexp_replace(regexp_extract({x},'^https?://([^?]*)',1),'/[^/]*$','')")
            }
            (
                "cutToFirstSignificantSubdomain"
                | "cutToFirstSignificantSubdomainRFC"
                | "cutToFirstSignificantSubdomainWithWWW"
                | "cutToFirstSignificantSubdomainWithWWWRFC",
                None,
            ) => {
                let host = format!("regexp_extract({x},'^https?://([^/?]+)',1)");
                let host = if name.contains("WithWWW") {
                    host
                } else {
                    format!("regexp_replace({host},'^www[.]','')")
                };
                format!("regexp_extract({host},'([^.]+[.])?[^.]+$')")
            }
            ("extractURLParameters", None) => format!("regexp_extract_all({x},'[?&]([^&]+)',1)"),
            ("extractURLParameterNames", None) => {
                format!("regexp_extract_all({x},'[?&]([^=]+)=',1)")
            }
            ("extractURLParameter", Some(key)) => {
                format!("regexp_extract({x},'[?&]{key}=([^&]*)',1)")
            }
            ("cutURLParameter", Some(key)) => cut_parameter(x, key),
            _ => return None,
        };
        Some((closed(site, &sql, log), array))
    }
}

/// The first key ending in `key` consumes the only match, even if a longer name must be restored unchanged.
fn cut_parameter(x: &str, key: &str) -> String {
    format!(
        r"regexp_replace({x},'([?&][A-Za-z0-9]+{key}=)|([?]){key}=[^&]*&?|&{key}=[^&]*','\1\2')"
    )
}

/// Names are interpolated as literals in both SQL and RE2.
fn valid_key(key: &str) -> bool {
    !key.is_empty() && key.bytes().all(|c| c.is_ascii_alphanumeric())
}

/// Outside an RFC 2606 reserved namespace, a subdomain may cross a private suffix boundary.
fn simple_url(text: &str, suffix: bool) -> bool {
    if text.is_empty() {
        return true;
    }
    let Some(rest) = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
    else {
        return false;
    };
    let (base, query) = rest
        .split_once('?')
        .map_or((rest, None), |(base, query)| (base, Some(query)));
    let (host, path) = base.split_once('/').unwrap_or((base, ""));
    if host.len() > DNS_NAME_BYTES || !path.bytes().all(|c| c == b'/' || c.is_ascii_alphanumeric())
    {
        return false;
    }
    for label in host.split('.') {
        if label.is_empty()
            || label.len() > DNS_LABEL_BYTES
            || !label
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        {
            return false;
        }
    }
    let Some((prefix, tld)) = host.rsplit_once('.') else {
        return false;
    };
    if !tld.bytes().all(|c| c.is_ascii_lowercase()) {
        return false;
    }
    if suffix
        && !matches!(tld, "test" | "example" | "invalid" | "localhost")
        && !(matches!(tld, "com" | "net" | "org")
            && (!prefix.contains('.') || prefix.ends_with(".example")))
    {
        return false;
    }
    let Some(query) = query else {
        return true;
    };
    let mut keys: BTreeSet<&str> = BTreeSet::new();
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            return false;
        };
        if !valid_key(key) || !keys.insert(key) || !value.bytes().all(|c| c.is_ascii_alphanumeric())
        {
            return false;
        }
    }
    true
}
