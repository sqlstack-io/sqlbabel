//! Result clauses after a query: `FOR XML`, `FOR JSON` and `FOR BROWSE`.

use std::collections::HashMap;

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::queries::models::ResultClause;
use sqlbabel_syntax::expressions::statements::models::Lock;
use sqlbabel_syntax::expressions::tables::models::QueryOption;
use sqlbabel_syntax::expressions::types::models::Tuple;

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{literal, var};
use crate::parse::constants::{
    BROWSE_IN_SET_OPERATION, BROWSE_NESTED, BROWSE_WITH_WRITE, HINT_CONFLICTS, INDEPENDENT_HINTS,
    JSON_MODES, JSON_ROOT, JSON_ROOT_WITHOUT_WRAPPER, JSON_WITHOUT_ARRAY_WRAPPER, MAX_GRANT,
    MAX_INTEGER_DIGITS, MAX_TRACE_FLAG, NAMED_XML_MODES, TRACE_HINT, XML_MODES,
};
use crate::scan::models::{NumberKind, TokenKind};

#[derive(Default)]
struct HintLimits {
    integers: HashMap<String, i32>,
    groups: HashMap<usize, &'static str>,
    minimum: Option<f64>,
    maximum: Option<f64>,
    scaleout: bool,
    plan: bool,
}

/// A result clause belongs to the complete query inside any surrounding parentheses.
fn result_owner(query: &mut Expression) -> &mut Expression {
    match query {
        Expression::Paren(paren) => result_owner(&mut paren.this),
        Expression::Subquery(subquery) => result_owner(&mut subquery.this),
        owner => owner,
    }
}

/// Check only set operands, not subqueries in a projection or a source.
fn writes_table(query: &Expression) -> bool {
    let mut pending = vec![query];
    while let Some(node) = pending.pop() {
        match node {
            Expression::Select(select) if select.into.is_some() => return true,
            Expression::Union(set) => pending.extend([&set.left, &set.right]),
            Expression::Intersect(set) => pending.extend([&set.left, &set.right]),
            Expression::Except(set) => pending.extend([&set.left, &set.right]),
            Expression::Paren(paren) => pending.push(&paren.this),
            Expression::Subquery(subquery) => pending.push(&subquery.this),
            _ => {}
        }
    }
    false
}

/// The result clause `query` ends in, `XML` or `JSON`; absent when it ends in neither.
pub(crate) fn xml_or_json_clause_name(query: &Expression) -> Option<&'static str> {
    let clause = match query {
        Expression::Select(select) if !select.for_xml.is_empty() => return Some("XML"),
        Expression::Select(select) if !select.for_json.is_empty() => return Some("JSON"),
        Expression::Union(set) => set.result_clause.as_deref(),
        Expression::Intersect(set) => set.result_clause.as_deref(),
        Expression::Except(set) => set.result_clause.as_deref(),
        Expression::Paren(paren) => return xml_or_json_clause_name(&paren.this),
        Expression::Subquery(subquery) if subquery.alias.is_none() => {
            return xml_or_json_clause_name(&subquery.this);
        }
        _ => None,
    };
    clause.map(|value| match value {
        ResultClause::Xml(_) => "XML",
        ResultClause::Json(_) => "JSON",
    })
}

/// Whether `query` ends in `FOR BROWSE`.
pub(crate) fn has_browse(query: &Expression) -> bool {
    match query {
        Expression::Select(select) => !select.locks.is_empty(),
        Expression::Paren(paren) => has_browse(&paren.this),
        Expression::Subquery(subquery) if subquery.alias.is_none() => has_browse(&subquery.this),
        _ => false,
    }
}

