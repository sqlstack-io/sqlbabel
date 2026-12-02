//! PostgreSQL's refusals of definitions and utility options that need no schema, each backed by a PostgreSQL 18.6 receipt.

use sqlbabel_syntax::expressions::names::models::{Identifier, Literal};
use sqlbabel_syntax::expressions::schema_objects::models::{
    CreateFunction, CreateObject, CreateProcedure, FunctionBody, FunctionParameter, ObjectProperty,
    ParameterMode,
};
use sqlbabel_syntax::{DataType, Expression};

use crate::lineage::constants::{SCOPE_PHASE, TYPE_PHASE};
use crate::lineage::models::{LineageContext, NameFinding};
use crate::postgres::profile::_helpers::rules::{bare, finding, resolved, select_width, var_is};
use crate::postgres::profile::constants::{
    ANALYZE_OPTIONS, CATALOG_SCHEMA, CLUSTER_OPTIONS, COLLATION_PARAMETERS, COLLATION_PROVIDERS,
    COMPOSITE_SOURCE, POLYMORPHIC_TYPES, PUBLICATION_LIST_ACTIONS, PUBLICATION_PARAMETERS,
    REINDEX_OPTIONS, SET_ACTION, SUBSCRIPTION_PARAMETERS, TEMP_SCHEMA, VACUUM_OPTIONS,
};

/// A parameter's mode as PostgreSQL reads it: IN when none is written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    In,
    Out,
    InOut,
    Variadic,
    /// A column of RETURNS TABLE.
    Table,
}

/// The refusals of `statement` when it defines an object or runs a utility command.
pub(crate) fn definition_rules(
    statement: &Expression,
    context: LineageContext<'_>,
) -> Vec<NameFinding> {
    match statement {
        Expression::CreateFunction(create) => function_rules(create, context, statement),
        Expression::CreateProcedure(create) => procedure_rules(create, context, statement),
        Expression::CreateObject(create) => object_rules(create, context, statement),
        Expression::AlterObject(alter) => match alter.kind.as_str() {
            "OPERATOR" if alter.action == SET_ACTION => {
                operator_flag_rule(&alter.operands, statement)
            }
            "PUBLICATION" => option_rule(
                &alter.operands,
                PUBLICATION_PARAMETERS,
                "publication parameter",
                statement,
            ),
            "SUBSCRIPTION" => option_rule(
                match PUBLICATION_LIST_ACTIONS.contains(&alter.action.as_str()) {
                    true => alter.operands.get(1..).unwrap_or_default(),
                    false => &alter.operands,
                },
                SUBSCRIPTION_PARAMETERS,
                "subscription parameter",
                statement,
            ),
            _ => Vec::new(),
        },
        Expression::CreateTable(create) => {
            let mut found: Vec<NameFinding> = Vec::new();
            let temporary: bool = create.temporary
                || create.name.schema.as_ref().is_some_and(|schema| {
                    let name: String = resolved(schema, context);
                    name == TEMP_SCHEMA
                        || name
                            .strip_prefix(TEMP_SCHEMA)
                            .and_then(|rest| rest.strip_prefix('_'))
                            .is_some_and(|rest| !rest.is_empty())
                });
            let on_commit: bool = create.properties.iter().any(|property| {
                match property {
                Expression::Tuple(tuple) => tuple.expressions.first().is_some_and(|word| {
                    matches!(word, Expression::Var(var) if var.this.starts_with("ON COMMIT"))
                }),
                _ => false,
            }
            });
            if on_commit && !temporary {
                found.push(finding(
                    ("E259", SCOPE_PHASE),
                    "ON COMMIT can only be used on temporary tables".to_owned(),
                    statement,
                ));
            }
            if let Some(query) = &create.as_select {
                found.extend(column_count_rule(create.columns.len(), query, statement));
            }
            found.extend(partition_key_rule(&create.properties, statement));
            found
        }
        Expression::CreateView(create) => {
            column_count_rule(create.columns.len(), &create.query, statement)
        }
        Expression::CreateDatabase(create) => database_rule(&create.properties, statement),
        Expression::UtilityStatement(utility) => {
            let (known, what): (&[&str], &str) = match utility.kind.as_str() {
                "VACUUM" => (VACUUM_OPTIONS, "VACUUM option"),
                "ANALYZE" | "ANALYSE" => (ANALYZE_OPTIONS, "ANALYZE option"),
                "CLUSTER" => (CLUSTER_OPTIONS, "CLUSTER option"),
                "REINDEX" => (REINDEX_OPTIONS, "REINDEX option"),
                _ => return Vec::new(),
            };
            option_rule(&utility.options, known, what, statement)
        }
        _ => Vec::new(),
    }
}

