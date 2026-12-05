//! Format checks of single records; joins across files belong to the checker.

use std::collections::{BTreeMap, BTreeSet};

use crate::formats::_helpers::dialect::{current_dialect, known_family};
use crate::formats::_helpers::hashes::{
    is_git_tree, is_sha256, session_sha256, setup_sha256, sha256_hex,
};
use crate::formats::_helpers::ids::{
    is_case_id, is_form_id, is_rfc3339_utc, is_segment, is_source_id, is_utc,
};
use crate::formats::constants::{
    DCM_LINE, DCM_POSITION, DEFINITION_SEPARATOR, GRAMMAR_JOIN, HTTPS, INTERACTION_MEMBERS,
    PROSE_HASH_PREFIX, QUERY_ID_GROUPS, RECEIPT_FORBIDDEN_TEXT, RECEIPT_FORMAT_ENGINE,
    RECEIPT_FORMAT_PUBLIC, REDACTED_LOCATION,
};
use crate::formats::main::obligation_form::obligation_form;
use crate::formats::models::{
    AccountSetting, AdoptedReason, Alias, CaptureMethod, Case, Definition, Diagnostic, Exclusion,
    Expect, Form, FormKind, FormStatus, Index, NoEffect, Obligation, ObligationKind, Phase,
    Reading, Receipt, ReceiptEvidence, Review, Source, SourceStatus, Unobservable,
    UnobservableCase, UnobservableCause, UnobservableProbe,
};

fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// Whether `text` holds an account, host, URL or address; `/2` lets operator `@`s such as `@>` pass.
fn identifying(text: &str, engine: bool) -> bool {
    let lower: String = text.to_ascii_lowercase();
    RECEIPT_FORBIDDEN_TEXT
        .iter()
        .any(|forbidden| match (engine, *forbidden) {
            (true, "@") => address_at(&lower),
            _ => lower.contains(forbidden),
        })
}

/// Whether `text` holds a query id: hex groups of `QUERY_ID_GROUPS`' lengths joined by hyphens.
fn holds_query_id(text: &str) -> bool {
    for token in text.split(|character: char| !character.is_ascii_hexdigit() && character != '-') {
        let groups: Vec<usize> = token.split('-').map(str::len).collect();
        if groups
            .windows(QUERY_ID_GROUPS.len())
            .any(|five| five == QUERY_ID_GROUPS)
        {
            return true;
        }
    }
    false
}

/// Whether an `@` in `text` has a word character on both sides.
fn address_at(text: &str) -> bool {
    let word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    text.as_bytes()
        .windows(3)
        .any(|three| three[1] == b'@' && word(&three[0]) && word(&three[2]))
}

/// The version fields a receipt of its format must carry, and those it must not.
fn version_problems(receipt: &Receipt) -> Vec<String> {
    let id: &str = &receipt.case_id;
    let engine: [Option<&String>; 6] = [
        receipt.engine.as_ref(),
        receipt.engine_version.as_ref(),
        receipt.engine_image_sha256.as_ref(),
        receipt.engine_code.as_ref(),
        receipt.parser_check.as_ref(),
        receipt.parse_only_sqlstate.as_ref(),
    ];
    let valid: bool = match receipt.is_engine() {
        false => {
            receipt
                .warehouse_version
                .as_deref()
                .is_some_and(|v| !blank(v))
                && engine.iter().all(Option::is_none)
        }
        true => {
            receipt.warehouse_version.is_none()
                && engine[..3]
                    .iter()
                    .all(|field| field.is_some_and(|v| !blank(v)))
                && receipt.parser_check.as_deref().is_some_and(|check| {
                    ["do_block", "sql_function", "whole_text"].contains(&check)
                })
        }
    };
    match valid {
        true => Vec::new(),
        false => vec![format!(
            "receipt {id}: format /1 carries warehouse_version alone; /2 carries engine, \
             engine_version, engine_image_sha256 and parser_check (do_block, sql_function or whole_text) instead"
        )],
    }
}

/// The family of a form id, whatever file it appears in.
fn form_family(id: &str) -> &str {
    id.split('.').nth(1).unwrap_or_default()
}

