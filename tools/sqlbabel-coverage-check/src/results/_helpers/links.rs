//! Which catalogue forms a recorded statement exercises, from the constructs it uses.

use std::collections::{BTreeMap, BTreeSet};

use crate::formats::main::content_sha256::content_sha256;
use crate::formats::models::{FormStatus, SyntaxCoverage};
use crate::results::_helpers::arity::{Arity, fits_arity, grammar_arity};
use crate::results::_helpers::files::shell_forms;
use crate::results::constants::{
    CALL, CALL_BARE, CALL_KEY_VALUE, CALL_NAMED, CALL_OPTIONALLY_NAMED, CALL_ORDERED, CALL_OVER,
    CALL_PREFIXES, CALL_SIMILAR, CALL_WITHIN_GROUP, CAST_PREFIX, FUNCTION_PREFIX, FUNCTIONS_FAMILY,
    NULL_FAMILY, STATEMENT_REFUSAL, SUBFAMILY_PARTS, WINDOW_SUBFAMILIES,
};
use crate::results::models::{
    LinksFile, RecordedCall, RecordedStatement, RefusedStatement, ResultsFiles, StatementOutcome,
    WithinLink,
};
use crate::results::types::ChargedForms;

/// A function form a call links to, and the call-shape key prefix its syntax needs.
pub(crate) type FunctionForm = (String, &'static str);

/// Function forms by the upper-case name their grammar calls, and the SHA-256 of that index.
pub(crate) struct FunctionIndex {
    pub(crate) forms: BTreeMap<String, Vec<FunctionForm>>,
    /// The type families a form's first argument takes, for the forms `argument-types.toml` lists.
    pub(crate) first: BTreeMap<String, BTreeSet<String>>,
    /// The argument counts each function form's grammar lines take, from its reading where one parses.
    pub(crate) arity: BTreeMap<String, Vec<Arity>>,
    pub(crate) sha256: String,
}

/// The forms a statement links to, and those its refusal names.
pub(crate) struct StatementLinks {
    /// Every form it links, shells included.
    pub(crate) forms: BTreeSet<String>,
    /// The forms it credits when it matches: every linked form but shells.
    pub(crate) credited: BTreeSet<String>,
    /// The forms a statement that differs counts against: as `credited`, or every linked form when it links only shells.
    pub(crate) carried: BTreeSet<String>,
    /// The forms of its refused constructs, with its shells when it links nothing else; when they name no form, those of the statement the refusal stopped at; only these when that is a setup statement, which leaves the statements under test unproven; else every linked form when it refuses the whole, and `carried` when its refused constructs name no form.
    pub(crate) refused_forms: BTreeSet<String>,
    /// Whether a refusal of it is the whole statement's: it names the whole, or no key names a form, and neither the statement it stopped at nor a setup statement takes it.
    pub(crate) whole_refusal: bool,
    /// The function forms its calls name, which alone a recording of an environment fault counts against.
    pub(crate) called: BTreeSet<String>,
    /// Constructs that neither link nor name no form.
    pub(crate) unaccounted: Vec<String>,
}

/// The name a grammar calls and the call shape it needs, such as `SUM` over a window.
fn call_shape(grammar: &str) -> Option<(String, &'static str)> {
    let grammar = grammar.trim();
    let end = grammar
        .find(|character: char| {
            !(character.is_ascii_alphanumeric() || matches!(character, '_' | '$' | '.'))
        })
        .unwrap_or(grammar.len());
    let (name, rest) = grammar.split_at(end);
    let starts = name
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_');
    if !starts {
        return None;
    }
    let rest = rest.trim_start();
    if rest.is_empty() {
        return Some((name.to_ascii_uppercase(), CALL_BARE));
    }
    if !rest.starts_with('(') {
        return None;
    }
    let upper = grammar.to_ascii_uppercase();
    if keyword_arguments(&upper[grammar.len() - rest.len()..]) {
        return None;
    }
    let required = required_words(&upper[grammar.len() - rest.len()..]);
    let shape =
        if upper.contains(" OVER ") || upper.contains(" OVER(") || upper.contains("PARTITION BY") {
            CALL_OVER
        } else if required.contains("WITHIN GROUP") {
            CALL_WITHIN_GROUP
        } else if required.contains("=>") {
            CALL_NAMED
        } else if upper.contains("=>") {
            CALL_OPTIONALLY_NAMED
        } else if required.contains("ORDER BY") {
            CALL_ORDERED
        } else if required.contains(" SIMILAR ") {
            CALL_SIMILAR
        } else if upper.contains(" VALUE ") {
            CALL_KEY_VALUE
        } else {
            CALL
        };
    Some((name.to_ascii_uppercase(), shape))
}

/// `grammar` without what its `[ ]` groups hold, which a call may leave out: the words every call of the form writes.
fn required_words(grammar: &str) -> String {
    let mut depth: usize = 0;
    let mut kept = String::new();
    for character in grammar.chars() {
        match character {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => kept.push(character),
            _ => {}
        }
    }
    kept.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('(', "( ")
        .replace(')', " )")
}

/// Whether the form id names a window function's subfamily, as `pg.functions.window.rank`.
fn window_function(id: &str) -> bool {
    id.split('.')
        .nth(2)
        .is_some_and(|subfamily| WINDOW_SUBFAMILIES.contains(&subfamily))
        && id.split('.').count() > SUBFAMILY_PARTS
}

/// Whether the parenthesised arguments that `call` starts with are joined by FROM or IN.
fn keyword_arguments(call: &str) -> bool {
    let mut depth: usize = 0;
    let mut end = call.len();
    for (position, character) in call.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => continue,
        }
        if depth == 0 {
            end = position;
            break;
        }
    }
    let arguments = &call[..end];
    arguments.contains(" FROM ") || arguments.contains(" IN ")
}

