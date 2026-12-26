//! What the checker decides for each obligation, form and page.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::formats::models::{
    AccountSetting, Expect, Form, Obligation, ObligationKind, Phase, Reading, Review, Stage,
};

/// The current parser's verdict on one case's SQL.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum LocalVerdict {
    /// Parsed; `opaque` when a statement or any node in it is a Command or Raw fallback.
    Accepted {
        opaque: bool,
        /// SHA-256 of the parsed statements as compact JSON: what a review fingerprint covers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tree_sha256: Option<String>,
    },
    Rejected,
    /// The parse did not end in a verdict of its own.
    Failed {
        failure: LocalFailure,
    },
}

/// How a local parse failed to end cleanly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalFailure {
    /// The parser panicked.
    Panic,
    /// The worker died: a stack overflow, an abort or the memory bound.
    Crash,
    /// The parse ran past the time bound.
    Timeout,
    /// The parse and its analysis allocated past the allocation bound.
    Allocation,
    /// A complexity guard refused the input; never a syntax verdict.
    Guard,
    /// The root's dialect has no local parser yet.
    NoParser,
}

impl LocalVerdict {
    /// A parser's refusal: a resource guard's fails as never a syntax verdict, any other rejects.
    pub(crate) fn refused(guard: bool) -> Self {
        match guard {
            true => Self::Failed {
                failure: LocalFailure::Guard,
            },
            false => Self::Rejected,
        }
    }
}

/// Why an obligation or a form is not satisfied; every failure names one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The form declares no required obligation.
    NoObligations,
    /// No case cites the obligation.
    MissingCase,
    /// Unverifiable: Snowflake answers the construct only with an internal error.
    UnverifiableInternalError,
    /// Unverifiable: the cases are never submitted, such as side-effecting calls a guard holds.
    UnverifiableNotSubmitted,
    /// A citing case has no receipt.
    MissingReceipt,
    /// A citing extreme case awaits Snowflake's answer (`expect = "observe"`).
    AwaitingObservation,
    /// A citing case has receipts, none bound to its SQL, setup and session hashes and query.
    StaleReceipt,
    /// A citing case has admissible receipts of different phases.
    AmbiguousReceipts,
    /// Snowflake's recorded phase contradicts what the case expects, so it is no evidence.
    UnexpectedOutcome,
    /// The local parse panicked, crashed, hit a guard or ran past its time or memory bound.
    LocalParseFailure,
    /// The current parser's verdict differs from the receipt's phase.
    Disagreement,
    /// The current parser accepts a case only through a Command or Raw fallback.
    OpaqueFallback,
    /// No review names the form, by its family or in its `forms` list.
    Unreviewed,
    /// No approved review matches the files and the form's fingerprint, or else the parser tree.
    StaleReview,
    /// A review bound to the form's current fingerprint and definition requests changes; no approval overrides it.
    ChangesRequested,
    /// Reserved for a capture hold; no current form is held.
    BlockedByHold,
}

/// What Snowflake's parser did with a case's statement, by every receipt of its SQL, setup and session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SnowflakeSyntax {
    /// Every receipt stopped after parsing or succeeded, with an errno other than 1003.
    Parsed,
    /// Every receipt's recorded phase is a syntax error, whatever its errno.
    Refused,
}

/// One case's result: its receipts against the current parser.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CaseResult {
    pub case_id: String,
    /// The case's declared SQL hash, part of its form's fingerprint.
    pub sql_sha256: String,
    /// What Snowflake must do with the SQL, as the case declares; part of its form's fingerprint.
    #[serde(skip)]
    pub expect: Option<Expect>,
    /// Where the case declares an accepted statement fails later; part of its form's fingerprint.
    #[serde(skip)]
    pub stage: Option<Stage>,
    /// The phase its admissible receipts agree on; none when there is no such single phase.
    pub phase: Option<Phase>,
    pub local: LocalVerdict,
    /// Why it does not agree; none when it does.
    pub reason: Option<Reason>,
    /// Agrees, while Snowflake stopped after parsing (semantic, runtime or unsupported phase).
    pub semantic_only: bool,
    /// What Snowflake's parser did, whatever the case expects; none on disagreeing or no receipts.
    pub snowflake: Option<SnowflakeSyntax>,
    /// The account parameters its admissible receipts ran under.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub account_state: BTreeMap<String, AccountSetting>,
    /// What the engine pin and floor set aside or settled among its receipts.
    #[serde(skip)]
    pub releases: ReleaseNote,
}

/// What the engine pin and floor did with one case's receipts; empty when nothing was set aside or settled.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ReleaseNote {
    /// Releases newer than the pin, whose receipts count only once the pin moves to them.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub above_pin: BTreeSet<String>,
    /// Releases older than the floor, whose receipts no longer count.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub below_floor: BTreeSet<String>,
    /// The release from which every admitted release records the newest one's phase, when an older admitted release records another.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed_in: Option<String>,
}