pub(crate) fn check_source(source: &Source) -> Vec<String> {
    let id: &str = &source.id;
    let mut problems: Vec<String> = Vec::new();
    if !is_source_id(id) {
        problems.push(format!("source {id}: not doc.<page-slug>"));
    }
    if !source.url.starts_with(HTTPS) || blank(&source.title) {
        problems.push(format!("source {id}: needs an https url and a title"));
    }
    if !is_utc(&source.retrieved_utc) {
        problems.push(format!(
            "source {id}: retrieved_utc is not YYYY-MM-DDTHH:MM:SSZ"
        ));
    }
    if !is_sha256(&source.page_sha256) || !is_sha256(&source.syntax_sha256) {
        problems.push(format!("source {id}: a hash is not a lower-case SHA-256"));
    }
    let family_valid: bool = match source.status {
        SourceStatus::OutOfScope => source.family.is_empty(),
        SourceStatus::Forms | SourceStatus::Restated | SourceStatus::NoSyntaxBlock => {
            known_family(&source.family)
        }
    };
    if !family_valid {
        problems.push(format!(
            "source {id}: an out-of-scope page has no family, every other page a known one"
        ));
    }
    if source.decisions.iter().any(|decision| blank(decision)) {
        problems.push(format!("source {id}: blank decision"));
    }
    problems
}

pub(crate) fn check_index(index: &Index) -> Vec<String> {
    match blank(&index.name) || !is_sha256(&index.sha256) {
        true => vec![format!("index {}: needs a name and a SHA-256", index.name)],
        false => Vec::new(),
    }
}

pub(crate) fn check_alias(alias: &Alias) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    let distinct: BTreeSet<&String> = alias.to.iter().collect();
    if !is_form_id(&alias.from, form_family(&alias.from))
        || alias.to.is_empty()
        || distinct.len() != alias.to.len()
        || alias
            .to
            .iter()
            .any(|to| to == &alias.from || !is_form_id(to, form_family(to)))
    {
        problems.push(format!(
            "alias {}: needs distinct form ids to rename or split into, none of them itself",
            alias.from
        ));
    }
    if blank(&alias.reason) {
        problems.push(format!("alias {}: no reason", alias.from));
    }
    problems
}

pub(crate) fn check_definition(definition: &Definition, sources: &BTreeSet<&str>) -> Vec<String> {
    let id: &str = &definition.id;
    let mut problems: Vec<String> = Vec::new();
    if id
        != format!(
            "{}{DEFINITION_SEPARATOR}{}",
            definition.source, definition.name
        )
        || blank(&definition.name)
        || blank(&definition.grammar)
    {
        problems.push(format!(
            "definition {id}: not <source>::<name> with a grammar"
        ));
    }
    if !sources.contains(definition.source.as_str()) {
        problems.push(format!(
            "definition {id}: unknown source {}",
            definition.source
        ));
    }
    problems
}

/// A form's fields; `sources` are the pinned source ids, `definitions` the file's.
pub(crate) fn check_form(
    form: &Form,
    family: &str,
    sources: &BTreeSet<&str>,
    definitions: &BTreeSet<(&str, &str)>,
) -> Vec<String> {
    let id: &str = &form.id;
    let mut problems: Vec<String> = Vec::new();
    if !is_form_id(id, family) || form.family != family {
        problems.push(format!(
            "form {id}: not sf.{family}.<page-slug>[.<variant>] of family {family}"
        ));
    }
    if !sources.contains(form.source.as_str()) {
        problems.push(format!("form {id}: unknown source {}", form.source));
    }
    if !form.also_sources.is_sorted_by(|left, right| left < right)
        || form.also_sources.contains(&form.source)
    {
        problems.push(format!(
            "form {id}: also_sources must be sorted, distinct and without its own source"
        ));
    }
    for also in &form.also_sources {
        if !sources.contains(also.as_str()) {
            problems.push(format!("form {id}: unknown also_source {also}"));
        }
    }
    if blank(&form.anchor) {
        problems.push(format!("form {id}: no anchor"));
    }
    let prose: bool = form.kind == FormKind::Prose;
    let hash_valid: bool = match prose {
        true => {
            form.grammar.is_empty()
                && form
                    .grammar_sha256
                    .strip_prefix(PROSE_HASH_PREFIX)
                    .is_some_and(|heading| !blank(heading))
        }
        false => {
            !form.grammar.is_empty()
                && !form.grammar.iter().any(|production| blank(production))
                && form.grammar_sha256 == sha256_hex(form.grammar.join(GRAMMAR_JOIN).as_bytes())
        }
    };
    if !hash_valid {
        problems.push(format!(
            "form {id}: grammar_sha256 does not match its grammar, or a prose form has a grammar"
        ));
    }
    for name in &form.uses {
        if !definitions.contains(&(form.source.as_str(), name.as_str())) {
            problems.push(format!(
                "form {id}: uses {name}, which its page does not define"
            ));
        }
    }
    problems
}

