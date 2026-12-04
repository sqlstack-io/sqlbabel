//! Syntax-coverage type aliases.

use std::collections::{BTreeMap, BTreeSet};

use crate::formats::models::{Definition, Form, Reading, Receipt, SuppressKey};

/// Each family's forms and definitions, in file order.
pub(crate) type FamilyCatalogue = BTreeMap<String, (Vec<Form>, Vec<Definition>)>;

/// The current receipts, the retired receipt line hashes, and the run reports' SQL by its hash.
pub(crate) type LoadedReceipts = (Vec<Receipt>, Vec<String>, BTreeMap<String, String>);

/// limits.toml's readings, its suppressed obligations counted by family, and its suppress entries.
pub(crate) type Limits = (Vec<Reading>, BTreeMap<String, usize>, BTreeSet<SuppressKey>);
