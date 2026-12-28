use std::collections::BTreeMap;
use std::process::ExitCode;

use crate::results::models::{
    ObligationState, RecordedStatement, ResultState, ResultsBaseline, StatementOutcome,
};

/// COUNT_IF's statements beside its cited matching case, the declared refusals and sign-offs, and COUNT_IF's state or a fragment of the problem.
pub(crate) struct DeclaredRefusalTestCase {
    pub(crate) description: &'static str,
    /// Each extra statement's reference, outcome and codes.
    pub(crate) statements: Vec<(&'static str, StatementOutcome, Vec<String>)>,
    pub(crate) declared: String,
    pub(crate) review: String,
    /// COUNT_IF's state with the matching and matching-with-declared-refusals form counts, `None` when measuring fails.
    pub(crate) expected_state: Option<(ResultState, usize, usize)>,
    /// A fragment of the problem measuring reports, empty when it measures.
    pub(crate) expected_problem: &'static str,
}

/// COUNT_IF's statements beside its cited matching case, as reference, outcome, code and refused construct; the declared refusals and sign-offs; and what measuring gives or a fragment of the problem.
pub(crate) struct ConvertRefusalTestCase {
    pub(crate) description: &'static str,
    pub(crate) statements: Vec<(&'static str, StatementOutcome, &'static str, &'static str)>,
    pub(crate) declared: String,
    pub(crate) review: String,
    /// COUNT_IF's state, the matching and matching-with-declared-refusals form counts, and the statements set aside by divergence and by convert-refusal groups; `None` when measuring fails.
    pub(crate) expected: Option<(ResultState, usize, usize, usize, usize)>,
    /// A fragment of the problem measuring reports, empty when it measures.
    pub(crate) expected_problem: &'static str,
}

/// The cases COUNT_IF's one required obligation cites, beside its matching case and a raise of the declared divergence; the review file, empty when the group is unsigned; and the obligation's and the form's states.
pub(crate) struct DeclaredObligationTestCase {
    pub(crate) description: &'static str,
    pub(crate) cited: Vec<&'static str>,
    pub(crate) review: String,
    pub(crate) expected_states: (ObligationState, ResultState),
}

pub(crate) struct ConversionLinksTestCase {
    pub(crate) description: &'static str,
    pub(crate) key: &'static str,
    pub(crate) matches: Vec<RecordedStatement>,
    pub(crate) expected_form: (ResultState, usize),
}

pub(crate) struct LimitTestCase {
    pub(crate) description: &'static str,
    pub(crate) review: String,
    pub(crate) expected_limit: bool,
}

/// COUNT_IF's statements, as reference, outcome, code and refused construct; the cases its one required obligation cites; the review file, empty when the convert-refusal group of its refused statement is unsigned; and the obligation's and the form's states.
pub(crate) struct RefusalObligationTestCase {
    pub(crate) description: &'static str,
    pub(crate) statements: Vec<(&'static str, StatementOutcome, &'static str, &'static str)>,
    pub(crate) cited: Vec<&'static str>,
    pub(crate) review: String,
    pub(crate) expected_states: (ObligationState, ResultState),
}

pub(crate) struct CreditedRejectionTestCase {
    pub(crate) description: &'static str,
    /// The valid cases verify names as keeping the rejection refused.
    pub(crate) siblings: &'static [&'static str],
    /// The declared-refusals file and the review file.
    pub(crate) declared: String,
    pub(crate) review: String,
    /// The rejection's outcome.
    pub(crate) expected_outcome: StatementOutcome,
    /// COUNT_IF's state.
    pub(crate) expected_state: ResultState,
}

/// A form's state in the base and head baselines, and whether the change regresses.
pub(crate) struct FormStateDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) base: ResultState,
    pub(crate) head: ResultState,
    pub(crate) expected_regression: bool,
}

