//! Local transient databases, schemas and their integer columns.

use std::collections::BTreeMap;

pub(crate) type LocalDatabases<'a> = BTreeMap<&'a str, BTreeMap<&'a str, BTreeMap<String, String>>>;
