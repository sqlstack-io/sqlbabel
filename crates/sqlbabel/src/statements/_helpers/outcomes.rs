//! A case's outcome from its verify verdict, with its refusal codes and refused constructs.

use std::collections::BTreeSet;

use sqlbabel_diagnostics::classification::models::ConstructFamily;
use sqlbabel_diagnostics::diagnostics::constants::{
    CODES, CONVERSION_BUDGET, DIVERGENCE_REFUSED, MISSING_RULE, NOT_EXPRESSIBLE, PARSE_FIDELITY,
    TYPE_CONDITION, UNRESOLVED_NAME,
};
use sqlbabel_diagnostics::provenance::models::Shape;
use sqlbabel_diagnostics::refusals::models::RefusalCategory;
use sqlbabel_evidence::cases::main::effect_parts::effect_parts;
use sqlbabel_evidence::cases::models::{CaseRole, LoadedCase};
use sqlbabel_evidence::constants::NO_EFFECT_RULE;
use sqlbabel_evidence::reverse::main::reverse_effect_parts::reverse_effect_parts;
use sqlbabel_evidence::verify::models::{
    CaseVerdict, Conversion, EffectConversion, ErrorCheck, Verdict,
};
use sqlbabel_evidence::verify::types::CaseConverter;
use sqlbabel_policy::policy::constants::{
    APPROXIMATE_RESULT, CLOCK_PRECISION, DIGEST_DIGITS, HASH_DIVERGENCE, INTERVAL_FIELDS,
    INTERVAL_RESULT, NANOSECOND_TRUNCATION, OPTIMIZER_STATISTICS, SIGNED_INTEGER_RESULT,
    UNORDERED_PICK,
};
use sqlbabel_policy::policy::models::EvidenceDialect;

use crate::analysis::constants::STATEMENT_REFUSAL;
use crate::statements::_helpers::clickhouse_spellings::clickhouse_effect_spellings;
use crate::statements::_helpers::constructs::{
    clickhouse_query_refusal, column_types, constructs, fixture_constructs, own_functions,
    own_keys, project_key, setup_constructs,
};
use crate::statements::constants::{CATEGORIES, FUNCTION_REASON_PREFIX, UNCODED};
use crate::statements::models::{Call, EffectCitation, Outcome, RefusedStatement, Statement};
use crate::statements::types::Judged;

/// One case's statement: its outcome, codes, refused and used constructs, and an effect case's citation.
pub(crate) fn case_statement(
    case: &LoadedCase,
    verdict: &CaseVerdict,
    converter: &dyn CaseConverter,
    (error_sqlstate, environment_fault): (Option<String>, Option<String>),
) -> Result<Statement, String> {
    let (outcome, codes, refused) = outcome(case, verdict, converter);
    let own = own_functions(case);
    let refused = match (&case.effect, &verdict.verdict) {
        (None, Verdict::Refused { reasons, .. })
            if case.source_dialect == EvidenceDialect::ClickHouse
                && reasons.len() == 1
                && (refused == ["node:from"] || refused == ["node:select"]) =>
        {
            let parsed = sqlbabel_parse::clickhouse::parse::main::parse::parse(&case.query_sql)
                .map_err(|error| format!("{}: {}", case.reference, error.message))?;
            clickhouse_query_refusal(&parsed, (&refused[0], &reasons[0]))
                .map_or(refused, |key| vec![key])
        }
        (Some(effect), Verdict::Refused { reasons, .. })
            if case.source_dialect == EvidenceDialect::ClickHouse
                && reasons == &[NO_EFFECT_RULE]
                && refused == [STATEMENT_REFUSAL]
                && !effect.statements.is_empty()
                && effect
                    .statements
                    .iter()
                    .all(|sql| !clickhouse_effect_spellings(sql).is_empty()) =>
        {
            clickhouse_effect_spellings(&case.query_sql)
                .into_iter()
                .collect()
        }
        _ => refused,
    };
    let refused: Vec<String> = refused
        .into_iter()
        .map(|key| project_key(key, &own))
        .collect();
    let constructs = constructs(case, &own)?;
    Ok(Statement {
        reference: verdict.reference.clone(),
        hash: verdict.hash.clone(),
        outcome,
        signed_result_function: signed_result_function(verdict, outcome),
        codes,
        fixture_constructs: fixture_constructs(case, &own, (&refused, &constructs)),
        refused_statement: matches!(verdict.verdict, Verdict::Refused { .. })
            .then(|| refused_statement(case, converter))
            .flatten(),
        refused,
        constructs,
        microsecond_receipt: verdict.microsecond_receipt.clone(),
        effect: if case.source_dialect == EvidenceDialect::Duckdb
            && verdict.verdict == Verdict::Pending
        {
            None
        } else {
            effect_citation(case, converter)
        },
        calls: calls(
            verdict,
            (
                converter.typed_calls(case),
                typed_calls_parsed(case.source_dialect),
            ),
        ),
        rejection_siblings: Vec::new(),
        setup_constructs: setup_constructs(case, &own),
        column_types: column_types(case),
        error_sqlstate,
        environment_fault,
    })
}

