//! Recorded statements, their links to catalogue forms, and the result-matching measure.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::formats::models::ReceiptEvidence;

/// The policy inputs that affect the result measure and its baseline.
#[derive(Debug)]
pub struct ResultsPolicy {
    pub constructs: BTreeSet<String>,
    pub estimates: BTreeSet<String>,
    pub digest: String,
    pub target_directory: Option<&'static str>,
}

/// `sqlbabel verify --translation-statements`: every recorded case's outcome and constructs.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatementsFile {
    pub format: String,
    pub statements: Vec<RecordedStatement>,
}

/// One case's Snowflake statement and what verify made of it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedStatement {
    /// `<file>#<id>`, relative to the evidence cases directory.
    pub reference: String,
    pub hash: String,
    pub outcome: StatementOutcome,
    /// The function solely responsible for a signed output opt-in, if known to the verifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_result_function: Option<String>,
    /// Diagnostic codes of its refusals, or `divergence:<id>` for a guard's raise.
    #[serde(default)]
    pub codes: Vec<String>,
    /// The refused construct keys.
    #[serde(default)]
    pub refused: Vec<String>,
    /// Every construct the statement uses, sorted.
    pub constructs: Vec<String>,
    /// The Arrow SHA-256 of the microsecond re-recording verify judged it against, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub microsecond_receipt: Option<String>,
    /// An effect case's parts and counts, which its receipt must repeat; absent for a query statement, which credits no effect form.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effect: Option<EffectCitation>,
    /// The function calls conversion recorded with their arguments' type families; absent where the converter records none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<RecordedCall>,
    /// For a recorded rejection verify kept refused only because valid cases of its file are refused on one of its keys: those cases.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rejection_siblings: Vec<String>,
    /// Every construct the case's setup statements use; a cited case reaches the forms they link to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup_constructs: Vec<String>,
    /// The constructs only the shared input fixture uses, recorded when a refused key is one of them; a refusal on such a key names its own forms, never the query's.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixture_constructs: Vec<String>,
    /// For a refused effect case, the statement its refusal stopped at; absent for a query case or when verify could not tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused_statement: Option<RefusedStatement>,
    /// For each input column the statement or setup references, the keys its type adds as a cast target; these reach only forms other than functions, through links of type keys alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub column_types: Vec<Vec<String>>,
    /// The SQLSTATE of the error the warehouse recorded for the case, as verify read it from the stored result; absent when it recorded none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_sqlstate: Option<String>,
    /// Why the error the warehouse recorded answers its environment rather than the case, as the stored result says; absent when it says none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment_fault: Option<String>,
}

/// The statement an effect case's refusal stopped at: a setup statement or one under test, and its own keys, its statement-form spellings and its root node.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RefusedStatement {
    pub setup: bool,
    pub keys: Vec<String>,
}

/// One function call a statement makes: its upper-case name and its arguments' type families, in order.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedCall {
    pub name: String,
    pub arguments: Vec<String>,
    /// Whether a parser walk recorded the call, so `arguments` are its arguments as written and their count is checked against the form's grammar; false for a rule's shape, checked by first argument only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub parsed: bool,
}

/// What an effect statement's receipt must name: the SHA-256 of each part of its case, and how many statements and probes the case has.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EffectCitation {
    pub statements_sha256: String,
    pub setup_sha256: String,
    pub state_sha256: String,
    pub parameters_sha256: String,
    pub statements: usize,
    pub probes: usize,
}

/// The parts of an effect receipt the checker binds: its case, part hashes, and each statement's and probe's entry.
#[derive(Clone, Debug, Deserialize)]
pub struct EffectReceiptParts {
    pub case_hash: String,
    pub statements_sha256: String,
    pub setup_sha256: String,
    pub state_sha256: String,
    pub parameters_sha256: String,
    pub outcomes: Vec<serde_json::Value>,
    pub probes: Vec<ProbeReceiptParts>,
    /// What the engine did with the case; an effect receipt must come from executing it.
    #[serde(default)]
    pub evidence: Option<ReceiptEvidence>,
}

/// One probe's two readings in an effect receipt.
#[derive(Clone, Debug, Deserialize)]
pub struct ProbeReceiptParts {
    pub before: ProbeRowsParts,
    pub after: ProbeRowsParts,
}

/// The Arrow SHA-256 one probe reading names.
#[derive(Clone, Debug, Deserialize)]
pub struct ProbeRowsParts {
    pub arrow_sha256: String,
}