impl ReleaseNote {
    /// Whether the pin and floor set nothing aside and settled no change.
    pub fn is_empty(&self) -> bool {
        self.above_pin.is_empty() && self.below_floor.is_empty() && self.changed_in.is_none()
    }
}

/// One obligation's result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ObligationResult {
    pub id: String,
    pub kind: ObligationKind,
    pub target: Option<String>,
    pub required: bool,
    /// The first reason it fails, in `Reason` order; none when satisfied.
    pub reason: Option<Reason>,
    /// Satisfied for syntax, while Snowflake stopped after parsing (semantic or runtime phase).
    pub semantic_only: bool,
    /// Every citing case; the obligation is satisfied only when all of them agree.
    pub cases: Vec<CaseResult>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormState {
    Verified,
    /// Accepted as excluded by a current approved review.
    Excluded,
    Unverified,
    /// Its grammar left the documentation; kept for its id, never counted.
    Absent,
}

/// One form's result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FormResult {
    pub id: String,
    pub family: String,
    pub source: String,
    /// Pages restating the same grammar; the form still counts once.
    pub also_sources: Vec<String>,
    pub state: FormState,
    /// Every reason it is not verified.
    pub reasons: Vec<Reason>,
    pub required_obligations: usize,
    pub satisfied_obligations: usize,
    /// SHA-256 over the form's cases, sorted by case id: what a review's `fingerprints` binds.
    pub fingerprint: String,
    /// SHA-256 of the form's catalogue entry and its own obligations: what `definitions` binds.
    pub definition_sha256: String,
    pub obligations: Vec<ObligationResult>,
}

/// The whole check: every form, and every problem joining the files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CheckResult {
    /// The parser source tree the verdicts came from; none when it is uncommitted.
    pub parser_tree: Option<String>,
    pub forms: Vec<FormResult>,
    /// Pages without forms that no current approved review excludes.
    pub unexcluded_pages: Vec<String>,
    /// References between files that do not resolve; any one fails the check.
    pub problems: Vec<String>,
    /// Receipt case ids whose statement the parser contradicts, cited by a form or not.
    pub receipt_contradictions: BTreeSet<String>,
    /// Receipt case ids whose SQL no case or run report gives, so no verdict can be compared.
    pub unjudged_receipts: BTreeSet<String>,
    /// Receipt case ids the engine refused as syntax whose case no longer exists.
    pub orphaned_refusals: BTreeSet<String>,
    /// Adopted rows whose reason is `former_orphan`: each must be an orphan on the target branch.
    pub adopted_former_orphans: BTreeSet<String>,
    /// Derived obligations `limits.toml` suppresses, by family; reported, never counted.
    pub suppressed: BTreeMap<String, usize>,
    /// The cases whose receipts the engine pin or floor set aside or settled, by case id.
    pub releases: BTreeMap<String, ReleaseNote>,
    /// Receipts by what they show the engine did: `executed`, `dry_run`, `dry_run_held`, or `unlabelled` for receipts that do not say, which no count calls executed.
    pub receipts_by_evidence: BTreeMap<String, usize>,
}

/// The files joined for checking, with every case already judged.
#[derive(Debug)]
pub(crate) struct Joined<'a> {
    /// Catalogued forms by id.
    pub(crate) forms: BTreeMap<&'a str, &'a Form>,
    /// Obligations by the form they belong to.
    pub(crate) obligations: BTreeMap<&'a str, Vec<&'a Obligation>>,
    /// Case ids by each obligation they cite.
    pub(crate) citing: BTreeMap<&'a str, Vec<&'a str>>,
    /// Each case's result by case id.
    pub(crate) cases: BTreeMap<&'a str, CaseResult>,
    /// Obligations listed as unobservable, with the reason they report; never satisfied.
    pub(crate) unobservable: BTreeMap<&'a str, Reason>,
    /// Each form's reading by form id.
    pub(crate) readings: BTreeMap<&'a str, &'a Reading>,
}

/// What every form of one family is judged against besides its own obligations.
#[derive(Debug)]
pub(crate) struct FamilyContext<'a> {
    pub(crate) joined: &'a Joined<'a>,
    /// Every review, judged against each form with its fingerprint.
    pub(crate) reviews: &'a [Review],
    /// Each coverage file's SHA-256 by its path under the root.
    pub(crate) hashes: &'a BTreeMap<String, String>,
    /// The parser source tree the verdicts came from; none when it is uncommitted.
    pub(crate) parser_tree: Option<&'a str>,
    /// Form ids excluded by current approved reviews.
    pub(crate) excluded: &'a BTreeSet<String>,
}