pub(crate) fn check_obligation(obligation: &Obligation, family: &str) -> Vec<String> {
    let id: &str = &obligation.id;
    let mut problems: Vec<String> = Vec::new();
    if obligation_form(id, family).is_none() {
        problems.push(format!("obligation {id}: not sf.{family}.<form>.o<NNN>"));
    }
    let depths: bool = !obligation.depths.is_empty();
    let pair: bool = !obligation.pair.is_empty();
    let shaped: bool = match obligation.kind {
        ObligationKind::NestingDepth => depths && !pair,
        ObligationKind::Interaction => {
            obligation.pair.len() == INTERACTION_MEMBERS
                && obligation.pair[0] != obligation.pair[1]
                && !depths
        }
        ObligationKind::InteractionAllOptions | ObligationKind::Extreme => {
            !depths && !pair && obligation.target.is_none()
        }
        _ => !depths && !pair,
    };
    if !shaped {
        problems.push(format!(
            "obligation {id}: nesting_depth needs depths, interaction needs a pair of two, \
             no other kind takes either, and interaction_all_options takes no target, nor does extreme"
        ));
    }
    let targeted: bool = matches!(
        obligation.kind,
        ObligationKind::Alternative
            | ObligationKind::OptionPresent
            | ObligationKind::OptionAbsent
            | ObligationKind::RequiredOperandMissing
            | ObligationKind::OperandTypeClass
            | ObligationKind::BoundaryBelow
            | ObligationKind::BoundaryAt
            | ObligationKind::BoundaryAbove
    );
    if obligation.kind == ObligationKind::Interaction
        && obligation.anchor.as_deref().is_none_or(blank)
    {
        problems.push(format!(
            "obligation {id}: interaction needs the anchor of the usage note constraining it"
        ));
    }
    if obligation.kind == ObligationKind::Extreme
        && (!obligation.required || obligation.note.as_deref().is_none_or(blank))
    {
        problems.push(format!(
            "obligation {id}: extreme is required and needs a note"
        ));
    }
    if targeted && obligation.target.as_deref().is_none_or(blank) {
        problems.push(format!(
            "obligation {id}: {:?} needs a target",
            obligation.kind
        ));
    }
    problems
}

pub(crate) fn check_case(case: &Case, family: &str) -> Vec<String> {
    let id: &str = &case.case_id;
    let mut problems: Vec<String> = statement_problems(case, "case");
    if case.obligations.is_empty()
        || case
            .obligations
            .iter()
            .any(|obligation| obligation_form(obligation, family).is_none())
    {
        problems.push(format!(
            "case {id}: needs obligation ids of family {family}"
        ));
    }
    if case.stage.is_some() && case.expect != Some(Expect::Accept) {
        problems.push(format!(
            "case {id}: a stage is only for a case expected to be accepted"
        ));
    }
    if case.reason.is_some() || case.suppressed.is_some() || case.restriction.is_some() {
        problems.push(format!(
            "case {id}: an adoption reason belongs to an adopted row only"
        ));
    }
    problems
}

/// An adopted row: a reject case with no stage that cites no obligation.
pub(crate) fn check_adopted(case: &Case) -> Vec<String> {
    let id: &str = &case.case_id;
    let mut problems: Vec<String> = statement_problems(case, "adopted");
    if !case.obligations.is_empty() {
        problems.push(format!("adopted {id}: cites an obligation"));
    }
    if case.expect != Some(Expect::Reject) || case.stage.is_some() {
        problems.push(format!("adopted {id}: expects reject, with no stage"));
    }
    match (case.reason, &case.suppressed) {
        (None, _) => problems.push(format!(
            "adopted {id}: needs a reason: former_orphan, suppressed_option, not_documented or documented_restriction"
        )),
        (Some(reason), suppressed)
            if (reason == AdoptedReason::SuppressedOption) != suppressed.is_some() =>
        {
            problems.push(format!(
                "adopted {id}: names a limits.toml suppress entry exactly when its reason is suppressed_option"
            ))
        }
        _ => {}
    }
    match (
        case.reason == Some(AdoptedReason::DocumentedRestriction),
        &case.restriction,
    ) {
        (true, Some(restriction)) if restriction.citation.trim().is_empty() => {
            problems.push(format!(
                "adopted {id}: a documented restriction cites the documentation that rules it out"
            ))
        }
        (true, None) | (false, Some(_)) => problems.push(format!(
            "adopted {id}: names a restriction exactly when its reason is documented_restriction"
        )),
        _ => {}
    }
    problems
}