/// What one statement shows; `matches` says which are results matching Snowflake.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatementOutcome {
    Matching,
    /// DuckDB returned the recorded rows, with floats within a declared last-place tolerance.
    MatchingWithinUlps,
    /// The result requires a named opt-in outside the floating-point tolerance.
    MatchingWithOptIn,
    /// DuckDB returned the exact value where the source recorded an estimate within its documented bound of it. Never counted as matching.
    MatchingWithinEstimate,
    /// DuckDB raised the same kind of error Snowflake recorded.
    MatchingError,
    /// Only types were recorded, or only Snowflake ran: no DuckDB result was compared.
    ShapeOnly,
    /// DuckDB raised a declared divergence's guard where Snowflake returned rows.
    DeclaredDivergence,
    Refused,
    /// SQLBabel refused it, and Snowflake refused to compile it too, as recorded.
    MatchingRejection,
    Unproven,
    UnrecordedTranslates,
    UnrecordedRefused,
    /// The replay differed from the recording: a bug.
    Differs,
}

impl StatementOutcome {
    /// Whether the statement translates with results matching Snowflake's recording.
    pub fn matches(self) -> bool {
        matches!(
            self,
            Self::Matching
                | Self::MatchingWithinUlps
                | Self::MatchingError
                | Self::MatchingRejection
        )
    }

    /// Whether a Snowflake result is recorded for it.
    pub fn recorded(self) -> bool {
        !matches!(self, Self::UnrecordedTranslates | Self::UnrecordedRefused)
    }

    /// Whether it is refused, or raised where Snowflake did not, or cannot be judged.
    pub fn refused(self) -> bool {
        matches!(
            self,
            Self::Refused | Self::UnrecordedRefused | Self::DeclaredDivergence | Self::Unproven
        )
    }
}

/// `form-links.toml`: how statement constructs other than function calls link to forms.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinksFile {
    #[serde(default, rename = "link")]
    pub links: Vec<FormLink>,
    #[serde(default, rename = "no_form")]
    pub no_forms: Vec<NoForm>,
    #[serde(default)]
    pub cited_forms: Vec<CitedForms>,
    #[serde(default, rename = "uncredited")]
    pub uncredited: Vec<UncreditedCases>,
    #[serde(default, rename = "within")]
    pub within: Vec<WithinLink>,
    #[serde(default, rename = "no_overload")]
    pub no_overloads: Vec<NoOverload>,
}

/// Every form of one function name, which one recorded no-matching-function error reaches at once: the warehouse resolved the call against every overload, implicit casts included, and none fitted. A citation of a listed form reaches it when a statement of its case calls the function and recorded `sqlstate`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoOverload {
    /// The function name, as its `fn:` construct key spells it.
    pub function: String,
    /// Every catalogued form of the function name.
    pub forms: Vec<String>,
    /// The recorded SQLSTATE: only the no-matching-function error, 42883.
    pub sqlstate: String,
    pub reason: String,
}

/// Function forms a call links to by name only in a statement using every one of `constructs`, such as a function only one clause can call, and, with `column_types`, only over columns of those types.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WithinLink {
    #[serde(default)]
    pub constructs: Vec<String>,
    pub forms: Vec<String>,
    /// Type keys, such as `cast:DATE`: a statement one of whose referenced columns has one of them links the function's name only to the forms entries like this one name for its columns' types, and to forms no such entry names. A statement whose columns meet no such entry of the name's forms, or that records no column types, links the name as without them.
    #[serde(default)]
    pub column_types: Vec<String>,
    /// Argument types every form of the function takes besides the one `column_types` tells apart, such as the INTERVAL width of `time_bucket`: a call's argument of one of them leaves the narrowing standing.
    #[serde(default)]
    pub other_argument_types: Vec<String>,
}

/// Recorded cases that count neither for nor against any form, for a reason the checker knows.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UncreditedCases {
    /// Statement references, `translation/<family>/<file>.toml#<case id>`.
    pub cases: Vec<String>,
    pub reason: UncreditedReason,
}

/// Why a case may go uncredited; a new reason needs a change to the checker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UncreditedReason {
    /// The recorded result depends on a row order the source engine leaves unspecified.
    UnspecifiedRowOrder,
}

impl UncreditedReason {
    /// The reason as the links file spells it.
    pub fn name(self) -> &'static str {
        match self {
            Self::UnspecifiedRowOrder => "unspecified_row_order",
        }
    }
}

