//! Functions no BigQuery SQL computes as DuckDB does, written as calls of the temporary JavaScript functions in `JAVASCRIPT_HELPERS`; the statement defines each one it calls.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::expressions::text::arity;
use crate::duckdb::conversion::_helpers::support::guards::doubled;
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::tree::outside_function;
use crate::duckdb::conversion::constants::{
    BIGINT_BITS, INT64_RAISE_DIVERGENCE, JAVASCRIPT_RULE, UINT_BITS,
};
use crate::duckdb::conversion::models::{DuckdbType, Emitted};

/// What a function's arguments must be for its JavaScript port to take them.
#[derive(Clone, Copy)]
enum Arguments {
    /// Two INTEGER operands for a HUGEINT binomial coefficient.
    Binomial,
    /// Two integers DuckDB binds to the function's BIGINT overload.
    Integers,
    /// Two texts.
    Texts,
    /// Two texts and an optional cutoff DuckDB casts to DOUBLE, 0 when absent.
    TextsAndCutoff,
    /// One DOUBLE and whether to return its log gamma.
    Gamma(&'static str),
    /// Two DOUBLEs.
    Doubles,
}

/// The call of `name`'s JavaScript port with converted arguments; `None` when `name` has none.
pub(crate) fn javascript_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let (helper, arguments, result) = match name {
        "binom" => ("sqlbabel_binom", Arguments::Binomial, DuckdbType::Hugeint),
        "gcd" | "greatest_common_divisor" => {
            ("sqlbabel_gcd", Arguments::Integers, DuckdbType::BIGINT)
        }
        "lcm" | "least_common_multiple" => {
            ("sqlbabel_lcm", Arguments::Integers, DuckdbType::BIGINT)
        }
        "damerau_levenshtein" => (
            "sqlbabel_damerau_levenshtein",
            Arguments::Texts,
            DuckdbType::BIGINT,
        ),
        "jaro_similarity" => (
            "sqlbabel_jaro_similarity",
            Arguments::TextsAndCutoff,
            DuckdbType::Double,
        ),
        "jaro_winkler_similarity" => (
            "sqlbabel_jaro_winkler_similarity",
            Arguments::TextsAndCutoff,
            DuckdbType::Double,
        ),
        "gamma" => (
            "sqlbabel_gamma",
            Arguments::Gamma("FALSE"),
            DuckdbType::Double,
        ),
        "lgamma" => (
            "sqlbabel_gamma",
            Arguments::Gamma("TRUE"),
            DuckdbType::Double,
        ),
        "nextafter" => ("sqlbabel_nextafter", Arguments::Doubles, DuckdbType::Double),
        _ => return None,
    };
    Some(called(name, (helper, arguments, result), args, site))
}

/// `helper` called with `args` once each is one its port takes.
fn called(
    name: &str,
    (helper, arguments, result): (&str, Arguments, DuckdbType),
    args: &[Emitted],
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let mut written: Vec<String> = Vec::with_capacity(3);
    for (position, argument) in args.iter().enumerate() {
        let wanted = match (arguments, position) {
            (Arguments::Binomial, 0 | 1) => {
                argument.data_type == DuckdbType::Null
                    || argument
                        .data_type
                        .integer_range()
                        .is_some_and(|(low, high)| {
                            low >= i128::from(i32::MIN) && high <= i128::from(i32::MAX)
                        })
            }
            (Arguments::Integers, 0 | 1) => binds_bigint(argument.data_type),
            (Arguments::Texts | Arguments::TextsAndCutoff, 0 | 1) => {
                matches!(argument.data_type, DuckdbType::Varchar | DuckdbType::Null)
            }
            (Arguments::TextsAndCutoff, 2) => {
                written.push(doubled(name, argument)?.sql);
                continue;
            }
            (Arguments::Gamma(_), 0) => {
                written.push(doubled(name, argument)?.sql);
                continue;
            }
            (Arguments::Doubles, 0 | 1) => {
                matches!(argument.data_type, DuckdbType::Double | DuckdbType::Null)
            }
            _ => return Err(arity(name, args.len())),
        };
        if !wanted {
            return Err(outside_function(
                name,
                format!(
                    "no rule converts {name} of type {}",
                    argument.data_type.name()
                ),
            ));
        }
        written.push(argument.sql.clone());
    }
    match (arguments, args.len()) {
        (Arguments::Gamma(logarithm), 1) => written.push(logarithm.to_owned()),
        (Arguments::TextsAndCutoff, 2) => written.push("0.0".to_owned()),
        (Arguments::TextsAndCutoff, 3) | (_, 2) => {}
        _ => return Err(arity(name, args.len())),
    }
    let _rule = site.log.rule(JAVASCRIPT_RULE);
    if matches!(arguments, Arguments::Binomial) {
        site.log.divergence(INT64_RAISE_DIVERGENCE, name);
    }
    Ok(computed(
        format!("{helper}({})", written.join(", ")),
        result,
        true,
    ))
}

/// Whether DuckDB binds an integer of `data_type` to a function's BIGINT overload: one BIGINT holds, as UBIGINT and HUGEINT bind the HUGEINT overload.
fn binds_bigint(data_type: DuckdbType) -> bool {
    match data_type {
        DuckdbType::Signed { bits } => bits <= BIGINT_BITS,
        DuckdbType::Unsigned { bits } => bits <= UINT_BITS,
        DuckdbType::Null => true,
        _ => false,
    }
}