/// For an effect case conversion refuses, the statement the refusal stopped at: the last of the shortest run of its setup statements and statements under test, in order and without probes, whose conversion refuses with the same reasons and keys; `None` for a query case, one that converts, a refusal no run repeats, as one a probe raises, or one the empty run repeats, as a refusal of the whole case.
pub(crate) fn refused_statement(
    case: &LoadedCase,
    converter: &dyn CaseConverter,
) -> Option<RefusedStatement> {
    let effect = case.effect.as_ref()?;
    let EffectConversion::Refused {
        reasons,
        constructs,
    } = converter.convert_effect(case)
    else {
        return None;
    };
    let every: Vec<&String> = case.setup.iter().chain(&effect.statements).collect();
    let refuses_alike = |count: usize| {
        let mut run = case.clone();
        let setup = case.setup.len().min(count);
        run.setup.truncate(setup);
        if let Some(effect) = run.effect.as_mut() {
            effect.statements.truncate(count - setup);
            effect.state.clear();
        }
        matches!(
            converter.convert_effect(&run),
            EffectConversion::Refused { reasons: stopped, constructs: keys }
                if stopped == reasons && keys == constructs
        )
    };
    let last = (0..=every.len())
        .find(|count| refuses_alike(*count))?
        .checked_sub(1)?;
    Some(RefusedStatement {
        setup: last < case.setup.len(),
        keys: own_keys(case, every[last]),
    })
}

/// Whether `dialect`'s typed calls count as parsed calls. DuckDB's are recorded as rule shapes until DuckDB has an argument-types file and the measure types a call by a later argument: read as parsed, 605 calls of names several DuckDB forms share would fit two forms and credit neither.
fn typed_calls_parsed(dialect: EvidenceDialect) -> bool {
    dialect != EvidenceDialect::Duckdb
}

/// The function calls of a case, each once: the shapes of `fn:` constructs a converted case's provenance records, with the calls the converter `typed` apart from converting, which a parser walk recorded as written and which count as `parsed` calls where the dialect says so.
fn calls(verdict: &CaseVerdict, (typed, parsed): (Vec<(String, Vec<String>)>, bool)) -> Vec<Call> {
    let prefix = format!("{}:", ConstructFamily::Function.prefix());
    let calls: BTreeSet<Call> = verdict
        .provenance
        .iter()
        .flat_map(|provenance| provenance.shapes.values().flatten())
        .filter_map(|shape| call(shape, &prefix))
        .chain(typed.into_iter().map(|(name, arguments)| Call {
            name,
            arguments,
            parsed,
        }))
        .collect();
    calls.into_iter().collect()
}

/// A shape of a function construct, whose key starts with `prefix`, as the call it records.
fn call(shape: &Shape, prefix: &str) -> Option<Call> {
    let name = shape.construct.strip_prefix(prefix)?.to_owned();
    let arguments: Vec<String> = shape
        .arguments
        .iter()
        .map(|argument| argument.family.clone())
        .collect();
    Some(Call {
        name,
        arguments,
        parsed: false,
    })
}