/// The id's shape, the capture the root's receipt format takes, and the statement's hashes.
fn statement_problems(case: &Case, label: &str) -> Vec<String> {
    let id: &str = &case.case_id;
    let mut problems: Vec<String> = Vec::new();
    if !is_case_id(id) {
        problems.push(format!(
            "{label} {id}: id is empty, too long or holds whitespace"
        ));
    }
    if case.capture.is_engine() != (current_dialect().receipt_format == RECEIPT_FORMAT_ENGINE) {
        problems.push(format!(
            "{label} {id}: receipt format /2 roots take exactly the engine captures \
             execute_in_rolled_back_transaction and execute_autocommit_in_throwaway_database"
        ));
    }
    if case.sql_sha256 != sha256_hex(case.sql.as_bytes())
        || case.setup_sha256 != setup_sha256(&case.setup)
        || case.session_sha256 != session_sha256(&case.session)
    {
        problems.push(format!(
            "{label} {id}: a hash does not match its SQL, setup or session"
        ));
    }
    problems
}

/// A held dry run's receipt names why it was held and records an acceptance; no other receipt names a hold.
fn held_problem(receipt: &Receipt) -> Option<String> {
    let held: bool = receipt.evidence == Some(ReceiptEvidence::DryRunHeld);
    let reason: bool = receipt
        .held_reason
        .as_deref()
        .is_some_and(|text| !blank(text));
    (held != reason || receipt.held_reason.is_some() && !held || held && receipt.phase != Phase::Accepted)
        .then(|| {
            format!(
                "receipt {}: evidence dry_run_held goes with an accepted phase and a held_reason, and only it names one",
                receipt.case_id
            )
        })
}

/// Identity problems: `/3` names no run and binds `capture_sha256`; `/1` and `/2` bind their run.
fn identity_problems(receipt: &Receipt, public: bool) -> Vec<String> {
    let id: &str = &receipt.case_id;
    let private: [bool; 5] = [
        receipt.run_id.is_some(),
        receipt.query_id.is_some(),
        receipt.dcm_project.is_some(),
        receipt.run_audit_sha256.is_some(),
        receipt.packet_sha256.is_some(),
    ];
    let valid: bool = match public {
        true => receipt.capture_sha256.is_some() && !private.contains(&true),
        false => {
            receipt.capture_sha256.is_none()
                && receipt.run_id.is_some()
                && receipt.run_audit_sha256.is_some()
                && receipt.packet_sha256.is_some()
        }
    };
    match valid {
        true => Vec::new(),
        false => vec![format!(
            "receipt {id}: format /3 carries capture_sha256 and no run_id, query_id, dcm_project, \
             run_audit_sha256 or packet_sha256; /1 and /2 carry run_id, run_audit_sha256 and \
             packet_sha256 instead of capture_sha256"
        )],
    }
}

