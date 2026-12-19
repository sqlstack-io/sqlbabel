//! Local transient databases, schemas and their integer columns.

use std::collections::BTreeMap;

pub(crate) type LocalDatabases<'a> = BTreeMap<&'a str, BTreeMap<&'a str, BTreeMap<String, String>>>;

pub(crate) type MetricTable<'a> = (&'a str, BTreeMap<&'a str, &'a str>, String);
pub(crate) type MetricTables<'a> = BTreeMap<&'a str, BTreeMap<&'a str, &'a str>>;
