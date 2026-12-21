use crate::known_differences::constants::KNOWN_DIFFERENCES;
use crate::known_differences::models::KnownDifference;
use crate::policy::main::evidence_policy::evidence_policy;
use crate::policy::models::{BuiltinDefault, DivergenceFailure, Policy};

const ERROR_ENDING: &str = ", never a different value.";

const VALUE_ENDING: &str = ", with no error.";

const MEMBER_ENDING: &str = ", never a value outside the group.";

const ENDINGS: [(DivergenceFailure, &str); 3] = [
    (DivergenceFailure::Loud, ERROR_ENDING),
    (DivergenceFailure::Value, VALUE_ENDING),
    (DivergenceFailure::Member, MEMBER_ENDING),
];

/// The known differences the built-in defaults refuse: every other one is allowed.
const REFUSED_BY_DEFAULT: [&str; 13] = [
    "array_undefined_as_null",
    "variant_timestamp_millis",
    "not_in_constant_set",
    "not_in_nullable",
    "array_agg_any_order",
    "listagg_any_order",
    "float_sum_any_order",
    "cbrt_rounding",
    "hash",
    "hll_estimate",
    "project_udf",
    "source_variant_json",
    "variant_chain_type",
];

const INTERNAL_WORDS: [&str; 10] = [
    "fn:",
    "node:",
    "cast:",
    "join:",
    "clause:",
    "syntax:",
    "loud",
    "assumption",
    "divergen",
    "--",
];

pub(crate) fn repository_policy() -> Policy {
    evidence_policy().clone()
}

pub(crate) fn entries_unlike_policy() -> Vec<String> {
    entries_unlike(KNOWN_DIFFERENCES, &repository_policy())
}

/// Each way `entries` and the divergences of `policy` disagree.
pub(crate) fn entries_unlike(entries: &[KnownDifference], policy: &Policy) -> Vec<String> {
    let described: Vec<(&str, DivergenceFailure)> = entries
        .iter()
        .map(|entry| (entry.name, entry.failure))
        .collect();
    let declared: Vec<(&str, DivergenceFailure)> = policy
        .divergences
        .iter()
        .map(|(name, divergence)| (name.as_str(), divergence.failure))
        .collect();
    let missing = declared
        .iter()
        .filter(|pair| described.iter().filter(|entry| entry == pair).count() != 1)
        .map(|(name, failure)| format!("{name} ({failure:?}) needs exactly one entry"));
    let unknown = described
        .iter()
        .filter(|pair| !declared.contains(pair))
        .map(|(name, failure)| format!("{name} ({failure:?}) is no divergence of the policy"));
    missing.chain(unknown).collect()
}

pub(crate) fn internal_names_in_text() -> Vec<String> {
    internal_names_in_text_of(KNOWN_DIFFERENCES, &repository_policy())
}

/// Each construct key, session name or internal word the texts of `entries` name.
pub(crate) fn internal_names_in_text_of(
    entries: &[KnownDifference],
    policy: &Policy,
) -> Vec<String> {
    let names: Vec<String> = policy
        .session_profiles
        .keys()
        .cloned()
        .chain(entries.iter().map(|entry| entry.name.to_owned()))
        .filter(|name| name.contains(['_', '-']))
        .chain(["`".to_owned()])
        .collect();
    entries
        .iter()
        .flat_map(|entry| {
            [
                entry.title,
                entry.differs,
                entry.fine_when,
                entry.wrong_when,
            ]
            .into_iter()
            .flat_map(|text| {
                let lower = text.to_lowercase();
                INTERNAL_WORDS
                    .iter()
                    .filter(|word| lower.contains(*word))
                    .map(|word| (*word).to_owned())
                    .chain(
                        names
                            .iter()
                            .filter(|name| text.contains(name.as_str()))
                            .cloned(),
                    )
                    .collect::<Vec<_>>()
            })
            .map(|found| format!("{}: {found}", entry.name))
        })
        .collect()
}

pub(crate) fn entries_off_style() -> Vec<String> {
    entries_off_style_of(KNOWN_DIFFERENCES)
}

/// Each text of `entries` too long, or not ending as its failure says.
pub(crate) fn entries_off_style_of(entries: &[KnownDifference]) -> Vec<String> {
    entries
        .iter()
        .flat_map(|entry| {
            let ending = ENDINGS
                .iter()
                .find(|(failure, _)| *failure == entry.failure)
                .map_or("", |(_, ending)| *ending);
            [
                (sentences(entry.differs) > 2).then_some("differs has more than two sentences"),
                (sentences(entry.fine_when) != 1).then_some("fine_when is not one sentence"),
                (sentences(entry.wrong_when) != 1).then_some("wrong_when is not one sentence"),
                (!entry.wrong_when.ends_with(ending))
                    .then_some("wrong_when does not end as its failure says"),
                (entry.failure == DivergenceFailure::Loud
                    && !entry.wrong_when.contains("DuckDB raises an error where "))
                .then_some("wrong_when does not say where DuckDB raises an error"),
            ]
            .into_iter()
            .flatten()
            .map(|problem| format!("{}: {problem}", entry.name))
        })
        .collect()
}

pub(crate) fn notes_off_style() -> Vec<String> {
    notes_off_style_of(KNOWN_DIFFERENCES)
}

/// Each entry of `entries` whose diagnostic would not show its notes as whole, labelled sentences.
pub(crate) fn notes_off_style_of(entries: &[KnownDifference]) -> Vec<String> {
    entries
        .iter()
        .flat_map(|entry| {
            let notes = entry.notes();
            let shown = format!("{}\n{}", entry.summary(), notes.join("\n"));
            let refers_back = [entry.fine_when, entry.wrong_when].iter().any(|text| {
                text.split("such ")
                    .skip(1)
                    .any(|after| !after.starts_with("as "))
            });
            let unlabelled = notes.iter().filter(|note| {
                let sentence = ["fine when: ", "wrong when: "]
                    .iter()
                    .find_map(|label| note.strip_prefix(label))
                    .unwrap_or(note);
                !(sentence.starts_with(char::is_uppercase) && sentence.ends_with('.'))
            });
            [
                (!shown.contains(entry.fine_when)).then_some("fine_when is not shown whole"),
                (!shown.contains(entry.wrong_when)).then_some("wrong_when is not shown whole"),
                (shown.matches(". ").count() + shown.matches(".\n").count()
                    < sentences(entry.differs) - 1)
                    .then_some("part of differs is not shown"),
                (refers_back && notes.len() < 3)
                    .then_some("\"such\" refers to a sentence the diagnostic does not show"),
            ]
            .into_iter()
            .flatten()
            .map(str::to_owned)
            .chain(unlabelled.map(|note| format!("not a whole sentence: {note}")))
            .map(|problem| format!("{}: {problem}", entry.name))
            .collect::<Vec<String>>()
        })
        .collect()
}

fn sentences(text: &str) -> usize {
    text.matches(". ").count() + usize::from(text.ends_with('.'))
}

pub(crate) fn defaults_unlike_the_rule() -> Vec<String> {
    repository_policy()
        .divergences
        .iter()
        .filter(|(name, divergence)| {
            let refused = REFUSED_BY_DEFAULT.contains(&name.as_str());
            (divergence.default == BuiltinDefault::Refuse) != refused
        })
        .map(|(name, divergence)| format!("{name} defaults to {:?}", divergence.default))
        .collect()
}