/// Every catalogued function form under the name its grammar calls, its reading's where one parses, with the first-argument families `first` lists.
pub(crate) fn function_index(
    coverage: &SyntaxCoverage,
    first: &BTreeMap<String, BTreeSet<String>>,
) -> FunctionIndex {
    let readings: BTreeMap<&str, &str> = coverage
        .readings
        .iter()
        .filter_map(|reading| Some((reading.form.as_str(), reading.grammar.first()?.as_str())))
        .collect();
    let mut forms: BTreeMap<String, Vec<FunctionForm>> = BTreeMap::new();
    let mut arity: BTreeMap<String, Vec<Arity>> = BTreeMap::new();
    for form in coverage
        .catalogue
        .get(FUNCTIONS_FAMILY)
        .into_iter()
        .flatten()
    {
        if form.status == FormStatus::AbsentFromSource {
            continue;
        }
        let read = readings
            .get(form.id.as_str())
            .and_then(|grammar| call_shape(grammar));
        let lines: Vec<&str> = match (read.is_some(), readings.get(form.id.as_str())) {
            (true, Some(grammar)) => vec![*grammar],
            _ => form.grammar.iter().map(String::as_str).collect(),
        };
        let Some((name, shape)) = read.or_else(|| call_shape(form.grammar.first()?)) else {
            continue;
        };
        let shape = match window_function(&form.id) {
            true => CALL_OVER,
            false => shape,
        };
        forms
            .entry(name.clone())
            .or_default()
            .push((form.id.clone(), shape));
        let arities: Vec<Arity> = lines
            .into_iter()
            .filter(|line| call_shape(line).is_some_and(|(called, _)| called == name))
            .map(grammar_arity)
            .collect();
        if !arities.is_empty() {
            arity.insert(form.id.clone(), arities);
        }
    }
    let mut text: String = String::new();
    for (name, ids) in &forms {
        let ids: Vec<String> = ids
            .iter()
            .map(|(id, shape)| format!("{id}+{shape}"))
            .collect();
        text.push_str(&format!("{name} {}\n", ids.join(",")));
    }
    for (id, families) in first {
        let families: Vec<&str> = families.iter().map(String::as_str).collect();
        text.push_str(&format!("first {id} {}\n", families.join(",")));
    }
    for (id, arities) in &arity {
        let arities: Vec<String> = arities
            .iter()
            .map(|(fewest, most)| match most {
                Some(most) => format!("{fewest}-{most}"),
                None => format!("{fewest}-"),
            })
            .collect();
        text.push_str(&format!("arity {id} {}\n", arities.join(",")));
    }
    FunctionIndex {
        sha256: content_sha256(text.as_bytes()),
        forms,
        first: first.clone(),
        arity,
    }
}