/// A statement using every one of `constructs` exercises each of `forms`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormLink {
    pub constructs: Vec<String>,
    pub forms: Vec<String>,
    /// Whether the forms are shells: grammar most statements wrap other forms in, such as identifiers. A shell form is credited only by the cases its own required obligations cite, and blamed only for a refusal of its own constructs, of the whole statement, or of a statement that links no other form.
    #[serde(default)]
    pub shell: bool,
}

/// Forms whose grammar no construct key tells apart, each linked only to the cases its own required obligations cite. A form whose grammar reads as one of several keys, such as binary and unary `+`, is listed in one group per key.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CitedForms {
    pub forms: Vec<String>,
    pub reason: String,
    /// The shared keys every form of the group uses, at least one: a cited case reaches one of its forms through this group only when one statement of the case, with its setup and referenced columns' types, holds them all.
    pub constructs: Vec<String>,
}

/// Constructs that are part of other forms' grammar and name no form of their own.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoForm {
    pub constructs: Vec<String>,
    pub reason: String,
}

/// `not-translatable.toml`: forms DuckDB has no meaningful equivalent for, each with a reason.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotTranslatableFile {
    #[serde(default, rename = "group")]
    pub groups: Vec<NotTranslatableGroup>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NotTranslatableGroup {
    /// A stable slug a reviewer's sign-off names.
    pub id: String,
    pub reason: String,
    pub forms: Vec<String>,
    /// DuckDB functions the reason says DuckDB lacks; the group goes stale once the pinned DuckDB catalogue has one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub duckdb_absent: Vec<String>,
}

/// `declared-refusals.toml`: statements a declared divergence makes DuckDB raise on where the source returned rows, grouped with a reason a reviewer signs off.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredRefusalsFile {
    #[serde(default, rename = "declared")]
    pub groups: Vec<DeclaredRefusal>,
    /// Groups of statements convert refuses, each set aside from part of a form only on a recorded counterexample.
    #[serde(default, rename = "refused")]
    pub refused: Vec<DeclaredConvertRefusal>,
}

/// One group of declared refusals: the divergence each statement raised, why that raise is the right answer, and the statements.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredRefusal {
    /// A stable slug a reviewer's sign-off names.
    pub id: String,
    /// The divergence id every listed statement's guard raised.
    pub divergence: String,
    pub reason: String,
    /// Statement references, `<file>#<id>`.
    pub statements: Vec<String>,
}

/// One group of statements convert refuses where the source returned rows: an argument kind of a form that no exact DuckDB form reaches, as the source's recorded counterexample shows.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredConvertRefusal {
    /// A stable slug a reviewer's sign-off names.
    pub id: String,
    /// The diagnostic code, such as `SBL0003`, every listed statement was refused with, and no other.
    pub refusal: String,
    /// The construct key, such as `fn:PG_SIZE_BYTES`, every listed statement's refusal names, and no other.
    pub construct: String,
    pub reason: String,
    /// The recorded statements the reason cites: the counterexample and the errors no exact form would reproduce, each with a recorded source result.
    pub receipts: Vec<String>,
    /// Statement references, `<file>#<id>`.
    pub statements: Vec<String>,
}

/// `reviews/results.toml`: the reviewers' sign-offs, each bound to a SHA-256.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultsReviewFile {
    #[serde(default, rename = "signoff")]
    pub signoffs: Vec<ResultsSignoff>,
    /// When present, require evidence for every unmeasured or unmet form.
    pub limits: Option<BTreeMap<String, ReviewedLimit>>,
}

/// A review of one translation obligation, bound to the refused recording.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewedLimit {
    pub hash: String,
    pub reason: String,
    /// Pinned syntax example whose conversion was refused, without a translation case.
    pub syntax_case: Option<String>,
    /// Validated source control, absent for a translation case.
    #[serde(skip)]
    pub control: Option<LimitControl>,
}

/// A source observation and the converter's first refusal. This is not a row match.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitControl {
    pub form: String,
    pub sql: String,
    pub code: String,
    pub construct: String,
    pub documentation: String,
    pub control: serde_json::Value,
}

/// Supplemental reporting only. Never changes the state used by regression checks.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum Classification {
    DocumentedLimit { evidence: BTreeMap<String, String> },
    Unclassified,
}

/// `subject` is `form-links`, `function-links`, `not-translatable:<id>` or `declared-refusal:<id>`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResultsSignoff {
    pub subject: String,
    pub sha256: String,
    /// `full` or `sample`.
    pub scope: String,
    pub reviewed_utc: String,
}

/// `obligations/<family>.toml`: what a family's forms must show before they count as matching.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObligationsFile {
    #[serde(default, rename = "obligation")]
    pub obligations: Vec<TranslationObligation>,
}