impl<'sql> Parser<'sql> {
    /// `FOR XML mode [, directive ...]` or `FOR JSON mode [, option ...]` after `query`, when it comes next.
    pub(crate) fn xml_or_json_clause(
        &mut self,
        mut query: Expression,
        outer: bool,
    ) -> Parsing<Expression> {
        if !(self.kw("FOR") && self.kw_in(1, &["XML", "JSON"])) {
            return Ok(query);
        }
        let start: usize = self.offset();
        let json: bool = self.kw_at(1, "JSON");
        self.at += 2;
        let options: Vec<Expression> = match json {
            true => self.json_options()?,
            false => self.xml_options()?,
        };
        if xml_or_json_clause_name(&query).is_some() {
            return Err(self.error());
        }
        if writes_table(&query) {
            let clause: &str = if json { "JSON" } else { "XML" };
            return Err(self.error_with(&format!(
                "The FOR {clause} clause is not allowed in a SELECT INTO statement."
            )));
        }
        let clause = if json {
            ResultClause::Json(options)
        } else {
            ResultClause::Xml(options)
        };
        match result_owner(&mut query) {
            Expression::Select(select) => match clause {
                ResultClause::Json(options) => select.for_json = options,
                ResultClause::Xml(options) => select.for_xml = options,
            },
            _ if !outer => {
                return Err(self
                    .error_with("FOR XML and FOR JSON cannot serialize a nested set operation."));
            }
            Expression::Union(set) => set.result_clause = Some(Box::new(clause)),
            Expression::Intersect(set) => set.result_clause = Some(Box::new(clause)),
            Expression::Except(set) => set.result_clause = Some(Box::new(clause)),
            _ => return Err(self.gap("set_operation_for_xml_json", start)),
        }
        Ok(query)
    }

    /// Statement-level hints follow result clauses, including `FOR BROWSE`.
    pub(crate) fn query_tail(&mut self, query: Expression) -> Parsing<Expression> {
        let mut query: Expression = self.browse_clause(query)?;
        if self.kw("OPTION") && self.char_at(1, '(') {
            let start: usize = self.offset();
            let Expression::Select(select) = result_owner(&mut query) else {
                return Err(self.gap("query_option", start));
            };
            self.at += 2;
            let mut limits = HintLimits::default();
            loop {
                let (hint, next) = self.query_hint(limits, start)?;
                select.query_hints.push(hint);
                limits = next;
                if !self.eat_char(',') {
                    break;
                }
            }
            self.expect_char(')')?;
            if limits.scaleout {
                return Err(self.gap("query_option", start));
            }
        }
        Ok(query)
    }

    fn query_hint(
        &mut self,
        mut limits: HintLimits,
        start: usize,
    ) -> Parsing<(Expression, HintLimits)> {
        let name = self.word_at(0).ok_or_else(|| self.error())?;
        let second = self.word_at(1).unwrap_or_default();
        let hint = match (name.as_str(), second.as_str()) {
            ("MAXDOP" | "MAXRECURSION" | "FAST" | TRACE_HINT, _) => {
                self.at += 1;
                let maximum = match name.as_str() {
                    "MAXDOP" | "MAXRECURSION" => i32::from(i16::MAX),
                    TRACE_HINT => MAX_TRACE_FLAG,
                    _ => i32::MAX,
                };
                let value = self
                    .peek()
                    .filter(|token| token.value.len() <= MAX_INTEGER_DIGITS)
                    .ok_or_else(|| self.error())?
                    .value
                    .parse::<i32>()
                    .map_err(|_| self.error())?;
                if value > maximum
                    || (name != TRACE_HINT
                        && limits
                            .integers
                            .insert(name.clone(), value)
                            .is_some_and(|old| old != value))
                {
                    return Err(self.error());
                }
                Ok(option(&name, Some(self.integer()?)))
            }
            ("MIN_GRANT_PERCENT" | "MAX_GRANT_PERCENT", _) => {
                return self.grant_hint(&name, limits);
            }
            ("OPTIMIZE", "FOR") if !self.char_at(2, '(') => {
                self.at += 2;
                self.expect_kw("UNKNOWN")?;
                Ok(option("OPTIMIZE FOR UNKNOWN", None))
            }
            ("USE", "HINT") => return self.use_hint(limits),
            ("USE", "PLAN") => {
                if limits.plan {
                    return Err(self.error());
                }
                limits.plan = true;
                self.at += 2;
                Ok(option("USE PLAN", Some(self.rowset_string()?)))
            }
            ("FORCE" | "DISABLE", "SCALEOUTEXECUTION") => {
                if limits.scaleout {
                    return Err(self.error());
                }
                limits.scaleout = true;
                self.at += 2;
                Ok(option(&format!("{name} SCALEOUTEXECUTION"), None))
            }
            ("DISABLE_OPTIMIZED_PLAN_FORCING" | "PARAMETERIZATION" | "FOR", _)
            | ("FORCE" | "DISABLE", "EXTERNALPUSHDOWN") => Err(self.error()),
            ("RECOMPILE" | "NO_PERFORMANCE_SPOOL" | "IGNORE_NONCLUSTERED_COLUMNSTORE_INDEX", _) => {
                self.at += 1;
                Ok(option(&name, None))
            }
            ("LOOP" | "HASH" | "MERGE", "JOIN")
            | ("HASH" | "ORDER", "GROUP")
            | ("CONCAT" | "HASH" | "MERGE", "UNION")
            | ("KEEP" | "KEEPFIXED" | "ROBUST", "PLAN")
            | ("EXPAND", "VIEWS")
            | ("FORCE", "ORDER") => {
                self.at += 2;
                Ok(option(&format!("{name} {second}"), None))
            }
            _ => Err(self.gap("query_option", start)),
        }?;
        Ok((hint, limits))
    }