/// Whether `calls` fit form `id` under each of the function `names` a link joins.
fn fits_every_name(
    id: &str,
    names: &[&str],
    calls: &[RecordedCall],
    functions: &FunctionIndex,
) -> bool {
    names
        .iter()
        .all(|name| calls_fit((id, name), calls, functions))
}

/// Whether the statement's `calls` of `name` fit form `id` by their first argument: some call's first argument is a family the form takes, or the form lists none, or the statement records no call of `name`.
fn calls_fit((id, name): (&str, &str), calls: &[RecordedCall], functions: &FunctionIndex) -> bool {
    let Some(families) = functions.first.get(id) else {
        return true;
    };
    let mut typed = false;
    let mut fits = false;
    for call in calls.iter().filter(|call| call.name == name) {
        typed = true;
        fits |= call
            .arguments
            .first()
            .is_some_and(|family| families.contains(family));
    }
    !typed || fits
}

/// Whether one recorded `call` fits form `id`: its first argument is a family the form takes, when the form lists any, and, for a call a parser walk recorded, its argument count one the form's grammar takes, when the grammar reads.
fn call_fits(id: &str, call: &RecordedCall, functions: &FunctionIndex) -> bool {
    let typed = functions.first.get(id).is_none_or(|families| {
        call.arguments
            .first()
            .is_some_and(|family| families.contains(family))
    });
    typed && (!call.parsed || count_fits(id, call, functions))
}

/// Whether `call`'s argument count is one form `id`'s grammar takes, or the grammar does not read.
fn count_fits(id: &str, call: &RecordedCall, functions: &FunctionIndex) -> bool {
    functions
        .arity
        .get(id)
        .is_none_or(|arities| fits_arity(arities, call.arguments.len()))
}

/// The forms the function `name` links to in a statement using `used` and making `calls`, by call shape and `[[within]]` clause; then, when the statement records calls of `name`, only those its calls fit: its parsed calls when a parser walk recorded any, which hold every call as written, else its rules' shapes. A parsed call two forms fit is ambiguous: it credits neither, and is returned as `NAME/<count>`; so is a parsed call no linked form fits, which credits none. A rule's shape credits every form it fits.
fn name_forms(
    name: &str,
    (used, calls, columns): (&BTreeSet<&str>, &[RecordedCall], &[Vec<String>]),
    functions: &FunctionIndex,
    links: &LinksFile,
) -> (BTreeSet<String>, Vec<String>, Vec<String>) {
    let candidates: Vec<&String> = functions
        .forms
        .get(name)
        .into_iter()
        .flatten()
        .filter(|(id, shape)| {
            let fits = |shape: &str| used.contains(format!("{shape}{name}").as_str());
            let shaped = match *shape == CALL_OPTIONALLY_NAMED {
                true => fits(CALL) || fits(CALL_NAMED),
                false => fits(shape),
            };
            shaped && within_met(id, used, links)
        })
        .map(|(id, _)| id)
        .collect();
    let shaped = typed_forms(candidates, columns, links);
    let named: Vec<&RecordedCall> = calls.iter().filter(|call| call.name == name).collect();
    let parsed = named.iter().any(|call| call.parsed);
    let recorded: Vec<&RecordedCall> = named
        .into_iter()
        .filter(|call| call.parsed || !parsed)
        .collect();
    if recorded.is_empty() {
        return (
            shaped.into_iter().cloned().collect(),
            Vec::new(),
            Vec::new(),
        );
    }
    let mut forms: BTreeSet<String> = BTreeSet::new();
    let mut ambiguous: Vec<String> = Vec::new();
    let mut unfitted: Vec<String> = Vec::new();
    for call in recorded {
        let fitting: Vec<&&String> = shaped
            .iter()
            .filter(|id| call_fits(id, call, functions))
            .collect();
        match (call.parsed, fitting.as_slice()) {
            (true, [_, _, ..]) => ambiguous.push(format!("{name}/{}", call.arguments.len())),
            (true, []) if !shaped.is_empty() => {
                unfitted.push(format!("{name}/{}", call.arguments.len()));
            }
            _ => forms.extend(fitting.into_iter().map(|id| (**id).clone())),
        }
    }
    (forms, ambiguous, unfitted)
}

