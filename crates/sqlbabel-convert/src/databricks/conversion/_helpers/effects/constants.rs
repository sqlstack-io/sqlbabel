//! The ALTER TABLE actions and properties a converted ALTER TABLE reads from the parsed statement.

/// The ALTER TABLE action that moves a table's or a partition's files.
pub(crate) const SET_LOCATION_ACTION: &str = "SetLocation";
/// The property an ALTER TABLE writes for `RECOVER PARTITIONS`.
pub(crate) const RECOVER_PARTITIONS_PROPERTY: &str = "RECOVER PARTITIONS";
/// The property an ALTER TABLE of a partition writes for `RENAME TO PARTITION`, valued the new spec.
pub(crate) const RENAME_PARTITION_PROPERTY: &str = "RENAME TO PARTITION";