/// CREATE FUNCTION: language, parameter names, result type and body, in the order PostgreSQL checks them.
fn function_rules(
    create: &CreateFunction,
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    let table_columns: Vec<&Identifier> = create
        .options
        .iter()
        .filter_map(|option| match option {
            Expression::Tuple(tuple) => match tuple.expressions.split_first() {
                Some((word, columns)) if var_is(word, "RETURNS TABLE") => Some(columns),
                _ => None,
            },
            _ => None,
        })
        .flatten()
        .filter_map(|column| match column {
            Expression::ColumnDef(column) => Some(&column.name),
            _ => None,
        })
        .collect();
    let mut parameters: Vec<(Option<&Identifier>, Mode)> =
        create.parameters.iter().map(parameter).collect();
    parameters.extend(table_columns.iter().map(|name| (Some(*name), Mode::Table)));
    if let Some(problem) = routine_rule(create.language.as_deref(), create.body.as_ref(), node) {
        return vec![problem];
    }
    let found: Vec<NameFinding> = duplicate_parameter_rule(&parameters, context, node);
    if !found.is_empty() {
        return found;
    }
    let returns: bool = create.return_type.is_some()
        || create.options.iter().any(|option| match option {
            Expression::Tuple(tuple) => tuple.expressions.first().is_some_and(
                |word| matches!(word, Expression::Var(var) if var.this.starts_with("RETURNS")),
            ),
            _ => false,
        })
        || parameters
            .iter()
            .any(|(_, mode)| matches!(mode, Mode::Out | Mode::InOut | Mode::Table));
    if !returns {
        return vec![finding(
            ("E251", SCOPE_PHASE),
            "Function result type must be specified".to_owned(),
            node,
        )];
    }
    if polymorphic_sql_body(&create.parameters, create.body.as_ref()) {
        return vec![polymorphic_body_finding(node)];
    }
    body_rule(create.body.as_ref(), node).into_iter().collect()
}

/// CREATE PROCEDURE: language, parameter names and body; a procedure needs no result type.
fn procedure_rules(
    create: &CreateProcedure,
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    if let Some(problem) = routine_rule(create.language.as_deref(), create.body.as_ref(), node) {
        return vec![problem];
    }
    let parameters: Vec<(Option<&Identifier>, Mode)> =
        create.parameters.iter().map(parameter).collect();
    let found: Vec<NameFinding> = duplicate_parameter_rule(&parameters, context, node);
    if !found.is_empty() {
        return found;
    }
    if polymorphic_sql_body(&create.parameters, create.body.as_ref()) {
        return vec![polymorphic_body_finding(node)];
    }
    body_rule(create.body.as_ref(), node).into_iter().collect()
}

/// Whether a routine with an unquoted SQL body takes a polymorphic input, which PostgreSQL refuses before it reads the body (functioncmds.c).
fn polymorphic_sql_body(parameters: &[FunctionParameter], body: Option<&FunctionBody>) -> bool {
    matches!(
        body,
        Some(FunctionBody::Return(_) | FunctionBody::Statements(_))
    ) && parameters.iter().any(|parameter| {
        !matches!(parameter.mode, Some(ParameterMode::Out))
            && matches!(&parameter.data_type, DataType::Custom { name, .. } if polymorphic(name))
    })
}

/// Whether a type name written as `name`, bare or in `pg_catalog`, quoted or not, is a polymorphic pseudo-type.
fn polymorphic(name: &str) -> bool {
    let folded = |part: &str| match part
        .strip_prefix('"')
        .and_then(|part| part.strip_suffix('"'))
    {
        Some(quoted) => quoted.to_owned(),
        None => part.to_ascii_lowercase(),
    };
    let parts: Vec<String> = name.split('.').map(folded).collect();
    match parts.as_slice() {
        [schema, type_name] if schema == CATALOG_SCHEMA => {
            POLYMORPHIC_TYPES.contains(&type_name.as_str())
        }
        [type_name] => POLYMORPHIC_TYPES.contains(&type_name.as_str()),
        _ => false,
    }
}

/// Whether `statement` creates a routine PostgreSQL refuses before reading its body, so no rule reads the body.
pub(crate) fn refused_before_body(statement: &Expression) -> bool {
    match statement {
        Expression::CreateFunction(create) => {
            polymorphic_sql_body(&create.parameters, create.body.as_ref())
        }
        Expression::CreateProcedure(create) => {
            polymorphic_sql_body(&create.parameters, create.body.as_ref())
        }
        _ => false,
    }
}

