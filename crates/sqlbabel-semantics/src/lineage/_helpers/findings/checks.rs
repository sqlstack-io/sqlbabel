//! What a column reference, USING key or UNPIVOT operand resolves to, as a finding when nothing.

use regex::Regex;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::ExpressionWalk;
use sqlbabel_syntax::expressions::names::models::{Column, Identifier, Literal};
use sqlbabel_syntax::expressions::queries::models::Select;

use crate::dialects::main::dialect_rules::dialect_rules;
use crate::lineage::_helpers::checks::scope_rules::output_width;
use crate::lineage::_helpers::tracing::queries::empty_scope;
use crate::lineage::_helpers::tracing::resolution::key;
use crate::lineage::_helpers::tracing::reuse::holds_unpivot;
use crate::lineage::_helpers::tracing::sources::{from_parts, item_sources, natural, sided_parts};
use crate::lineage::constants::{
    ALIAS_COUNT_CODE, AMBIGUOUS_COLUMN_CODE, COLUMNS_NO_MATCH, CONNECT_BY_LEVEL, NAME_PHASE,
    UNKNOWN_COLUMN_CODE, UNKNOWN_QUALIFIER_CODE, WITH_ORDINALITY_SUFFIX,
};
use crate::lineage::constants::{
    METADATA_PREFIX, POSITIONAL_PREFIX, SEQUENCE_COLUMNS, SINGLE_JOIN_SOURCES, SQL_STAR,
};
use crate::lineage::models::{Engine, NameFinding};
use crate::lineage::models::{LineageContext, LineageScope, MergedKey, NamedQuery, ScopeSource};

/// The level a clause is read in: its scope, the aliases it may read, CONNECT BY and filter joins.
#[derive(Clone, Copy)]
pub(crate) struct Level<'s, 'a> {
    pub(crate) scope: &'s LineageScope<'a>,
    /// The output aliases of enclosing levels the clause may read.
    pub(crate) enclosing: &'s [String],
    /// This level's output aliases the clause may read.
    pub(crate) own: &'s [String],
    /// The name of the projection being read, which hides own aliases spelled the same.
    pub(crate) hidden: Option<&'s str>,
    /// Whether the keys of a window the clause reads may read this level's output aliases.
    pub(crate) windows_read_outputs: bool,
    pub(crate) connect: bool,
    /// Whether a SEMI or ANTI join filters the level, its right side hidden from the outputs.
    pub(crate) filtering_join: bool,
}

/// The output aliases a clause at `level` may read: enclosing levels', then its own unhidden ones.
pub(crate) fn level_outputs<'s>(
    level: Level<'s, '_>,
    context: LineageContext<'_>,
) -> impl Iterator<Item = &'s str> {
    let own = level.own.iter().filter(move |alias| {
        level
            .hidden
            .is_none_or(|hidden| !context.profile.same_identifier(alias, hidden))
    });
    level.enclosing.iter().chain(own).map(String::as_str)
}

