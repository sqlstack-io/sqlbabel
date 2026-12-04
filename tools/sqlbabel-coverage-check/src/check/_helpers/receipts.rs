//! One case's result: its receipts against the current parser verdict.

use std::collections::{BTreeMap, BTreeSet};

use crate::check::models::{CaseResult, LocalVerdict, Reason, ReleaseNote, SnowflakeSyntax};
use crate::formats::constants::SYNTAX_ERRNO;
use crate::formats::main::current_dialect::current_dialect;
use crate::formats::main::engine_release::engine_release;
use crate::formats::models::{AccountSetting, Case, Expect, NoEffect, Phase, Receipt};

/// One admitted release: its version as recorded, its receipts' phases, and its receipts.
pub(crate) type ReleaseReceipts<'a> = (String, BTreeSet<String>, Vec<&'a Receipt>);

/// A receipt bound to this case's SQL, setup, session and capture; a probe-role receipt binds any setup.
fn admissible(case: &Case, receipt: &Receipt) -> bool {
    let parsed_without_setup: bool =
        receipt.no_effect == Some(NoEffect::ProbeRole) && receipt.shows_parse_without_privileges();
    receipt.measure.is_none()
        && receipt.capture_method == case.capture
        && receipt.sql_sha256 == case.sql_sha256
        && (receipt.setup_sha256 == case.setup_sha256 || parsed_without_setup)
        && receipt.session_sha256 == case.session_sha256
        && (receipt.is_engine()
            || receipt
                .query_id
                .as_deref()
                .is_some_and(|query| !query.trim().is_empty())
            || receipt.query_id_sha256.is_some())
}

/// The single phase of the admissible receipts, or why there is none, and what the engine pin and floor set aside or settled.
fn receipt_phase(case: &Case, receipts: &[&Receipt]) -> (Result<Phase, Reason>, ReleaseNote) {
    if receipts.is_empty() {
        return (Err(Reason::MissingReceipt), ReleaseNote::default());
    }
    let admitted: Vec<&Receipt> = receipts
        .iter()
        .copied()
        .filter(|receipt| admissible(case, receipt))
        .collect();
    let dialect = current_dialect();
    let pinned = dialect
        .engine_pin
        .as_deref()
        .and_then(engine_release)
        .map(|pin| {
            (
                pin,
                dialect.engine_floor.as_deref().and_then(engine_release),
            )
        });
    let (admitted, note): (Vec<&Receipt>, ReleaseNote) = match pinned {
        Some((pin, floor)) => newest_release((floor, pin), admitted),
        None => (admitted, ReleaseNote::default()),
    };
    let phases: BTreeSet<String> = admitted
        .iter()
        .map(|receipt| format!("{:?}", receipt.phase))
        .collect();
    let phase = match admitted.first() {
        None => Err(Reason::StaleReceipt),
        Some(_) if phases.len() > 1 => Err(Reason::AmbiguousReceipts),
        Some(receipt) => Ok(receipt.phase),
    };
    (phase, note)
}

/// The receipts of the newest release between the floor and the pin, which decides; what lies outside is named in the note, and so is the release an older admitted one's other phase changed in.
fn newest_release<'a>(
    (floor, pin): (Option<(u32, u32)>, (u32, u32)),
    admitted: Vec<&'a Receipt>,
) -> (Vec<&'a Receipt>, ReleaseNote) {
    let mut note: ReleaseNote = ReleaseNote::default();
    let mut releases: BTreeMap<(u32, u32), ReleaseReceipts<'a>> = BTreeMap::new();
    for receipt in admitted {
        let Some(version) = receipt.engine_version.as_deref() else {
            continue;
        };
        let Some(release) = engine_release(version) else {
            continue;
        };
        if release > pin {
            note.above_pin.insert(version.to_owned());
        } else if floor.is_some_and(|floor| release < floor) {
            note.below_floor.insert(version.to_owned());
        } else {
            let entry = releases
                .entry(release)
                .or_insert_with(|| (version.to_owned(), BTreeSet::new(), Vec::new()));
            entry.1.insert(format!("{:?}", receipt.phase));
            entry.2.push(receipt);
        }
    }
    let Some((_, (_, newest, _))) = releases.last_key_value() else {
        return (Vec::new(), note);
    };
    let agreeing: Vec<&String> = releases
        .values()
        .rev()
        .take_while(|(_, phases, _)| phases == newest)
        .map(|(version, _, _)| version)
        .collect();
    if agreeing.len() < releases.len() {
        note.changed_in = agreeing.last().map(|version| (*version).clone());
    }
    let decided = releases
        .pop_last()
        .map(|(_, (_, _, receipts))| receipts)
        .unwrap_or_default();
    (decided, note)
}