/// The outcomes of the statements calling COUNT_IF, and the state its form must take.
pub(crate) struct FormStateTestCase {
    pub(crate) description: &'static str,
    pub(crate) outcomes: &'static [StatementOutcome],
    /// Writes the not-translatable list for COUNT_IF's form, or nothing.
    pub(crate) list: fn(&str) -> String,
    /// Writes a reviewer's sign-off of that list, or nothing.
    pub(crate) review: fn(&str) -> String,
    pub(crate) expected_state: ResultState,
    /// The form figure's denominator: catalogued forms less signed-off listed ones.
    pub(crate) expected_translatable: usize,
}

/// Translation files the measure must refuse, and a fragment of the problem it reports.
pub(crate) struct RefusalTestCase {
    pub(crate) description: &'static str,
    pub(crate) links: &'static str,
    pub(crate) constructs: &'static [&'static str],
    pub(crate) expected_problem: &'static str,
}

/// DuckDB functions a signed-off not-translatable group says DuckDB lacks, and how many the pinned DuckDB catalogue has.
pub(crate) struct AbsentFunctionTestCase {
    pub(crate) description: &'static str,
    pub(crate) absent: &'static [&'static str],
    pub(crate) expected_stale: usize,
}

/// A statement matching a signed-off not-translatable form, and the problem reported.
pub(crate) struct ListedMatchTestCase {
    pub(crate) description: &'static str,
    pub(crate) outcome: StatementOutcome,
    pub(crate) expected_problem: &'static str,
}

/// The constructs of a refused IFF statement, and the states of the forms it links to.
pub(crate) struct LinkTestCase {
    pub(crate) description: &'static str,
    pub(crate) refused_constructs: &'static [&'static str],
    pub(crate) expected_iff: (ResultState, usize),
    pub(crate) expected_top: ResultState,
    /// Forms the worklist's first refusal keeps from matching.
    pub(crate) expected_blocked_forms: usize,
    /// Forms the pending COUNT_IF statement's needs_receipt item keeps from matching.
    pub(crate) expected_pending_forms: usize,
}

/// The constructs a statement's refusal names, and the state IFF's form must take.
pub(crate) struct FixtureRefusalTestCase {
    pub(crate) description: &'static str,
    /// The keys only the input fixture uses, as the reader records them.
    pub(crate) fixture: &'static [&'static str],
    pub(crate) expected_count_if: ResultState,
    pub(crate) expected_iff: ResultState,
}

pub(crate) struct RefusedStatementTestCase {
    pub(crate) description: &'static str,
    /// Whether the refusal stopped at a setup statement, and that statement's own keys; `None` when verify could not tell.
    pub(crate) stopped: Option<(bool, &'static [&'static str])>,
    pub(crate) expected_count_if: ResultState,
    pub(crate) expected_iff: ResultState,
    pub(crate) expected_select: ResultState,
    pub(crate) expected_refused_in_setup: usize,
}

pub(crate) struct RefusedConstructTestCase {
    pub(crate) description: &'static str,
    pub(crate) refused: &'static [&'static str],
    pub(crate) expected_count_if: ResultState,
    pub(crate) expected_iff: ResultState,
    /// The query shell's form, which both statements use.
    pub(crate) expected_select: ResultState,
}

/// One statement calling COUNT_IF in the query shell beside a matching IFF statement, recorded with `outcome` and, when the stored result says so, an environment fault.
pub(crate) struct EnvironmentFaultTestCase {
    pub(crate) description: &'static str,
    pub(crate) outcome: StatementOutcome,
    pub(crate) environment_fault: Option<&'static str>,
    pub(crate) constructs: &'static [&'static str],
    pub(crate) expected_count_if: ResultState,
    /// The query shell's form, which both statements use.
    pub(crate) expected_select: ResultState,
}

/// A statement using `constructs` and refusing one construct, recorded or pending, beside a matching IFF statement, and the state `form` takes.
pub(crate) struct PendingRefusalTestCase {
    pub(crate) description: &'static str,
    pub(crate) outcome: StatementOutcome,
    pub(crate) constructs: &'static [&'static str],
    pub(crate) refused: &'static str,
    pub(crate) form: &'static str,
    pub(crate) expected_state: ResultState,
}