/// The parts and counts an effect case's receipt must name: for a DuckDB case, the target's receipt of its conversion, which a refused conversion has none of; `None` for a query case.
pub(crate) fn effect_citation(
    case: &LoadedCase,
    converter: &dyn CaseConverter,
) -> Option<EffectCitation> {
    let effect = case.effect.as_ref()?;
    let parts = match case.source_dialect {
        EvidenceDialect::Duckdb => reverse_effect_parts(case, converter)?,
        _ => effect_parts(case)?,
    };
    Some(EffectCitation {
        statements_sha256: parts.statements_sha256,
        setup_sha256: parts.setup_sha256,
        state_sha256: parts.state_sha256,
        parameters_sha256: parts.parameters_sha256,
        statements: effect.statements.len(),
        probes: effect.state.len(),
    })
}

/// The outcome, codes and refused constructs of one case.
fn outcome(case: &LoadedCase, verdict: &CaseVerdict, converter: &dyn CaseConverter) -> Judged {
    let none = (Vec::new(), Vec::new());
    let (outcome, (codes, refused)) = match &verdict.verdict {
        Verdict::Failed { .. } => (Outcome::Differs, none),
        Verdict::Typed => (Outcome::ShapeOnly, none),
        Verdict::Unproven { .. } => (Outcome::Unproven, none),
        Verdict::Diverged { divergence, .. } => {
            (Outcome::DeclaredDivergence, diverged(verdict, divergence))
        }
        Verdict::Refused {
            reasons,
            constructs,
            snowflake_rejected,
        } => (
            match snowflake_rejected {
                true => Outcome::MatchingRejection,
                false => Outcome::Refused,
            },
            (codes(reasons, constructs), constructs.clone()),
        ),
        Verdict::Pending
            if case.source_dialect == EvidenceDialect::Duckdb && case.effect.is_some() =>
        {
            match converter.convert_effect(case) {
                EffectConversion::Converted { .. } => (Outcome::UnrecordedTranslates, none),
                EffectConversion::Refused {
                    reasons,
                    constructs,
                } => (
                    Outcome::UnrecordedRefused,
                    (codes(&reasons, &constructs), constructs),
                ),
            }
        }
        Verdict::Pending => match converter.convert(case) {
            Conversion::Converted { .. } => (Outcome::UnrecordedTranslates, none),
            Conversion::Refused {
                reasons,
                constructs,
            } => (
                Outcome::UnrecordedRefused,
                (codes(&reasons, &constructs), constructs.clone()),
            ),
        },
        Verdict::Passed => return passed(case, verdict),
        Verdict::WithinEstimate => (Outcome::MatchingWithinEstimate, (Vec::new(), Vec::new())),
    };
    (outcome, codes, refused)
}

/// Only attribute an opt-in to a function when no other difference could have required it.
fn signed_result_function(verdict: &CaseVerdict, outcome: Outcome) -> Option<String> {
    let differences = &verdict.provenance.as_ref()?.divergences;
    let keys = differences.get(SIGNED_INTEGER_RESULT)?;
    if !matches!(
        outcome,
        Outcome::MatchingWithOptIn | Outcome::UnrecordedTranslates
    ) || differences.len() != 1
        || keys.len() != 1
    {
        return None;
    }
    Some(keys.first()?.strip_prefix("fn:")?.to_ascii_uppercase())
}

