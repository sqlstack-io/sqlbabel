//! Function calls: the scalar functions DuckDB computes as PostgreSQL does, and function-style casts.

use serde_json::Value;
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::provenance::models::ShapeArgument;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::range_types::marked_subtype;
use crate::postgres::conversion::_helpers::expressions::arrays::array_function;
use crate::postgres::conversion::_helpers::expressions::bitstrings::bit_function;
use crate::postgres::conversion::_helpers::expressions::bitstrings::{guarded, rejected};
use crate::postgres::conversion::_helpers::expressions::bytes::bytea_function;
use crate::postgres::conversion::_helpers::expressions::datetimes::{
    clock_value, datetime_function, rounded_clock_value,
};
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::encodings::encoding_function;
use crate::postgres::conversion::_helpers::expressions::fields::field_function;
use crate::postgres::conversion::_helpers::expressions::json::json_function;
use crate::postgres::conversion::_helpers::expressions::jsonpath::jsonpath_call;
use crate::postgres::conversion::_helpers::expressions::literals::{
    cast_value, double_constant, quoted_text, typed,
};
use crate::postgres::conversion::_helpers::expressions::network::network;
use crate::postgres::conversion::_helpers::expressions::operators::{
    coerced, common_type, comparable, divide, json_compared,
};
use crate::postgres::conversion::_helpers::expressions::patterns::pattern_function;
use crate::postgres::conversion::_helpers::expressions::ranges::{created_range, ranges};
use crate::postgres::conversion::_helpers::expressions::shapes::geometric;
use crate::postgres::conversion::_helpers::expressions::snapshots::snapshots;
use crate::postgres::conversion::_helpers::expressions::strings::{
    literal_integer, string_function,
};
use crate::postgres::conversion::_helpers::expressions::templates::template_function;
use crate::postgres::conversion::_helpers::expressions::texts::input_is_valid;
use crate::postgres::conversion::_helpers::expressions::tsearch::tsearch;
use crate::postgres::conversion::_helpers::expressions::xml::xml;
use crate::postgres::conversion::_helpers::functions::aggregates::aggregate;
use crate::postgres::conversion::_helpers::functions::exact_numerics;
use crate::postgres::conversion::_helpers::functions::floats::float_function;
use crate::postgres::conversion::_helpers::functions::maths::{
    degrees, div, factorial, gcd_lcm, min_scale, radians, rounding, scale, sign, size_bytes,
    size_pretty, sqrt, trim_scale, width_bucket,
};
use crate::postgres::conversion::_helpers::functions::routine_calls::routine_call;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    digits_value, field, flag, list, node_kind, outside_function, refused_function, understood,
};
use crate::postgres::conversion::constants::{
    AGGREGATE_NAMES, ARGUMENT_CONSTRUCT, BOOLEAN_CONSTANTS, CAST_FUNCTIONS, CAST_RULE,
    CLIENT_ENCODING, COALESCE, CURRENT_SCHEMA, GREGORIAN_TO_UNIX_MICROS, GROUP_RULE,
    GROUPING_FUNCTION, JSON_RULE, NUMBER_FUNCTION_RULE, NUMBER_ONLY_FUNCTIONS,
    NUMERIC_DIGITS_DIVERGENCE, RANDOM_BOUNDS_ERROR, RANGE_TYPE, ROW_TYPE_ERROR, SAME_FUNCTION_RULE,
    SCHEMA_PATH_FUNCTIONS, SEED_RANGE_ERROR, SEQUENCE_RULE, SESSION_ZONE_DIVERGENCE,
    TIME_ZONE_SETTING, TYPE_OF_RULE, UUID_VARIANT_DIGIT, UUID_VERSION_DIGIT, WINDOW_ONLY_FUNCTIONS,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};
use crate::postgres::text_formats::constants::{POPULATE_FUNCTIONS, RECORD_FUNCTIONS};