/// A signed aggregate result and the grouping clause surrounding it.
pub(crate) struct SignedFunctionTestCase {
    pub(crate) description: &'static str,
    pub(crate) function: Option<&'static str>,
    pub(crate) constructs: &'static [&'static str],
    pub(crate) expected_grouped: usize,
}

/// The constructs a policy lets differ within ULPs, those of a statement matching only within ULPs beside COUNT_IF's exactly matching cited case, and what COUNT_IF and IFF show.
pub(crate) struct ToleranceTestCase {
    pub(crate) description: &'static str,
    pub(crate) tolerance: &'static [&'static str],
    pub(crate) within_ulps: &'static [&'static str],
    /// Whether COUNT_IF's exactly matching case, and the obligation citing it, are there too.
    pub(crate) exact: bool,
    /// COUNT_IF's state and linked statement count.
    pub(crate) expected_count_if: (ResultState, usize),
    /// IFF's linked statement count.
    pub(crate) expected_iff: usize,
}

/// A policy's text, and the constructs it lets differ within ULPs and the problem it raises, empty for none.
pub(crate) struct PolicyToleranceTestCase {
    pub(crate) description: &'static str,
    pub(crate) policy: &'static str,
    pub(crate) expected_constructs: &'static [&'static str],
    pub(crate) expected_problem: &'static str,
}

/// A tolerance construct, and the problem the measure fails with.
pub(crate) struct ToleranceProblemTestCase {
    pub(crate) description: &'static str,
    pub(crate) tolerance: &'static str,
    pub(crate) expected_problem: &'static str,
}

/// The outcome and codes `DIVERGED` moves to from matching, the declared refusals and sign-offs measured beside it, and how the diff must file the move.
pub(crate) struct DeclaredDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) head: (StatementOutcome, Vec<String>),
    pub(crate) declared: String,
    pub(crate) review: String,
    /// The statement's line is filed as declared, not as a regression.
    pub(crate) expected_declared: bool,
}

/// A head measuring a statement that matched at the base, with declared-refusal and review files, and how the diff must file it: as declared, as a regression, or not at all for a measure problem.
pub(crate) struct ConvertRefusalDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) head: Vec<(&'static str, StatementOutcome, &'static str, &'static str)>,
    /// The cases COUNT_IF's one obligation cites.
    pub(crate) cited: &'static [&'static str],
    pub(crate) declared: String,
    pub(crate) review: String,
    /// The statement's declared and regression line counts and the diff's regressions in all (the statement's, its obligation's and its form's), or none where the head's measure fails.
    pub(crate) expected_counts: Option<(usize, usize, usize)>,
    /// A problem the head's measure reports, empty where it measures.
    pub(crate) expected_problem: &'static str,
}

/// A statement's reference and outcome, refused with its code on its construct.
pub(crate) type RefusedStatement = (&'static str, StatementOutcome, &'static str, &'static str);

/// One side of a diff: its statements, the cases COUNT_IF's one obligation cites, and its declared-refusal and review files.
pub(crate) type MeasuredSide = (
    Vec<RefusedStatement>,
    &'static [&'static str],
    (String, String),
);

/// A base and a head, each with its cases COUNT_IF's one obligation cites and its signed convert-refusal group, and whether the obligation's change regresses.
pub(crate) struct DeclaredObligationDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) base: MeasuredSide,
    pub(crate) head: MeasuredSide,
    pub(crate) expected_regresses: bool,
}

/// A head listing the statement as declared, its outcome there after matching, and how the diff must file it.
pub(crate) struct DeclaredListingTestCase {
    pub(crate) description: &'static str,
    pub(crate) head: StatementOutcome,
    /// The regressions and declared lines the diff reports.
    pub(crate) expected_counts: (usize, usize),
}

/// A statement's outcome in the baseline and now, and whether the change regresses.
pub(crate) struct DiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) base: Option<StatementOutcome>,
    pub(crate) head: Option<StatementOutcome>,
    pub(crate) expected_regression: bool,
}

