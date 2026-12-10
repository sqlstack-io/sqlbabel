//! `json_text_schema`: the schema Databricks infers from constant JSON text, as SCHEMA_OF_JSON writes it.

use crate::databricks::text_formats::_helpers::inference::named;
use crate::databricks::text_formats::models::{Inferred, Reader};

/// The schema SCHEMA_OF_JSON writes for the JSON `text`; `None` for text that is not one JSON value, or that holds a shape no recording shows Databricks naming: a field name it quotes, two names alike but for case, an empty object inside another value, a whole number of more than 38 digits, or values merged by a rule no recording shows.
pub(in crate::databricks) fn json_text_schema(text: &str) -> Option<String> {
    let mut reader = Reader {
        text,
        bytes: text.as_bytes(),
        at: 0,
    };
    let inferred = reader.value()?;
    reader.blank();
    if reader.at != reader.bytes.len() {
        return None;
    }
    match inferred {
        Inferred::Struct(fields) if fields.is_empty() => Some("STRUCT<>".to_owned()),
        inferred => named(&inferred),
    }
}