pub(crate) fn check_receipt(receipt: &Receipt) -> Vec<String> {
    let id: &str = &receipt.case_id;
    let mut problems: Vec<String> = Vec::new();
    let expected_format: &str = &current_dialect().receipt_format;
    let public: bool = receipt.format == RECEIPT_FORMAT_PUBLIC;
    if receipt.format != expected_format && !public {
        problems.push(format!(
            "receipt {id}: format {} is not {expected_format} or {RECEIPT_FORMAT_PUBLIC}",
            receipt.format
        ));
    }
    problems.extend(version_problems(receipt));
    if receipt.capture_method.is_engine() != (expected_format == RECEIPT_FORMAT_ENGINE) {
        problems.push(format!(
            "receipt {id}: engine captures go with format /2 and only with it, or with /3 under an engine dialect"
        ));
    }
    problems.extend(identity_problems(receipt, public));
    if !is_case_id(id) {
        problems.push(format!(
            "receipt {id}: id is empty, too long or holds whitespace"
        ));
    }
    problems.extend(dcm_problems(receipt));
    problems.extend(held_problem(receipt));
    problems.extend(redaction_problem(receipt));
    problems.extend(no_effect_problems(receipt));
    let names_raw_parser: bool = receipt
        .raw_parser
        .as_deref()
        .is_some_and(|name| !blank(name));
    if receipt.raw_parser.is_some()
        && (receipt.phase != Phase::RawParserRefusal || !names_raw_parser || !receipt.is_engine())
        || receipt.phase == Phase::RawParserRefusal && receipt.raw_parser.is_none()
    {
        problems.push(format!(
            "receipt {id}: phase raw_parser_refusal goes with an engine receipt naming its raw_parser, and only with it"
        ));
    }
    let hashes: [Option<&String>; 13] = [
        Some(&receipt.sql_sha256),
        Some(&receipt.setup_sha256),
        Some(&receipt.session_sha256),
        Some(&receipt.raw_record_sha256),
        receipt.run_audit_sha256.as_ref(),
        receipt.packet_sha256.as_ref(),
        receipt.capture_sha256.as_ref(),
        receipt.query_id_sha256.as_ref(),
        receipt.case_hash.as_ref(),
        receipt.input_sha256.as_ref(),
        receipt.supersedes_receipt_sha256.as_ref(),
        receipt.definition_file_sha256.as_ref(),
        receipt.engine_image_sha256.as_ref(),
    ];
    if !hashes.iter().flatten().all(|hash| is_sha256(hash)) {
        problems.push(format!("receipt {id}: a hash is not a lower-case SHA-256"));
    }
    if receipt.session_sha256 != session_sha256(&receipt.session_parameters) {
        problems.push(format!(
            "receipt {id}: session_sha256 does not match its parameters"
        ));
    }
    if !is_rfc3339_utc(&receipt.recorded_at) {
        problems.push(format!("receipt {id}: recorded_at is not RFC 3339 in UTC"));
    }
    if receipt.run_id.as_deref().is_some_and(blank)
        || receipt.warehouse_version.as_deref().is_some_and(blank)
        || blank(&receipt.outcome)
        || blank(&receipt.phase_basis)
    {
        problems.push(format!(
            "receipt {id}: run, version, outcome and phase basis are required"
        ));
    }
    let categorized: bool = match (&receipt.reason_category, &receipt.reason_category_basis) {
        (None, None) => true,
        (Some(_), Some(basis)) => {
            !blank(basis) && receipt.phase != Phase::Accepted && !receipt.phase.refused_at_parse()
        }
        _ => false,
    };
    if !categorized {
        problems.push(format!(
            "receipt {id}: a reason category needs its basis and a phase after parsing"
        ));
    }
    let text: [Option<&String>; 17] = [
        receipt.run_id.as_ref(),
        receipt.query_id.as_ref(),
        receipt.warehouse_version.as_ref(),
        receipt.engine.as_ref(),
        receipt.engine_version.as_ref(),
        receipt.engine_code.as_ref(),
        receipt.parse_only_sqlstate.as_ref(),
        Some(&receipt.outcome),
        Some(&receipt.phase_basis),
        receipt.sqlstate.as_ref(),
        receipt.after_sql.as_ref(),
        receipt.category.as_ref(),
        receipt.reason_category_basis.as_ref(),
        receipt.measure.as_ref(),
        receipt.message.as_ref(),
        receipt.inner_message.as_ref(),
        receipt.dcm_project.as_ref(),
    ];
    let settings: Vec<(&String, &AccountSetting)> =
        receipt.account_state.iter().flatten().collect();
    if receipt
        .account_state
        .as_ref()
        .is_some_and(BTreeMap::is_empty)
        || settings.iter().any(|(name, setting)| {
            blank(name) || setting.value.as_deref().is_some_and(blank) || blank(&setting.basis)
        })
    {
        problems.push(format!(
            "receipt {id}: account_state names at least one parameter, each with a value and basis"
        ));
    }
    let account_text = settings
        .iter()
        .flat_map(|(name, setting)| [Some(*name), setting.value.as_ref(), Some(&setting.basis)])
        .flatten();
    if text
        .iter()
        .flatten()
        .copied()
        .chain(account_text)
        .any(|field| identifying(field, receipt.is_engine()))
    {
        problems.push(format!(
            "receipt {id}: holds an account, host, URL or address"
        ));
    }
    let mut bases = [
        Some(&receipt.phase_basis),
        receipt.reason_category_basis.as_ref(),
    ]
    .into_iter()
    .flatten()
    .chain(settings.iter().map(|(_, setting)| &setting.basis));
    if public && bases.any(|basis| holds_query_id(basis)) {
        problems.push(format!(
            "receipt {id}: format /3 names a query id in a basis; it carries only its SHA-256 as \
             query_id_sha256"
        ));
    }
    problems
}

/// The line and position an inner error's text points at: `line <n> at position <m>`.
fn inner_position(text: &str) -> Option<(u32, u32)> {
    let (_, rest) = text.split_once(DCM_LINE)?;
    let (line, rest) = rest.split_once(DCM_POSITION)?;
    let position: &str = rest
        .split(|character: char| !character.is_ascii_digit())
        .next()?;
    match (line.parse::<u32>(), position.parse::<u32>()) {
        (Ok(line), Ok(position)) => Some((line, position)),
        _ => None,
    }
}

/// A no-effect receipt ran with no setup and records a refusal after parsing or a syntax error.
fn no_effect_problems(receipt: &Receipt) -> Vec<String> {
    let id: &str = &receipt.case_id;
    match receipt.no_effect {
        None => Vec::new(),
        Some(NoEffect::ProbeRole) => [
            (
                !receipt.shows_parse_without_privileges(),
                "is neither a refusal after parsing nor a syntax error",
            ),
            (receipt.setup_sha256 != setup_sha256(&[]), "names a setup"),
            (receipt.capture_method.is_engine(), "is an engine capture"),
        ]
        .into_iter()
        .filter(|(wrong, _)| *wrong)
        .map(|(_, why)| format!("receipt {id}: a receipt run without privileges {why}"))
        .collect(),
    }
}