/// Whether `calls` hold parsed calls of a name linking form `id` and none of their argument counts fits it, by `count_fits`.
pub(crate) fn misfits(id: &str, calls: &[RecordedCall], functions: &FunctionIndex) -> bool {
    let mut linked = calls
        .iter()
        .filter(|call| call.parsed && names_form(&call.name, id, functions))
        .peekable();
    linked.peek().is_some() && linked.all(|call| !count_fits(id, call, functions))
}

/// Whether the function `name` links to form `id` by name.
fn names_form(name: &str, id: &str, functions: &FunctionIndex) -> bool {
    let forms = functions.forms.get(name).map_or(&[][..], Vec::as_slice);
    forms.iter().any(|(form, _)| form == id)
}

/// The parsed calls of `statement` that two of their name's forms both fit, and those that none of the forms it links by name fits, each as `NAME/<count>`, once.
pub(crate) fn arity_findings(
    statement: &RecordedStatement,
    functions: &FunctionIndex,
    links: &LinksFile,
) -> (BTreeSet<String>, BTreeSet<String>) {
    let used: BTreeSet<&str> = statement.constructs.iter().map(String::as_str).collect();
    let names: BTreeSet<&str> = statement
        .calls
        .iter()
        .map(|call| call.name.as_str())
        .filter(|name| used.contains(format!("{FUNCTION_PREFIX}{name}").as_str()))
        .collect();
    let mut ambiguous: BTreeSet<String> = BTreeSet::new();
    let mut unfitted: BTreeSet<String> = BTreeSet::new();
    for name in names {
        let (_, two, none) = name_forms(
            name,
            (&used, &statement.calls, &statement.column_types),
            functions,
            links,
        );
        ambiguous.extend(two);
        unfitted.extend(none);
    }
    (ambiguous, unfitted)
}

/// The forms of `shaped` a statement over columns of types `columns` links by name: when one column's type meets a `[[within]]` entry's types for one of them, those whose entry's types it meets and those no entry gives types; otherwise all of them, so a statement without column types links as before.
fn typed_forms<'a>(
    shaped: Vec<&'a String>,
    columns: &[Vec<String>],
    links: &LinksFile,
) -> Vec<&'a String> {
    let held: BTreeSet<&str> = columns.iter().flatten().map(String::as_str).collect();
    let met = |form: &str| -> Option<bool> {
        links
            .within
            .iter()
            .find(|within| types_form(within, form))
            .map(|within| holds_type(within, &held))
    };
    if !shaped.iter().any(|form| met(form) == Some(true)) {
        return shaped;
    }
    shaped
        .into_iter()
        .filter(|form| met(form) != Some(false))
        .collect()
}

/// The function index of `coverage` under `first`, or the problems `typed_link_problems` finds in `statements` under `links`.
pub(crate) fn checked_function_index(
    (coverage, first): (&SyntaxCoverage, &BTreeMap<String, BTreeSet<String>>),
    statements: &[RecordedStatement],
    links: &LinksFile,
) -> Result<FunctionIndex, Vec<String>> {
    let functions = function_index(coverage, first);
    let problems = typed_link_problems(statements, &functions, links);
    match problems.is_empty() {
        true => Ok(functions),
        false => Err(problems),
    }
}