/// What a column reference resolves to, as a finding when it resolves to nothing.
pub(crate) fn column_finding(
    column: &Column,
    (level, bound): (&Level<'_, '_>, &[String]),
    context: LineageContext<'_>,
) -> Option<NameFinding> {
    let name: &Identifier = &column.name;
    if name.name.is_empty() || name.name == SQL_STAR {
        return None;
    }
    let wanted: String = key(name, context);
    let span = name.span.or(column.span);
    let finding = |code: &'static str, message: String| NameFinding {
        code,
        message,
        span,
        written: name.name.clone(),
        phase: NAME_PHASE,
        ..NameFinding::default()
    };
    let written: String = match dialect_rules(context.profile).findings_keep_written_case() {
        true => name.name.clone(),
        false => name.name.to_lowercase(),
    };
    if pseudo_column(name, column.table.is_some(), context) {
        return None;
    }
    if let Some(qualifier) = &column.table {
        let field_of_bound: bool = bound.iter().any(|name| {
            context
                .profile
                .same_identifier(name, &key(qualifier, context))
        });
        if field_of_bound {
            return None;
        }
        return qualified_finding((qualifier, &wanted, &written), (level, bound), context).map(
            |(code, message, at)| NameFinding {
                span: at.or(span),
                ..finding(code, message)
            },
        );
    }
    if bound
        .iter()
        .any(|bound| context.profile.same_identifier(bound, &wanted))
        || connect_by_level(name, level, context)
    {
        return None;
    }
    let mut scope: Option<&LineageScope<'_>> = Some(level.scope);
    while let Some(current) = scope {
        if merged_answers(current, &wanted, context) {
            return None;
        }
        let matches: usize = offering_count(current, &wanted, context);
        if matches > 1
            && !(level.filtering_join && std::ptr::eq(current, level.scope))
            && !single_join_prefers_left(current, context)
        {
            return Some(finding(
                AMBIGUOUS_COLUMN_CODE,
                format!(
                    "Ambiguous unqualified column '{written}' found in {matches} referenced tables"
                ),
            ));
        }
        if matches >= 1
            || current
                .sources
                .iter()
                .any(|source| unjudged(source) || source.query.faulted)
        {
            return None;
        }
        scope = current.outer;
    }
    if level_outputs(*level, context).any(|output| context.profile.same_identifier(output, &wanted))
        || keyword_function(column, level.scope, context)
        || (column.table.is_none()
            && column.name.quoted
            && dialect_rules(context.profile).unknown_quoted_names_read_as_text())
        || (column.table.is_none() && names_item_row(level.scope, &wanted, context))
    {
        return None;
    }
    Some(finding(
        UNKNOWN_COLUMN_CODE,
        unknown_message(&written, level.scope, context),
    ))
}

/// Whether `wanted` names a FROM item in reach, whose row the dialect reads for a bare name.
fn names_item_row(scope: &LineageScope<'_>, wanted: &str, context: LineageContext<'_>) -> bool {
    if !dialect_rules(context.profile).bare_item_names_read_as_rows() {
        return false;
    }
    let mut reach: Option<&LineageScope<'_>> = Some(scope);
    while let Some(current) = reach {
        if current.sources.iter().any(|source| {
            source
                .key
                .as_deref()
                .is_some_and(|key| context.profile.same_identifier(key, wanted))
        }) {
            return true;
        }
        reach = current.outer;
    }
    false
}