/// The refusal of a polymorphic input to a routine with an unquoted SQL body.
fn polymorphic_body_finding(node: &Expression) -> NameFinding {
    finding(
        ("E282", TYPE_PHASE),
        "An SQL function with an unquoted body cannot have polymorphic arguments".to_owned(),
        node,
    )
}

fn parameter(parameter: &FunctionParameter) -> (Option<&Identifier>, Mode) {
    let mode: Mode = match parameter.mode {
        None | Some(ParameterMode::In) => Mode::In,
        Some(ParameterMode::Out) => Mode::Out,
        Some(ParameterMode::InOut) => Mode::InOut,
        Some(ParameterMode::Variadic) => Mode::Variadic,
    };
    (parameter.name.as_ref(), mode)
}

/// No LANGUAGE and no SQL-standard body to imply SQL.
fn routine_rule(
    language: Option<&str>,
    body: Option<&FunctionBody>,
    node: &Expression,
) -> Option<NameFinding> {
    let standard: bool = matches!(
        body,
        Some(FunctionBody::Return(_) | FunctionBody::Statements(_))
    );
    (language.is_none() && !standard).then(|| {
        finding(
            ("E250", SCOPE_PHASE),
            "No language specified".to_owned(),
            node,
        )
    })
}

/// No AS clause and no SQL-standard body.
fn body_rule(body: Option<&FunctionBody>, node: &Expression) -> Option<NameFinding> {
    body.is_none().then(|| {
        finding(
            ("E253", SCOPE_PHASE),
            "No function body specified".to_owned(),
            node,
        )
    })
}

/// Two parameters of one name, except an input beside an output (functioncmds.c).
fn duplicate_parameter_rule(
    parameters: &[(Option<&Identifier>, Mode)],
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    let input = |mode: Mode| matches!(mode, Mode::In | Mode::Variadic);
    let output = |mode: Mode| matches!(mode, Mode::Out | Mode::Table);
    for (at, (name, mode)) in parameters.iter().enumerate() {
        let Some(name) = name else {
            continue;
        };
        let clash = parameters[..at].iter().any(|(earlier, earlier_mode)| {
            !(input(*mode) && output(*earlier_mode))
                && !(input(*earlier_mode) && output(*mode))
                && earlier
                    .is_some_and(|earlier| resolved(earlier, context) == resolved(name, context))
        });
        if clash {
            return vec![finding(
                ("E255", SCOPE_PHASE),
                format!("Parameter name '{}' is used more than once", name.name),
                node,
            )];
        }
    }
    Vec::new()
}

/// CREATE AGGREGATE, CAST, OPERATOR, TYPE, COLLATION, PUBLICATION and SUBSCRIPTION.
fn object_rules(
    create: &CreateObject,
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    match create.kind.as_str() {
        "AGGREGATE" => aggregate_rules(create, context, node),
        "CAST" => cast_rule(&create.operands, node),
        "OPERATOR" => (!create
            .properties
            .iter()
            .any(|property| property_is(property, "rightarg")))
        .then(|| {
            finding(
                ("E262", SCOPE_PHASE),
                "Operator argument types must be specified, the right one at least".to_owned(),
                node,
            )
        })
        .into_iter()
        .collect(),
        "TYPE" if create.source == COMPOSITE_SOURCE => {
            attribute_rule(&create.operands, context, node)
        }
        "COLLATION" => collation_rule(&create.properties, node),
        "PUBLICATION" => option_rule(
            &create.operands,
            PUBLICATION_PARAMETERS,
            "publication parameter",
            node,
        ),
        "SUBSCRIPTION" => option_rule(
            &create.operands,
            SUBSCRIPTION_PARAMETERS,
            "subscription parameter",
            node,
        ),
        _ => Vec::new(),
    }
}

/// Whether `property` is named `name`.
fn property_is(property: &ObjectProperty, name: &str) -> bool {
    property
        .name
        .as_ref()
        .is_some_and(|written| written.name.eq_ignore_ascii_case(name))
}