/// The problem, if any, when `locations_redacted` miscounts the DCM import's placeholders.
fn redaction_problem(receipt: &Receipt) -> Option<String> {
    if receipt.capture_method != CaptureMethod::DcmDefinitionFile {
        return receipt.locations_redacted.map(|_| {
            format!(
                "receipt {}: locations_redacted on a capture other than definition_plan, whose \
                 import alone redacts",
                receipt.case_id
            )
        });
    }
    let written: usize = receipt
        .message
        .as_deref()
        .map_or(0, |message| message.matches(REDACTED_LOCATION).count());
    let recorded: Option<u32> = receipt.locations_redacted;
    match recorded != Some(0) && usize::try_from(recorded.unwrap_or(0)) == Ok(written) {
        true => None,
        false => Some(format!(
            "receipt {}: locations_redacted must count the {REDACTED_LOCATION} placeholders in \
             its message, and is absent when there are none",
            receipt.case_id
        )),
    }
}

/// The rules of a `dcm_definition_file` receipt, and that no other receipt carries its fields.
fn dcm_problems(receipt: &Receipt) -> Vec<String> {
    let id: &str = &receipt.case_id;
    let inner: [bool; 4] = [
        receipt.inner_errno.is_some(),
        receipt.inner_message.is_some(),
        receipt.definition_line.is_some(),
        receipt.definition_position.is_some(),
    ];
    if receipt.capture_method != CaptureMethod::DcmDefinitionFile {
        let dcm: bool = receipt.dcm_project.is_some()
            || receipt.definition_file_sha256.is_some()
            || inner.contains(&true);
        return match dcm {
            true => vec![format!(
                "receipt {id}: DCM fields on a capture other than dcm_definition_file"
            )],
            false => Vec::new(),
        };
    }
    let mut problems: Vec<String> = Vec::new();
    if receipt.format != RECEIPT_FORMAT_PUBLIC && receipt.dcm_project.as_deref().is_none_or(blank) {
        problems.push(format!("receipt {id}: a DCM receipt names its project"));
    }
    if receipt.definition_file_sha256.as_ref() != Some(&receipt.sql_sha256) {
        problems.push(format!(
            "receipt {id}: the definition file's sha256 must equal the case SQL's"
        ));
    }
    let Some(inner_message) = receipt.inner_message.as_deref() else {
        if receipt.phase != Phase::Accepted || inner.contains(&true) {
            problems.push(format!(
                "receipt {id}: a failed PLAN needs its inner message; a changeset has no inner error"
            ));
        }
        return problems;
    };
    let suffix: bool = receipt
        .message
        .as_deref()
        .is_some_and(|message| !blank(inner_message) && message.ends_with(inner_message));
    if receipt.phase == Phase::Accepted || !suffix {
        problems.push(format!(
            "receipt {id}: an inner message belongs to a failed PLAN and ends its whole message"
        ));
    }
    let recorded: Option<(u32, u32)> = receipt.definition_line.zip(receipt.definition_position);
    let both_or_neither: bool =
        receipt.definition_line.is_some() == receipt.definition_position.is_some();
    let stated: bool = match inner_position(inner_message) {
        Some(position) => recorded == Some(position),
        None => {
            recorded.is_none() || recorded == receipt.message.as_deref().and_then(inner_position)
        }
    };
    if !both_or_neither || !stated {
        problems.push(format!(
            "receipt {id}: definition_line and definition_position must be the line and position \
             the inner message states, else those the whole message states, or absent"
        ));
    }
    problems
}

/// The exclusion problem, if any: exactly one target, a reason, and a target the review may name.
fn exclusion_problem(exclusion: &Exclusion, family: &str) -> Option<&'static str> {
    let target_valid: bool = match (&exclusion.form, &exclusion.source) {
        (Some(form), None) => !family.is_empty() && is_form_id(form, family),
        (None, Some(source)) => family.is_empty() && is_source_id(source),
        _ => false,
    };
    match (target_valid, blank(&exclusion.reason)) {
        (true, false) => None,
        (false, _) => Some(
            "an exclusion needs exactly one target: a form id of its family, or a source id in a \
                 page review",
        ),
        (true, true) => Some("an exclusion needs a reason"),
    }
}

