//! Cases whose source returned an estimate the conversion computes exactly, judged against the estimate's documented bound.

use std::collections::BTreeSet;

use arrow::array::{Array, AsArray, RecordBatch};
use arrow::compute::{cast, concat_batches};
use arrow::datatypes::{DataType, Int64Type};
use sqlbabel_compare::comparison::main::compare_with_replay::compare_with_replay;
use sqlbabel_compare::comparison::models::{RecordedColumn, RecordedResult, RowOrder};
use sqlbabel_compare::values::models::ResultSet;
use sqlbabel_diagnostics::provenance::models::{Estimate, Provenance};
use sqlbabel_policy::policy::constants::ESTIMATE;
use sqlbabel_policy::policy::models::ComparatorPolicy;

use crate::verify::constants::{PERCENTILE_RECEIPT, TOP_K_RECEIPT};
use crate::verify::models::{TopItem, Verdict};

/// A recorded estimate beside DuckDB's exact value, either NULL.
type Paired = (Option<i64>, Option<i64>);

/// A receipt's rows, each its named columns' text in the receipt's order, NULL as `None`.
type Receipt = Vec<Vec<Option<String>>>;

/// Judges `replayed` against `recorded` for a case relying on estimate: its other columns compare as `comparator` says, and each estimated column's recorded value lies within the bound of DuckDB's exact one. Passed where every value is equal, within the estimate where one differs inside the bound.
pub(crate) fn estimate_verdict(
    (recorded, replayed): (&RecordedResult, &ResultSet),
    (order, comparator): (RowOrder, &ComparatorPolicy),
    provenance: &Provenance,
) -> Verdict {
    match compare_with_replay(recorded, replayed, order, comparator) {
        Ok(()) => return Verdict::Passed,
        Err(_differs) => {}
    }
    let estimated = provenance
        .column_divergences
        .get(ESTIMATE)
        .cloned()
        .unwrap_or_default();
    let [estimate] = provenance.estimates.iter().collect::<Vec<_>>()[..] else {
        return Verdict::Unproven {
            reason: "the conversion relies on several estimates or on none, so no single bound judges the case".to_owned(),
        };
    };
    let verdict =
        match estimate {
            Estimate::CountDistinct { .. } => None,
            Estimate::Percentile {
                fractions,
                accuracy,
            } => Some(receipt(recorded, replayed, &PERCENTILE_RECEIPT).and_then(
                |(source, duckdb)| percentile_verdict(&source, &duckdb, fractions, accuracy),
            )),
            Estimate::TopK { max_items, .. } => Some(
                receipt(recorded, replayed, &TOP_K_RECEIPT)
                    .and_then(|(source, duckdb)| top_k_verdict(&source, &duckdb, max_items)),
            ),
        };
    if let Some(verdict) = verdict {
        return verdict.unwrap_or_else(|reason| Verdict::Unproven { reason });
    }
    let kept: Vec<usize> = (0..recorded.columns.len())
        .filter(|column| !estimated.contains(column))
        .collect();
    if let Err(mismatch) = projected(recorded, replayed, &kept).and_then(|(recorded, replayed)| {
        compare_with_replay(&recorded, &replayed, order, comparator)
            .map_err(|mismatch| mismatch.to_string())
    }) {
        return Verdict::Failed { reason: mismatch };
    }
    match estimated_values((recorded, replayed), order, &estimated) {
        Ok(pairs) => bounded(estimate, &pairs),
        Err(reason) => Verdict::Unproven { reason },
    }
}

/// `recorded` and `replayed` keeping only the columns at `kept`.
fn projected(
    recorded: &RecordedResult,
    replayed: &ResultSet,
    kept: &[usize],
) -> Result<(RecordedResult, ResultSet), String> {
    let set = |rows: &ResultSet| -> Result<ResultSet, String> {
        let batches = rows
            .batches
            .iter()
            .map(|batch| batch.project(kept))
            .collect::<Result<Vec<RecordBatch>, _>>()
            .map_err(|error| error.to_string())?;
        let schema = rows
            .schema
            .project(kept)
            .map_err(|error| error.to_string())?;
        Ok(ResultSet {
            schema: schema.into(),
            batches,
        })
    };
    let columns: Vec<RecordedColumn> = kept
        .iter()
        .filter_map(|column| recorded.columns.get(*column).cloned())
        .collect();
    Ok((
        RecordedResult {
            columns,
            rows: set(&recorded.rows)?,
        },
        set(replayed)?,
    ))
}