/// CREATE AGGREGATE: parameter names, MSTYPE without MSFUNC, and serialization without an internal state.
fn aggregate_rules(
    create: &CreateObject,
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    let mut names: Vec<&Identifier> = Vec::new();
    for operand in &create.operands {
        let (call, ordered): (&Expression, Vec<&Expression>) = match operand {
            Expression::WithinGroup(within) => (
                &within.this,
                within.order_by.iter().map(|key| &key.this).collect(),
            ),
            _ => (operand, Vec::new()),
        };
        let Expression::Function(function) = call else {
            continue;
        };
        for argument in function.args.iter().chain(ordered) {
            let column = match argument {
                Expression::Tuple(tuple) => tuple.expressions.last(),
                _ => Some(argument),
            };
            if let Some(Expression::ColumnDef(column)) = column {
                names.push(&column.name);
            }
        }
    }
    let parameters: Vec<(Option<&Identifier>, Mode)> = names
        .into_iter()
        .map(|name| (Some(name), Mode::In))
        .collect();
    let mut found: Vec<NameFinding> = duplicate_parameter_rule(&parameters, context, node);
    let has = |name: &str| {
        create
            .properties
            .iter()
            .any(|property| property_is(property, name))
    };
    if has("mstype") && !has("msfunc") {
        found.push(finding(
            ("E284", SCOPE_PHASE),
            "Aggregate msfunc must be specified when mstype is specified".to_owned(),
            node,
        ));
    }
    let state: Option<&DataType> = create
        .properties
        .iter()
        .find(|property| property_is(property, "stype"))
        .and_then(|property| match &property.value {
            Some(Expression::DataType(data_type)) => Some(data_type),
            _ => None,
        });
    if (has("serialfunc") || has("deserialfunc"))
        && state.is_some_and(|state| !matches!(state, DataType::Custom { .. } | DataType::Unknown))
    {
        found.push(finding(
            ("E284", SCOPE_PHASE),
            "Serialization functions need the internal transition type".to_owned(),
            node,
        ));
    }
    found
}

/// CREATE CAST from a type to itself, unless a function of two or more arguments coerces its length.
fn cast_rule(operands: &[Expression], node: &Expression) -> Vec<NameFinding> {
    let Some(Expression::Tuple(types)) = operands.first() else {
        return Vec::new();
    };
    let [Expression::DataType(source), Expression::DataType(target)] = types.expressions.as_slice()
    else {
        return Vec::new();
    };
    let one_argument: bool = operands.iter().skip(1).any(|operand| match operand {
        Expression::Tuple(tuple) => match tuple.expressions.as_slice() {
            [word] => var_is(word, "WITHOUT FUNCTION") || var_is(word, "WITH INOUT"),
            [word, Expression::Function(function)] => {
                var_is(word, "WITH FUNCTION") && function.args.len() == 1
            }
            _ => false,
        },
        _ => false,
    });
    match source == target && one_argument {
        true => vec![finding(
            ("E261", SCOPE_PHASE),
            "Source data type and target data type are the same".to_owned(),
            node,
        )],
        false => Vec::new(),
    }
}

/// CREATE TYPE ... AS ( ... ) naming one attribute twice.
fn attribute_rule(
    operands: &[Expression],
    context: LineageContext<'_>,
    node: &Expression,
) -> Vec<NameFinding> {
    let mut names: Vec<String> = Vec::new();
    for operand in operands {
        let Expression::Tuple(attribute) = operand else {
            continue;
        };
        let Some(Expression::Identifier(name)) = attribute.expressions.first() else {
            continue;
        };
        let name: String = resolved(name, context);
        if names.contains(&name) {
            return vec![finding(
                ("E273", SCOPE_PHASE),
                format!("Column '{name}' is specified more than once"),
                node,
            )];
        }
        names.push(name);
    }
    Vec::new()
}

/// More column names than the query returns, for a view, a materialized view or CREATE TABLE AS.
fn column_count_rule(names: usize, query: &Expression, node: &Expression) -> Vec<NameFinding> {
    match select_width(query) {
        Some(width) if names > width => vec![finding(
            ("E268", SCOPE_PHASE),
            format!("{names} column names are specified for a query of {width} columns"),
            node,
        )],
        _ => Vec::new(),
    }
}