/// One documented behaviour of a form, met only by a cited case whose replay matches Snowflake.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TranslationObligation {
    /// `<form>.t<digits>`.
    pub id: String,
    pub form: String,
    pub kind: ObligationKind,
    /// The boundary's kind, on boundary obligations only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subkind: Option<String>,
    pub target: String,
    pub note: String,
    pub catches: String,
    pub reading: String,
    /// `cases/translation/<family>/<file>.toml#<case id>`.
    pub cases: Vec<String>,
    pub required: bool,
    /// What its cited cases must show; absent means a rejection for error parity and either otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expects: Option<Expects>,
    /// Why a required obligation has no case yet; it is never met.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<String>,
    /// Why an obligation that is not required no case can measure; it is never met.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The header of a case file a translation obligation cites: the form its cases exercise.
#[derive(Clone, Debug, Deserialize)]
pub struct CaseFileHeader {
    pub construct: String,
}

/// `retired-obligations.toml`: obligation ids withdrawn, never to be reused.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetiredFile {
    #[serde(default, rename = "retired")]
    pub retired: Vec<RetiredObligation>,
}

/// One withdrawn obligation id, why, and the live obligations that carry its cases now.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetiredObligation {
    pub id: String,
    pub form: String,
    pub reason: String,
    #[serde(default)]
    pub replaced_by: Vec<String>,
}

/// What a translation obligation's cited cases must show to meet it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Expects {
    /// Rows matching the source's: a case both engines reject or raise on never meets it.
    Rows,
    /// The source's rejection or error, matched: a case returning rows never meets it.
    Rejection,
    /// Either, since both say what the source does with the case.
    Either,
}

impl TranslationObligation {
    /// What its cited cases must show: as declared, else a rejection for error parity and either otherwise.
    pub fn expected(&self) -> Expects {
        self.expects.unwrap_or(match self.kind {
            ObligationKind::ErrorParity => Expects::Rejection,
            _ => Expects::Either,
        })
    }
}

/// What a translation obligation checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ObligationKind {
    TypeCombination,
    NullArgument,
    Boundary,
    ErrorParity,
    /// An effect case: its statements' outcomes and the state its probes read before and after them.
    Effect,
    /// A documented grammar alternative of the form, read from its pinned page and signed before any case.
    GrammarAlternative,
}

/// Whether an obligation is met: only `met` lets its form count as matching.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ObligationState {
    /// A cited case translates with results matching Snowflake.
    Met,
    /// Required, and no cited case matches: refused, differing, unrecorded or only shaped.
    Unmet,
    /// Required, with no case yet and a `held` reason.
    Held,
    /// Not required: a documented alternative no case can measure, with its reason.
    Unmeasured,
    /// Required, and every cited case is uncredited; an obligation of its form and kind with credited cases stands in for it.
    Uncredited,
    /// Required, and every credited cited case is a statement of a signed-off declared convert-refusal group: neither met nor unmet, and its form at best matches apart from declared refusals.
    DeclaredRefusal,
}

/// Obligation counts by state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ObligationTally {
    pub declared: usize,
    pub met: usize,
    pub unmet: usize,
    pub held: usize,
    pub unmeasured: usize,
    #[serde(skip_serializing_if = "crate::results::_helpers::uncredited::is_none")]
    pub uncredited: usize,
    #[serde(skip_serializing_if = "crate::results::_helpers::uncredited::is_none")]
    pub declared_refusal: usize,
    /// Met obligations whose credited, recorded cases are all rejections both engines share; counted, not deducted.
    #[serde(skip_serializing_if = "crate::results::_helpers::uncredited::is_none")]
    pub proved_by_rejection: usize,
}