/// A problem for each statement calling a function whose referenced columns hold two or more of the types the `[[within]]` entries giving the function's forms column types name, as no one type then says which form its calls reach; and for each statement those entries narrow by one such type that records no call of the function, or a call with an argument of another type than the ones the narrowing entry lists as other argument types, as only the call's own arguments show it reads that type. A NULL argument takes its type from the others.
fn typed_link_problems(
    statements: &[RecordedStatement],
    functions: &FunctionIndex,
    links: &LinksFile,
) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    for statement in statements {
        let held: BTreeSet<&str> = statement
            .column_types
            .iter()
            .flatten()
            .map(String::as_str)
            .collect();
        for name in statement
            .constructs
            .iter()
            .filter_map(|construct| construct.strip_prefix(FUNCTION_PREFIX))
        {
            let Some(forms) = functions.forms.get(name) else {
                continue;
            };
            let keys: BTreeSet<&str> = links
                .within
                .iter()
                .filter(|within| types_any(within, forms))
                .flat_map(|within| within.column_types.iter().map(String::as_str))
                .filter(|key| held.contains(key))
                .collect();
            let reference = &statement.reference;
            let key = match keys.iter().collect::<Vec<&&str>>().as_slice() {
                [] => continue,
                [key] => **key,
                _ => {
                    problems.push(format!(
                        "{reference}: {name} reads columns of the types {}, which [[within]] entries give forms of it; give the case columns of one of them",
                        keys.into_iter().collect::<Vec<&str>>().join(", ")
                    ));
                    continue;
                }
            };
            let calls: Vec<&RecordedCall> = statement
                .calls
                .iter()
                .filter(|call| call.name == name)
                .collect();
            if calls.is_empty() {
                problems.push(format!(
                    "{reference}: {name} is narrowed by its {key} column, but the statement records no call of it to show the call reads that type"
                ));
            }
            let others: BTreeSet<&str> = other_argument_types(links, forms, key);
            for family in calls
                .iter()
                .flat_map(|call| &call.arguments)
                .filter(|family| *family != NULL_FAMILY)
                .filter(|family| key.strip_prefix(CAST_PREFIX) != Some(family.as_str()))
                .filter(|family| !others.contains(family.as_str()))
                .collect::<BTreeSet<&String>>()
            {
                problems.push(format!(
                    "{reference}: {name} is narrowed by its {key} column, but a call of it takes an argument of the type {family}"
                ));
            }
        }
    }
    problems
}

/// The other argument types the `[[within]]` entries narrowing `forms` by the type key `key` list.
fn other_argument_types<'a>(
    links: &'a LinksFile,
    forms: &[FunctionForm],
    key: &str,
) -> BTreeSet<&'a str> {
    links
        .within
        .iter()
        .filter(|within| types_any(within, forms) && holds_type(within, &BTreeSet::from([key])))
        .flat_map(|within| within.other_argument_types.iter().map(String::as_str))
        .collect()
}

/// Whether `within` gives one of `forms` column types.
fn types_any(within: &WithinLink, forms: &[FunctionForm]) -> bool {
    forms.iter().any(|(form, _)| types_form(within, form))
}

/// Whether `within` gives `form` column types.
fn types_form(within: &WithinLink, form: &str) -> bool {
    !within.column_types.is_empty() && within.forms.iter().any(|named| named == form)
}

/// Whether a column of the types in `held` meets one of `within`'s column types.
fn holds_type(within: &WithinLink, held: &BTreeSet<&str>) -> bool {
    within
        .column_types
        .iter()
        .any(|key| held.contains(key.as_str()))
}

/// Whether a statement using `used` holds every construct the `[[within]]` entries naming `form` need.
fn within_met(form: &str, used: &BTreeSet<&str>, links: &LinksFile) -> bool {
    for within in &links.within {
        let names = within.forms.iter().any(|named| named == form);
        if names
            && !within
                .constructs
                .iter()
                .all(|key| used.contains(key.as_str()))
        {
            return false;
        }
    }
    true
}

/// The forms `construct` links to in a statement using `used` and making `calls`, and whether anything accounts for it. With `typed`, a `[[link]]` form must fit the calls of the link's functions too, as function-name links always must.
fn construct_forms(
    (construct, typed): (&str, bool),
    (used, calls, columns): (&BTreeSet<&str>, &[RecordedCall], &[Vec<String>]),
    functions: &FunctionIndex,
    links: &LinksFile,
) -> (BTreeSet<String>, bool) {
    let mut forms: BTreeSet<String> = BTreeSet::new();
    let mut accounted = false;
    if let Some(name) = construct
        .strip_prefix(FUNCTION_PREFIX)
        .filter(|name| functions.forms.contains_key(*name))
    {
        accounted = true;
        forms.extend(name_forms(name, (used, calls, columns), functions, links).0);
    }
    for link in &links.links {
        if !link.constructs.iter().any(|key| key == construct) {
            continue;
        }
        accounted = true;
        if link
            .constructs
            .iter()
            .all(|key| used.contains(key.as_str()))
        {
            let names: Vec<&str> = link
                .constructs
                .iter()
                .filter_map(|key| key.strip_prefix(FUNCTION_PREFIX))
                .collect();
            forms.extend(
                link.forms
                    .iter()
                    .filter(|id| !typed || fits_every_name(id, &names, calls, functions))
                    .cloned(),
            );
        }
    }
    for no_form in &links.no_forms {
        accounted |= no_form.constructs.iter().any(|key| key == construct);
    }
    (forms, accounted)
}