    fn use_hint(&mut self, mut limits: HintLimits) -> Parsing<(Expression, HintLimits)> {
        self.at += 2;
        self.expect_char('(')?;
        let mut expressions: Vec<Expression> = Vec::new();
        loop {
            let name = self
                .peek()
                .ok_or_else(|| self.error())?
                .value
                .trim_end_matches(' ')
                .to_ascii_uppercase();
            let mut known = INDEPENDENT_HINTS.contains(&name.as_str());
            for (index, group) in HINT_CONFLICTS.iter().enumerate() {
                if let Some(&member) = group.iter().find(|&&member| member == name) {
                    known = true;
                    if limits
                        .groups
                        .insert(index, member)
                        .is_some_and(|prior| prior != member)
                    {
                        return Err(self.error());
                    }
                }
            }
            if !known {
                return Err(self.error());
            }
            expressions.push(self.rowset_string()?);
            if !self.eat_char(',') {
                break;
            }
        }
        self.expect_char(')')?;
        let names = Expression::Tuple(Box::new(Tuple { expressions }));
        Ok((option("USE HINT", Some(names)), limits))
    }

    fn grant_hint(
        &mut self,
        name: &str,
        mut limits: HintLimits,
    ) -> Parsing<(Expression, HintLimits)> {
        self.at += 1;
        self.expect_char('=')?;
        let token = self.expect_token(|t| {
            matches!(
                t.kind,
                TokenKind::Number(NumberKind::Integer | NumberKind::Decimal)
            )
        })?;
        let value = token.value.parse::<f64>().map_err(|_| self.error())?;
        let slot = match name {
            "MIN_GRANT_PERCENT" => &mut limits.minimum,
            _ => &mut limits.maximum,
        };
        if value > MAX_GRANT
            || slot.replace(value).is_some_and(|prior| prior != value)
            || limits
                .minimum
                .zip(limits.maximum)
                .is_some_and(|(min, max)| min > max)
        {
            return Err(self.error());
        }
        Ok((
            option(name, Some(literal(Literal::Number(token.value)))),
            limits,
        ))
    }

    /// `FOR BROWSE` after a statement's `query`, when it comes next.
    fn browse_clause(&mut self, mut query: Expression) -> Parsing<Expression> {
        if !(self.kw("FOR") && self.kw_at(1, "BROWSE")) {
            return Ok(query);
        }
        if xml_or_json_clause_name(&query).is_some() {
            return Err(self.error());
        }
        let Expression::Select(select) = result_owner(&mut query) else {
            return Err(self.error_with(BROWSE_IN_SET_OPERATION));
        };
        if select.into.is_some() {
            return Err(self.error_with(BROWSE_WITH_WRITE));
        }
        self.at += 2;
        select.locks = vec![Lock {
            ignore_locked: false,
            update: Some(Box::new(var("BROWSE"))),
            expressions: Vec::new(),
            wait: None,
            key: None,
        }];
        Ok(query)
    }

    /// Refuses a `FOR BROWSE` where only a statement's own query takes one.
    pub(crate) fn refuse_nested_browse(&self) -> Parsing<()> {
        match self.kw("FOR") && self.kw_at(1, "BROWSE") {
            true => Err(self.error_with(BROWSE_NESTED)),
            false => Ok(()),
        }
    }