/// The loaded link and list files, checked against the catalogue.
#[derive(Clone, Debug)]
pub struct ResultsFiles {
    pub links: LinksFile,
    pub not_translatable: NotTranslatableFile,
    pub declared_refusals: DeclaredRefusalsFile,
    pub review: ResultsReviewFile,
    /// SHA-256 of `form-links.toml`'s text.
    pub links_sha256: String,
    /// Every family's obligations, in file then declaration order.
    pub obligations: Vec<TranslationObligation>,
    /// The ids `retired-obligations.toml` withdraws.
    pub retired: BTreeSet<String>,
    /// Each form `argument-types.toml` lists, with the type families its first argument takes; empty without the file.
    pub argument_types: BTreeMap<String, BTreeSet<String>>,
    /// The constructs of the policy's divergences that let a result differ within ULPs: a statement matching only within ULPs counts for the forms they reach and neither for nor against its other forms. Empty until a policy is read, which charges every linked form.
    pub tolerance: BTreeSet<String>,
    /// The constructs of the policy's estimate divergences, a subset of `tolerance`: each form they reach reads at most as matching within its estimate.
    pub estimates: BTreeSet<String>,
    /// SHA-256 of the policy file `tolerance` comes from; empty without one.
    pub policy_sha256: String,
    /// The citations `unreached-citations.toml` lists, as `<obligation> <case>`: each counts unmet.
    pub unreached: BTreeSet<String>,
    /// The cases `unfitted-cases.toml` lists, as `<form> <case>`.
    pub unfitted: BTreeSet<String>,
    /// The form each translation case file names, by its path relative to the cases root.
    pub case_forms: BTreeMap<String, String>,
    /// The statement keys `moved-statements.toml` lists, from each old key to its new one.
    pub moved: BTreeMap<String, String>,
    /// The entries `corrected-forms.toml` lists.
    pub corrected_forms: Vec<CorrectedForm>,
    /// The entries `retired-statements.toml` lists.
    pub retired_statements: Vec<RetiredStatement>,
    /// The link subjects `unsigned-signoffs.toml` lists: each may stay unsigned.
    pub unsigned_signoffs: BTreeSet<String>,
    /// The forms `raising-forms.toml` lists: documented to raise, so no case of theirs returns rows.
    pub raising: Vec<RaisingForm>,
    /// The entries `rule-changes.toml` lists.
    pub rule_changes: Vec<RuleChange>,
    /// The groups `distinct-argument-exemptions.toml` lists.
    pub distinct_exemptions: DistinctExemptionsFile,
    /// The forms whose translation cases include one with two or more input columns, and none whose rows ever give two different non-NULL values.
    pub undistinct: BTreeSet<String>,
}

/// `distinct-argument-exemptions.toml`: forms whose cases never pass two different values through their input columns, each group with why its other cases still tell the arguments apart.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistinctExemptionsFile {
    #[serde(default, rename = "group")]
    pub groups: Vec<DistinctExemption>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DistinctExemption {
    /// A stable slug a reviewer's sign-off names.
    pub id: String,
    pub reason: String,
    pub forms: Vec<String>,
}

/// The input columns and rows of each case in a translation case file; other keys are read elsewhere.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct CaseRowsFile {
    #[serde(default)]
    pub case: Vec<CaseRows>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CaseRows {
    #[serde(default)]
    pub columns: Vec<toml::Value>,
    #[serde(default)]
    pub rows: Vec<Vec<toml::Value>>,
}

/// `rule-changes.toml`: changes to how the measure judges obligations, each binding the exact baselines it moves between.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleChangesFile {
    #[serde(default, rename = "change")]
    pub entries: Vec<RuleChange>,
}

/// One rule change: the SHA-256 of the baseline before it and after it, how many obligations go from met to unmet, how many forms from matching and how many from matching with declared refusals to unmet obligations, and why. Its sign-off subject is `rule-change:<id>`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RuleChange {
    pub id: String,
    pub base_sha256: String,
    pub head_sha256: String,
    pub obligations: usize,
    pub forms: usize,
    pub declared_forms: usize,
    pub reason: String,
}

/// `raising-forms.toml`: forms whose documented result is to raise. A type obligation of one of them is met by a matching error; every other form's needs a cited case that returns rows once any cited case only errors.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RaisingFormsFile {
    #[serde(default, rename = "form")]
    pub forms: Vec<RaisingForm>,
}

/// One form documented to raise: its catalogue source, which must be the form's own, and the page's sentence.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RaisingForm {
    pub id: String,
    pub source: String,
    pub quote: String,
}

/// `unsigned-signoffs.toml`: link sign-offs left unsigned for now.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsignedSignoffsFile {
    #[serde(default, rename = "unsigned")]
    pub entries: Vec<UnsignedSignoff>,
}

/// One link subject left unsigned: why, and the work whose sign-off removes the entry.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsignedSignoff {
    pub subject: String,
    pub reason: String,
    pub removed_by: String,
}

/// `corrected-forms.toml`: forms whose state at the base was an over-credit.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectedFormsFile {
    #[serde(default, rename = "corrected")]
    pub entries: Vec<CorrectedForm>,
}