pub(crate) fn check_review(review: &Review) -> Vec<String> {
    let id: &str = &review.id;
    let mut problems: Vec<String> = Vec::new();
    if !is_segment(id) {
        problems.push(format!("review {id}: id is not a lower-case name"));
    }
    let hash = |value: &Option<String>| value.as_deref().is_some_and(is_sha256);
    let bound: bool = match review.family.as_str() {
        "" => {
            hash(&review.sources_sha256)
                && review.catalogue_sha256.is_none()
                && review.obligations_sha256.is_none()
        }
        family => {
            known_family(family)
                && review.sources_sha256.is_none()
                && match review.definitions.is_empty() {
                    true => hash(&review.catalogue_sha256) && hash(&review.obligations_sha256),
                    false => {
                        review.catalogue_sha256.is_none() && review.obligations_sha256.is_none()
                    }
                }
        }
    };
    if !bound {
        problems.push(format!(
            "review {id}: a family review binds its catalogue and obligation hashes, or instead \
             each listed form's definition; a page review (empty family) binds only sources_sha256"
        ));
    }
    let tree_valid: bool = match (&review.parser_tree, review.family.as_str()) {
        (Some(tree), _) => is_git_tree(tree),
        (None, family) => family.is_empty(),
    };
    if !tree_valid {
        problems.push(format!(
            "review {id}: parser_tree is not a Git tree id; only a page review may omit it"
        ));
    }
    if let Some(forms) = &review.forms {
        if forms.is_empty() || review.family.is_empty() {
            problems.push(format!(
                "review {id}: forms, when present, lists at least one form of a family review"
            ));
        }
        problems.extend(
            forms
                .iter()
                .filter(|form| !is_form_id(form, &review.family))
                .map(|form| {
                    format!(
                        "review {id}: form {form} is not of family {}",
                        review.family
                    )
                }),
        );
    }
    let listed: Vec<&String> = review.forms.iter().flatten().collect();
    problems.extend(
        review
            .fingerprints
            .iter()
            .filter(|(form, fingerprint)| !listed.contains(form) || !is_sha256(fingerprint))
            .map(|(form, _)| {
                format!("review {id}: fingerprint of {form} is not a SHA-256 of a form it lists")
            }),
    );
    if !review.fingerprints.is_empty()
        && listed
            .iter()
            .any(|form| !review.fingerprints.contains_key(*form))
    {
        problems.push(format!(
            "review {id}: fingerprints, when present, give one for every form it lists"
        ));
    }
    problems.extend(
        review
            .definitions
            .iter()
            .filter(|(form, definition)| !listed.contains(form) || !is_sha256(definition))
            .map(|(form, _)| {
                format!("review {id}: definition of {form} is not a SHA-256 of a form it lists")
            }),
    );
    if !review.definitions.is_empty()
        && (listed.iter().any(|form| {
            !review.definitions.contains_key(*form) || !review.fingerprints.contains_key(*form)
        }) || !review.exclusions.is_empty())
    {
        problems.push(format!(
            "review {id}: definitions, when present, give one and a fingerprint for every form it \
             lists, and the review excludes nothing"
        ));
    }
    let excluded: BTreeSet<&str> = review
        .exclusions
        .iter()
        .filter_map(|exclusion| exclusion.form.as_deref())
        .collect();
    if !review.family.is_empty()
        && !review.exclusions.is_empty()
        && review.forms.as_ref().is_none_or(|forms| {
            forms.iter().map(String::as_str).collect::<BTreeSet<&str>>() != excluded
        })
    {
        problems.push(format!(
            "review {id}: a family review that excludes forms lists exactly those forms, so it \
             approves no other"
        ));
    }
    if !is_utc(&review.reviewed_utc) {
        problems.push(format!(
            "review {id}: reviewed_utc is not YYYY-MM-DDTHH:MM:SSZ"
        ));
    }
    problems.extend(
        review
            .exclusions
            .iter()
            .filter_map(|exclusion| exclusion_problem(exclusion, &review.family))
            .map(|problem| format!("review {id}: {problem}")),
    );
    problems
}

pub(crate) fn check_unobservable(entry: &Unobservable, family: &str) -> Vec<String> {
    if entry.cause == Some(UnobservableCause::NotSubmitted) {
        return check_not_submitted(entry, family);
    }
    check_record(
        &UnobservableRecord {
            obligation: &entry.obligation,
            form: &entry.form,
            construct: &entry.construct,
            reason: &entry.reason,
            cases: &entry.cases,
            runs: &entry.runs,
            probes: &entry.probes,
        },
        family,
        "unobservable",
    )
}

pub(crate) fn check_diagnostic(entry: &Diagnostic, family: &str) -> Vec<String> {
    check_record(
        &UnobservableRecord {
            obligation: &entry.obligation,
            form: &entry.form,
            construct: &entry.construct,
            reason: &entry.reason,
            cases: &entry.captured,
            runs: &entry.runs,
            probes: &entry.probes,
        },
        family,
        "diagnostic",
    )
}