/// Whether the recorded phase is the syntax verdict the case expects; stages are never compared.
fn expected(case: &Case, phase: Phase) -> bool {
    match case.expect {
        None | Some(Expect::Terminates) => true,
        Some(Expect::Reject) => phase.refused_at_parse(),
        Some(Expect::Accept) => !phase.refused_at_parse(),
        Some(Expect::Observe) => false,
    }
}

/// Whether the local verdict agrees with the phase (any clean one for `terminates`), syntax only.
fn agreement(phase: Phase, local: &LocalVerdict, terminates: bool) -> Result<bool, Reason> {
    match (phase, local) {
        (_, LocalVerdict::Failed { .. }) => Err(Reason::LocalParseFailure),
        _ if terminates => Ok(false),
        (_, LocalVerdict::Rejected) if phase.refused_at_parse() => Ok(false),
        (_, LocalVerdict::Accepted { .. }) if phase.refused_at_parse() => Err(Reason::Disagreement),
        (_, LocalVerdict::Rejected) => Err(Reason::Disagreement),
        (_, LocalVerdict::Accepted { opaque: true, .. }) => Err(Reason::OpaqueFallback),
        (Phase::Accepted, LocalVerdict::Accepted { opaque: false, .. }) => Ok(false),
        (_, LocalVerdict::Accepted { opaque: false, .. }) => Ok(true),
    }
}

/// What Snowflake's parser did by the phases the importer recorded for the case's statement; none unless all agree.
pub(crate) fn snowflake_syntax(statement_receipts: &[&Receipt]) -> Option<SnowflakeSyntax> {
    let verdicts: BTreeSet<Option<SnowflakeSyntax>> = statement_receipts
        .iter()
        .filter(|receipt| receipt.measure.is_none())
        .map(|receipt| match (receipt.phase, receipt.errno) {
            _ if receipt.is_engine() => engine_syntax(receipt),
            (phase, _) if phase.refused_at_parse() => Some(SnowflakeSyntax::Refused),
            (_, Some(errno)) if errno == SYNTAX_ERRNO => None,
            _ => Some(SnowflakeSyntax::Parsed),
        })
        .collect();
    match verdicts.len() {
        1 => verdicts.into_iter().next().flatten(),
        _ => None,
    }
}

/// What the engine's parser did by a `/2` receipt: refused when a syntax code decided the phase.
fn engine_syntax(receipt: &Receipt) -> Option<SnowflakeSyntax> {
    let syntax_code: bool = receipt
        .engine_code
        .as_ref()
        .is_some_and(|code| current_dialect().syntax_codes.contains(code));
    match (receipt.phase, syntax_code) {
        (Phase::RawParserRefusal, _) => Some(SnowflakeSyntax::Refused),
        (Phase::SyntaxError, true) => Some(SnowflakeSyntax::Refused),
        (Phase::SyntaxError, false) => None,
        _ => Some(SnowflakeSyntax::Parsed),
    }
}

/// The case's result against its receipts, its statement's receipts and the parser's verdict.
pub(crate) fn case_result(
    case: &Case,
    receipts: &[&Receipt],
    statement_receipts: &[&Receipt],
    local: LocalVerdict,
) -> CaseResult {
    let (recorded, releases): (Result<Phase, Reason>, ReleaseNote) = receipt_phase(case, receipts);
    let (phase, reason, semantic_only): (Option<Phase>, Option<Reason>, bool) = match recorded {
        _ if case.expect == Some(Expect::Observe) => {
            (None, Some(Reason::AwaitingObservation), false)
        }
        Err(reason) => (None, Some(reason), false),
        Ok(phase) if !expected(case, phase) => {
            (Some(phase), Some(Reason::UnexpectedOutcome), false)
        }
        Ok(phase) => match agreement(phase, &local, case.expect == Some(Expect::Terminates)) {
            Ok(semantic_only) => (Some(phase), None, semantic_only),
            Err(reason) => (Some(phase), Some(reason), false),
        },
    };
    CaseResult {
        case_id: case.case_id.clone(),
        sql_sha256: case.sql_sha256.clone(),
        expect: case.expect,
        stage: case.stage,
        phase,
        local,
        reason,
        semantic_only,
        snowflake: snowflake_syntax(statement_receipts),
        account_state: receipts
            .iter()
            .filter(|receipt| admissible(case, receipt))
            .flat_map(|receipt| receipt.account_state.iter().flatten())
            .map(|(name, setting)| (name.clone(), setting.clone()))
            .collect::<BTreeMap<String, AccountSetting>>(),
        releases,
    }
}