/// One corrected form: the state the base credited it with, the fail-closed state it takes at the head, and why the base's state was wrong. Its sign-off subject is `corrected-form:<form>`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CorrectedForm {
    pub form: String,
    pub base: ResultState,
    pub head: ResultState,
    pub reason: String,
}

/// `retired-statements.toml`: recorded statement keys withdrawn for good.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetiredStatementsFile {
    #[serde(default, rename = "retired")]
    pub entries: Vec<RetiredStatement>,
}

/// One retired statement key and why its case was withdrawn. Its sign-off subject is `retired-statement:<key>`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RetiredStatement {
    pub key: String,
    pub reason: String,
}

/// `moved-statements.toml`: recorded statements whose case moved to another key with the same content.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MovedStatementsFile {
    #[serde(default, rename = "moved")]
    pub moves: Vec<MovedStatement>,
}

/// One moved statement: its key in the base and its key in the head.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MovedStatement {
    pub from: String,
    pub to: String,
}

/// `unreached-citations.toml`: citations whose case reaches no form of its obligation yet.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnreachedCitationsFile {
    #[serde(default, rename = "citation")]
    pub citations: Vec<UnreachedCitation>,
}

/// One listed citation: the obligation and the case it cites, as the obligation writes it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnreachedCitation {
    pub obligation: String,
    pub case: String,
}

/// `unfitted-cases.toml`: the cases whose parsed calls fit none of their own form's argument counts.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnfittedCasesFile {
    #[serde(default, rename = "case")]
    pub cases: Vec<UnfittedCase>,
}

/// One unfitted case: the form its file names and the case, as an obligation cites it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnfittedCase {
    pub form: String,
    pub case: String,
}

/// `argument-types.toml`: for function names several forms share, the type families each form's first argument takes, so a typed call links only to its own forms.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArgumentTypesFile {
    #[serde(default, rename = "form")]
    pub forms: Vec<ArgumentTypes>,
}

/// One form and the type families of its first argument, as the dialect's converter names them.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArgumentTypes {
    pub id: String,
    pub first: Vec<String>,
}

/// A form's state over the recorded statements linked to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultState {
    /// Listed with a reason and signed off: outside the denominator.
    NotTranslatable,
    /// None of its statements is refused or differs, and at least one returns Snowflake's rows.
    Matching,
    /// As `Matching`, but some statement returns the rows only within a declared float tolerance.
    MatchingWithinUlps,
    /// The result requires a named opt-in outside the floating-point tolerance.
    MatchingWithOptIn,
    /// As `Matching`, but the source estimates its value, and some statement shows a recorded estimate differing within the documented bound. Wins over within ULPs; never counted as matching.
    MatchingWithinEstimate,
    /// As `Matching` once the statements of signed-off declared-refusal groups are set aside: DuckDB raises on those where the source returned rows. A form matching only within ULPs stays `MatchingWithinUlps`. Never counted as matching.
    MatchingWithDeclaredRefusals,
    /// None refused or differs, and none returns compared rows: only types or matching errors.
    SyntaxOnly,
    /// A refusal or guard raise names it, a linked statement cannot be judged, or every link is a signed conversion refusal.
    Refused,
    /// Its statements would match, but a required obligation is unmet or held.
    UnmetObligations,
    /// Its statements would match, but it declares no required obligation, so nothing shows it.
    NoObligations,
    /// At least one linked statement's replay differs from Snowflake's result: a bug.
    Differs,
    /// No statement links to it, or only signed groups including a runtime divergence link to it.
    Unmeasured,
}

/// One form's state and the statements behind it.
#[derive(Clone, Debug, Serialize)]
pub struct FormResult {
    pub id: String,
    pub family: String,
    pub state: ResultState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub classification: Option<Classification>,
    pub statements: usize,
    pub matching_statements: usize,
    /// Its required obligations that are not met, by id.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unmet_obligations: Vec<String>,
    /// The refusal codes of its statements, sorted and distinct.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub codes: Vec<String>,
}

/// Form counts, for the whole catalogue or one family.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FormTally {
    pub catalogued: usize,
    /// Recorded cases the links file leaves uncredited, beside the matching count; whole catalogue only.
    #[serde(skip_serializing_if = "crate::results::_helpers::uncredited::is_none")]
    pub uncredited_cases: usize,
    pub not_translatable: usize,
    /// Catalogued less signed-off not-translatable: the form figure's denominator.
    pub translatable: usize,
    pub matching: usize,
    pub matching_within_ulps: usize,
    pub matching_with_opt_in: usize,
    pub matching_within_estimate: usize,
    pub matching_with_declared_refusals: usize,
    pub syntax_only: usize,
    pub refused: usize,
    pub unmet_obligations: usize,
    pub no_obligations: usize,
    pub differs: usize,
    pub unmeasured: usize,
}