/// A `LENGTH` statement's outcome, calls and argument types, and the forms it links or the problem.
pub(crate) struct TypedCallTestCase {
    pub(crate) description: &'static str,
    pub(crate) outcome: StatementOutcome,
    /// The statement's constructs: `BY_NAME`, or `SPELLED` to reach LENGTH only through a keyword spelling's `[[link]]`.
    pub(crate) constructs: &'static [&'static str],
    pub(crate) calls: &'static [(&'static str, &'static [&'static str])],
    pub(crate) argument_types: &'static str,
    pub(crate) expected_forms: Result<&'static [&'static str], &'static str>,
}

/// The `[[within]]` entries beside the links, one statement calling GREATEST with its outcome, refused key and column types, and each GREATEST form it reaches with that form's state.
pub(crate) struct TypedWithinTestCase {
    pub(crate) description: &'static str,
    pub(crate) withins: &'static [&'static str],
    pub(crate) outcome: StatementOutcome,
    pub(crate) refused: &'static [&'static str],
    pub(crate) column_types: &'static [&'static str],
    pub(crate) expected_forms: &'static [(&'static str, ResultState)],
}

/// The `[[within]]` entries beside the links, and the number form's state and statement count beside a date refusal.
pub(crate) struct TypedRefusalTestCase {
    pub(crate) description: &'static str,
    pub(crate) withins: &'static [&'static str],
    pub(crate) expected_number_form: Option<(ResultState, usize)>,
}

/// One `[[within]]` entry's text, and the problem loading it, if any.
pub(crate) struct WithinTypesLoadTestCase {
    pub(crate) description: &'static str,
    pub(crate) within: &'static str,
    pub(crate) expected_problem: Option<&'static str>,
}

/// The type of a GREATEST statement's one column, the argument types of each GREATEST call it records, and the problem measuring it gives, if any.
pub(crate) struct CallTypesTestCase {
    pub(crate) description: &'static str,
    /// The `[[within]]` entries beside `LINKS`.
    pub(crate) withins: &'static [&'static str],
    pub(crate) column_type: &'static str,
    pub(crate) calls: &'static [&'static [&'static str]],
    pub(crate) expected_problem: Option<&'static str>,
}

/// The types of a GREATEST statement's columns, one per column, and the problem measuring it gives, if any.
pub(crate) struct MixedTypesTestCase {
    pub(crate) description: &'static str,
    pub(crate) column_types: &'static [&'static str],
    pub(crate) expected_problem: Option<&'static str>,
}

/// The keys of one statement calling SUM, REGR_SYY, EXTRACT or CURRENT_DATE, and the forms it credits.
pub(crate) struct CallShapeTestCase {
    pub(crate) description: &'static str,
    pub(crate) constructs: &'static [&'static str],
    pub(crate) expected_forms: &'static [&'static str],
}

/// An obligation file the loader must refuse, and a fragment of the problem it reports.
pub(crate) struct ObligationLoadTestCase {
    pub(crate) description: &'static str,
    pub(crate) obligations: String,
    /// The retired-obligations file, or nothing.
    pub(crate) retired: &'static str,
    pub(crate) expected_problem: &'static str,
}

/// IFF's form listed as cited or not, its obligations and statements, and the state it must take or the load problem.
pub(crate) struct CitedFormTestCase {
    pub(crate) description: &'static str,
    /// The `[[cited_forms]]` sections appended to the fixture links.
    pub(crate) cited: &'static str,
    pub(crate) obligations: String,
    /// The outcomes of IFF's cases t001 and t002, which call no function a construct key links.
    pub(crate) outcomes: [StatementOutcome; 2],
    /// The refused construct keys of t001, which it also uses.
    pub(crate) refused: &'static [&'static str],
    /// The form's state, or none when loading fails.
    pub(crate) expected_state: Option<ResultState>,
    /// Text the load problems hold, empty when there are none.
    pub(crate) expected_problem: &'static str,
}

