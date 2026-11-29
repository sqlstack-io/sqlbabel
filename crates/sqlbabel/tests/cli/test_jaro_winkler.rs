use crate::helpers::databricks_column;

/// How many generated pairs the differential check compares.
const PAIRS: usize = 40_000;
/// How many pairs one converted statement holds.
const PAIRS_PER_STATEMENT: usize = 2_000;
/// The most characters a generated text holds.
const LONGEST_TEXT: u64 = 9;
/// The characters generated texts draw from: ASCII letters in both cases, a two-byte character and two characters above U+FFFF, whose UTF-16 surrogates match one another.
const ALPHABET: [char; 9] = ['a', 'b', 'c', 'd', 'e', 'A', 'é', '😀', '😁'];
/// The most common leading UTF-16 units the Winkler step counts.
const MOST_PREFIX: usize = 4;
/// The Winkler step's weight per common leading unit.
const PREFIX_WEIGHT: f64 = 0.1;
/// The lowest Jaro score the recordings show the Winkler step raising.
const LOWEST_BOOSTED: f64 = 2.0 / 3.0;

/// A generator of pseudo-random numbers, xorshift64, so the pairs are the same on every run.
struct Pairs(u64);

impl Pairs {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn text(&mut self) -> String {
        let length = self.next() % (LONGEST_TEXT + 1);
        (0..length)
            .map(|_| ALPHABET[(self.next() % ALPHABET.len() as u64) as usize])
            .collect()
    }
}

/// The matched units of the shorter text in its order, and whether each unit of the longer text matched, as Jaro matches within the window.
fn matching(longer: &[u16], shorter: &[u16]) -> (Vec<u16>, Vec<bool>) {
    let window = (longer.len() / 2).saturating_sub(1);
    let mut flags = vec![false; longer.len()];
    let mut matched = Vec::new();
    for (place, unit) in shorter.iter().enumerate() {
        let end = (place + window + 1).min(longer.len());
        let hit = (place.saturating_sub(window)..end).find(|&at| !flags[at] && longer[at] == *unit);
        if let Some(at) = hit {
            flags[at] = true;
            matched.push(*unit);
        }
    }
    (matched, flags)
}

/// Databricks's JARO_WINKLER_SIMILARITY over UTF-16 units as the recordings show it, `None` where the converted SQL raises: a Jaro score below 2/3 with a common prefix.
fn reference(left: &str, right: &str) -> Option<f64> {
    let (left, right): (Vec<u16>, Vec<u16>) = (
        left.encode_utf16().collect(),
        right.encode_utf16().collect(),
    );
    if left == right {
        return Some(1.0);
    }
    let (longer, shorter) = match left.len() > right.len() {
        true => (&left, &right),
        false => (&right, &left),
    };
    let (matched, flags) = matching(longer, shorter);
    let m = matched.len() as f64;
    if matched.is_empty() {
        return Some(0.0);
    }
    let in_longer = longer
        .iter()
        .zip(&flags)
        .filter(|(_, flag)| **flag)
        .map(|(unit, _)| *unit);
    let transpositions = matched
        .iter()
        .zip(in_longer)
        .filter(|(a, b)| **a != *b)
        .count() as f64;
    let jaro =
        (m / left.len() as f64 + m / right.len() as f64 + (m - transpositions / 2.0) / m) / 3.0;
    let prefix = left
        .iter()
        .zip(&right)
        .take_while(|(a, b)| a == b)
        .count()
        .min(MOST_PREFIX) as f64;
    match jaro < LOWEST_BOOSTED && prefix > 0.0 {
        true => None,
        false => Some(jaro + PREFIX_WEIGHT * prefix * (1.0 - jaro)),
    }
}

/// The Databricks query scoring `pairs` in order.
fn scored(pairs: &[(String, String)]) -> String {
    let rows: Vec<String> = pairs
        .iter()
        .enumerate()
        .map(|(ordinal, (a, b))| {
            format!("({ordinal}, CAST('{a}' AS STRING), CAST('{b}' AS STRING))")
        })
        .collect();
    format!(
        "WITH input AS (SELECT * FROM VALUES {} AS input(ordinal, a, b)) \
         SELECT jaro_winkler_similarity(a, b) AS r FROM input ORDER BY ordinal",
        rows.join(", ")
    )
}

#[test]
fn given_generated_text_pairs_when_converting_jaro_winkler_similarity_then_duckdb_scores_each_as_the_reference()
 {
    let mut generator = Pairs(0x9E37_79B9_7F4A_7C15);
    let pairs: Vec<(String, String, f64)> = (0..PAIRS)
        .map(|_| (generator.text(), generator.text()))
        .filter_map(|(a, b)| reference(&a, &b).map(|score| (a, b, score)))
        .collect();
    assert!(pairs.len() > PAIRS / 2, "most pairs score without raising");
    for chunk in pairs.chunks(PAIRS_PER_STATEMENT) {
        let texts: Vec<(String, String)> = chunk
            .iter()
            .map(|(a, b, _)| (a.clone(), b.clone()))
            .collect();
        let expected: Vec<String> = chunk
            .iter()
            .map(|(_, _, score)| format!("Double({score:?})"))
            .collect();
        assert_eq!(databricks_column(&scored(&texts)), Ok(expected.join(", ")));
    }
}

#[test]
fn given_a_jaro_score_below_two_thirds_with_a_common_prefix_when_running_then_duckdb_raises() {
    assert_eq!(
        reference("abcde", "aexyzw"),
        None,
        "the pair scores below 2/3 with a prefix"
    );
    let error = databricks_column(&scored(&[("abcde".to_owned(), "aexyzw".to_owned())])).err();
    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("below 2/3")),
        "{error:?}"
    );
}