/// Statement counts by outcome; `recorded` is the statement figure's denominator.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct StatementTally {
    pub recorded: usize,
    /// Rows or errors matching Snowflake: the sum of the next three.
    pub matching: usize,
    /// DuckDB returned Snowflake's recorded rows.
    pub matching_rows: usize,
    /// DuckDB returned the recorded rows within a declared number of units in the last place.
    pub matching_within_ulps: usize,
    pub matching_with_opt_in: usize,
    /// DuckDB returned the exact value where the recorded estimate differs within its bound; not in `matching`.
    pub matching_within_estimate: usize,
    /// Both sides raised the same kind of error.
    pub matching_errors: usize,
    pub by_outcome: BTreeMap<StatementOutcome, usize>,
    /// Recorded statements that link to no catalogue form.
    pub unlinked: usize,
    /// Refused recorded statements whose refusal stopped at a setup statement: unproven, as their own statements never ran.
    pub refused_in_setup: usize,
}

/// One worklist entry: a gap to close, most urgent first.
#[derive(Clone, Debug, Serialize)]
pub struct WorkItem {
    /// `differs`, `refused` or `needs_receipt`.
    pub kind: String,
    /// The code and refused construct, or the statement reference.
    pub subject: String,
    /// Translatable forms this gap keeps from matching.
    pub forms: usize,
    pub statements: usize,
    /// Up to a few statement references.
    pub examples: Vec<String>,
}

/// The whole measure.
#[derive(Clone, Debug, Serialize)]
pub struct ResultsReport {
    /// Resolved links for the optional route export, outside the scored report.
    #[serde(skip)]
    pub case_forms: BTreeMap<String, BTreeSet<String>>,
    pub forms: FormTally,
    /// Separate from scoring: named conversion refusals can explain an unmeasured form.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assessed_forms: Option<FormTally>,
    pub families: BTreeMap<String, FormTally>,
    pub statements: StatementTally,
    /// Which link files and list entries carry a current sign-off.
    pub signed_off: Vec<String>,
    pub unsigned: Vec<String>,
    pub not_translatable: Vec<NotTranslatableGroup>,
    pub worklist: Vec<WorkItem>,
    /// Translatable query-result forms with no matching, refused or pending statement: the capture queue.
    pub capture_forms: Vec<String>,
    /// Translatable DDL, DML, session and utility forms with none, needing an effect receipt.
    pub effect_receipt_forms: Vec<String>,
    /// Statements that convert but have no compared result, the queue's re-captures.
    pub capture_statements: Vec<String>,
    pub unlinked_statements: Vec<String>,
    /// SHA-256 of the function-name index, which a `function-links` sign-off names.
    pub function_links_sha256: String,
    /// SHA-256 of the policy file whose ULP divergences name the constructs a within-ULP match is charged to.
    pub policy_sha256: String,
    pub form_results: Vec<FormResult>,
    pub statement_outcomes: BTreeMap<String, StatementOutcome>,
    pub obligations: ObligationTally,
    /// Each obligation's state, by id.
    pub obligation_states: BTreeMap<String, ObligationState>,
    /// Each obligation that is a declared refusal, with the credited cases it cites. Never written: the diff reads it to excuse only an obligation whose every such case left matching for its signed group in the same change.
    #[serde(skip)]
    pub declared_obligation_cases: BTreeMap<String, BTreeSet<String>>,
    /// Each held obligation's reason, and each unmeasured one's.
    pub held: BTreeMap<String, String>,
    pub unmeasured: BTreeMap<String, String>,
    /// Recorded translation cases no obligation cites; they meet no obligation.
    pub uncited_cases: Vec<String>,
    /// The obligation ids withdrawn in `retired-obligations.toml`.
    pub retired_obligations: BTreeSet<String>,
    /// The statements a signed declared-refusal group lists, each raising exactly that group's divergence.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub declared_refusals: BTreeSet<String>,
    /// The statements a signed declared convert-refusal group lists, each refused with exactly that group's code and construct; strict matching never counts them.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub declared_convert_refusals: BTreeSet<String>,
    /// The rejections credited back as matching because a signed declared convert-refusal group lists every valid case that kept them refused.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub credited_rejections: BTreeSet<String>,
    /// The listed citations whose case reaches no form of its obligation, as `<obligation> <case>`; each counts unmet.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unreached_citations: Vec<String>,
    /// The citations reaching their form only through its `[[cited_forms]]` group's shared keys, as `<obligation> <case>`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cited_form_citations: Vec<String>,
    /// The citations reaching their form only through `[[cited_forms]]` keys every effect case's setup holds, as `<obligation> <case>`: these tell the form apart from no other effect case's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub setup_key_citations: Vec<String>,
    /// The citations a `[[no_overload]]` group reaches, by function name, each as `<obligation> <case>`: one recorded no-matching-function error counted once, apart from ordinary citations.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub no_overload_citations: BTreeMap<String, Vec<String>>,
    /// Each case the links file leaves uncredited, with its reason.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub uncredited_cases: BTreeMap<String, UncreditedReason>,
    /// The entries `corrected-forms.toml` lists, signed or not.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub corrected_forms: Vec<CorrectedForm>,
    /// The entries `rule-changes.toml` lists, signed or not.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rule_changes: Vec<RuleChange>,
    /// The entries `retired-statements.toml` lists, signed or not.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub retired_statements: Vec<RetiredStatement>,
    /// The link subjects `unsigned-signoffs.toml` lists.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unsigned_signoffs: Vec<String>,
    /// The recorded calls two forms of their name both fit, by statement, each as `NAME/<count>`: they credit neither form.
    pub ambiguous_calls: BTreeMap<String, BTreeSet<String>>,
    /// The parsed calls no form their statement links by name fits, by statement, each as `NAME/<count>`: they credit no form.
    pub unfitted_calls: BTreeMap<String, BTreeSet<String>>,
}