/// The name a call node names, as the parser folded it.
fn field_name(payload: &Value) -> String {
    payload
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// A call the parser kept as a function: its name, already folded to lower case unless quoted.
pub(crate) fn call(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    if let Some(converted) = routine_call(payload, site) {
        return converted;
    }
    let called = field_name(payload);
    if AGGREGATE_NAMES.contains(&called.as_str()) {
        return aggregate(payload, site);
    }
    if WINDOW_ONLY_FUNCTIONS.contains(&called.as_str()) {
        return Err(outside_function(
            &called,
            format!("PostgreSQL computes {called} only over a window, with OVER"),
        ));
    }
    let call = understood(
        payload,
        "function",
        &["name", "args", "set_quantifier", "no_parens", RANGE_TYPE],
    )?;
    let name = field(call, "name").as_str().unwrap_or_default().to_owned();
    match field(call, "set_quantifier").as_str() {
        None | Some("none") => {}
        Some(other) => {
            return Err(refused_function(
                &name,
                format!("no rule reads the set quantifier `{other}` of a scalar function"),
            ));
        }
    }
    if name == GROUPING_FUNCTION {
        return grouping(list(call, "args"), site);
    }
    if let Some(converted) = json_function(&name, list(call, "args"), site) {
        return converted;
    }
    if let ("num_nulls" | "num_nonnulls", [argument]) = (name.as_str(), list(call, "args"))
        && let Some(("variadic", variadic)) = node_kind(argument)
    {
        let variadic = understood(variadic, "variadic", &["this"])?;
        let array = expression(field(variadic, "this"), site)?;
        let _rule = site.log.rule(SAME_FUNCTION_RULE);
        return variadic_null_count(&name, &array);
    }
    let args: Vec<Emitted> = list(call, "args")
        .iter()
        .map(|argument| expression(argument, site))
        .collect::<Result<_, _>>()?;
    site.log.call(&name, argument_families(&args));
    site.log
        .enter(&format!("fn:{}", name.to_ascii_uppercase()), false);
    for (index, argument) in args.iter().enumerate() {
        site.log.enter(ARGUMENT_CONSTRUCT, false);
        site.log
            .leave(Some(shape_argument(argument)), (index, Some(index)));
    }
    let created = field(call, RANGE_TYPE);
    let converted = match flag(call, "no_parens") {
        _ if let Some(sub) = marked_subtype(created) => created_range(&name, sub, &args, site),
        true if name == SCHEMA_PATH_FUNCTIONS[0] => known_function(&name, &args, site),
        true => clock_value(&name, site),
        false => known_function(&name, &args, site),
    };
    let argument = match &converted {
        Ok(emitted) => Some(shape_argument(emitted)),
        Err(_) => None,
    };
    site.log
        .leave(argument, (std::ptr::from_ref(payload) as usize, None));
    converted
}

/// Whether `setting` is the literal name of the TimeZone setting, in any case, as PostgreSQL matches setting names.
fn zone_setting(setting: &Emitted) -> bool {
    matches!(&setting.literal, Some(Literal::Text(name)) if name.eq_ignore_ascii_case(TIME_ZONE_SETTING))
}

/// `current_schemas(implicit)` as the schemas of the profile's search path, `"$user", public`, of which only public exists, after pg_catalog when `implicit` is true: folded for a literal, NULL for NULL, as the function is strict.
fn current_schemas(args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let [implicit] = args else {
        return Err(outside_function(
            "current_schemas",
            "PostgreSQL's current_schemas takes one boolean".to_owned(),
        ));
    };
    if !matches!(
        implicit.data_type,
        PostgresType::Boolean | PostgresType::Null
    ) {
        return Err(outside_function(
            "current_schemas",
            format!(
                "PostgreSQL has no current_schemas of {}",
                implicit.data_type.name()
            ),
        ));
    }
    let _rule = site.log.rule(SAME_FUNCTION_RULE);
    let with = schemas(&["pg_catalog", CURRENT_SCHEMA]);
    let without = schemas(&[CURRENT_SCHEMA]);
    Ok(match implicit.sql.as_str() {
        "TRUE" => with,
        "FALSE" => without,
        value => typed(
            format!(
                "CASE {value} WHEN TRUE THEN {} WHEN FALSE THEN {} END",
                with.sql, without.sql
            ),
            PostgresType::NameArray,
        ),
    })
}

/// The search path's `names` as a `name[]` constant, folded so its text is written once.
fn schemas(names: &[&str]) -> Emitted {
    let quoted: Vec<String> = names.iter().map(|name| quoted_text(name)).collect();
    Emitted {
        literal: Some(Literal::Labels(
            names.iter().map(|name| (*name).to_owned()).collect(),
        )),
        ..typed(format!("[{}]", quoted.join(", ")), PostgresType::NameArray)
    }
}

/// `grouping(key, ...)` where the select list, `HAVING` or `ORDER BY` of a block reads it, under a plain `GROUP BY`, as no rule converts `ROLLUP`, `CUBE` or `GROUPING SETS`: every row groups by every key, so the value is PostgreSQL's integer 0. An argument other than a column the block groups by, and a call elsewhere, are refused, as PostgreSQL rejects them.
fn grouping(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    if !site.aggregates || site.scope.groups.is_none() || args.is_empty() {
        return Err(outside_function(
            "grouping",
            "PostgreSQL rejects GROUPING outside the select list, HAVING or ORDER BY of a block that groups by its arguments".to_owned(),
        ));
    }
    for argument in args {
        if !matches!(node_kind(argument), Some(("column", _))) {
            return Err(outside_function(
                "grouping",
                "PostgreSQL rejects a GROUPING argument other than an expression the block groups by, and no rule converts a GROUP BY key other than a column".to_owned(),
            ));
        }
        expression(argument, site)?;
    }
    let _rule = site.log.rule(GROUP_RULE);
    Ok(typed("0".to_owned(), PostgresType::Integer))
}

/// A converted argument's type family: its type's name without a length or precision.
pub(crate) fn argument_family(argument: &Emitted) -> String {
    let name = argument.data_type.name();
    name.split('(').next().unwrap_or_default().to_owned()
}

/// The type families of converted arguments, in order.
pub(crate) fn argument_families(args: &[Emitted]) -> Vec<String> {
    args.iter().map(argument_family).collect()
}

/// A converted argument as a shape records it: its type's name without a length or precision, and whether it is a literal.
fn shape_argument(argument: &Emitted) -> ShapeArgument {
    ShapeArgument {
        family: argument_family(argument),
        literal: argument.literal.is_some(),
        source: None,
    }
}

/// A scalar function, a function-style cast or `mod` over its converted arguments.
fn known_function(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    if let Some(converted) = ranges(name, args, site)
        .or_else(|| tsearch(name, args, site))
        .or_else(|| snapshots(name, args, site))
        .or_else(|| xml(name, args, site))
        .or_else(|| network(name, args, site))
        .or_else(|| geometric(name, args, site))
    {
        return converted;
    }
    let name = name.to_owned();
    if let Some((_, target)) = CAST_FUNCTIONS
        .iter()
        .find(|(function, _)| *function == name)
    {
        let _rule = site.log.rule(CAST_RULE);
        return match args {
            [value] => cast_value(value, *target).ok_or_else(|| {
                outside_function(
                    &name,
                    format!(
                        "no rule shows DuckDB casts {} to {} as PostgreSQL does",
                        value.data_type.name(),
                        target.name()
                    ),
                )
            }),
            _ => Err(refused_function(
                &name,
                format!("{name} as a cast takes one argument"),
            )),
        };
    }
    if let Some(converted) = jsonpath_call(&name, args) {
        let _rule = site.log.rule(JSON_RULE);
        return converted;
    }
    for function in [
        array_function,
        bit_function,
        bytea_function,
        datetime_function,
        encoding_function,
        field_function,
        pattern_function,
        string_function,
        template_function,
    ] {
        if let Some(converted) = function(&name, args, site) {
            return converted;
        }
    }
    match name.as_str() {
        "abs" | "@" | "coalesce" | "greatest" | "least" | "nullif" => {
            same_function(&name, args, site)
        }
        "uuid_extract_version" => uuid_version(args, site),
        "uuid_extract_timestamp" => uuid_timestamp(args, site),
        "num_nulls" | "num_nonnulls" => null_count(&name, args, site),
        "pg_typeof" => type_of(args, site),
        "current_schema" if args.is_empty() => {
            let _rule = site.log.rule(SAME_FUNCTION_RULE);
            Ok(typed(quoted_text(CURRENT_SCHEMA), PostgresType::Name))
        }
        "current_schemas" => current_schemas(args, site),
        "current_setting" => match args {
            [setting] if zone_setting(setting) => {
                let _rule = site.log.rule(SAME_FUNCTION_RULE);
                site.log.divergence(SESSION_ZONE_DIVERGENCE, "fn:CURRENT_SETTING");
                Ok(typed(
                    format!("current_setting('{TIME_ZONE_SETTING}')"),
                    PostgresType::Text,
                ))
            }
            [setting, missing]
                if zone_setting(setting)
                    && matches!(
                        missing.data_type,
                        PostgresType::Boolean | PostgresType::Null
                    ) =>
            {
                let _rule = site.log.rule(SAME_FUNCTION_RULE);
                site.log.divergence(SESSION_ZONE_DIVERGENCE, "fn:CURRENT_SETTING");
                let zone = format!("current_setting('{TIME_ZONE_SETTING}')");
                let sql = match (missing.data_type, missing.sql.as_str()) {
                    (PostgresType::Null, _) => "CAST(NULL AS VARCHAR)".to_owned(),
                    (_, "TRUE" | "FALSE") => zone,
                    (_, value) => format!("CASE WHEN {value} IS NOT NULL THEN {zone} END"),
                };
                Ok(typed(sql, PostgresType::Text))
            }
            _ => Err(refused_function(
                &name,
                "no rule converts current_setting of a setting other than a literal TimeZone, whose value both engines write alike".to_owned(),
            )),
        },
        "nextval" | "currval" | "setval" => sequence_value(&name, args, site),
        "set_config" => Err(refused_function(
            &name,
            "set_config changes a session setting, which converts only as an effect statement SELECT set_config('TimeZone', zone, false) alone".to_owned(),
        )),
        "enum_first" | "enum_last" | "enum_range" => Err(refused_function(
            &name,
            format!("{name} converts only cast to text, or for a range to text[], over an enum type the script created"),
        )),
        "lastval" => Err(refused_function(
            &name,
            "lastval reads the sequence the session's last nextval advanced, which only an effect script's earlier statements show".to_owned(),
        )),
        "random" => random(args, site),
        "current_timestamp" | "localtimestamp" | "localtime" | "current_time"
            if args.len() == 1 =>
        {
            rounded_clock_value(&name, args, site)
        }
        "now" | "transaction_timestamp" | "statement_timestamp" if args.is_empty() => {
            clock_value(&name, site)
        }
        "pg_sleep" | "pg_sleep_for" | "pg_sleep_until" | "setseed" => void_call(&name, args, site),
        "pg_client_encoding" if args.is_empty() => {
            let _rule = site.log.rule(SAME_FUNCTION_RULE);
            Ok(typed(format!("'{CLIENT_ENCODING}'"), PostgresType::Name))
        }
        "json_to_record" | "jsonb_to_record" if untyped_record(&name, args) => {
            Ok(untyped_record_call(&name, args, site))
        }
        name if POPULATE_FUNCTIONS.contains(&name)
            && args.first().is_some_and(|base| {
                !matches!(base.data_type, PostgresType::Null | PostgresType::Record)
                    && !matches!(base.literal, Some(Literal::Text(_)))
            }) =>
        {
            Err(outside_function(
                name,
                format!("PostgreSQL requires a row type as the first argument of {name}"),
            ))
        }
        name if RECORD_FUNCTIONS.contains(&name) => Err(outside_function(
            name,
            format!(
                "PostgreSQL determines the row type of {name} only from a column definition list in FROM"
            ),
        )),
        "mod" => match args {
            [left, right] => divide("mod", left.clone(), right.clone(), site),
            _ => Err(refused_function(
                &name,
                "mod takes two arguments".to_owned(),
            )),
        },
        _ => number_function(&name, args, site),
    }
}

/// `pg_sleep`, `pg_sleep_for`, `pg_sleep_until` and `setseed`, which return `void`: DuckDB's `pg_sleep` or `setseed` runs, and the value is PostgreSQL's empty text, NULL for a NULL argument. A sleep of no finite positive length returns at once, as in PostgreSQL; a seed outside [-1, 1] raises PostgreSQL's error, checked at run time unless it is a literal.
fn void_call(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let wrong = || {
        Err(outside_function(
            name,
            format!(
                "PostgreSQL has no {name} of {}",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ))
    };
    let number = |value: &Emitted| {
        value.data_type.is_float() || value.data_type.is_exact() || value.data_type == T::Null
    };
    let [value] = args else {
        return wrong();
    };
    let digits = match &value.literal {
        Some(Literal::Number(digits)) => Some(digits.as_str()),
        _ => None,
    };
    let mut check: Option<String> = None;
    let call = match name {
        "setseed" if number(value) => {
            let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
            let seed = match digits {
                Some(digits) => match digits.parse::<f64>() {
                    Ok(seed) if (-1.0..=1.0).contains(&seed) => digits.to_owned(),
                    _ => {
                        return Ok(typed(
                            format!("CAST(error({}) AS VARCHAR)", rejected(SEED_RANGE_ERROR)),
                            T::Void,
                        ));
                    }
                },
                None => {
                    let seed = coerced(value, T::Double, name)?;
                    check = Some(format!("NOT ({seed} >= -1 AND {seed} <= 1)"));
                    seed
                }
            };
            format!("setseed({seed})")
        }
        "pg_sleep" if number(value) => {
            let _rule = site.log.rule(SAME_FUNCTION_RULE);
            match (digits, value.data_type.is_float()) {
                (Some(digits), _) => format!("pg_sleep({digits})"),
                (None, false) => format!("pg_sleep({})", coerced(value, T::Double, name)?),
                (None, true) => {
                    let s = &value.sql;
                    format!("pg_sleep(CASE WHEN {s} > 0 AND isfinite({s}) THEN {s} END)")
                }
            }
        }
        "pg_sleep_for" if matches!(value.data_type, T::Interval | T::Null) => {
            let _rule = site.log.rule(SAME_FUNCTION_RULE);
            format!("pg_sleep(epoch({}))", value.sql)
        }
        "pg_sleep_until" if matches!(value.data_type, T::Timestamptz | T::Null) => {
            let _rule = site.log.rule(SAME_FUNCTION_RULE);
            format!("pg_sleep(epoch({}) - epoch(now()))", value.sql)
        }
        _ if value.data_type == T::Text && matches!(value.literal, Some(Literal::Text(_))) => {
            return Err(refused_function(
                name,
                format!("no rule reads a string as the argument of {name}"),
            ));
        }
        _ => return wrong(),
    };
    if value.data_type == T::Null {
        return Ok(typed("CAST(NULL AS VARCHAR)".to_owned(), T::Void));
    }
    let present = match digits.is_some() || typed_constant(&value.sql) {
        true => String::new(),
        false => format!("{} IS NOT NULL AND ", value.sql),
    };
    let raise = check
        .map(|check| {
            format!(
                "WHEN {check} THEN CAST(error({}) AS VARCHAR) ",
                rejected(SEED_RANGE_ERROR)
            )
        })
        .unwrap_or_default();
    Ok(typed(
        format!("(CASE {raise}WHEN {present}{call} IS NULL THEN '' END)"),
        T::Void,
    ))
}

/// Whether `sql` is a typed constant as the literal rules write one, such as `INTERVAL '00:00:01'`, which is never NULL.
fn typed_constant(sql: &str) -> bool {
    sql.split_once(" '").is_some_and(|(name, rest)| {
        !name.is_empty()
            && name.bytes().all(|byte| byte.is_ascii_uppercase())
            && rest
                .strip_suffix('\'')
                .is_some_and(|text| !text.contains('\''))
    })
}

/// `random()`, uniform over [0, 1) as DuckDB's is, and `random(min, max)` of integers, uniform over [min, max] and raising PostgreSQL's error for reversed bounds, checked at run time unless both are literals. The values are DuckDB's own, never PostgreSQL's sequence.
fn random(args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    use PostgresType as T;
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    let integer = |value: &Emitted| matches!(value.data_type, T::Integer | T::SmallInt | T::Null);
    match args {
        [] => Ok(typed("random()".to_owned(), T::Double)),
        [low, high] if integer(low) && integer(high) => {
            let bound = |value: &Emitted| match value.data_type {
                T::Null => "CAST(NULL AS BIGINT)".to_owned(),
                _ => format!("CAST({} AS BIGINT)", value.sql),
            };
            let (lo, hi) = (bound(low), bound(high));
            let reversed = match (literal_integer(low), literal_integer(high)) {
                (Some(low), Some(high)) if low > high => {
                    return Ok(typed(
                        format!("CAST(error({}) AS INTEGER)", rejected(RANDOM_BOUNDS_ERROR)),
                        T::Integer,
                    ));
                }
                (Some(_), Some(_)) => None,
                _ => Some(format!("{lo} > {hi}")),
            };
            let checks: Vec<(String, String)> = reversed
                .into_iter()
                .map(|check| (check, rejected(RANDOM_BOUNDS_ERROR)))
                .collect();
            Ok(typed(
                guarded(
                    args,
                    &checks,
                    &format!("CAST({lo} + floor(random() * ({hi} - {lo} + 1)) AS INTEGER)"),
                    "INTEGER",
                ),
                T::Integer,
            ))
        }
        _ => Err(refused_function(
            "random",
            format!(
                "no rule converts random of {}",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
    }
}

/// A function DuckDB has under the same name with the same results, arguments resolved as PostgreSQL does, NULLIF keeping a numeric first argument's type.
fn same_function(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(SAME_FUNCTION_RULE);
    match (name, args) {
        ("abs" | "@", [value]) => match value.data_type {
            data_type if data_type.is_exact() || data_type.is_float() => {
                Ok(typed(format!("abs({})", value.sql), data_type))
            }
            other => Err(outside_function(
                name,
                format!("PostgreSQL has no {name} of {}", other.name()),
            )),
        },
        ("nullif", [left, right]) => {
            let common = common_type(name, args)?;
            let common = match (left.data_type, common) {
                (left_type @ PostgresType::Numeric { .. }, PostgresType::Numeric { .. })
                    if right.data_type.is_exact() || right.data_type == PostgresType::Null =>
                {
                    left_type
                }
                _ => common,
            };
            if common != left.data_type {
                return Err(refused_function(
                    name,
                    "no rule converts NULLIF whose arguments resolve to a type other than the first's"
                        .to_owned(),
                ));
            }
            let (left_sql, right_sql) = comparable(name, left, right)?;
            Ok(typed(format!("nullif({left_sql}, {right_sql})"), common))
        }
        ("coalesce" | "greatest" | "least", values) if !values.is_empty() => {
            if matches!(name, "greatest" | "least") {
                json_compared(name, &values.iter().collect::<Vec<_>>())?;
            }
            let common = common_type(name, values)?;
            if common == PostgresType::Timetz && name != COALESCE {
                return Err(refused_function(
                    name,
                    format!(
                        "DuckDB's {name} of time with time zone does not pick the value PostgreSQL's ordering of instants then offsets does"
                    ),
                ));
            }
            let sqls: Vec<String> = values
                .iter()
                .map(|value| coerced(value, common, name))
                .collect::<Result<_, _>>()?;
            Ok(typed(format!("{name}({})", sqls.join(", ")), common))
        }
        _ => Err(refused_function(
            name,
            format!("no rule converts {name} of {} arguments", args.len()),
        )),
    }
}

/// A number function whose result DuckDB computes exactly as PostgreSQL does.
fn number_function(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(NUMBER_FUNCTION_RULE);
    if let Some(converted) = float_function(name, args) {
        return converted;
    }
    let number = |value: &Emitted| {
        value.data_type.is_exact()
            || value.data_type.is_float()
            || value.data_type == PostgresType::Null
    };
    let converted = match (name, args) {
        ("pi", []) => Some(double_constant(std::f64::consts::PI)),
        ("gcd" | "lcm" | "div", [_, _]) if !args.iter().all(number) => {
            return Err(outside_function(
                name,
                format!(
                    "no rule converts {name} of {}",
                    args.iter()
                        .map(|value| value.data_type.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
        (_, [value]) if !number(value) && NUMBER_ONLY_FUNCTIONS.contains(&name) => {
            return Err(outside_function(
                name,
                format!("no rule converts {name} of {}", value.data_type.name()),
            ));
        }
        ("degrees", [value]) => degrees(value, site),
        ("radians", [value]) => radians(value, site),
        ("sqrt" | "|/", [value]) if !value.data_type.is_numeric() => sqrt(value),
        ("sqrt" | "|/", [value]) => exact_numerics::folded_root(value).or_else(|| {
            value.data_type.value_scale().map(|scale| {
                site.log.divergence(NUMERIC_DIGITS_DIVERGENCE, "fn:SQRT");
                typed(
                    exact_numerics::root(&exact_numerics::unscaled(&value.sql, scale), scale),
                    exact_numerics::HELD,
                )
            })
        }),
        ("ceil" | "ceiling" | "floor" | "trunc" | "round", [value]) => rounding(name, value),
        ("sign", [value]) => sign(value),
        ("gcd" | "lcm", [left, right]) => gcd_lcm(name, left, right),
        ("div", [left, right]) => div(left, right),
        ("factorial", [value]) => factorial(value),
        ("pg_size_bytes", [value]) => return size_bytes(value, site),
        ("pg_input_is_valid", [value, type_name]) => {
            let _rule = site.log.rule(CAST_RULE);
            input_is_valid(value, type_name)
        }
        ("pg_size_pretty", [value]) => size_pretty(value),
        ("width_bucket", [_, _, _, _])
            if args[..3]
                .iter()
                .any(|value| !number(value) && value.literal.is_none()) =>
        {
            return Err(outside_function(
                name,
                format!(
                    "PostgreSQL has no width_bucket of {}",
                    args.iter()
                        .map(|value| value.data_type.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
        ("width_bucket", [_, _, _, _]) => width_bucket(args),
        ("min_scale", [value]) if value.data_type.is_exact() => Some(min_scale(value)),
        ("scale", [value]) if value.data_type.is_exact() => scale(value),
        ("trim_scale", [value]) if value.data_type.is_exact() => trim_scale(value),
        _ => {
            return Err(refused_function(
                name,
                format!(
                    "no rule converts {name} of {}",
                    args.iter()
                        .map(|value| value.data_type.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
    };
    converted.ok_or_else(|| {
        refused_function(
            name,
            format!(
                "no rule converts {name} of {}",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )
    })
}

/// `uuid_extract_version(u)`: the version digit of a UUID of the RFC 9562 variant, variant digit 8 to b, else NULL, read from its text.
fn uuid_version(args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(SAME_FUNCTION_RULE);
    match args {
        [value] if value.data_type == PostgresType::Uuid => {
            let text = format!("CAST({} AS VARCHAR)", value.sql);
            Ok(typed(
                format!(
                    "(CASE WHEN substr({text}, {UUID_VARIANT_DIGIT}, 1) IN ('8', '9', 'a', 'b') \
                     THEN CAST(instr('0123456789abcdef', substr({text}, {UUID_VERSION_DIGIT}, 1)) - 1 AS SMALLINT) END)"
                ),
                PostgresType::SmallInt,
            ))
        }
        _ => Err(outside_function(
            "uuid_extract_version",
            format!(
                "PostgreSQL has no uuid_extract_version of {}",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
    }
}

/// `uuid_extract_timestamp(u)` of a UUID of the RFC 9562 variant: a version 1 UUID's 60-bit clock in units of 100 ns from 1582-10-15, truncated to the microsecond, or a version 7 UUID's 48-bit Unix milliseconds; NULL for any other.
fn uuid_timestamp(args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(SAME_FUNCTION_RULE);
    match args {
        [value] if value.data_type == PostgresType::Uuid => {
            let t = format!("CAST({} AS VARCHAR)", value.sql);
            let hex = |parts: &[(usize, usize)]| {
                let parts: Vec<String> = parts
                    .iter()
                    .map(|(start, length)| format!("substr({t}, {start}, {length})"))
                    .collect();
                format!("CAST('0x' || {} AS BIGINT)", parts.join(" || "))
            };
            let clock = hex(&[(16, 3), (10, 4), (1, 8)]);
            let millis = hex(&[(1, 8), (10, 4)]);
            Ok(typed(
                format!(
                    "(CASE WHEN substr({t}, {UUID_VARIANT_DIGIT}, 1) IN ('8', '9', 'a', 'b') THEN CASE substr({t}, {UUID_VERSION_DIGIT}, 1) \
                     WHEN '1' THEN timezone('UTC', make_timestamp({clock} // 10 - {GREGORIAN_TO_UNIX_MICROS})) \
                     WHEN '7' THEN timezone('UTC', make_timestamp({millis} * 1000)) END END)"
                ),
                PostgresType::Timestamptz,
            ))
        }
        _ => Err(outside_function(
            "uuid_extract_timestamp",
            format!(
                "PostgreSQL has no uuid_extract_timestamp of {}",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
    }
}

/// `num_nulls(...)` and `num_nonnulls(...)` of separate arguments: how many are NULL, or not.
fn null_count(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(SAME_FUNCTION_RULE);
    if args.is_empty() {
        return Err(outside_function(
            name,
            format!("PostgreSQL has no {name} of no arguments"),
        ));
    }
    let test = match name {
        "num_nulls" => "IS NULL",
        _ => "IS NOT NULL",
    };
    let counts: Vec<String> = args
        .iter()
        .map(|value| format!("CAST({} {test} AS INTEGER)", value.sql))
        .collect();
    Ok(typed(
        format!("({})", counts.join(" + ")),
        PostgresType::Integer,
    ))
}

/// `num_nulls(VARIADIC a)` and `num_nonnulls(VARIADIC a)`: how many of the array's elements are NULL, or not; NULL for a NULL array.
fn variadic_null_count(name: &str, array: &Emitted) -> Result<Emitted, Refusal> {
    if array.data_type.element().is_none() {
        return Err(outside_function(
            name,
            format!(
                "PostgreSQL has no {name} of VARIADIC {}",
                array.data_type.name()
            ),
        ));
    }
    let test = match name {
        "num_nulls" => "IS NULL",
        _ => "IS NOT NULL",
    };
    Ok(typed(
        format!(
            "CAST(len(list_filter({}, lambda v: v {test})) AS INTEGER)",
            array.sql
        ),
        PostgresType::Integer,
    ))
}

/// `nextval('s')` and `currval('s')` of a sequence named by a lower-case literal, which PostgreSQL's `regclass` and DuckDB both read as the sequence `s`; a bigint either way.
fn sequence_value(name: &str, args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(SEQUENCE_RULE);
    let named = |value: &Emitted| value.literal.as_ref().is_some_and(plain_sequence);
    let within = |value: &Emitted| match &value.literal {
        Some(Literal::Number(digits)) => digits_value(digits).is_some_and(|value| value >= 1),
        _ => false,
    };
    let called = |value: &Emitted| {
        value.data_type == PostgresType::Boolean
            && BOOLEAN_CONSTANTS.contains(&value.sql.to_ascii_lowercase().as_str())
    };
    match (name, args) {
        ("nextval" | "currval", [sequence]) if named(sequence) => Ok(typed(
            format!("{name}({})", sequence.sql),
            PostgresType::BigInt,
        )),
        ("setval", [sequence, value] | [sequence, value, _])
            if named(sequence) && within(value) && args.get(2).is_none_or(called) =>
        {
            let sql: Vec<&str> = args.iter().map(|value| value.sql.as_str()).collect();
            Ok(typed(
                format!("setval({})", sql.join(", ")),
                PostgresType::BigInt,
            ))
        }
        _ => Err(outside_function(
            name,
            format!(
                "no rule converts {name} of anything but a sequence named by a lower-case literal, set to a literal number from 1 and a literal boolean"
            ),
        )),
    }
}

/// Whether `literal` is text naming a sequence as written: a lower-case identifier, which `regclass` does not fold.
fn plain_sequence(literal: &Literal) -> bool {
    let Literal::Text(text) = literal else {
        return false;
    };
    let mut characters = text.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first == '_')
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

/// `pg_typeof(x)`: the argument's type name as `regtype` output writes it, folded; refused for non-literal text, which may be a `varchar`.
fn type_of(args: &[Emitted], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TYPE_OF_RULE);
    if let [value] = args
        && matches!(value.data_type, PostgresType::Enum { .. })
    {
        return Err(refused_function(
            "pg_typeof",
            "no rule names an enum type the script created".to_owned(),
        ));
    }
    let name = match args {
        [value] => match (value.data_type, &value.literal) {
            (PostgresType::Text, Some(Literal::Text(_))) | (PostgresType::Null, _) => {
                Some("unknown")
            }
            (PostgresType::Text, _) => None,
            (data_type, _) => data_type.regtype(),
        },
        _ => None,
    };
    match name {
        Some(name) => Ok(typed(quoted_text(name), PostgresType::RegType)),
        None => Err(outside_function(
            "pg_typeof",
            format!(
                "no rule names the type of {}",
                args.iter()
                    .map(|value| value.data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
    }
}

/// Whether `name` is called on one value of its own JSON type, or NULL, which PostgreSQL resolves without a column definition list.
fn untyped_record(name: &str, args: &[Emitted]) -> bool {
    match (name, args) {
        ("json_to_record", [value]) => {
            matches!(
                value.data_type,
                PostgresType::Json | PostgresType::JsonText | PostgresType::Null
            )
        }
        ("jsonb_to_record", [value]) => {
            matches!(value.data_type, PostgresType::Jsonb | PostgresType::Null)
        }
        _ => false,
    }
}

/// `json_to_record(value)` or `jsonb_to_record(value)` with no column definition list: a strict call, so NULL for NULL, and for any other value PostgreSQL's error, as it can name no row type, folded to NULL for NULL.
fn untyped_record_call(name: &str, args: &[Emitted], site: Site<'_>) -> Emitted {
    let _rule = site.log.rule(JSON_RULE);
    let raise = format!("CAST(error('{ARGUMENT_REJECTED}: {ROW_TYPE_ERROR} {name}') AS VARCHAR)");
    let sql = match args {
        [value] if value.data_type == PostgresType::Null => "CAST(NULL AS VARCHAR)".to_owned(),
        [value] => format!("(CASE WHEN {} IS NOT NULL THEN {raise} END)", value.sql),
        _ => raise,
    };
    typed(sql, PostgresType::Record)
}