/// COUNT_IF's obligation citing two cases with these outcomes, the raising forms, and its state or a problem.
pub(crate) struct ErrorOnlyTypeTestCase {
    pub(crate) description: &'static str,
    pub(crate) kind: &'static str,
    pub(crate) outcomes: [StatementOutcome; 2],
    pub(crate) raising: &'static str,
    /// The results sign-offs: the raising entry's, or none.
    pub(crate) review: fn() -> String,
    /// The second case's constructs, and the constructs the policy lets differ within ULPs.
    pub(crate) constructs: (&'static [&'static str], &'static [&'static str]),
    /// The obligation's state, or none when measuring fails.
    pub(crate) expected_state: Option<ObligationState>,
    /// Text the problems hold, empty when there are none.
    pub(crate) expected_problem: &'static str,
}

/// COUNT_IF's one obligation, citing a case recorded with `cited_outcome` beside a matching statement, and its state and the count of obligations only a shared rejection proves.
pub(crate) struct ExpectsTestCase {
    pub(crate) description: &'static str,
    pub(crate) obligations: String,
    pub(crate) cited_outcome: StatementOutcome,
    pub(crate) expected_outcome: (ObligationState, usize),
}

/// COUNT_IF's obligations, its cited case's outcome beside a matching statement, and the states.
pub(crate) struct ObligationStateTestCase {
    pub(crate) description: &'static str,
    pub(crate) cited_outcome: StatementOutcome,
    /// The outcome of the form's other, uncited statement.
    pub(crate) other_outcome: StatementOutcome,
    pub(crate) obligations: String,
    pub(crate) expected_form: ResultState,
    /// Each obligation's state, in id order.
    pub(crate) expected_states: Vec<ObligationState>,
}

/// The results command over an obligation file, and its exit and JSON buckets.
pub(crate) struct ObligationsCliTestCase {
    pub(crate) description: &'static str,
    /// The functions obligation file, or no obligations directory at all.
    pub(crate) obligations: Option<String>,
    /// The `unsigned-signoffs.toml` text: both link subjects listed, or neither.
    pub(crate) unsigned: &'static str,
    pub(crate) expected_exit: ExitCode,
    /// Met, held and unmeasured obligations in the report, and obligations in the baseline.
    pub(crate) expected_buckets: Option<(u64, u64, u64, u64)>,
}

/// One obligation's state before and after, and how many regressions the diff reports.
pub(crate) struct ObligationDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) before: ObligationState,
    /// None when the head drops the obligation.
    pub(crate) after: Option<ObligationState>,
    /// Whether the head's retired-obligations.toml lists it.
    pub(crate) retired: bool,
    pub(crate) expected_regressions: usize,
}

/// Where `syntax-coverage results` reads its cases, beside stale local copies of both kinds.
pub(crate) struct ResultsRootsTestCase {
    pub(crate) description: &'static str,
    /// The recorded syntax cases' root, under the test directory.
    pub(crate) evidence: &'static str,
    /// The recorded translation cases' root, under the test directory.
    pub(crate) cases: &'static str,
    /// The `unsigned-signoffs.toml` text: both link subjects listed, or neither.
    pub(crate) unsigned: &'static str,
    pub(crate) expected_exit: ExitCode,
}

/// The arguments after `syntax-coverage results`, and whether they parse.
pub(crate) struct ResultsArgumentsTestCase {
    pub(crate) description: &'static str,
    pub(crate) arguments: &'static [&'static str],
    pub(crate) expected_parses: bool,
}