/// `results-baseline.json`: every statement's outcome and every form's state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResultsBaseline {
    pub format: String,
    pub statements: BTreeMap<String, StatementOutcome>,
    pub forms: BTreeMap<String, ResultState>,
    /// Absent from baselines written before obligations were read.
    #[serde(default)]
    pub obligations: BTreeMap<String, ObligationState>,
    /// The withdrawn obligation ids; dropping any other obligation regresses.
    #[serde(default)]
    pub retired: BTreeSet<String>,
    /// The statements raising their signed declared-refusal group's divergence; leaving matching for that raise is declared, not a regression.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub declared_refusals: BTreeSet<String>,
    /// The statements convert refused with exactly their signed declared convert-refusal group's code and construct, beside its recorded receipts; leaving matching for that refusal is declared, not a regression. Never written, so no baseline changes for it: the diff reads only the measured head's.
    #[serde(skip)]
    pub declared_convert_refusals: BTreeSet<String>,
    /// Each obligation that is a declared refusal, with the credited cases it cites; leaving met for that is no regression only where every one of them left matching for its signed group in the same change. Never written: the diff reads only the measured head's.
    #[serde(skip)]
    pub declared_obligation_cases: BTreeMap<String, BTreeSet<String>>,
    /// The listed unreached citations; a later baseline may only drop entries. Absent before they were tracked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreached_citations: Option<BTreeSet<String>>,
    /// The link subjects `unsigned-signoffs.toml` lists; a later baseline may only drop entries. Absent before they were tracked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsigned_signoffs: Option<BTreeSet<String>>,
    /// Each form a signed not-translatable group lists, with the group's id. Absent before they were tracked.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub not_translatable: BTreeMap<String, String>,
    /// The corrected forms a reviewer signed off; leaving its base state for exactly its fail-closed head state is no regression. Never written: the diff reads only the measured head's.
    #[serde(skip)]
    pub corrected_forms: Vec<CorrectedForm>,
    /// The rule changes a reviewer signed off; each excuses exactly the move between the two baselines it names. Never written, so a baseline's SHA-256 never depends on them: the diff reads only the measured head's.
    #[serde(skip)]
    pub rule_changes: Vec<RuleChange>,
    /// The statement keys a signed `retired-statements.toml` entry withdraws; a later baseline may only add keys, and records no statement with one.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub retired_statements: BTreeSet<String>,
}

/// How a report differs from the baseline.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ResultsDiff {
    /// Drops out of matching, or from refused to differs; these fail the gate.
    pub regressions: Vec<String>,
    /// Statements leaving matching for exactly their signed declared-refusal group's raise, or their signed declared convert-refusal group's refusal.
    pub declared: Vec<String>,
    /// Every other change; the baseline must be re-recorded to hold them.
    pub changes: Vec<String>,
    /// Signed corrected forms whose base state the base does not record: they excuse nothing and are for deleting.
    pub inert: Vec<String>,
}