/// A bare DuckDB value keyword no FROM item in scope offers, which DuckDB reads as its function.
pub(crate) fn keyword_function(
    column: &Column,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> bool {
    column.table.is_none() && value_keyword(&column.name, scope, context)
}

/// Whether an unqualified name is a dialect value keyword that no FROM item in reach offers.
pub(crate) fn value_keyword(
    name: &Identifier,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> bool {
    if name.quoted
        || !context
            .profile
            .value_keywords()
            .iter()
            .any(|keyword| name.name.eq_ignore_ascii_case(keyword))
    {
        return false;
    }
    let wanted: String = key(name, context);
    let mut current: Option<&LineageScope<'_>> = Some(scope);
    while let Some(level) = current {
        if offering_count(level, &wanted, context) > 0
            || level
                .merged
                .iter()
                .any(|merged| context.profile.same_identifier(&merged.column.key, &wanted))
        {
            return false;
        }
        current = level.outer;
    }
    true
}

/// Whether the dialect reads a name both sides of the one join offer from the left side.
fn single_join_prefers_left(scope: &LineageScope<'_>, context: LineageContext<'_>) -> bool {
    dialect_rules(context.profile).single_join_prefers_left()
        && scope.sources.len() == SINGLE_JOIN_SOURCES
}

/// A qualified reference's finding: its qualifier names no FROM item, or a closed one lacks it.
fn qualified_finding(
    (qualifier, wanted, written): (&Identifier, &str, &str),
    (level, bound): (&Level<'_, '_>, &[String]),
    context: LineageContext<'_>,
) -> Option<(
    &'static str,
    String,
    Option<sqlbabel_syntax::tokens::models::Span>,
)> {
    let alias: String = key(qualifier, context);
    let mut scope: Option<&LineageScope<'_>> = Some(level.scope);
    while let Some(current) = scope {
        let named: Vec<&ScopeSource> = sources_named(current, &alias, context);
        if let Some(source) = named.first() {
            let by_alias: bool =
                dialect_rules(context.profile).messages_name_unstored_items_by_alias();
            let table: String = match by_alias && source.query.stored_relation.is_none() {
                true => qualifier.name.clone(),
                false => display_name(source, &alias),
            };
            return named
                .iter()
                .all(|member| {
                    !unjudged(member) && !member.query.faulted && !offers(member, wanted, context)
                })
                .then(|| {
                    (
                        UNKNOWN_COLUMN_CODE,
                        format!("Unknown column '{written}' in table '{table}'"),
                        None,
                    )
                });
        }
        scope = current.outer;
    }
    let no_relation: bool = match dialect_rules(context.profile).qualifiers_reach_every_name() {
        true => clickhouse_no_relation(&alias, (level, bound), context),
        false => definitely_no_relation(&alias, level, context),
    };
    if !no_relation {
        return None;
    }
    Some((
        UNKNOWN_QUALIFIER_CODE,
        format!(
            "Unknown table or alias '{}' referenced by column '{written}'",
            qualifier.name
        ),
        qualifier.span,
    ))
}

/// Whether an unaliased function item goes by `alias`, with or without its schema and WITH ORDINALITY.
fn function_item_named(name: &str, alias: &str, context: LineageContext<'_>) -> bool {
    let name: &str = match name.len().checked_sub(WITH_ORDINALITY_SUFFIX.len()) {
        Some(end)
            if name.is_char_boundary(end)
                && name[end..].eq_ignore_ascii_case(WITH_ORDINALITY_SUFFIX) =>
        {
            &name[..end]
        }
        _ => name,
    };
    let base: &str = name.rsplit('.').next().unwrap_or(name);
    context.profile.same_identifier(name, alias) || context.profile.same_identifier(base, alias)
}

/// Whether a qualifier names nothing: where it names items, only item names and struct columns.
fn definitely_no_relation(alias: &str, level: &Level<'_, '_>, context: LineageContext<'_>) -> bool {
    let by_name: bool = dialect_rules(context.profile).qualifiers_name_items_by_name();
    let mut scope: Option<&LineageScope<'_>> = Some(level.scope);
    while let Some(current) = scope {
        if current.join_aliases.iter().any(|source| {
            source
                .key
                .as_deref()
                .is_some_and(|key| context.profile.same_identifier(key, alias))
        }) || current.sources.iter().any(|source| {
            let unnamed: bool = source.key.is_none() && !source.query.derived;
            offers(source, alias, context)
                || match by_name {
                    true => source
                        .query
                        .function_name
                        .as_deref()
                        .map_or(unnamed, |name| function_item_named(name, alias, context)),
                    false => unjudged(source) || unnamed,
                }
        }) {
            return false;
        }
        scope = current.outer;
    }
    true
}

/// Whether a ClickHouse qualifier names nothing in reach; wrong for an open relation's subcolumn reads.
fn clickhouse_no_relation(
    alias: &str,
    (level, bound): (&Level<'_, '_>, &[String]),
    context: LineageContext<'_>,
) -> bool {
    let named = |name: &str| context.profile.same_identifier(name, alias);
    if bound
        .iter()
        .map(String::as_str)
        .chain(level_outputs(*level, context))
        .any(named)
    {
        return false;
    }
    let mut scope: Option<&LineageScope<'_>> = Some(level.scope);
    while let Some(current) = scope {
        let in_scope = current
            .ctes
            .iter()
            .map(|cte| cte.key.as_str())
            .chain(current.aliases.iter().map(|alias| alias.key.as_str()))
            .chain(current.lambda_names.iter().map(String::as_str));
        if in_scope.into_iter().any(named)
            || current
                .sources
                .iter()
                .any(|source| clickhouse_source_names(source, alias, context))
        {
            return false;
        }
        scope = current.outer;
    }
    true
}

/// Whether a FROM item may be what a ClickHouse qualifier names: its table, or a known column it begins.
fn clickhouse_source_names(source: &ScopeSource, alias: &str, context: LineageContext<'_>) -> bool {
    let dotted: String = format!("{alias}.");
    let table: Option<&str> = source
        .query
        .written_name
        .as_deref()
        .and_then(|written| written.rsplit('.').next());
    (source.key.is_none() && !source.query.derived)
        || table.is_some_and(|table| table.eq_ignore_ascii_case(alias))
        || source.query.columns.iter().any(|offered| {
            context.profile.same_identifier(&offered.key, alias) || offered.key.starts_with(&dotted)
        })
}

/// A pseudo-column no relation lists: `METADATA$…`, `$n`, the dialect's own, NEXTVAL or CURRVAL.
fn pseudo_column(name: &Identifier, qualified: bool, context: LineageContext<'_>) -> bool {
    let upper: String = name.name.to_uppercase();
    !name.quoted
        && (upper.starts_with(METADATA_PREFIX)
            || name
                .name
                .strip_prefix(POSITIONAL_PREFIX)
                .is_some_and(|digits| {
                    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
                })
            || dialect_rules(context.profile)
                .pseudo_columns()
                .iter()
                .any(|pseudo| name.name.eq_ignore_ascii_case(pseudo))
            || (qualified && SEQUENCE_COLUMNS.contains(&upper.as_str())))
}

/// CONNECT BY LEVEL, a pseudo-column of a hierarchical query.
fn connect_by_level(name: &Identifier, level: &Level<'_, '_>, context: LineageContext<'_>) -> bool {
    level.connect
        && dialect_rules(context.profile).has_connect_by_level()
        && !name.quoted
        && name.name.eq_ignore_ascii_case(CONNECT_BY_LEVEL)
}

/// A COLUMNS pattern that matches no column of FROM items that list all of theirs.
pub(crate) fn columns_pattern_finding(
    pattern: &Expression,
    level: &Level<'_, '_>,
    context: LineageContext<'_>,
) -> Option<NameFinding> {
    let Expression::Literal(literal) = pattern else {
        return None;
    };
    let (Literal::String(pattern) | Literal::JoinedString(pattern, _), true) = (
        literal.as_ref(),
        dialect_rules(context.profile).checks_columns_patterns(),
    ) else {
        return None;
    };
    let pattern: Regex = match Regex::new(pattern) {
        Ok(pattern) => pattern,
        Err(_) => return None,
    };
    let sources = &level.scope.sources;
    (!sources.is_empty()
        && !sources.iter().any(unjudged)
        && !sources
            .iter()
            .flat_map(|source| source.query.columns.iter())
            .any(|column| pattern.is_match(&column.name)))
    .then(|| NameFinding {
        code: UNKNOWN_COLUMN_CODE,
        message: COLUMNS_NO_MATCH.to_owned(),
        phase: NAME_PHASE,
        ..NameFinding::default()
    })
}

/// The words of an unknown column: in the one named FROM item, or in none of the items.
fn unknown_message(written: &str, scope: &LineageScope<'_>, context: LineageContext<'_>) -> String {
    match scope.sources.as_slice() {
        [only] if only.key.is_some() || only.query.written_name.is_some() => {
            let alias: &str = only.key.as_deref().unwrap_or_default();
            let by_alias: bool = dialect_rules(context.profile)
                .messages_name_unstored_items_by_alias()
                && only.query.stored_relation.is_none()
                && !alias.is_empty();
            let table: String = match by_alias {
                true => alias.to_owned(),
                false => display_name(only, alias),
            };
            format!("Unknown column '{written}' in table '{table}'")
        }
        _ => format!("Unknown column '{written}' (not found in any referenced table)"),
    }
}

/// A USING key a closed side of its join lacks, or on DuckDB a NATURAL join of closed sides sharing no name.
pub(crate) fn using_findings(
    select: &Select,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Vec<NameFinding> {
    let at = select.expressions.first().and_then(Expression::source_span);
    let mut findings: Vec<NameFinding> = Vec::new();
    let sources = |parts: std::ops::Range<usize>| {
        let at = |part: usize| {
            scope.starts.get(part).map_or(scope.sources.len(), |start| {
                *start.min(&scope.sources.len())
            })
        };
        &scope.sources[at(parts.start)..at(parts.end)]
    };
    for part in sided_parts(select) {
        let Some(join) = part.join else {
            continue;
        };
        let (left, right) = (sources(part.left), sources(part.right));
        if natural(join.kind)
            && Engine::of(context) == Engine::DuckDB
            && !shares_name(left, right, context)
        {
            findings.push(NameFinding {
                code: UNKNOWN_COLUMN_CODE,
                message: "NATURAL JOIN has no column both sides offer".to_owned(),
                span: join.this.source_span().or(at),
                phase: NAME_PHASE,
                ..NameFinding::default()
            });
        }
        for name in &join.using {
            let wanted: String = key(name, context);
            if lacks(left, &wanted, context) || lacks(right, &wanted, context) {
                findings.push(NameFinding {
                    code: UNKNOWN_COLUMN_CODE,
                    message: format!("JOIN USING column '{}' must exist on both sides", name.name),
                    span: at,
                    written: name.name.clone(),
                    phase: NAME_PHASE,
                    ..NameFinding::default()
                });
            }
        }
    }
    findings
}

/// Whether a side of a join is open or offers a column the other side offers.
fn shares_name(left: &[ScopeSource], right: &[ScopeSource], context: LineageContext<'_>) -> bool {
    left.iter().chain(right).any(unjudged)
        || right
            .iter()
            .flat_map(|source| source.query.columns.iter())
            .any(|column| !lacks(left, &column.key, context))
}

/// Whether a closed side of a join offers no column named `wanted`.
fn lacks(side: &[ScopeSource], wanted: &str, context: LineageContext<'_>) -> bool {
    !side.iter().any(unjudged) && !side.iter().any(|source| offers(source, wanted, context))
}

/// UNPIVOT operands its closed input does not offer; an item holding no UNPIVOT is not walked.
pub(crate) fn unpivot_findings(
    item: &Expression,
    ctes: &[NamedQuery],
    context: LineageContext<'_>,
) -> Vec<NameFinding> {
    let mut findings: Vec<NameFinding> = Vec::new();
    if !holds_unpivot(item) {
        return findings;
    }
    for node in item.dfs() {
        let Expression::Unpivot(unpivot) = node else {
            continue;
        };
        let input: Vec<ScopeSource> =
            item_sources(&unpivot.this, &empty_scope(ctes, None), context);
        if input.iter().any(unjudged) {
            continue;
        }
        for operand in unpivot.columns.iter().flat_map(|operand| operand.dfs()) {
            let Expression::Column(column) = operand else {
                continue;
            };
            let wanted: String = key(&column.name, context);
            if !input.iter().any(|source| offers(source, &wanted, context)) {
                findings.push(NameFinding {
                    code: UNKNOWN_COLUMN_CODE,
                    message: format!("Unknown UNPIVOT input column '{}'", column.name.name),
                    span: column.span.or(column.name.span),
                    written: column.name.name.clone(),
                    phase: NAME_PHASE,
                    ..NameFinding::default()
                });
            }
        }
    }
    findings
}

/// The column a field follows: its own finding, unless the field is a pseudo-column or with it names a FROM item and a column of it.
pub(crate) fn field_access_finding(
    column: &Column,
    field: &Identifier,
    (level, bound): (&Level<'_, '_>, &[String]),
    context: LineageContext<'_>,
) -> Option<NameFinding> {
    if pseudo_column(field, true, context) {
        return None;
    }
    let parts: Vec<String> = column
        .table
        .iter()
        .chain([&column.name, field])
        .map(|part| key(part, context))
        .collect();
    if (parts.len() - 1..=parts.len())
        .any(|length| names_relation(&parts[..length], level, context))
    {
        return None;
    }
    column_finding(column, (level, bound), context)
}

/// Whether the resolved `parts` and the resolved name of a FROM item in reach agree from their last segment back.
fn names_relation(parts: &[String], level: &Level<'_, '_>, context: LineageContext<'_>) -> bool {
    let mut scope: Option<&LineageScope<'_>> = Some(level.scope);
    while let Some(current) = scope {
        let named: bool = current
            .sources
            .iter()
            .chain(&current.join_aliases)
            .filter_map(|source| source.query.resolved_name.as_deref())
            .any(|resolved| ends_alike(resolved, parts, context));
        if named {
            return true;
        }
        scope = current.outer;
    }
    false
}

/// Whether the dotted `resolved` name and `parts` agree from their last segment back.
fn ends_alike(resolved: &str, parts: &[String], context: LineageContext<'_>) -> bool {
    resolved
        .rsplit('.')
        .zip(parts.iter().rev())
        .all(|(segment, part)| context.profile.same_identifier(segment, part))
}

/// Whether `source` offers a column named `wanted`; a stored table also its system columns.
fn offers(source: &ScopeSource, wanted: &str, context: LineageContext<'_>) -> bool {
    source
        .query
        .columns
        .iter()
        .any(|offered| context.profile.same_identifier(&offered.key, wanted))
        || (source.query.stored_relation.is_some()
            && dialect_rules(context.profile)
                .system_columns()
                .contains(&wanted))
}

/// Whether a USING or NATURAL key named `wanted` answers it: where other items may share the name, alone.
fn merged_answers(scope: &LineageScope<'_>, wanted: &str, context: LineageContext<'_>) -> bool {
    let named = |merged: &&MergedKey| context.profile.same_identifier(&merged.column.key, wanted);
    if !scope.merged.iter().any(|merged| named(&merged)) {
        return false;
    }
    if dialect_rules(context.profile).merged_keys_hide_other_items() {
        return true;
    }
    let keys: Vec<&std::ops::Range<usize>> = scope
        .merged
        .iter()
        .filter(named)
        .map(|merged| &merged.sources)
        .collect();
    let uncovered: usize = scope
        .sources
        .iter()
        .enumerate()
        .filter(|(index, source)| !covered(&keys, *index) && offers(source, wanted, context))
        .count();
    keys.len() + uncovered <= 1
}

/// Whether one of the merged keys' joins holds the `index`th source.
fn covered(keys: &[&std::ops::Range<usize>], index: usize) -> bool {
    keys.iter().any(|range| range.contains(&index))
}

/// How many FROM items offer `wanted`, two under one name counted once.
fn offering_count(scope: &LineageScope<'_>, wanted: &str, context: LineageContext<'_>) -> usize {
    let mut names: Vec<&str> = Vec::new();
    let mut keyless: usize = 0;
    for source in scope
        .sources
        .iter()
        .filter(|source| offers(source, wanted, context))
    {
        match source.key.as_deref() {
            Some(name) if !names.contains(&name) => names.push(name),
            Some(_) => {}
            None => keyless += 1,
        }
    }
    names.len() + keyless
}

/// Whether a FROM item's names are not judged: open, VALUES, or with an output of unknown name.
fn unjudged(source: &ScopeSource) -> bool {
    source.query.open
        || source.query.from_values
        || source
            .query
            .columns
            .iter()
            .any(|column| column.name.is_empty())
}

/// The FROM items `wanted` names in `scope`: one, or each member of an aliased join group.
fn sources_named<'s>(
    scope: &'s LineageScope<'_>,
    wanted: &str,
    context: LineageContext<'_>,
) -> Vec<&'s ScopeSource> {
    scope
        .sources
        .iter()
        .chain(&scope.join_aliases)
        .filter(|source| {
            source
                .key
                .as_deref()
                .is_some_and(|key| context.profile.same_identifier(key, wanted))
        })
        .collect()
}

/// How a finding names a FROM item: the table it names as written, else its alias, in lower case.
fn display_name(source: &ScopeSource, alias: &str) -> String {
    source
        .query
        .written_name
        .clone()
        .unwrap_or_else(|| alias.to_lowercase())
}

/// FROM items with more column aliases than their relation has columns, as polyglot words it.
pub(crate) fn alias_count_findings(
    select: &Select,
    scope: &LineageScope<'_>,
    context: LineageContext<'_>,
) -> Vec<NameFinding> {
    let mut findings: Vec<NameFinding> = Vec::new();
    for (item, _) in from_parts(select) {
        let (relation, aliases, width) = match item {
            Expression::Subquery(subquery) => (
                "Derived-table",
                &subquery.column_aliases,
                output_width(&subquery.this),
            ),
            Expression::Alias(alias) => (
                "Derived-table",
                &alias.column_aliases,
                output_width(&alias.this),
            ),
            Expression::Table(table) => {
                let name: String = key(table.alias.as_ref().unwrap_or(&table.name), context);
                let width: Option<usize> = scope
                    .sources
                    .iter()
                    .find(|source| source.key.as_deref() == Some(name.as_str()))
                    .filter(|source| !source.query.open && !source.query.columns.is_empty())
                    .map(|source| source.query.columns.len());
                ("Table", &table.column_aliases, width)
            }
            _ => continue,
        };
        if !aliases.is_empty() && width.is_some_and(|width| aliases.len() > width) {
            findings.push(NameFinding {
                code: ALIAS_COUNT_CODE,
                message: format!("{relation} column alias count exceeds its output column count"),
                span: aliases.last().and_then(|alias| alias.span),
                phase: NAME_PHASE,
                ..NameFinding::default()
            });
        }
    }
    findings
}