/// PostgreSQL's refusal of a partition key, the key at `column` counting from 1, that is a parenthesized constant: an untyped string or NULL has the pseudo-type unknown, which PostgreSQL reports first; any other constant, such as `N'x'`, a string cast to `character`, is refused as a constant.
fn constant_key_problem(column: usize, key: &Expression) -> Option<String> {
    let Expression::Paren(paren) = key else {
        return None;
    };
    match bare(&paren.this) {
        Expression::Null(_) => {}
        Expression::Literal(literal) if untyped_string(literal) => {}
        Expression::Literal(_) | Expression::Boolean(_) => {
            return Some("A constant expression cannot be a partition key".to_owned());
        }
        Expression::Cast(cast)
            if matches!(cast.to, DataType::Char { .. })
                && matches!(&cast.this, Expression::Literal(literal) if untyped_string(literal)) =>
        {
            return Some("A constant expression cannot be a partition key".to_owned());
        }
        _ => return None,
    }
    Some(format!(
        "Partition key column {column} has the pseudo-type unknown"
    ))
}

/// Whether `literal` is a string PostgreSQL has not typed yet.
fn untyped_string(literal: &Literal) -> bool {
    matches!(
        literal,
        Literal::String(_) | Literal::EscapeString(_) | Literal::DollarString(_)
    )
}

/// The refusal of a key of a PARTITION BY list, the key at `column` counting from 1, written with its collation or operator class.
fn key_problem(column: usize, key: &Expression) -> Option<String> {
    match key {
        Expression::Tuple(key) => key
            .expressions
            .iter()
            .find_map(|part| constant_key_problem(column, part)),
        _ => None,
    }
}

/// The refusal of a table property that is PARTITION BY with a constant key: its first such key's, as PostgreSQL checks the keys in order.
fn partition_problem(property: &Expression) -> Option<String> {
    match property {
        Expression::Tuple(tuple) => match tuple.expressions.split_first() {
            Some((word, keys)) if var_is(word, "PARTITION BY") => keys
                .iter()
                .filter(|key| matches!(key, Expression::Tuple(_)))
                .enumerate()
                .find_map(|(at, key)| key_problem(at + 1, key)),
            _ => None,
        },
        _ => None,
    }
}

/// PARTITION BY a key expression that is a constant.
fn partition_key_rule(properties: &[Expression], node: &Expression) -> Vec<NameFinding> {
    properties
        .iter()
        .find_map(partition_problem)
        .map(|problem| finding(("E272", SCOPE_PHASE), problem, node))
        .into_iter()
        .collect()
}

/// The written name of an option tuple `( name [ value ] )`, lower-cased.
fn option_name(option: &Expression) -> Option<String> {
    match option {
        Expression::Tuple(tuple) => match tuple.expressions.first() {
            Some(Expression::Identifier(name)) => Some(name.name.to_ascii_lowercase()),
            _ => None,
        },
        _ => None,
    }
}

/// An option name outside PostgreSQL 18's fixed list for the command.
fn option_rule(
    options: &[Expression],
    known: &[&str],
    what: &str,
    node: &Expression,
) -> Vec<NameFinding> {
    let listed: Vec<&Expression> = options
        .iter()
        .flat_map(|option| match option {
            Expression::Tuple(tuple)
                if tuple
                    .expressions
                    .first()
                    .is_some_and(|word| var_is(word, "WITH")) =>
            {
                tuple.expressions.iter().skip(1).collect()
            }
            _ => vec![option],
        })
        .collect();
    listed
        .into_iter()
        .filter_map(option_name)
        .filter(|name| !known.contains(&name.as_str()))
        .map(|name| {
            finding(
                ("E271", SCOPE_PHASE),
                format!("Unrecognized {what} '{name}'"),
                node,
            )
        })
        .collect()
}

/// ALTER OPERATOR ... SET ( MERGES | HASHES ) on a built-in arithmetic operator, which returns no boolean.
fn operator_flag_rule(operands: &[Expression], node: &Expression) -> Vec<NameFinding> {
    let Some(Expression::Operator(operator)) = operands.first() else {
        return Vec::new();
    };
    let numeric = |side: &Expression| {
        matches!(
            side,
            Expression::DataType(
                DataType::SmallInt { .. }
                    | DataType::Int { .. }
                    | DataType::BigInt { .. }
                    | DataType::Float { .. }
                    | DataType::Double { .. }
                    | DataType::Decimal { .. }
            )
        )
    };
    let arithmetic: bool = matches!(
        operator.operator.as_deref(),
        Some(Expression::Identifier(op)) if ["+", "-", "*", "/"].contains(&op.name.as_str())
    );
    let same: bool = numeric(&operator.this) && operator.expression == operator.this;
    let flagged: bool = operands.iter().skip(1).any(|option| match option {
        Expression::Tuple(tuple) => match tuple.expressions.as_slice() {
            [Expression::Identifier(name)] => {
                ["merges", "hashes"].contains(&name.name.to_ascii_lowercase().as_str())
            }
            [Expression::Identifier(name), Expression::Boolean(value)] => {
                value.value
                    && ["merges", "hashes"].contains(&name.name.to_ascii_lowercase().as_str())
            }
            _ => false,
        },
        _ => false,
    });
    match arithmetic && same && flagged {
        true => vec![finding(
            ("E285", SCOPE_PHASE),
            "Only boolean operators can merge join or hash".to_owned(),
            node,
        )],
        false => Vec::new(),
    }
}