/// Each estimated BIGINT value, recorded beside DuckDB's, row by row: only where rows pair by position.
fn estimated_values(
    (recorded, replayed): (&RecordedResult, &ResultSet),
    order: RowOrder,
    estimated: &BTreeSet<usize>,
) -> Result<Vec<Paired>, String> {
    let joined = |rows: &ResultSet| {
        concat_batches(&rows.schema, &rows.batches).map_err(|error| error.to_string())
    };
    let (source, duckdb) = (joined(&recorded.rows)?, joined(replayed)?);
    if source.num_rows() != duckdb.num_rows() {
        return Err(format!(
            "the source recorded {} rows and DuckDB returned {}",
            source.num_rows(),
            duckdb.num_rows()
        ));
    }
    if order != RowOrder::Ordered && source.num_rows() > 1 {
        return Err(
            "rows of an unordered case do not pair, so no estimate pairs with its exact value"
                .to_owned(),
        );
    }
    let mut pairs: Vec<Paired> = Vec::new();
    for column in estimated {
        let integers = |batch: &RecordBatch| {
            batch
                .columns()
                .get(*column)
                .and_then(|values| values.as_primitive_opt::<Int64Type>())
                .cloned()
                .ok_or_else(|| "an estimated column holds no BIGINT values".to_owned())
        };
        let (source, duckdb) = (integers(&source)?, integers(&duckdb)?);
        for row in 0..source.len() {
            let read =
                |values: &arrow::array::Int64Array| values.is_valid(row).then(|| values.value(row));
            pairs.push((read(&source), read(&duckdb)));
        }
    }
    Ok(pairs)
}

/// Whether each recorded estimate lies within `estimate`'s bound of DuckDB's exact value beside it.
fn bounded(estimate: &Estimate, pairs: &[Paired]) -> Verdict {
    let Estimate::CountDistinct { relative_sd } = estimate else {
        return Verdict::Unproven {
            reason: "only a distinct count is judged column by column".to_owned(),
        };
    };
    let Some((numerator, denominator)) = fraction(relative_sd) else {
        return Verdict::Unproven {
            reason: format!("the relative standard deviation {relative_sd} is no decimal"),
        };
    };
    let mut differed = false;
    for pair in pairs {
        let (source, exact) = match pair {
            (None, None) => continue,
            (Some(source), Some(exact)) => (i128::from(*source), i128::from(*exact)),
            _ => {
                return Verdict::Failed {
                    reason: "one engine returned NULL where the other returned a count".to_owned(),
                };
            }
        };
        if (source - exact).abs() * denominator > numerator * exact {
            return Verdict::Failed {
                reason: format!(
                    "the source estimated {source} distinct values, outside relativeSD {relative_sd} of the exact {exact}"
                ),
            };
        }
        differed |= source != exact;
    }
    match differed {
        true => Verdict::WithinEstimate,
        false => Verdict::Failed {
            reason: "the replay differs from the recording outside its estimated columns' values"
                .to_owned(),
        },
    }
}

/// A decimal written as digits with a fraction, as a numerator over a power of ten.
fn fraction(decimal: &str) -> Option<(i128, i128)> {
    let (whole, part) = decimal.split_once('.')?;
    let digits: String = [whole, part].concat();
    let numerator = match digits.parse::<i128>() {
        Ok(numerator) => numerator,
        Err(_not_digits) => return None,
    };
    let places = match u32::try_from(part.len()) {
        Ok(places) => places,
        Err(_too_long) => return None,
    };
    Some((numerator, 10_i128.checked_pow(places)?))
}

