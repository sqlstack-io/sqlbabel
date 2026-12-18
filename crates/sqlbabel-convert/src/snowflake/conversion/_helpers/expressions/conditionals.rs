//! CASE, COALESCE, NVL, IFF, DECODE, ZEROIFNULL and the unification of their branches.

use serde_json::{Value, json};
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::floats::constants::EXACT_DOUBLE_INTEGER;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::schemas::models::LeafKind;
use sqlbabel_semantics::snowflake::types::main::utc_kept::utc_kept;
use sqlbabel_semantics::snowflake::typing::constants::{MAX_PRECISION, NUMBER_38_0};
use sqlbabel_semantics::snowflake::typing::main::text_reading::text_reading;
use sqlbabel_semantics::snowflake::typing::main::unify::unify;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::{cast_to, literal_cast};
use crate::snowflake::conversion::_helpers::expressions::operators::{boolean_operand, comparable};
use crate::snowflake::conversion::_helpers::expressions::scalar::{
    convert_expression, convert_held,
};
use crate::snowflake::conversion::_helpers::expressions::temporal::{far_timestamp, unified_cast};
use crate::snowflake::conversion::_helpers::support::declared::declared_of;
use crate::snowflake::conversion::_helpers::support::divergence::require_widening_range;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::Site;
use crate::snowflake::conversion::_helpers::support::tree::{
    field, list, node_construct, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::_helpers::support::typed_leaves::{built_kind, comparison_key};
use crate::snowflake::conversion::constants::{
    CASE, CASE_SUBJECT, COALESCE, DECODE_RULE, DIV0_RULE, IFF, NULL_BRANCHES, NULL_IF_ZERO_RULE,
    NVL2_RULE, SEMI_STRUCTURED_HOLDING, TEXT_BRANCHES, VARIANT_HELD_UNREAD, ZERO_IF_NULL_RULE,
    ZERO_TESTED,
};

/// The branches cast to their unified type, and that type; text beside other types refuses.
pub(crate) fn unified(
    branches: &[Emitted],
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(Vec<String>, SnowflakeType), Refusal> {
    unified_branches(branches, TextReading::Refused, (construct, context))
}

/// How a construct reads text branches beside other types.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TextReading {
    /// Text beside other types refuses.
    Refused,
    /// Every text branch is read for every row, as COALESCE was recorded reading it.
    Eager,
    /// Only the chosen branch is read, as IFF, CASE and DECODE were recorded reading it.
    Lazy,
}

/// As `unified`, reading only the chosen text branch, as IFF, CASE and DECODE were recorded.
pub(crate) fn unified_reading_lazily(
    branches: &[Emitted],
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(Vec<String>, SnowflakeType), Refusal> {
    unified_branches(branches, TextReading::Lazy, (construct, context))
}

/// As `unified`, reading text beside other types as recorded, for a construct choosing a branch every row.
pub(crate) fn unified_reading_text(
    branches: &[Emitted],
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(Vec<String>, SnowflakeType), Refusal> {
    unified_branches(branches, TextReading::Eager, (construct, context))
}

fn unified_branches(
    branches: &[Emitted],
    reads_text: TextReading,
    (construct, context): (&Construct, &Context<'_>),
) -> Result<(Vec<String>, SnowflakeType), Refusal> {
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let reading = match reads_text != TextReading::Refused {
        true => text_reading(
            &branches
                .iter()
                .map(|branch| branch.data_type)
                .collect::<Vec<SnowflakeType>>(),
            context.log,
        ),
        false => None,
    };
    let read = |branch: &Emitted| {
        branch.data_type == SnowflakeType::Varchar && branch.literal.is_none() && reading.is_some()
    };
    let types: Vec<SnowflakeType> = branches
        .iter()
        .map(|branch| match (read(branch), reading) {
            (true, Some(reading)) => reading,
            _ => branch.data_type,
        })
        .collect();
    let target = unify(&types, context.log).map_err(refuse)?;
    require_widening_range(&types, construct, context)?;
    if target == SnowflakeType::Null {
        let _rule = context.log.rule(NULL_BRANCHES);
        let null = cast("NULL", SnowflakeType::Varchar, context.log).map_err(refuse)?;
        return Ok((vec![null; branches.len()], target));
    }
    let mut cast_branches: Vec<String> = Vec::with_capacity(branches.len());
    let mut readings: Vec<String> = Vec::new();
    for branch in branches {
        let branch = match (read(branch), reading) {
            (true, Some(reading)) => {
                let text = read_text(branch, (reading, target), construct, context)?;
                readings.push(text.sql.clone());
                &text.clone()
            }
            _ => branch,
        };
        cast_branches.push(match (target, branch.data_type) {
            (SnowflakeType::SemiStructured, SnowflakeType::SemiStructured) => branch.sql.clone(),
            (SnowflakeType::SemiStructured, _) => {
                format!("CAST(NULL AS {SEMI_STRUCTURED_HOLDING})")
            }
            _ => unified_cast(
                &branch.sql,
                (branch.data_type, target),
                (context, construct),
            )
            .map_err(refuse)?,
        });
    }
    match reads_text {
        TextReading::Eager => Ok((eagerly_read(cast_branches, &readings), target)),
        _ => Ok((cast_branches, target)),
    }
}

/// Branches that each first read every text branch, since Snowflake reads all of them for every row.
fn eagerly_read(branches: Vec<String>, readings: &[String]) -> Vec<String> {
    if readings.is_empty() {
        return branches;
    }
    let texts: Vec<String> = readings
        .iter()
        .map(|reading| format!("CAST({reading} AS VARCHAR)"))
        .collect();
    let guard = format!("length(concat_ws('', {})) >= 0", texts.join(", "));
    branches
        .into_iter()
        .map(|branch| format!("(CASE WHEN {guard} THEN {branch} END)"))
        .collect()
}

/// A text branch cast as Snowflake reads it beside other types, before widening to `target`.
pub(crate) fn read_text(
    branch: &Emitted,
    (reading, target): (SnowflakeType, SnowflakeType),
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    if let (
        SnowflakeType::Number {
            scale: read_scale, ..
        },
        SnowflakeType::Number { scale, .. },
    ) = (reading, target)
        && scale > read_scale
    {
        return Err(refuse(format!(
            "text beside a {target}, whose reading at more than {read_scale} fraction digits no \
             recording shows"
        )));
    }
    let _rule = context.log.rule(TEXT_BRANCHES);
    let sql = cast_to(branch, &reading.to_string(), false, (context, construct)).map_err(refuse)?;
    Ok(Emitted::new(sql, reading))
}

fn coalesce_arguments(
    arguments: &[&Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(COALESCE);
    let mut branches: Vec<Emitted> = Vec::with_capacity(arguments.len());
    for argument in arguments {
        branches.push(convert_expression(argument, site)?);
    }
    if branches.is_empty() {
        return Err(missing(
            construct.clone(),
            "COALESCE without arguments".to_owned(),
        ));
    }
    let (cast_branches, target) = unified_reading_text(&branches, construct, site.context)?;
    Ok(Emitted {
        utc_offset: utc_kept(&marks(&branches), target),
        declared: declared_of(branches.iter()),
        ..Emitted::new(format!("COALESCE({})", cast_branches.join(", ")), target)
    })
}

/// COALESCE and IFNULL.
pub(crate) fn coalesce(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("coalesce");
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["expressions"], &construct)?;
    let arguments: Vec<&Value> = list(payload, "expressions").iter().collect();
    coalesce_arguments(&arguments, &construct, site)
}

/// NVL.
pub(crate) fn nvl(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("nvl");
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "expression"], &construct)?;
    let arguments = [
        field(payload, "this", &construct)?,
        field(payload, "expression", &construct)?,
    ];
    coalesce_arguments(&arguments, &construct, site)
}

/// IFF chooses between held values without reading either as JSON.
pub(crate) fn iff(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("if_func");
    let _rule = site.context.log.rule(IFF);
    let payload = payload_object(payload, &construct)?;
    require_understood(
        payload,
        &["condition", "true_value", "false_value"],
        &construct,
    )?;
    let condition = boolean_operand(field(payload, "condition", &construct)?, site)?;
    let yes = field(payload, "true_value", &construct)?;
    let no = field(payload, "false_value", &construct)?;
    let value = convert_held(yes, site)?;
    let otherwise = convert_held(no, site)?;
    if value.is_variant_held() && no.get("null").is_some() {
        return Ok(Emitted {
            sql: format!("(CASE WHEN {condition} THEN {} END)", value.sql),
            not_null: false,
            ..value
        });
    }
    if otherwise.is_variant_held() && yes.get("null").is_some() {
        return Ok(Emitted {
            sql: format!(
                "(CASE WHEN {condition} THEN NULL ELSE {} END)",
                otherwise.sql
            ),
            not_null: false,
            ..otherwise
        });
    }
    if value.is_variant_held() != otherwise.is_variant_held() {
        return Err(outside_conditions(
            construct,
            VARIANT_HELD_UNREAD.to_owned(),
        ));
    }
    let branches = [value, otherwise];
    let (cast_branches, target) = unified_reading_lazily(&branches, &construct, site.context)?;
    let tagged_key =
        if target == SnowflakeType::SemiStructured && branches.iter().any(|v| !v.untainted) {
            comparison_key(&branches[0], site.context)
                .zip(comparison_key(&branches[1], site.context))
                .map(|(yes, no)| format!("(CASE WHEN {condition} THEN {yes} ELSE {no} END)"))
        } else {
            None
        };
    Ok(Emitted {
        tagged_key,
        held: if branches[0].is_variant_held() {
            branches[0].held
        } else {
            Default::default()
        },
        utc_offset: utc_kept(&marks(&branches), target),
        declared: declared_of(branches.iter()),
        leaf_kind: variant_kind(&branches, target),
        ..Emitted::new(
            format!(
                "(CASE WHEN {condition} THEN {} ELSE {} END)",
                cast_branches[0], cast_branches[1]
            ),
            target,
        )
    })
}

/// NVL2: the second argument where the first is not NULL, else the third; text beside other types refuses.
pub(crate) fn nvl2(
    (tested, when_set, otherwise): (&Value, &Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(NVL2_RULE);
    let tested = convert_expression(tested, site)?;
    if tested.data_type == SnowflakeType::SemiStructured {
        return Err(outside_conditions(
            construct.clone(),
            "NVL2 of a semi-structured value, whose JSON null no recording shows".to_owned(),
        ));
    }
    let branches = [
        convert_expression(when_set, site)?,
        convert_expression(otherwise, site)?,
    ];
    let (cast_branches, target) = unified(&branches, construct, site.context)?;
    Ok(Emitted::new(
        format!(
            "(CASE WHEN ({}) IS NOT NULL THEN {} ELSE {} END)",
            tested.sql, cast_branches[0], cast_branches[1]
        ),
        target,
    ))
}

/// A single future sentinel sorts above every finite TIMESTAMP_NS. It cannot be read as a value.
pub(crate) fn ordering_case(node: &Value, site: Site<'_>) -> Option<Result<Emitted, Refusal>> {
    let payload = node.get("case")?;
    if payload.get("operand").is_some_and(|value| !value.is_null()) {
        return None;
    }
    let index = payload.get("whens")?.as_array()?.iter().position(|when| {
        when.get(1)
            .and_then(literal_cast)
            .and_then(|(text, to)| far_timestamp(&text, to))
            .is_some_and(|sentinel| sentinel.future)
    })?;
    Some(case_expression(payload, site, Some(index)))
}

/// Searched and simple CASE.
pub(crate) fn case_expression(
    payload: &Value,
    site: Site<'_>,
    sentinel: Option<usize>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct("case");
    let _rule = site.context.log.rule(CASE);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["operand", "whens", "else_"], &construct)?;
    let whens = list(payload, "whens");
    let operand_node = payload.get("operand").filter(|operand| !operand.is_null());
    let otherwise_node = payload.get("else_").filter(|value| !value.is_null());
    let mut carried: Option<Vec<String>> = None;
    let (subject, conditions, mut branches) = match operand_node {
        Some(node) if !plain(node) && whens.iter().all(|when| when.get(0).is_some_and(plain)) => {
            let carry = whens.iter().all(|when| when.get(1).is_some_and(plain))
                && otherwise_node.is_none_or(plain);
            let bound = bound_whens(node, whens, carry, site)?;
            match carry {
                true => {
                    carried = Some(bound.packed);
                    (String::new(), bound.tests, bound.results)
                }
                false => {
                    let positions = (1..=bound.results.len()).map(|position| position.to_string());
                    (
                        format!(" {}", bound.subject()),
                        positions.collect(),
                        bound.results,
                    )
                }
            }
        }
        Some(node) => {
            let operand = convert_expression(node, site)?;
            let (conditions, results) = case_whens(whens, Some(&operand), site, None)?;
            (String::new(), conditions, results)
        }
        None => {
            let (conditions, results) = case_whens(whens, None, site, sentinel)?;
            (String::new(), conditions, results)
        }
    };
    let otherwise = match otherwise_node {
        Some(otherwise) => Some(carried_branch(
            convert_expression(otherwise, site)?,
            "e",
            carried.as_mut(),
        )),
        None => None,
    };
    branches.extend(otherwise.iter().cloned());
    // A constant integer string beside NUMBER(38,0) does not go through the
    // narrower conversion used for a VARCHAR column.
    if operand_node.is_none()
        && branches.iter().any(|b| b.data_type == NUMBER_38_0)
        && branches
            .iter()
            .all(|b| b.data_type == NUMBER_38_0 || matches!(b.literal, Some(Literal::Text(_))))
    {
        for branch in &mut branches {
            if let Some(Literal::Text(text)) = &branch.literal {
                let digits = text.strip_prefix('-').unwrap_or(text);
                if !digits.is_empty()
                    && digits.len() <= usize::from(MAX_PRECISION)
                    && digits.bytes().all(|c| c.is_ascii_digit())
                {
                    let sql = cast(&branch.sql, NUMBER_38_0, site.context.log)
                        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
                    *branch = Emitted::new(sql, NUMBER_38_0);
                }
            }
        }
    }
    if sentinel.is_some()
        && branches.iter().any(|branch| {
            !matches!(
                branch.data_type,
                SnowflakeType::TimestampNtz { precision: 7..=9 } | SnowflakeType::Null
            )
        })
    {
        return Err(outside_conditions(
            construct,
            "a far ordering sentinel beside a value not held as a nanosecond timestamp".to_owned(),
        ));
    }
    let (cast_branches, target) = unified_reading_lazily(&branches, &construct, site.context)?;
    let choose = |values: &[String]| {
        let mut sql = format!("(CASE{subject}");
        for (condition, result) in conditions.iter().zip(values) {
            sql.push_str(&format!(" WHEN {condition} THEN {result}"));
        }
        if let (Some(_), Some(last)) = (&otherwise, values.last()) {
            sql.push_str(&format!(" ELSE {last}"));
        }
        sql.push_str(" END)");
        sql
    };
    let mut sql = choose(&cast_branches);
    let mut tagged_key = None;
    let mut array_keys = None;
    if target == SnowflakeType::SemiStructured && carried.is_none() {
        if let Some(keys) = branches
            .iter()
            .map(|v| v.array_keys.clone())
            .collect::<Option<Vec<_>>>()
        {
            array_keys = Some(choose(&keys));
        } else if branches
            .iter()
            .any(|v| v.tagged_key.is_some() || v.temporal_scalar.is_some())
            && let Some(keys) = branches
                .iter()
                .map(|v| comparison_key(v, site.context))
                .collect::<Option<Vec<_>>>()
        {
            tagged_key = Some(choose(&keys));
        }
    }
    if let Some(packed) = carried {
        sql = bound_subject(&packed, &sql);
    }
    let mut values = marks(&branches);
    if otherwise.is_none() {
        values.push((SnowflakeType::Null, false));
    }
    Ok(Emitted {
        tagged_key,
        array_keys,
        utc_offset: utc_kept(&values, target),
        declared: declared_of(branches.iter()),
        leaf_kind: variant_kind(&branches, target),
        ..Emitted::new(sql, target)
    })
}

/// A VARIANT result's leaf kind: the one every branch is proven to hold, NULL branches aside.
fn variant_kind(branches: &[Emitted], target: SnowflakeType) -> Option<LeafKind> {
    match target {
        SnowflakeType::SemiStructured => built_kind(branches),
        _ => None,
    }
}

/// Each branch's type, and whether it is known to hold the UTC offset.
fn marks(branches: &[Emitted]) -> Vec<(SnowflakeType, bool)> {
    branches
        .iter()
        .map(|branch| (branch.data_type, branch.utc_offset))
        .collect()
}

/// Whether evaluating `node` is cheap to repeat and cannot fail: a column or a literal.
fn plain(node: &Value) -> bool {
    match node_kind(node) {
        Some(("column" | "literal" | "null" | "boolean", _)) => true,
        Some(("neg" | "paren", payload)) => payload.get("this").is_some_and(plain),
        _ => false,
    }
}

/// Whether `node` is a window function over plain arguments, which DuckDB computes once however often written.
fn plain_window(node: &Value) -> bool {
    let Some(("window_function", payload)) = node_kind(node) else {
        return false;
    };
    let operands_plain = payload
        .get("this")
        .and_then(node_kind)
        .and_then(|(_, aggregate)| aggregate.as_object())
        .is_some_and(|fields| {
            fields.values().all(|operand| match operand {
                Value::Array(items) => items.iter().all(plain),
                Value::Object(_) => plain(operand),
                _ => true,
            })
        });
    let over = payload.get("over").and_then(Value::as_object);
    let ordered = |item: &Value| {
        node_kind(item).is_some_and(|(_, order)| order.get("this").is_some_and(plain))
    };
    operands_plain
        && over.is_some_and(|over| {
            list(over, "partition_by").iter().all(plain)
                && list(over, "order_by").iter().all(ordered)
                && over.get("frame").is_none_or(Value::is_null)
        })
}

/// A simple CASE's operand packed once, as DuckDB repeats a simple CASE's operand in every WHEN.
struct BoundWhens {
    /// The `struct_pack` fields: the operand, the WHEN values and any carried results.
    packed: Vec<String>,
    /// Each WHEN's test of the packed operand against its packed value.
    tests: Vec<String>,
    /// The results, read from the pack when carried.
    results: Vec<Emitted>,
}

impl BoundWhens {
    /// The first equal WHEN's position, for a CASE over the positions choosing uncarried results.
    fn subject(&self) -> String {
        let tests: Vec<String> = self
            .tests
            .iter()
            .enumerate()
            .map(|(position, test)| format!(" WHEN {test} THEN {}", position + 1))
            .collect();
        bound_subject(&self.packed, &format!("CASE{} END", tests.concat()))
    }
}

/// `body` over the packed fields, read through the lambda parameter once per row.
fn bound_subject(packed: &[String], body: &str) -> String {
    format!(
        "list_transform([struct_pack({})], lambda {CASE_SUBJECT}: {body})[1]",
        packed.join(", ")
    )
}

/// `branch` read from the pack as `field` when the results are carried in it.
fn carried_branch(branch: Emitted, field: &str, packed: Option<&mut Vec<String>>) -> Emitted {
    let Some(packed) = packed else {
        return branch;
    };
    packed.push(format!("{field} := {}", branch.sql));
    Emitted {
        sql: format!("{CASE_SUBJECT}['{field}']"),
        ..branch
    }
}

/// A simple CASE's operand packed once with its WHEN values and, when `carry`, its plain results.
fn bound_whens(
    operand: &Value,
    whens: &[Value],
    carry: bool,
    site: Site<'_>,
) -> Result<BoundWhens, Refusal> {
    let construct = node_construct("case");
    let operand = convert_expression(operand, site)?;
    let mut packed = vec![format!("o := {}", operand.sql)];
    let subject = Emitted {
        sql: format!("{CASE_SUBJECT}['o']"),
        ..operand
    };
    let mut tests: Vec<String> = Vec::new();
    let mut results: Vec<Emitted> = Vec::new();
    for (position, when) in whens.iter().enumerate() {
        let [value, result] = when.as_array().map_or(&[][..], Vec::as_slice) else {
            return Err(missing(
                construct,
                "a WHEN has an unexpected shape".to_owned(),
            ));
        };
        let value = convert_expression(value, site)?;
        packed.push(format!("w{position} := {}", value.sql));
        let value = Emitted {
            sql: format!("{CASE_SUBJECT}['w{position}']"),
            ..value
        };
        let (left, right) = comparable(subject.clone(), value, &construct, site.context)?;
        tests.push(format!("{} = {}", left.sql, right.sql));
        let result = convert_expression(result, site)?;
        results.push(carried_branch(
            result,
            &format!("r{position}"),
            carry.then_some(&mut packed),
        ));
    }
    if tests.is_empty() {
        return Err(missing(construct, "CASE without WHEN".to_owned()));
    }
    Ok(BoundWhens {
        packed,
        tests,
        results,
    })
}

fn case_whens(
    whens: &[Value],
    operand: Option<&Emitted>,
    site: Site<'_>,
    sentinel: Option<usize>,
) -> Result<(Vec<String>, Vec<Emitted>), Refusal> {
    let construct = node_construct("case");
    let mut conditions: Vec<String> = Vec::new();
    let mut results: Vec<Emitted> = Vec::new();
    for (index, when) in whens.iter().enumerate() {
        let [condition, result] = when.as_array().map_or(&[][..], Vec::as_slice) else {
            return Err(missing(
                construct,
                "a WHEN has an unexpected shape".to_owned(),
            ));
        };
        let condition = match operand {
            Some(operand) => {
                let value = convert_expression(condition, site)?;
                let (left, right) = comparable(operand.clone(), value, &construct, site.context)?;
                format!("{} = {}", left.sql, right.sql)
            }
            None => boolean_operand(condition, site)?,
        };
        conditions.push(condition);
        results.push(if sentinel == Some(index) {
            Emitted::new(
                "CAST('infinity' AS TIMESTAMP_NS)".to_owned(),
                SnowflakeType::TimestampNtz { precision: 9 },
            )
        } else {
            convert_expression(result, site)?
        });
    }
    if conditions.is_empty() {
        return Err(missing(construct, "CASE without WHEN".to_owned()));
    }
    Ok((conditions, results))
}

/// DECODE: the first result whose search equals the expression, NULL matching NULL.
pub(crate) fn decode(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(DECODE_RULE);
    let [subject, _, _, ..] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "DECODE without a search and result".to_owned(),
        ));
    };
    let rest = &arguments[1..];
    let subject = convert_expression(subject, site)?;
    let mut tests: Vec<String> = Vec::new();
    let mut branches: Vec<Emitted> = Vec::new();
    for pair in rest.chunks(2) {
        match pair {
            [search, result] => {
                let mut search = convert_expression(search, site)?;
                let mut operand = subject.clone();
                guard_decode_integer(&mut operand, &mut search, construct)?;
                let (left, right) = comparable(operand, search, construct, site.context)?;
                tests.push(format!("{} IS NOT DISTINCT FROM {}", left.sql, right.sql));
                branches.push(convert_expression(result, site)?);
            }
            [default] => branches.push(convert_expression(default, site)?),
            _ => {}
        }
    }
    let (cast_branches, target) = unified_reading_lazily(&branches, construct, site.context)?;
    let mut sql = String::from("(CASE");
    for (test, branch) in tests.iter().zip(&cast_branches) {
        sql.push_str(&format!(" WHEN {test} THEN {branch}"));
    }
    if let Some(default) = cast_branches.get(tests.len()) {
        sql.push_str(&format!(" ELSE {default}"));
    }
    sql.push_str(" END)");
    Ok(Emitted::new(sql, target))
}