/// The forms `statement` links to, those its refusal names, and its unaccounted constructs. A refused or diverged statement counts only against the forms its recorded calls fit.
pub(crate) fn link_statement(
    statement: &RecordedStatement,
    functions: &FunctionIndex,
    links: &LinksFile,
) -> StatementLinks {
    let used: BTreeSet<&str> = statement.constructs.iter().map(String::as_str).collect();
    let calls = statement.calls.as_slice();
    let columns = statement.column_types.as_slice();
    let typed = matches!(
        statement.outcome,
        StatementOutcome::Refused
            | StatementOutcome::UnrecordedRefused
            | StatementOutcome::DeclaredDivergence
    );
    let mut forms: BTreeSet<String> = BTreeSet::new();
    let mut called: BTreeSet<String> = BTreeSet::new();
    let mut unaccounted: Vec<String> = Vec::new();
    for construct in &statement.constructs {
        if CALL_PREFIXES
            .iter()
            .any(|prefix| construct.starts_with(prefix))
        {
            continue;
        }
        if let Some(name) = construct
            .strip_prefix(FUNCTION_PREFIX)
            .filter(|name| functions.forms.contains_key(*name))
        {
            called.extend(name_forms(name, (&used, calls, columns), functions, links).0);
        }
        let (linked, accounted) = construct_forms(
            (construct, typed),
            (&used, calls, columns),
            functions,
            links,
        );
        forms.extend(linked);
        if !accounted {
            unaccounted.push(construct.clone());
        }
    }
    let whole = statement.refused.is_empty()
        || statement.refused.iter().any(|key| key == STATEMENT_REFUSAL);
    let mut named: BTreeSet<String> = BTreeSet::new();
    for key in &statement.refused {
        let mut met_with_refused = used.clone();
        met_with_refused.extend(statement.fixture_constructs.iter().map(String::as_str));
        met_with_refused.insert(key.as_str());
        named.extend(
            construct_forms(
                (key, typed),
                (&met_with_refused, calls, columns),
                functions,
                links,
            )
            .0,
        );
    }
    let shells = shell_forms(links);
    let credited: BTreeSet<String> = forms
        .iter()
        .filter(|form| !shells.contains(form.as_str()))
        .cloned()
        .collect();
    let carried = match credited.is_empty() {
        true => forms.clone(),
        false => credited.clone(),
    };
    let own: BTreeSet<String> = statement
        .refused_statement
        .as_ref()
        .filter(|_| named.is_empty())
        .map(|stopped| own_forms((stopped, statement), (typed, &shells), functions, links))
        .unwrap_or_default();
    let in_setup = statement
        .refused_statement
        .as_ref()
        .is_some_and(|stopped| stopped.setup);
    let blocked = in_setup && !(named.is_empty() && own.is_empty());
    let whole_refusal = (whole || named.is_empty()) && own.is_empty() && !blocked;
    let refused_forms: BTreeSet<String> = match (whole, named.is_empty()) {
        _ if !own.is_empty() => own,
        _ if blocked => named,
        (true, _) => forms.clone(),
        (false, true) => carried.clone(),
        (false, false) if credited.is_empty() => named.union(&forms).cloned().collect(),
        (false, false) => named,
    };
    StatementLinks {
        forms,
        credited,
        carried,
        refused_forms,
        whole_refusal,
        called,
        unaccounted,
    }
}