/// The source's and DuckDB's rows of a case whose result columns are exactly `names`, each cell as text; an error where the case records other columns.
fn receipt(
    recorded: &RecordedResult,
    replayed: &ResultSet,
    names: &[&str],
) -> Result<(Receipt, Receipt), String> {
    let texts = |rows: &ResultSet| -> Result<Receipt, String> {
        let fields: Vec<&str> = rows
            .schema
            .fields()
            .iter()
            .map(|field| field.name().as_str())
            .collect();
        if !fields
            .iter()
            .map(|field| field.to_ascii_lowercase())
            .eq(names.iter().map(|name| (*name).to_owned()))
        {
            return Err(format!(
                "the case records the columns {}, not a receipt's {}",
                fields.join(", "),
                names.join(", ")
            ));
        }
        let batch =
            concat_batches(&rows.schema, &rows.batches).map_err(|error| error.to_string())?;
        let mut columns: Vec<Vec<Option<String>>> = Vec::new();
        for values in batch.columns() {
            let text = cast(values, &DataType::Utf8).map_err(|error| error.to_string())?;
            let text = text.as_string::<i32>();
            columns.push(
                (0..text.len())
                    .map(|row| text.is_valid(row).then(|| text.value(row).to_owned()))
                    .collect(),
            );
        }
        let mut rows: Receipt = vec![Vec::new(); batch.num_rows()];
        for column in columns {
            for (row, cell) in rows.iter_mut().zip(column) {
                row.push(cell);
            }
        }
        Ok(rows)
    };
    Ok((texts(&recorded.rows)?, texts(replayed)?))
}

/// The whole number `text` writes, with or without a zero fraction; an error for NULL or any other text.
fn whole(text: &Option<String>) -> Result<i128, String> {
    let unwhole = || "a receipt holds a value that is no whole number".to_owned();
    let text = text.as_deref().ok_or_else(unwhole)?;
    let (digits, part) = text.split_once('.').unwrap_or((text, ""));
    if !part.bytes().all(|byte| byte == b'0') {
        return Err(unwhole());
    }
    digits.parse::<i128>().map_err(|_not_a_number| unwhole())
}

/// Judges a percentile receipt: DuckDB's value is the recorded exact percentile over the same count, and the source's value ranks within `n / accuracy` of the fraction whose rank DuckDB's value holds.
fn percentile_verdict(
    source: &Receipt,
    duckdb: &Receipt,
    fractions: &[String],
    accuracy: &str,
) -> Result<Verdict, String> {
    let ([source], [duckdb]) = (&source[..], &duckdb[..]) else {
        return Err("a percentile receipt holds one row".to_owned());
    };
    let numbers =
        |row: &[Option<String>]| -> Result<Vec<i128>, String> { row.iter().map(whole).collect() };
    let (source, duckdb) = (numbers(source)?, numbers(duckdb)?);
    let (
        &[estimate, exact, n, below, at_or_below],
        &[value, duck_exact, duck_n, duck_below, duck_at_or_below],
    ) = (&source[..], &duckdb[..])
    else {
        return Err("a percentile receipt holds five columns".to_owned());
    };
    if (exact, n) != (duck_exact, duck_n) {
        return Ok(Verdict::Failed {
            reason: format!(
                "the source recorded the exact percentile {exact} of {n} values, and DuckDB {duck_exact} of {duck_n}"
            ),
        });
    }
    if value != exact {
        return Ok(Verdict::Failed {
            reason: format!("DuckDB returned {value}, not the exact percentile {exact}"),
        });
    }
    let accuracy: i128 = accuracy
        .parse()
        .map_err(|_not_integer| format!("the accuracy {accuracy} is no integer"))?;
    let ranked = fractions.iter().filter_map(|written| {
        let (numerator, denominator) = fraction(written)?;
        let target = ((numerator * n + denominator - 1) / denominator).max(1);
        (duck_below < target && target <= duck_at_or_below).then_some((
            written,
            numerator,
            denominator,
        ))
    });
    let mut checked: Vec<String> = Vec::new();
    for (written, numerator, denominator) in ranked {
        let scale = denominator * accuracy;
        let low = (numerator * accuracy - denominator) * n;
        let high = (numerator * accuracy + denominator) * n;
        if (below + 1) * scale <= high && at_or_below * scale >= low {
            return Ok(match estimate == value {
                true => Verdict::Failed {
                    reason: "the replay differs from the recording outside its estimated value"
                        .to_owned(),
                },
                false => Verdict::WithinEstimate,
            });
        }
        checked.push(written.clone());
    }
    Ok(Verdict::Failed {
        reason: match checked.is_empty() {
            true => format!("DuckDB's value {value} ranks at no fraction the call gives"),
            false => format!(
                "the source's value {estimate} ranks {} to {at_or_below} of {n}, outside 1/{accuracy} of the fraction {}",
                below + 1,
                checked.join(" or ")
            ),
        },
    })
}