/// The microsecond re-recordings beside a suite, and the problems binding a statement's receipt gives.
pub(crate) struct MicrosecondReceiptTestCase {
    pub(crate) description: &'static str,
    /// The Arrow bytes of the `results` and `repeats` re-recordings; `None` leaves one out.
    pub(crate) recorded: [Option<&'static [u8]>; 2],
    /// Bytes the `repeats` metadata names instead of its own Arrow file's.
    pub(crate) repeat_names: Option<&'static [u8]>,
    pub(crate) expected_problems: Vec<&'static str>,
}

/// A change to a fresh effect receipt, and the problem the checker reports.
pub(crate) struct EffectReceiptTestCase {
    pub(crate) description: &'static str,
    pub(crate) change: fn(&std::path::Path, &mut serde_json::Value),
    pub(crate) expected_problem: Option<&'static str>,
}

/// Whether a DML form's one linked statement carries an effect citation, and the form's state.
pub(crate) struct EffectFormTestCase {
    pub(crate) description: &'static str,
    pub(crate) effect: bool,
    pub(crate) outcome: StatementOutcome,
    /// The DML obligations file: one declaring an effect obligation of the form, or none.
    pub(crate) obligations: &'static str,
    pub(crate) expected_statements: usize,
}

/// An `[[uncredited]]` section over COUNT_IF's cases t001 and t009, their outcomes, and the form's state or the problem.
pub(crate) struct UncreditedTestCase {
    pub(crate) description: &'static str,
    /// The `[[uncredited]]` sections appended to the fixture links.
    pub(crate) uncredited: &'static str,
    pub(crate) obligations: String,
    /// The outcome of t001, which the section lists, and its codes.
    pub(crate) listed: (StatementOutcome, &'static [&'static str]),
    /// The outcome of t009, the case an obligation of the same kind may cite as a stand-in.
    pub(crate) stand_in: StatementOutcome,
    /// The form's state, or none when loading or measuring fails.
    pub(crate) expected_state: Option<ResultState>,
    /// The uncredited cases and uncredited obligations the report counts.
    pub(crate) expected_uncredited: (usize, usize),
    /// Text the problems hold, empty when there are none.
    pub(crate) expected_problem: &'static str,
}

/// COUNT_IF's listed case t001 recorded twice, in order, and the problem the measure reports.
pub(crate) struct RepeatedUncreditedTestCase {
    pub(crate) description: &'static str,
    /// The outcomes and codes of t001's two statements, in the order the statements file lists them.
    pub(crate) recorded: [(StatementOutcome, &'static [&'static str]); 2],
    pub(crate) expected_problem: &'static str,
}

/// IFF's form linked as a shell by `spelling:identifier`: its cited case and one other statement, each an outcome with refused keys, and IFF's state or a fragment of the problem.
pub(crate) struct ShellLinkTestCase {
    pub(crate) description: &'static str,
    /// Links added to the fixture's, after the shell link.
    pub(crate) links: &'static str,
    pub(crate) obligations: String,
    /// IFF's cited case, which uses an identifier and the select.
    pub(crate) cited: (StatementOutcome, &'static [&'static str]),
    /// Another statement: its outcome, constructs and refused keys.
    pub(crate) other: (
        StatementOutcome,
        &'static [&'static str],
        &'static [&'static str],
    ),
    pub(crate) expected_state: Option<ResultState>,
    pub(crate) expected_problem: &'static str,
}

/// A statement beside COUNT_IF's matching case, absent or with its outcome in the base, raising in the head under the given declared refusals and sign-offs, and how many form regressions the diff reports, or `Err` when the measure refuses the files.
pub(crate) struct DeclaredFormTestCase {
    pub(crate) description: &'static str,
    pub(crate) base: Option<StatementOutcome>,
    pub(crate) head: (StatementOutcome, Vec<String>),
    pub(crate) files: (String, String),
    pub(crate) expected_form_regressions: Result<usize, ()>,
}

/// The construct a signed convert-refusal group refuses, the key its refused statement is charged to, and COUNT_IF's obligation state and form state and statement count.
pub(crate) struct RefusalElsewhereTestCase {
    pub(crate) description: &'static str,
    pub(crate) key: &'static str,
    pub(crate) expected_states: (ObligationState, Option<(ResultState, usize)>),
}

/// A cited COUNT_IF case, the links and listed citations it is measured with, and the cited obligation's state or a problem naming the text.
pub(crate) struct UnreachedCitationTestCase<'a> {
    pub(crate) description: &'static str,
    pub(crate) statement: RecordedStatement,
    pub(crate) links: &'a str,
    pub(crate) listed: &'static str,
    pub(crate) expected_state: Result<Option<ObligationState>, &'static str>,
}

/// Two baselines' listed unreached citations, and how many regressions and changes the diff finds.
pub(crate) struct UnreachedListTestCase {
    pub(crate) description: &'static str,
    pub(crate) base: ResultsBaseline,
    pub(crate) head: ResultsBaseline,
    pub(crate) expected_counts: (usize, usize),
}

