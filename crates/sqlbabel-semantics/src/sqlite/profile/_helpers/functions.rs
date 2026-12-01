//! SQLite's built-in functions as the engine lists them: their argument counts and kinds.

use std::collections::HashMap;
use std::sync::LazyLock;

/// `pragma_function_list` of SQLite 3.54.1 as the pinned build compiles it; see `manifest.toml`.
const FUNCTIONS: &str = include_str!("sqlite_catalog/functions.csv");
/// The kind the catalogue writes for a plain scalar function.
const SCALAR: &str = "s";

/// One registered form: whether it is an aggregate or window form, and its `(least, most)` counts.
type Form = (bool, usize, Option<usize>);

static CATALOG: LazyLock<HashMap<&'static str, Vec<Form>>> = LazyLock::new(catalog);

/// Read `name,kind,least,most` rows into each name's forms; an empty `most` is unbounded.
fn catalog() -> HashMap<&'static str, Vec<Form>> {
    let mut names: HashMap<&'static str, Vec<Form>> = HashMap::new();
    for line in FUNCTIONS.lines().skip(1) {
        let mut fields = line.split(',');
        let (Some(name), Some(kind), Some(least), Some(most)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Ok(least) = least.parse::<usize>() else {
            continue;
        };
        let most: Option<usize> = if most.is_empty() {
            None
        } else {
            let Ok(most) = most.parse::<usize>() else {
                continue;
            };
            Some(most)
        };
        names
            .entry(name)
            .or_default()
            .push((kind != SCALAR, least, most));
    }
    names
}

fn accepts((least, most): (usize, Option<usize>), count: usize) -> bool {
    count >= least && most.is_none_or(|most| count <= most)
}

/// The `(least, most)` counts SQLite accepts for the built-in `name`; none when it is not built in.
pub(crate) fn sqlite_arities(name: &str) -> Option<Vec<(usize, Option<usize>)>> {
    let forms: &Vec<Form> = CATALOG.get(name.to_ascii_lowercase().as_str())?;
    let mut arities: Vec<(usize, Option<usize>)> = forms
        .iter()
        .map(|(_, least, most)| (*least, *most))
        .collect();
    arities.sort_unstable();
    arities.dedup();
    Some(arities)
}

/// Whether `count` arguments call a scalar form of the built-in `name`, and no aggregate or window form.
pub(crate) fn sqlite_scalar_only(name: &str, count: usize) -> bool {
    CATALOG
        .get(name.to_ascii_lowercase().as_str())
        .is_some_and(|forms| {
            let takes = |windowed: bool| {
                forms
                    .iter()
                    .any(|(kind, least, most)| *kind == windowed && accepts((*least, *most), count))
            };
            takes(false) && !takes(true)
        })
}