/// The text a collation parameter's value spells, when it is a word or a string, without a quoted word's quotes.
fn property_text(property: &ObjectProperty) -> Option<String> {
    match property.value.as_ref()? {
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::String(text) => Some(text.clone()),
            _ => None,
        },
        Expression::Identifier(name) => Some(name.name.clone()),
        Expression::DataType(DataType::Custom { name, .. }) => match name.strip_prefix('"') {
            Some(quoted) => quoted
                .strip_suffix('"')
                .map(|word| word.replace("\"\"", "\"")),
            None => Some(name.clone()),
        },
        _ => None,
    }
}

/// A property's name, lower-cased, when it has one.
fn property_name(property: &ObjectProperty) -> Option<String> {
    property
        .name
        .as_ref()
        .map(|name| name.name.to_ascii_lowercase())
}

/// CREATE COLLATION with an unknown or repeated parameter, conflicting ones, an unknown provider, or a missing locale.
fn collation_rule(properties: &[ObjectProperty], node: &Expression) -> Vec<NameFinding> {
    let names: Vec<String> = properties.iter().filter_map(property_name).collect();
    if names.len() != properties.len() {
        return Vec::new();
    }
    let has = |name: &str| names.iter().any(|written| written == name);
    let repeated: bool = names
        .iter()
        .enumerate()
        .any(|(at, name)| names[..at].contains(name));
    let unknown: bool = names
        .iter()
        .any(|name| !COLLATION_PARAMETERS.contains(&name.as_str()));
    let conflicting: bool = (has("locale") && (has("lc_collate") || has("lc_ctype")))
        || (has("from") && names.len() != 1);
    let message: Option<String> = if unknown || repeated || conflicting {
        Some("Conflicting, repeated or unrecognized collation parameters".to_owned())
    } else if has("from") {
        None
    } else {
        let provider: Option<String> = match properties
            .iter()
            .find(|property| property_is(property, "provider"))
        {
            Some(property) => match property_text(property) {
                Some(text) => Some(text.to_ascii_lowercase()),
                None => return Vec::new(),
            },
            None => Some("libc".to_owned()),
        };
        match provider.as_deref() {
            Some("libc") if !(has("locale") || (has("lc_collate") && has("lc_ctype"))) => {
                Some("Parameters lc_collate and lc_ctype must be specified".to_owned())
            }
            Some("icu" | "builtin") if !has("locale") => {
                Some("Parameter locale must be specified".to_owned())
            }
            Some(provider) if !COLLATION_PROVIDERS.contains(&provider) => {
                Some(format!("Unrecognized collation provider '{provider}'"))
            }
            _ => None,
        }
    };
    message
        .map(|message| finding(("E286", SCOPE_PHASE), message, node))
        .into_iter()
        .collect()
}

/// CREATE DATABASE with ALLOW_CONNECTIONS or IS_TEMPLATE set to something no boolean spells.
fn database_rule(properties: &[Expression], node: &Expression) -> Vec<NameFinding> {
    let refused = |value: &Expression| match value {
        Expression::Literal(literal) => match literal.as_ref() {
            Literal::String(text) => !["true", "false", "on", "off"]
                .iter()
                .any(|word| text.eq_ignore_ascii_case(word)),
            Literal::Number(digits) => {
                digits
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'.')
                    && !matches!(digits.parse::<u64>(), Ok(0 | 1))
            }
            _ => false,
        },
        _ => false,
    };
    properties
        .iter()
        .filter_map(|property| match property {
            Expression::Tuple(tuple) => match tuple.expressions.as_slice() {
                [Expression::Identifier(name), value]
                    if ["allow_connections", "is_template"]
                        .contains(&name.name.to_ascii_lowercase().as_str())
                        && refused(value) =>
                {
                    Some(finding(
                        ("E287", SCOPE_PHASE),
                        format!(
                            "{} requires a Boolean value",
                            name.name.to_ascii_lowercase()
                        ),
                        node,
                    ))
                }
                _ => None,
            },
            _ => None,
        })
        .collect()
}