/// The statements of the base and of the head, each a key and its outcome, diffed with `old#t001` listed as moved to `new#t001`: the regression and change counts, and a reason the regressions name.
pub(crate) struct MovedStatementTestCase {
    pub(crate) description: &'static str,
    pub(crate) base: &'static [(&'static str, StatementOutcome)],
    pub(crate) head: &'static [(&'static str, StatementOutcome)],
    pub(crate) expected_counts: (usize, usize),
    pub(crate) expected_reason: &'static str,
}

/// A form's state at the base and at the head, and the not-translatable group listing it at each, if any: the diff's regression and change counts.
pub(crate) struct NotTranslatableDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) base_state: ResultState,
    pub(crate) base_group: Option<&'static str>,
    pub(crate) head_state: ResultState,
    pub(crate) head_group: Option<&'static str>,
    pub(crate) expected_counts: (usize, usize),
}

/// The sign-offs of a group listing COUNT_IF, and the forms the recorded baseline lists as not translatable.
pub(crate) struct NotTranslatableBaselineTestCase {
    pub(crate) description: &'static str,
    pub(crate) review: String,
    pub(crate) expected_listed: BTreeMap<String, String>,
}

/// A cited_forms group keyed `key`, and how many citations count as distinct and as held by every effect setup.
pub(crate) struct SetupKeyTestCase {
    pub(crate) description: &'static str,
    pub(crate) key: &'static str,
    pub(crate) expected_counts: (usize, usize),
}

/// The statements and `[[no_overload]]` groups measured, and COUNT_IF's obligation state with its no-overload citation count, or a problem's text.
pub(crate) struct NoOverloadTestCase {
    pub(crate) description: &'static str,
    pub(crate) statements: Vec<RecordedStatement>,
    pub(crate) groups: &'static str,
    /// The cited obligation's kind, as obligations files spell it.
    pub(crate) kind: &'static str,
    pub(crate) expected_result: Result<(ObligationState, usize), &'static str>,
}

/// A form's state at the base and at the head, and the signed corrected form's listed base and head states: the diff's regression, change and inert counts.
pub(crate) struct CorrectedFormDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) base_state: ResultState,
    pub(crate) head_state: ResultState,
    pub(crate) listed: (ResultState, ResultState),
    pub(crate) expected_counts: (usize, usize, usize),
}

/// The sign-offs of a corrected COUNT_IF, and whether the recorded baseline holds the entry.
pub(crate) struct CorrectedFormBaselineTestCase {
    pub(crate) description: &'static str,
    pub(crate) review: String,
    pub(crate) expected_held: bool,
}

/// Three matching forms leaving matching in one diff: `f.listed` for a signed not-translatable group, listed there at the base or not; `f.corrected` for refused under a signed corrected form; `f.both` for not translatable under both. The diff's regression, change and inert counts.
pub(crate) struct BothRulesDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) listed_at_base: Option<&'static str>,
    pub(crate) expected_counts: (usize, usize, usize),
}

/// The review and unsigned-list files, with `{form}` and `{function}` standing for the links' current SHA-256s, and a fragment of each link sign-off problem, in order.
pub(crate) struct LinkSignoffTestCase {
    pub(crate) description: &'static str,
    pub(crate) review: String,
    pub(crate) unsigned: String,
    pub(crate) expected_problems: &'static [&'static str],
}

/// An `unsigned-signoffs.toml` that fails to load, and a fragment of the problem.
pub(crate) struct UnsignedListTestCase {
    pub(crate) description: &'static str,
    pub(crate) unsigned: String,
    pub(crate) expected_problem: &'static str,
}

/// One statement's calls of a name whose catalogued forms take different argument counts, and the forms it credits, the calls it leaves ambiguous and the parsed calls no form fits.
pub(crate) struct ArityTestCase {
    pub(crate) description: &'static str,
    /// The forms of the name, each an id and its grammar.
    pub(crate) forms: &'static [(&'static str, &'static str)],
    /// Each call's name, argument count and whether a parser walk recorded it.
    pub(crate) calls: &'static [(&'static str, usize, bool)],
    pub(crate) expected_forms: &'static [&'static str],
    pub(crate) expected_ambiguous: &'static [&'static str],
    pub(crate) expected_unfitted: &'static [&'static str],
}

