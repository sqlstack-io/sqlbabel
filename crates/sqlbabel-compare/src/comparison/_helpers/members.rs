//! Rows matched against a members result, whose member columns list each group's values.

use std::collections::BTreeSet;

use arrow::array::{Array, AsArray};

use crate::comparison::_helpers::rows::{RowRules, normalised, values_match};
use crate::comparison::models::{Mismatch, MismatchKind, RowOrder};
use crate::values::main::canonical_column::canonical_column;
use crate::values::models::{CanonicalValue, ResultSet};

/// One cell of a members row: a value compared exactly, or the values its group holds.
pub(crate) enum MemberCell {
    /// A column compared as any other.
    Exact(CanonicalValue),
    /// A member column: the group's values, NULL among them where the group holds one.
    Members(Vec<CanonicalValue>),
}

/// The rows of `members`, each member column read as its list of the group's values.
pub(crate) fn member_rows(
    members: &ResultSet,
    member_columns: &BTreeSet<usize>,
    rules: &RowRules,
) -> Result<Vec<Vec<MemberCell>>, Mismatch> {
    let unsupported = |detail: String| Mismatch {
        kind: MismatchKind::Unsupported,
        detail,
    };
    let mut rows: Vec<Vec<MemberCell>> = Vec::new();
    for batch in &members.batches {
        let mut columns: Vec<std::vec::IntoIter<MemberCell>> =
            Vec::with_capacity(batch.num_columns());
        for (index, array) in batch.columns().iter().enumerate() {
            let cells = match member_columns.contains(&index) {
                true => listed_members(array.as_ref(), index, rules).map_err(unsupported)?,
                false => canonical_column(array.as_ref())
                    .map_err(unsupported)?
                    .into_iter()
                    .map(|value| MemberCell::Exact(normalised(value, index, rules)))
                    .collect(),
            };
            columns.push(cells.into_iter());
        }
        for _ in 0..batch.num_rows() {
            rows.push(columns.iter_mut().filter_map(Iterator::next).collect());
        }
    }
    Ok(rows)
}

/// Each row's list of values in member column `index`; a NULL list stands for a group of no values.
fn listed_members(
    array: &dyn Array,
    index: usize,
    rules: &RowRules,
) -> Result<Vec<MemberCell>, String> {
    let lists: Vec<Option<std::sync::Arc<dyn Array>>> =
        match (array.as_list_opt::<i32>(), array.as_list_opt::<i64>()) {
            (Some(list), _) => list.iter().collect(),
            (None, Some(list)) => list.iter().collect(),
            (None, None) => {
                return Err(format!(
                    "member column {index} lists no group values: the members query left it a {}",
                    array.data_type()
                ));
            }
        };
    let mut cells: Vec<MemberCell> = Vec::with_capacity(lists.len());
    for list in lists {
        let values = match list {
            Some(values) => canonical_column(values.as_ref())?,
            None => vec![CanonicalValue::Null],
        };
        cells.push(MemberCell::Members(
            values
                .into_iter()
                .map(|value| normalised(value, index, rules))
                .collect(),
        ));
    }
    Ok(cells)
}

/// Pairs every row of `rows` with its own members row, in order or as a bag, or names the first that fits none.
pub(crate) fn match_members(
    rows: &[Vec<CanonicalValue>],
    members: &[Vec<MemberCell>],
    rules: &RowRules,
    which: &str,
) -> Result<(), Mismatch> {
    if rows.len() != members.len() {
        return Err(Mismatch {
            kind: MismatchKind::RowCount,
            detail: format!(
                "the {which} result has {} rows, the group values {}",
                rows.len(),
                members.len()
            ),
        });
    }
    let fits = |row: usize, group: usize| fits(&rows[row], &members[group], rules);
    let unmatched = match rules.order {
        RowOrder::Ordered => (0..rows.len()).find(|row| !fits(*row, *row)),
        RowOrder::Bag => unmatched_row(rows.len(), &fits),
    };
    match unmatched {
        None => Ok(()),
        Some(row) => Err(Mismatch {
            kind: MismatchKind::Value,
            detail: format!(
                "{which} row {row}, {:?}, holds a value its group does not, or differs elsewhere",
                rows[row]
            ),
        }),
    }
}

/// Whether `row` equals `members` in every exact column and holds one of the listed values in each member column.
fn fits(row: &[CanonicalValue], members: &[MemberCell], rules: &RowRules) -> bool {
    row.len() == members.len()
        && row
            .iter()
            .zip(members)
            .enumerate()
            .all(|(column, (value, cell))| fits_cell(value, cell, column, rules))
}

/// Whether `value` equals an exact cell, or is one of a member cell's listed values.
fn fits_cell(value: &CanonicalValue, cell: &MemberCell, column: usize, rules: &RowRules) -> bool {
    match cell {
        MemberCell::Exact(expected) => values_match(expected, value, column, rules),
        MemberCell::Members(listed) => listed
            .iter()
            .any(|member| values_match(member, value, column, rules)),
    }
}

/// The first row no perfect pairing of rows with members rows can place, by augmenting paths.
fn unmatched_row(count: usize, fits: &dyn Fn(usize, usize) -> bool) -> Option<usize> {
    let mut pairing = Pairing {
        fits,
        owner: vec![None; count],
        seen: Vec::new(),
    };
    (0..count).find(|row| {
        pairing.seen = vec![false; count];
        !pairing.place(*row)
    })
}

/// A pairing of rows with members rows under construction: each members row's row, and the members rows one search has tried.
struct Pairing<'a> {
    fits: &'a dyn Fn(usize, usize) -> bool,
    owner: Vec<Option<usize>>,
    seen: Vec<bool>,
}

impl Pairing<'_> {
    /// Places `row` on a free members row it fits, moving earlier rows along an augmenting path.
    fn place(&mut self, row: usize) -> bool {
        for group in 0..self.owner.len() {
            if self.seen[group] || !(self.fits)(row, group) {
                continue;
            }
            self.seen[group] = true;
            let free = match self.owner[group] {
                None => true,
                Some(held) => self.place(held),
            };
            if free {
                self.owner[group] = Some(row);
                return true;
            }
        }
        false
    }
}