/// A never-submitted entry: a reason and cases, but no runs or probes, since nothing ran.
fn check_not_submitted(entry: &Unobservable, family: &str) -> Vec<String> {
    let id: &str = &entry.obligation;
    let mut problems: Vec<String> = Vec::new();
    if obligation_form(id, family) != Some(entry.form.as_str()) {
        problems.push(format!(
            "unobservable {id}: not an obligation of form {} in family {family}",
            entry.form
        ));
    }
    if blank(&entry.construct) || blank(&entry.reason) || entry.cases.is_empty() {
        problems.push(format!(
            "unobservable {id}: needs a construct, a reason and at least one case"
        ));
    }
    if !entry.runs.is_empty() || !entry.probes.is_empty() {
        problems.push(format!(
            "unobservable {id}: a not_submitted entry has no runs or probes"
        ));
    }
    if entry.cases.iter().any(|case| !is_sha256(&case.sql_sha256)) {
        problems.push(format!("unobservable {id}: a sql_sha256 is not a SHA-256"));
    }
    problems
}

/// The fields an unobservable entry and a diagnostic share.
struct UnobservableRecord<'a> {
    obligation: &'a str,
    form: &'a str,
    construct: &'a str,
    reason: &'a str,
    cases: &'a [UnobservableCase],
    runs: &'a [String],
    probes: &'a [UnobservableProbe],
}

fn check_record(entry: &UnobservableRecord, family: &str, table: &str) -> Vec<String> {
    let id: &str = entry.obligation;
    let mut problems: Vec<String> = Vec::new();
    if obligation_form(id, family) != Some(entry.form) {
        problems.push(format!(
            "{table} {id}: not an obligation of form {} in family {family}",
            entry.form
        ));
    }
    if blank(entry.construct) || blank(entry.reason) || entry.runs.iter().any(|run| blank(run)) {
        problems.push(format!(
            "{table} {id}: needs a construct, a reason and run ids"
        ));
    }
    if entry.cases.is_empty() || entry.runs.is_empty() {
        problems.push(format!("{table} {id}: needs at least one case and one run"));
    }
    let hashes = entry
        .cases
        .iter()
        .map(|case| &case.sql_sha256)
        .chain(entry.probes.iter().map(|probe| &probe.sql_sha256));
    if hashes.clone().any(|hash| !is_sha256(hash)) {
        problems.push(format!("{table} {id}: a sql_sha256 is not a SHA-256"));
    }
    problems
}

/// Restated pages against the forms: each is listed in an `also_sources`, none has a live form.
pub(crate) fn check_restatements<'a>(
    sources: &[Source],
    forms: impl Iterator<Item = &'a Form>,
) -> Vec<String> {
    let status: BTreeMap<&str, SourceStatus> = sources
        .iter()
        .map(|source| (source.id.as_str(), source.status))
        .collect();
    let mut problems: Vec<String> = Vec::new();
    let mut cited: BTreeSet<&str> = BTreeSet::new();
    for form in forms {
        if form.status == FormStatus::Catalogued
            && status.get(form.source.as_str()) == Some(&SourceStatus::Restated)
        {
            problems.push(format!(
                "form {}: its source {} is restated, so it has no form of its own",
                form.id, form.source
            ));
        }
        for also in &form.also_sources {
            cited.insert(also.as_str());
            if matches!(
                status.get(also.as_str()),
                Some(SourceStatus::NoSyntaxBlock | SourceStatus::OutOfScope)
            ) {
                problems.push(format!(
                    "form {}: also_source {also} has no in-scope syntax to restate",
                    form.id
                ));
            }
        }
    }
    problems.extend(
        sources
            .iter()
            .filter(|source| {
                source.status == SourceStatus::Restated && !cited.contains(source.id.as_str())
            })
            .map(|source| {
                format!(
                    "source {}: restated, but no form lists it in also_sources",
                    source.id
                )
            }),
    );
    problems
}

/// A reading pins the page grammar it reads, by hash or prose heading, and gives its reason.
pub(crate) fn check_reading(reading: &Reading) -> Vec<String> {
    let id: &str = &reading.form;
    let mut problems: Vec<String> = Vec::new();
    let prose: bool = reading
        .grammar_sha256
        .strip_prefix(PROSE_HASH_PREFIX)
        .is_some_and(|heading| !blank(heading));
    if !prose && !is_sha256(&reading.grammar_sha256) {
        problems.push(format!(
            "reading {id}: grammar_sha256 is neither a SHA-256 nor a prose heading"
        ));
    }
    if reading.grammar.iter().any(|line| blank(line)) || blank(&reading.reason) {
        problems.push(format!(
            "reading {id}: needs a reason and no blank grammar line"
        ));
    }
    problems
}