/// One measure against an `unfitted-cases.toml` list.
pub(crate) struct UnfittedCaseTestCase {
    pub(crate) description: &'static str,
    /// Each parsed call's name and argument count.
    pub(crate) calls: &'static [(&'static str, usize)],
    /// The statement's other constructs, and links beside the fixture's.
    pub(crate) constructs: &'static [&'static str],
    pub(crate) links: &'static str,
    /// The text of `unfitted-cases.toml`.
    pub(crate) listed: &'static str,
    /// The start of each problem the measure reports, in order.
    pub(crate) expected_problems: &'static [&'static str],
}

/// A base with a matching-error statement, a form in `base_form` and its obligation in `base_obligation`, a head with these states, and a signed rule change naming the given counts and the base's SHA-256 or another's: the diff's regression, change and inert counts.
pub(crate) struct RuleChangeDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) base_obligation: ObligationState,
    pub(crate) base_form: ResultState,
    pub(crate) head_statement: StatementOutcome,
    pub(crate) head_form: ResultState,
    pub(crate) head_obligation: ObligationState,
    /// Whether the entry names the base's SHA-256, rather than another baseline's.
    pub(crate) names_base: bool,
    /// The statements the measured head sets aside by signed convert-refusal groups, each with an obligation citing it, which no baseline records.
    pub(crate) head_set_aside: &'static [&'static str],
    /// The obligations, matching forms and forms matching with declared refusals the entry names as moving.
    pub(crate) counts: (usize, usize, usize),
    pub(crate) expected_counts: (usize, usize, usize),
}

/// The statements and retired keys of the base and of the head: the diff's regression and change counts.
pub(crate) struct RetiredStatementDiffTestCase {
    pub(crate) description: &'static str,
    pub(crate) base: &'static [(&'static str, StatementOutcome)],
    pub(crate) base_retired: &'static [&'static str],
    pub(crate) head: &'static [(&'static str, StatementOutcome)],
    pub(crate) head_retired: &'static [&'static str],
    pub(crate) expected_counts: (usize, usize),
}

/// The text of `retired-statements.toml` and of the review file: the retired keys the recorded baseline holds, or the load problems.
pub(crate) struct RetiredStatementBaselineTestCase {
    pub(crate) description: &'static str,
    pub(crate) listed: String,
    pub(crate) review: String,
    pub(crate) expected_retired: Result<Vec<&'static str>, Vec<&'static str>>,
}

/// The rows of COUNT_IF's two-column case, its exemption file and sign-offs, and the state the form takes or a fragment of the problem reported.
pub(crate) struct DistinctArgumentTestCase {
    pub(crate) description: &'static str,
    pub(crate) rows: &'static str,
    pub(crate) exemptions: &'static str,
    pub(crate) signed: bool,
    pub(crate) expected_state: Option<ResultState>,
    pub(crate) expected_problem: &'static str,
}

/// IFF's form in the given `[[cited_forms]]` groups, the keys its cited case t001 holds beside `node:column`, and the state it must take or the load problem.
pub(crate) struct CitedGroupsTestCase {
    pub(crate) description: &'static str,
    /// The `[[cited_forms]]` and `[[no_form]]` sections appended to the fixture links.
    pub(crate) cited: &'static str,
    pub(crate) keys: &'static [&'static str],
    /// The form's state, or none when loading fails.
    pub(crate) expected_state: Option<ResultState>,
    /// Text the load problems hold, empty when there are none.
    pub(crate) expected_problem: &'static str,
}

/// COUNT_IF as a form an estimate reaches: the outcomes of its statements beside its exactly matching cited case, and the state it takes.
pub(crate) struct EstimateFormTestCase {
    pub(crate) description: &'static str,
    pub(crate) others: &'static [StatementOutcome],
    pub(crate) expected_state: ResultState,
}