/// ZEROIFNULL: the NUMBER or FLOAT value, or zero where it is NULL, of the value's type.
pub(crate) fn zero_if_null(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(ZERO_IF_NULL_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [value] = arguments else {
        return Err(refuse("ZEROIFNULL with these arguments".to_owned()));
    };
    let operand = convert_expression(value, site)?;
    match operand.data_type {
        SnowflakeType::Number { .. } | SnowflakeType::Float => Ok(Emitted::new(
            cast(
                &format!("coalesce({}, 0)", operand.sql),
                operand.data_type,
                site.context.log,
            )
            .map_err(refuse)?,
            operand.data_type,
        )),
        other => Err(refuse(format!("ZEROIFNULL of {other}"))),
    }
}

/// DIV0 (DIV0NULL with `null_divisor`): zero for a zero divisor, NULL for a NULL dividend.
pub(crate) fn div0(
    arguments: &[Value],
    null_divisor: bool,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(DIV0_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [dividend, divisor] = arguments else {
        return Err(refuse(format!("{} with these arguments", construct.name)));
    };
    let quotient = convert_expression(&json!({"div": {"left": dividend, "right": divisor}}), site)?;
    let dividend = convert_expression(dividend, site)?;
    let divisor = convert_expression(divisor, site)?;
    let zero = cast("0", quotient.data_type, site.context.log).map_err(refuse)?;
    let null_test = match null_divisor {
        true => format!(" OR {} IS NULL", divisor.sql),
        false => String::new(),
    };
    if let Some(Literal::Number(digits)) = &divisor.literal
        && digits.trim_start_matches(['0', '.']).is_empty()
    {
        return Ok(Emitted::new(
            format!(
                "(CASE WHEN {} IS NULL THEN NULL ELSE {zero} END)",
                dividend.sql
            ),
            quotient.data_type,
        ));
    }
    Ok(Emitted::new(
        format!(
            "(CASE WHEN {} IS NULL THEN NULL WHEN {} = 0{null_test} THEN {zero} ELSE {} END)",
            dividend.sql, divisor.sql, quotient.sql
        ),
        quotient.data_type,
    ))
}

/// NULLIFZERO of a NUMBER or FLOAT: NULL for zero, otherwise the value; a computed one bound once.
pub(crate) fn null_if_zero(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(NULL_IF_ZERO_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [value] = arguments else {
        return Err(refuse("NULLIFZERO with these arguments".to_owned()));
    };
    let operand = convert_expression(value, site)?;
    let sql = match plain(value) || plain_window(value) {
        true => format!("nullif({}, 0)", operand.sql),
        false => format!(
            "list_transform([{}], lambda {ZERO_TESTED}: nullif({ZERO_TESTED}, 0))[1]",
            operand.sql
        ),
    };
    match operand.data_type {
        SnowflakeType::Number { .. } | SnowflakeType::Float => {
            Ok(Emitted::new(sql, operand.data_type))
        }
        other => Err(refuse(format!("NULLIFZERO of {other}"))),
    }
}

/// Check before widening, since adjacent integers can round to the same double.
fn guard_decode_integer(
    left: &mut Emitted,
    right: &mut Emitted,
    construct: &Construct,
) -> Result<(), Refusal> {
    let number = match (left.data_type, right.data_type) {
        (SnowflakeType::Float, SnowflakeType::Number { .. }) => right,
        (SnowflakeType::Number { .. }, SnowflakeType::Float) => left,
        _ => return Ok(()),
    };
    let SnowflakeType::Number {
        precision,
        scale: 0,
    } = number.data_type
    else {
        return Err(outside_conditions(
            construct.clone(),
            "DECODE comparing FLOAT with fractional NUMBER".to_owned(),
        ));
    };
    if usize::from(precision) >= EXACT_DOUBLE_INTEGER.len() {
        number.sql = format!(
            "list_transform([{}], lambda n: CASE WHEN abs(n) > {EXACT_DOUBLE_INTEGER} THEN error('DECODE integer outside exact FLOAT range') ELSE n END)[1]",
            number.sql
        );
    }
    Ok(())
}