    /// A `FOR XML` mode and its directives, each directive at most once and XMLDATA or XMLSCHEMA, not both.
    fn xml_options(&mut self) -> Parsing<Vec<Expression>> {
        let mode: String = self.mode(&XML_MODES)?;
        let named: bool = NAMED_XML_MODES.contains(&mode.as_str());
        if !named && self.is_char('(') {
            return Err(self.error_with(&format!("Parameterized FOR XML {mode} is not supported.")));
        }
        let argument: Option<Expression> = match named {
            true => self.string_argument()?,
            false => None,
        };
        let mut options: Vec<Expression> = vec![option(&mode, argument)];
        let mut seen: Vec<&'static str> = Vec::new();
        while self.eat_char(',') {
            let (kind, text, argument): (&'static str, String, Option<Expression>) =
                match self.word_at(0).as_deref() {
                    Some("BINARY") if self.kw_at(1, "BASE64") => {
                        self.at += 2;
                        ("BINARY", "BINARY BASE64".to_owned(), None)
                    }
                    Some("TYPE") => {
                        self.at += 1;
                        ("TYPE", "TYPE".to_owned(), None)
                    }
                    Some("ROOT") => {
                        self.at += 1;
                        ("ROOT", "ROOT".to_owned(), self.string_argument()?)
                    }
                    Some("ELEMENTS") => {
                        self.at += 1;
                        let text: String = match self.word_at(0).as_deref() {
                            Some(qualifier @ ("XSINIL" | "ABSENT")) => {
                                let text: String = format!("ELEMENTS {qualifier}");
                                self.at += 1;
                                text
                            }
                            _ => "ELEMENTS".to_owned(),
                        };
                        ("ELEMENTS", text, None)
                    }
                    Some("XMLDATA") => {
                        self.at += 1;
                        ("SCHEMA", "XMLDATA".to_owned(), None)
                    }
                    Some("XMLSCHEMA") => {
                        self.at += 1;
                        ("SCHEMA", "XMLSCHEMA".to_owned(), self.string_argument()?)
                    }
                    _ => return Err(self.error()),
                };
            if seen.contains(&kind) {
                return Err(self.error_at(self.at - 1));
            }
            seen.push(kind);
            options.push(option(&text, argument));
        }
        Ok(options)
    }

    /// A `FOR JSON` mode and its options, each at most once and ROOT or WITHOUT_ARRAY_WRAPPER, not both.
    fn json_options(&mut self) -> Parsing<Vec<Expression>> {
        let mode: String = self.mode(&JSON_MODES)?;
        let mut options: Vec<Expression> = vec![option(&mode, None)];
        let mut seen: Vec<String> = Vec::new();
        while self.eat_char(',') {
            let word: String = match self.word_at(0) {
                Some(word)
                    if matches!(
                        word.as_str(),
                        "ROOT" | "INCLUDE_NULL_VALUES" | "WITHOUT_ARRAY_WRAPPER"
                    ) =>
                {
                    word
                }
                _ => return Err(self.error()),
            };
            if seen.contains(&word) {
                return Err(self.error());
            }
            self.at += 1;
            let argument: Option<Expression> = match word.as_str() {
                "ROOT" => self.string_argument()?,
                _ => None,
            };
            seen.push(word.clone());
            options.push(option(&word, argument));
        }
        if seen.iter().any(|word| word == JSON_ROOT)
            && seen.iter().any(|word| word == JSON_WITHOUT_ARRAY_WRAPPER)
        {
            return Err(self.error_with(JSON_ROOT_WITHOUT_WRAPPER));
        }
        Ok(options)
    }

    /// The mode word after `FOR XML` or `FOR JSON`, one of `modes`.
    fn mode(&mut self, modes: &[&str]) -> Parsing<String> {
        match self.word_at(0) {
            Some(word) if modes.contains(&word.as_str()) => {
                self.at += 1;
                Ok(word)
            }
            _ => Err(self.error_at(self.at - 1)),
        }
    }

    /// A `('string')` argument, when one comes next.
    fn string_argument(&mut self) -> Parsing<Option<Expression>> {
        if !self.eat_char('(') {
            return Ok(None);
        }
        let value: Expression = match self.peek().cloned() {
            Some(token) if matches!(token.kind, TokenKind::String { .. }) => {
                self.at += 1;
                literal(match token.kind {
                    TokenKind::String { national: true } => Literal::NationalString(token.value),
                    _ => Literal::String(token.value),
                })
            }
            _ => return Err(self.error()),
        };
        self.expect_char(')')?;
        Ok(Some(value))
    }
}

/// A named option with its optional argument.
pub(crate) fn option(text: &str, argument: Option<Expression>) -> Expression {
    Expression::QueryOption(Box::new(QueryOption {
        this: Box::new(var(text)),
        expression: argument.map(Box::new),
    }))
}