/// A passed case's outcome: an opt-in divergence or a Snowflake-only or catalogue-only proof does not match.
fn passed(case: &LoadedCase, verdict: &CaseVerdict) -> Judged {
    let opt_in = verdict
        .provenance
        .as_ref()
        .and_then(|provenance| provenance.divergences.get(HASH_DIVERGENCE));
    if let Some(constructs) = opt_in {
        return (
            Outcome::Refused,
            vec![DIVERGENCE_REFUSED.to_owned()],
            constructs.iter().cloned().collect(),
        );
    }
    let catalogue_only = case.source_dialect == EvidenceDialect::Snowflake
        && case
            .effect
            .as_ref()
            .is_some_and(|effect| effect.state.iter().all(|probe| probe.table.is_none()));
    if catalogue_only || matches!(case.role, CaseRole::EquivalenceSource { .. }) {
        return (Outcome::ShapeOnly, Vec::new(), Vec::new());
    }
    let outcome = match &verdict.error_check {
        None if verdict.provenance.as_ref().is_some_and(|p| {
            [
                SIGNED_INTEGER_RESULT,
                INTERVAL_RESULT,
                INTERVAL_FIELDS,
                DIGEST_DIGITS,
                CLOCK_PRECISION,
                NANOSECOND_TRUNCATION,
                OPTIMIZER_STATISTICS,
                UNORDERED_PICK,
                APPROXIMATE_RESULT,
            ]
            .iter()
            .any(|key| p.divergences.contains_key(*key))
        }) =>
        {
            Outcome::MatchingWithOptIn
        }
        None if verdict.float64_ulps.is_some() => Outcome::MatchingWithinUlps,
        None => Outcome::Matching,
        Some(ErrorCheck::Agrees { .. }) => Outcome::MatchingError,
        Some(ErrorCheck::DivergenceRaise { divergence }) => {
            let (codes, refused) = diverged(verdict, divergence);
            return (Outcome::DeclaredDivergence, codes, refused);
        }
        Some(_) => Outcome::Differs,
    };
    (outcome, Vec::new(), Vec::new())
}

/// A guard's raise as a code, and the constructs conversion relied on the divergence for.
fn diverged(verdict: &CaseVerdict, divergence: &str) -> (Vec<String>, Vec<String>) {
    let constructs = verdict
        .provenance
        .as_ref()
        .and_then(|provenance| provenance.divergences.get(divergence))
        .map(|constructs| constructs.iter().cloned().collect())
        .unwrap_or_default();
    (vec![format!("divergence:{divergence}")], constructs)
}

/// The distinct codes of `reasons`, each read from the category its reason starts with.
fn codes(reasons: &[String], refused: &[String]) -> Vec<String> {
    let mut codes: BTreeSet<String> = BTreeSet::new();
    for reason in reasons {
        let reason = match reason.strip_prefix(FUNCTION_REASON_PREFIX) {
            Some(rest) => rest.split_once(": ").map_or(rest, |(_, rest)| rest),
            None => reason,
        };
        let category = CATEGORIES
            .iter()
            .find(|category| reason.starts_with(category.label()));
        codes.insert(
            category
                .map_or(UNCODED, |category| code_of(*category, refused))
                .to_owned(),
        );
    }
    codes.into_iter().collect()
}

/// The diagnostic code of `category`; a Snowflake rejection's is its refused construct's own.
fn code_of(category: RefusalCategory, refused: &[String]) -> &'static str {
    match category {
        RefusalCategory::ParseFidelity => PARSE_FIDELITY,
        RefusalCategory::MissingRule => MISSING_RULE,
        RefusalCategory::TypeCondition => TYPE_CONDITION,
        RefusalCategory::UnresolvedName => UNRESOLVED_NAME,
        RefusalCategory::NotExpressible => NOT_EXPRESSIBLE,
        RefusalCategory::ConversionBudget => CONVERSION_BUDGET,
        RefusalCategory::DivergenceRefused => DIVERGENCE_REFUSED,
        RefusalCategory::SnowflakeRejects | RefusalCategory::SourceRejects => {
            rejection_code(refused)
        }
    }
}

/// The code a Snowflake rejection's refused construct names, or the missing-rule code.
fn rejection_code(refused: &[String]) -> &'static str {
    for key in refused {
        let name: &str = key.split_once(':').map_or(key.as_str(), |(_, name)| name);
        for entry in CODES {
            if entry.name == name || entry.alias == Some(name) {
                return entry.code;
            }
        }
    }
    MISSING_RULE
}