/// Judges a top-k receipt: as many items as DuckDB returns over the same rows, each count within `2 * n / max_items` of its exact count, each item DuckDB's or one whose exact count lies within that bound of DuckDB's least.
fn top_k_verdict(source: &Receipt, duckdb: &Receipt, max_items: &str) -> Result<Verdict, String> {
    let items = |rows: &Receipt| -> Result<Vec<TopItem>, String> {
        rows.iter()
            .map(|row| match &row[..] {
                [item, approximate, exact, rows] => {
                    match (whole(approximate), whole(exact), whole(rows)) {
                        (Ok(approximate), Ok(exact), Ok(rows)) => Ok(TopItem {
                            item: item.clone(),
                            approximate,
                            exact,
                            rows,
                        }),
                        _ => {
                            Err("a top-k receipt holds a count that is no whole number".to_owned())
                        }
                    }
                }
                _ => Err("a top-k receipt holds four columns".to_owned()),
            })
            .collect()
    };
    let (source, duckdb) = (items(source)?, items(duckdb)?);
    let max_items: i128 = max_items
        .parse()
        .map_err(|_not_integer| format!("maxItemsTracked {max_items} is no integer"))?;
    if source.len() != duckdb.len() {
        return Ok(Verdict::Failed {
            reason: format!(
                "the source returned {} items and DuckDB {}",
                source.len(),
                duckdb.len()
            ),
        });
    }
    let rows: BTreeSet<i128> = source.iter().chain(&duckdb).map(|top| top.rows).collect();
    let [n] = rows.into_iter().collect::<Vec<_>>()[..] else {
        return Ok(Verdict::Failed {
            reason: "the source and DuckDB count different rows".to_owned(),
        });
    };
    if let Some(top) = duckdb.iter().find(|top| top.approximate != top.exact) {
        return Ok(Verdict::Failed {
            reason: format!(
                "DuckDB counted the item {} {} times, not its exact {}",
                top.item.as_deref().unwrap_or("NULL"),
                top.approximate,
                top.exact
            ),
        });
    }
    let least = duckdb.iter().map(|top| top.exact).min().unwrap_or_default();
    let mut seen: BTreeSet<&Option<String>> = BTreeSet::new();
    let mut differed = false;
    for TopItem {
        item,
        approximate,
        exact,
        ..
    } in &source
    {
        let shown = item.as_deref().unwrap_or("NULL");
        if !seen.insert(item) {
            return Ok(Verdict::Failed {
                reason: format!("the source returned the item {shown} twice"),
            });
        }
        if (approximate - exact).abs() * max_items > 2 * n {
            return Ok(Verdict::Failed {
                reason: format!(
                    "the source counted the item {shown} {approximate} times, outside 2 * {n} / {max_items} of its exact {exact}"
                ),
            });
        }
        let kept = match duckdb.iter().find(|top| top.item == *item) {
            Some(top) => top.exact == *exact,
            None => *exact <= least && (least - exact) * max_items <= 2 * n,
        };
        if !kept {
            return Ok(Verdict::Failed {
                reason: format!(
                    "the source returned the item {shown}, counted {exact} times, which DuckDB's top items leave out"
                ),
            });
        }
        differed |= approximate != exact || !duckdb.iter().any(|top| top.item == *item);
    }
    Ok(match differed {
        true => Verdict::WithinEstimate,
        false => Verdict::Failed {
            reason: "the replay differs from the recording outside its estimated counts".to_owned(),
        },
    })
}