/// The forms the own keys of the statement a refusal `stopped` at link to, read with the constructs of the case's setup or of its statements under test, as it is one or the other; shells only when it links nothing else.
fn own_forms(
    (stopped, statement): (&RefusedStatement, &RecordedStatement),
    (typed, shells): (bool, &BTreeSet<&str>),
    functions: &FunctionIndex,
    links: &LinksFile,
) -> BTreeSet<String> {
    let read = match stopped.setup {
        true => &statement.setup_constructs,
        false => &statement.constructs,
    };
    let used: BTreeSet<&str> = read
        .iter()
        .chain(&stopped.keys)
        .map(String::as_str)
        .collect();
    let forms: BTreeSet<String> = stopped
        .keys
        .iter()
        .flat_map(|key| {
            construct_forms(
                (key, typed),
                (&used, &statement.calls, &statement.column_types),
                functions,
                links,
            )
            .0
        })
        .collect();
    let credited: BTreeSet<String> = forms
        .iter()
        .filter(|form| !shells.contains(form.as_str()))
        .cloned()
        .collect();
    match credited.is_empty() {
        true => forms,
        false => credited,
    }
}

/// The forms each statement matching only within ULPs or within an estimate is charged to, as `charged_forms` gives them, and the forms an estimate reaches, as `estimate_forms` gives them.
pub(crate) fn tolerance_forms<'a>(
    statements: &'a [RecordedStatement],
    functions: &FunctionIndex,
    files: &ResultsFiles,
) -> Result<(ChargedForms<'a>, BTreeSet<String>), Vec<String>> {
    let charged = charged_forms(statements, functions, (&files.links, &files.tolerance))?;
    let estimated = estimate_forms(statements, functions, (&files.links, &files.estimates));
    Ok((charged, estimated))
}

/// The forms each statement matching only within ULPs or within an estimate is charged to, by reference: those its `tolerance` constructs reach, which alone it counts for or against. A statement using no tolerance construct is absent and charges every form it links. Fails on a tolerance construct that calls no catalogued function form.
fn charged_forms<'a>(
    statements: &'a [RecordedStatement],
    functions: &FunctionIndex,
    (links, tolerance): (&LinksFile, &BTreeSet<String>),
) -> Result<BTreeMap<&'a str, BTreeSet<String>>, Vec<String>> {
    let problems: Vec<String> = tolerance
        .iter()
        .filter(|construct| {
            construct
                .strip_prefix(FUNCTION_PREFIX)
                .and_then(|name| functions.forms.get(name))
                .is_none_or(Vec::is_empty)
        })
        .map(|construct| {
            format!("tolerance construct {construct} calls no catalogued function form")
        })
        .collect();
    if !problems.is_empty() {
        return Err(problems);
    }
    let charged = statements.iter().filter(|statement| {
        matches!(
            statement.outcome,
            StatementOutcome::MatchingWithinUlps | StatementOutcome::MatchingWithinEstimate
        )
    });
    Ok(reached_forms(charged, functions, (links, tolerance)))
}

/// The forms the `estimates` constructs reach in any recorded statement: each reads as matching only within its estimate.
fn estimate_forms(
    statements: &[RecordedStatement],
    functions: &FunctionIndex,
    (links, estimates): (&LinksFile, &BTreeSet<String>),
) -> BTreeSet<String> {
    reached_forms(statements.iter(), functions, (links, estimates))
        .into_values()
        .flatten()
        .collect()
}

/// The forms `constructs` reach in each of `statements`, by reference; a statement using none is absent.
fn reached_forms<'a>(
    statements: impl Iterator<Item = &'a RecordedStatement>,
    functions: &FunctionIndex,
    (links, constructs): (&LinksFile, &BTreeSet<String>),
) -> BTreeMap<&'a str, BTreeSet<String>> {
    let mut reached: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for statement in statements {
        let used: BTreeSet<&str> = statement.constructs.iter().map(String::as_str).collect();
        let forms: BTreeSet<String> = statement
            .constructs
            .iter()
            .filter(|construct| constructs.contains(*construct))
            .flat_map(|construct| {
                construct_forms(
                    (construct, false),
                    (&used, &statement.calls, &statement.column_types),
                    functions,
                    links,
                )
                .0
            })
            .collect();
        if !forms.is_empty() {
            reached.insert(&statement.reference, forms);
        }
    }
    reached
}
