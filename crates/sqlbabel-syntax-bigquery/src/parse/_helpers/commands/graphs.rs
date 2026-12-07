//! `gql_query`, `graph_table_query`, braced graph subqueries and graph patterns (googlesql.tm) as keyword-tagged clauses.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::queries::models::Ordered;

use crate::parse::_helpers::commands::alters::{clause, named, path_operand};
use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_identifier, is_path_word};
use crate::parse::_helpers::tree::nodes::{alias, null, star, table, tuple, var};
use crate::parse::constants::{
    ANY_WORD, GRAPH_EDGE_ENDS, GRAPH_OPERATOR_WORDS, GRAPH_PATH_MODES, GRAPH_PATH_WORDS,
    GRAPH_QUERY, GRAPH_SEARCH_COSTS, GRAPH_TABLE, ORDER_WORD,
};
use crate::scan::models::{NumberKind, Token, TokenKind};

/// `graph_identifier`: an identifier other than the words a path pattern reserves.
fn graph_identifier(token: &Token) -> bool {
    is_identifier(token)
        && !(token.kind == TokenKind::Word
            && GRAPH_PATH_WORDS
                .iter()
                .any(|word| token.value.eq_ignore_ascii_case(word)))
}

/// An optional part in its slot, `NULL` when not written.
fn slot(part: Option<Expression>) -> Expression {
    part.unwrap_or_else(null)
}

impl Parser<'_> {
    /// `gql_query`: `GRAPH path` and its operation block.
    pub(crate) fn gql_query(&mut self) -> Parsing<Expression> {
        self.expect_kw("GRAPH")?;
        let graph: Expression = self.graph_name()?;
        let block: Expression = self.operation_block(None)?;
        Ok(clause(GRAPH_QUERY, vec![graph, block]))
    }

    /// `graph_table_query`: `GRAPH_TABLE ( path ... )`, an operation block or `MATCH` with its `COLUMNS`.
    pub(crate) fn graph_table(&mut self) -> Parsing<Expression> {
        self.expect_kw("GRAPH_TABLE")?;
        self.expect_char('(')?;
        let graph: Expression = self.graph_name()?;
        let block = self.attempt(|parser| {
            let block: Expression = parser.operation_block(None)?;
            parser.expect_char(')')?;
            Ok(block)
        });
        if let Ok(block) = block {
            return Ok(clause(GRAPH_TABLE, vec![graph, block]));
        }
        self.expect_kw("MATCH")?;
        let pattern: Expression = self.graph_pattern()?;
        let columns: Option<Expression> = match self.eat_kw("COLUMNS") {
            true => Some(clause(
                "COLUMNS",
                self.parenthesized(|parser| parser.named_expression())?,
            )),
            false => None,
        };
        self.expect_char(')')?;
        Ok(clause(
            GRAPH_TABLE,
            vec![graph, clause("MATCH", vec![pattern]), slot(columns)],
        ))
    }

    /// A graph subquery after `kind`: `{ [GRAPH path] block }`, or for `EXISTS` also a pattern or operators.
    pub(crate) fn graph_subquery(&mut self, kind: &str) -> Parsing<Expression> {
        self.expect_char('{')?;
        let graph: Expression = match self.eat_kw("GRAPH") {
            true => self.graph_name()?,
            false => null(),
        };
        let body: Expression = match kind {
            "EXISTS" => {
                let operators: Vec<Expression> = self.linear_operators()?;
                if self.kw("RETURN") {
                    self.operation_block(Some(operators))?
                } else if operators.is_empty() {
                    self.graph_pattern()?
                } else {
                    tuple(operators)
                }
            }
            _ => self.operation_block(None)?,
        };
        self.expect_char('}')?;
        Ok(clause(&format!("{kind} {GRAPH_QUERY}"), vec![graph, body]))
    }

    /// A graph's name: a path.
    fn graph_name(&mut self) -> Parsing<Expression> {
        Ok(path_operand(&table(self.multipart_identifier()?)))
    }

    /// `graph_operation_block`: composite queries joined by `NEXT`, the first after `first` operators.
    fn operation_block(&mut self, first: Option<Vec<Expression>>) -> Parsing<Expression> {
        let mut blocks: Vec<Expression> = vec![self.composite_query(first)?];
        while self.eat_kw("NEXT") {
            blocks.push(self.composite_query(None)?);
        }
        Ok(match blocks.len() {
            1 => blocks.remove(0),
            _ => clause("NEXT", blocks),
        })
    }

    /// `graph_composite_query_block`: linear queries joined left to right by set operations.
    fn composite_query(&mut self, first: Option<Vec<Expression>>) -> Parsing<Expression> {
        let mut node: Expression = self.linear_query(first)?;
        while self.pipe_set_ahead() {
            let modifier: usize = self.set_outer_mode_width() + 2;
            if self.kw_in(modifier, &["BY", "CORRESPONDING", "STRICT"]) {
                self.at += modifier;
                return Err(self.error());
            }
            let header = self.set_operator()?;
            let right: Expression = self.linear_query(None)?;
            node = header.node(node, right);
        }
        Ok(node)
    }

    /// `graph_linear_query_operation`: operators, then `RETURN`.
    fn linear_query(&mut self, first: Option<Vec<Expression>>) -> Parsing<Expression> {
        let mut operators: Vec<Expression> = match first {
            Some(operators) => operators,
            None => self.linear_operators()?,
        };
        operators.push(self.return_operator()?);
        Ok(tuple(operators))
    }

    /// `graph_linear_op`s while one starts at the cursor.
    fn linear_operators(&mut self) -> Parsing<Vec<Expression>> {
        let mut operators: Vec<Expression> = Vec::new();
        while let Some(operator) = self.deeper(|parser| parser.linear_operator())? {
            operators.push(operator);
        }
        Ok(operators)
    }

    /// One `graph_linear_op`, or nothing when none starts at the cursor.
    fn linear_operator(&mut self) -> Parsing<Option<Expression>> {
        let optional: bool = self.kw("OPTIONAL") && self.kw_in(1, &["MATCH", "CALL"]);
        let Some(word) = self.word_at(usize::from(optional)) else {
            return Ok(None);
        };
        if !GRAPH_OPERATOR_WORDS.contains(&word.as_str())
            || (word == ORDER_WORD && (optional || !self.kw_at(1, "BY")))
        {
            return Ok(None);
        }
        if word == ORDER_WORD {
            return self.graph_order_by().map(Some);
        }
        self.at += usize::from(optional) + 1;
        let words: String = match optional {
            true => format!("OPTIONAL {word}"),
            false => word.clone(),
        };
        Ok(Some(match word.as_str() {
            "MATCH" => clause(&words, vec![self.graph_pattern()?]),
            "CALL" => clause(&words, self.graph_call()?),
            "LET" => clause(
                "LET",
                self.comma_list(|parser| {
                    let name = parser.ident()?;
                    parser.expect_char('=')?;
                    Ok(alias(parser.expression()?, name, true))
                })?,
            ),
            "FILTER" => match self.eat_kw("WHERE") {
                true => clause("FILTER WHERE", vec![self.expression()?]),
                false => clause("FILTER", vec![self.expression()?]),
            },
            "WITH" => {
                let (words, parts) = self.graph_items("WITH")?;
                clause(&words, parts)
            }
            "FOR" => self.graph_for()?,
            _ => clause(&words, vec![self.graph_count()?]),
        }))
    }

    /// `graph_return_operator`: its items, `GROUP BY`, `ORDER BY` and page.
    fn return_operator(&mut self) -> Parsing<Expression> {
        self.expect_kw("RETURN")?;
        let (words, mut parts) = self.graph_items("RETURN")?;
        if self.kw("ORDER") && self.kw_at(1, "BY") {
            parts.push(self.graph_order_by()?);
        }
        for page in [["OFFSET", "SKIP"], ["LIMIT", "LIMIT"]] {
            if let Some(word) = self.word_at(0).filter(|word| page.contains(&word.as_str())) {
                self.at += 1;
                parts.push(clause(&word, vec![self.graph_count()?]));
            }
        }
        Ok(clause(&words, parts))
    }

    /// The `[ALL | DISTINCT] item, ... [GROUP BY ...]` after `kind`, `WITH` or `RETURN`.
    fn graph_items(&mut self, kind: &str) -> Parsing<(String, Vec<Expression>)> {
        let words: String = match self.word_at(0).as_deref() {
            Some(quantifier @ ("ALL" | "DISTINCT")) => {
                self.at += 1;
                format!("{kind} {quantifier}")
            }
            _ => kind.to_owned(),
        };
        let items: Vec<Expression> = self.comma_list(|parser| parser.graph_item())?;
        let mut parts: Vec<Expression> = vec![tuple(items)];
        if self.kw("GROUP") && self.kw_at(1, "BY") {
            self.at += 2;
            parts.push(match self.eat_kw("ALL") {
                true => clause("GROUP BY ALL", Vec::new()),
                false => clause("GROUP BY", self.comma_list(|parser| parser.expression())?),
            });
        }
        Ok((words, parts))
    }

    /// `graph_return_item`: `*`, or an expression with an optional `AS` name.
    fn graph_item(&mut self) -> Parsing<Expression> {
        if self.eat_char('*') {
            return Ok(Expression::Star(Box::new(star(None, None))));
        }
        let value: Expression = self.expression()?;
        match self.eat_kw("AS") {
            true => Ok(alias(value, self.ident()?, true)),
            false => Ok(value),
        }
    }

    /// `graph_order_by_clause`, where `ASCENDING` and `DESCENDING` also spell the directions.
    fn graph_order_by(&mut self) -> Parsing<Expression> {
        self.at += 2;
        let items: Vec<Expression> = self.comma_list(|parser| {
            let mut item: Ordered = parser.sort_item()?;
            let unordered: bool = !item.desc && !item.explicit_asc && item.nulls_first.is_none();
            if unordered && parser.kw_in(0, &["ASCENDING", "DESCENDING"]) {
                item.desc = parser.kw("DESCENDING");
                item.explicit_asc = !item.desc;
                item.long_direction = true;
                parser.at += 1;
                if parser.kw("NULLS") && parser.kw_in(1, &["FIRST", "LAST"]) {
                    item.nulls_first = Some(parser.kw_at(1, "FIRST"));
                    parser.at += 2;
                }
            }
            Ok(Expression::Ordered(Box::new(item)))
        })?;
        Ok(clause("ORDER BY", items))
    }

    /// `graph_for_operator`: `FOR name IN expression [WITH OFFSET [AS name]]`.
    fn graph_for(&mut self) -> Parsing<Expression> {
        let name = self.ident()?;
        self.expect_kw("IN")?;
        let mut parts: Vec<Expression> = vec![named(name), self.expression()?];
        if self.kw("WITH") && self.kw_at(1, "OFFSET") {
            self.at += 2;
            let offset: Option<Expression> = match self.eat_kw("AS") {
                true => Some(named(self.ident()?)),
                false => None,
            };
            parts.push(clause("WITH OFFSET", vec![slot(offset)]));
        }
        Ok(clause("FOR", parts))
    }

    /// `graph_call_operator_core` after `CALL`: a table function with `YIELD`, or a braced subquery.
    fn graph_call(&mut self) -> Parsing<Vec<Expression>> {
        if self.is_char('(') {
            let names: Vec<Expression> = self.graph_names()?;
            return Ok(vec![clause("()", names), self.graph_subquery("CALL")?]);
        }
        let mut parts: Vec<Expression> = Vec::new();
        if self.eat_kw("PER") {
            parts.push(clause("PER", self.graph_names()?));
        }
        if self.is_char('{') {
            parts.push(self.graph_subquery("CALL")?);
            return Ok(parts);
        }
        let name = self.tvf_name()?;
        parts.push(self.tvf(name)?);
        if self.eat_kw("YIELD") {
            let items: Vec<Expression> = self.comma_list(|parser| {
                let name: Expression = named(parser.ident()?);
                match parser.eat_kw("AS") {
                    true => Ok(alias(name, parser.ident()?, true)),
                    false => Ok(name),
                }
            })?;
            parts.push(clause("YIELD", items));
        }
        Ok(parts)
    }

    /// `parenthesized_identifier_list`, possibly empty.
    fn graph_names(&mut self) -> Parsing<Vec<Expression>> {
        self.expect_char('(')?;
        if self.eat_char(')') {
            return Ok(Vec::new());
        }
        let names: Vec<Expression> = self.comma_list(|parser| parser.ident().map(named))?;
        self.expect_char(')')?;
        Ok(names)
    }

    /// `possibly_cast_int_literal_or_parameter`.
    fn graph_count(&mut self) -> Parsing<Expression> {
        if self.kw("CAST") && self.char_at(1, '(') {
            return self.primary_expression();
        }
        match self.graph_bound()? {
            Some(bound) => Ok(bound),
            None => Err(self.error()),
        }
    }

    /// Whether `int_literal_or_parameter` starts `offset` tokens on.
    fn bound_at(&self, offset: usize) -> bool {
        match self.peek_at(offset).map(|token| token.kind) {
            Some(
                TokenKind::Number(NumberKind::Integer | NumberKind::Hex) | TokenKind::Char('?'),
            ) => true,
            Some(TokenKind::Char('@')) => self.is_at(offset + 1, is_path_word),
            Some(TokenKind::Op) => self.op_at(offset, "@@"),
            _ => false,
        }
    }

    /// `int_literal_or_parameter`, when one is at the cursor.
    fn graph_bound(&mut self) -> Parsing<Option<Expression>> {
        match self.bound_at(0) {
            true => self.primary_expression().map(Some),
            false => Ok(None),
        }
    }

    /// `graph_pattern`: paths, then an optional `WHERE`.
    fn graph_pattern(&mut self) -> Parsing<Expression> {
        let mut parts: Vec<Expression> =
            self.comma_list(|parser| parser.deeper(|parser| parser.path_pattern()))?;
        if self.eat_kw("WHERE") {
            parts.push(clause("WHERE", vec![self.expression()?]));
        }
        Ok(clause("PATTERN", parts))
    }

    /// `graph_path_pattern`: `[name =] [search prefix] [mode] [PATH | PATHS]` and its factors.
    fn path_pattern(&mut self) -> Parsing<Expression> {
        let variable: Option<Expression> = match self.is(graph_identifier) && self.char_at(1, '=') {
            true => {
                let name = self.name(graph_identifier)?;
                self.at += 1;
                Some(named(name))
            }
            false => None,
        };
        let search: Option<Expression> = self.search_prefix()?;
        let mut words: Vec<Expression> = Vec::new();
        for choices in [&GRAPH_PATH_MODES[..], &["PATH", "PATHS"]] {
            let word: Option<String> = self
                .word_at(0)
                .filter(|word| choices.contains(&word.as_str()));
            if word.is_some() {
                self.at += 1;
            }
            words.push(slot(word.map(|word| var(&word))));
        }
        let mut factors: Vec<Expression> = Vec::new();
        while self.path_factor_at() {
            factors.push(self.deeper(|parser| parser.path_factor())?);
        }
        if factors.is_empty() {
            return Err(self.error());
        }
        let mut parts: Vec<Expression> = vec![slot(variable), slot(search)];
        parts.extend(words);
        parts.push(tuple(factors));
        Ok(clause("PATH", parts))
    }

    /// `graph_search_prefix`, when written.
    fn search_prefix(&mut self) -> Parsing<Option<Expression>> {
        let Some(word) = self.word_at(0) else {
            return Ok(None);
        };
        match word.as_str() {
            "ANY" | "ALL" => {
                self.at += 1;
                if let Some(cost) = self
                    .word_at(0)
                    .filter(|cost| GRAPH_SEARCH_COSTS.contains(&cost.as_str()))
                {
                    self.at += 1;
                    return Ok(Some(var(&format!("{word} {cost}"))));
                }
                match (word == ANY_WORD, self.graph_bound()?) {
                    (true, Some(bound)) => Ok(Some(clause("ANY", vec![bound]))),
                    _ => Ok(Some(var(&word))),
                }
            }
            _ if GRAPH_SEARCH_COSTS.contains(&word.as_str()) => {
                self.at += 1;
                match self.graph_bound()? {
                    Some(bound) => Ok(Some(clause(&word, vec![bound]))),
                    None => Err(self.error()),
                }
            }
            _ => Ok(None),
        }
    }

    /// Whether a node or edge pattern, or a parenthesized path, starts at the cursor.
    fn path_factor_at(&self) -> bool {
        self.is_char('(')
            || self.is_char('-')
            || self.is_op("->")
            || (self.is_char('<') && self.char_at(1, '-'))
    }

    /// `graph_path_factor`: a path primary with an optional quantifier, which a node takes none of.
    fn path_factor(&mut self) -> Parsing<Expression> {
        let (primary, node) = self.path_primary()?;
        let Some(quantifier) = self.graph_quantifier()? else {
            return Ok(primary);
        };
        if node {
            return Err(self.error());
        }
        Ok(clause("QUANTIFIED", vec![primary, quantifier]))
    }

    /// `graph_quantifier`: `{n}`, `{[m], [n]}`, `*` or `+`, when written.
    fn graph_quantifier(&mut self) -> Parsing<Option<Expression>> {
        if self.is_char('*') || self.is_char('+') {
            let symbol: String = self.advance()?.value;
            return Ok(Some(var(&symbol)));
        }
        if !self.eat_char('{') {
            return Ok(None);
        }
        let lower: Option<Expression> = self.graph_bound()?;
        if let Some(fixed) = lower.clone().filter(|_| self.is_char('}')) {
            self.at += 1;
            return Ok(Some(clause("{}", vec![fixed])));
        }
        self.expect_char(',')?;
        let upper: Option<Expression> = self.graph_bound()?;
        self.expect_char('}')?;
        Ok(Some(clause("{,}", vec![slot(lower), slot(upper)])))
    }

    /// Whether the `(` at the cursor opens a parenthesized path rather than a node.
    fn parenthesized_path_at(&self) -> bool {
        self.char_at(1, '(')
            || self.char_at(1, '-')
            || self.op_at(1, "->")
            || (self.char_at(1, '<') && self.char_at(2, '-'))
            || self.kw_in(1, &GRAPH_PATH_WORDS)
            || self.kw_in(1, &["ANY", "ALL"])
            || (self.kw_in(1, &GRAPH_SEARCH_COSTS) && self.bound_at(2))
            || (self.is_at(1, graph_identifier) && self.char_at(2, '='))
    }

    /// `graph_path_primary`, and whether it is a node pattern.
    fn path_primary(&mut self) -> Parsing<(Expression, bool)> {
        if self.is_char('(') && self.parenthesized_path_at() {
            self.at += 1;
            let mut parts: Vec<Expression> = vec![self.path_pattern()?];
            if self.eat_kw("WHERE") {
                parts.push(clause("WHERE", vec![self.expression()?]));
            }
            self.expect_char(')')?;
            return Ok((clause("()", parts), false));
        }
        if self.eat_char('(') {
            let filler: Vec<Expression> = self.element_filler()?;
            self.expect_char(')')?;
            return Ok((clause("NODE", filler), true));
        }
        if self.eat_op("->") {
            return Ok((clause(GRAPH_EDGE_ENDS[2], Vec::new()), false));
        }
        let left: bool = self.eat_char('<');
        self.expect_char('-')?;
        if !self.eat_char('[') {
            let end: &str = GRAPH_EDGE_ENDS[usize::from(left)];
            return Ok((clause(end, Vec::new()), false));
        }
        let filler: Vec<Expression> = self.element_filler()?;
        self.expect_char(']')?;
        let shape: &str = match !left && self.eat_op("->") {
            true => "-[]->",
            false => {
                self.expect_char('-')?;
                match left {
                    true => "<-[]-",
                    false => "-[]-",
                }
            }
        };
        Ok((clause(shape, filler), false))
    }

    /// `graph_element_pattern_filler`: name, label, properties or `WHERE`, and `COST`, each in its slot.
    fn element_filler(&mut self) -> Parsing<Vec<Expression>> {
        let cost_clause: bool = self.kw("COST")
            && !self.char_at(1, ')')
            && !self.char_at(1, ']')
            && !self.kw_at(1, "IS");
        let name: Option<Expression> = match self.is(graph_identifier) && !cost_clause {
            true => Some(named(self.name(graph_identifier)?)),
            false => None,
        };
        let spelling: Option<&str> = match (self.eat_kw("IS"), self.eat_char(':')) {
            (true, _) => Some("IS"),
            (false, true) => Some(":"),
            (false, false) => None,
        };
        let label: Option<Expression> = match spelling {
            Some(words) => Some(clause(words, vec![self.label_expression()?])),
            None => None,
        };
        let properties: Option<Expression> = match self.is_char('{') {
            true => Some(self.property_specification()?),
            false => None,
        };
        let filter: Option<Expression> = match self.eat_kw("WHERE") {
            true if properties.is_some() => return Err(self.error()),
            true => Some(self.expression()?),
            false => None,
        };
        let cost: Option<Expression> = match self.eat_kw("COST") {
            true => Some(self.expression()?),
            false => None,
        };
        Ok(vec![
            slot(name),
            slot(label),
            slot(properties),
            slot(filter),
            slot(cost),
        ])
    }

    /// `{ name: value, ... }`, an element's property specification.
    fn property_specification(&mut self) -> Parsing<Expression> {
        self.expect_char('{')?;
        let properties: Vec<Expression> = self.comma_list(|parser| {
            let name: Expression = named(parser.ident()?);
            parser.expect_char(':')?;
            Ok(tuple(vec![name, parser.expression()?]))
        })?;
        self.expect_char('}')?;
        Ok(clause("{}", properties))
    }

    /// `label_expression`: `|` over `&` over `!`, over a name, `%` or a parenthesized label expression.
    pub(crate) fn label_expression(&mut self) -> Parsing<Expression> {
        self.deeper(|parser| {
            let mut left: Expression = parser.label_conjunction()?;
            while parser.eat_char('|') {
                left = clause("|", vec![left, parser.label_conjunction()?]);
            }
            Ok(left)
        })
    }

    /// Label terms joined by `&`.
    fn label_conjunction(&mut self) -> Parsing<Expression> {
        let mut left: Expression = self.label_term()?;
        while self.eat_char('&') {
            left = clause("&", vec![left, self.label_term()?]);
        }
        Ok(left)
    }

    /// `!` label term, `label_primary`.
    fn label_term(&mut self) -> Parsing<Expression> {
        if self.eat_char('!') {
            let negated: Expression = self.deeper(|parser| parser.label_term())?;
            return Ok(clause("!", vec![negated]));
        }
        if self.eat_char('%') {
            return Ok(var("%"));
        }
        if self.eat_char('(') {
            let inner: Expression = self.label_expression()?;
            self.expect_char(')')?;
            return Ok(clause("()", vec![inner]));
        }
        self.ident().map(named)
    }
}

impl Parser<'_> {
    /// `create_property_graph_statement` after its name: node tables, which BigQuery requires, edge tables, connection and options.
    pub(crate) fn property_graph_parts(&mut self) -> Parsing<Vec<Expression>> {
        self.expect_kw("NODE")?;
        self.expect_kw("TABLES")?;
        let mut parts: Vec<Expression> = vec![clause("NODE TABLES", self.element_tables()?)];
        if self.kw("EDGE") && self.kw_at(1, "TABLES") {
            self.at += 2;
            parts.push(clause("EDGE TABLES", self.element_tables()?));
        }
        parts.extend(self.connection_clause()?);
        parts.extend(self.options_clause()?);
        Ok(parts)
    }

    /// `element_table_list`: `( definition, ... [,] )`.
    fn element_tables(&mut self) -> Parsing<Vec<Expression>> {
        self.expect_char('(')?;
        let mut tables: Vec<Expression> = vec![self.element_table()?];
        while self.eat_char(',') && !self.is_char(')') {
            tables.push(self.element_table()?);
        }
        self.expect_char(')')?;
        Ok(tables)
    }

    /// `element_table_definition`: a table with its alias, keys, options, labels, properties and inlined edges.
    fn element_table(&mut self) -> Parsing<Expression> {
        let mut parts: Vec<Expression> = vec![self.graph_name()?];
        if self.eat_kw("AS") {
            parts.push(clause("AS", vec![named(self.ident()?)]));
        }
        if self.eat_kw("KEY") {
            parts.push(clause("KEY", self.column_names()?));
        }
        for end in ["SOURCE", "DESTINATION"] {
            if self.kw(end) && self.kw_at(1, "KEY") {
                self.at += 2;
                parts.push(clause(&format!("{end} KEY"), self.key_reference()?));
            }
        }
        parts.extend(self.options_clause()?);
        parts.extend(self.labels_and_properties()?);
        parts.extend(self.dynamic_labels()?);
        while self.kw("EDGE") && self.kw_at(1, "AS") {
            parts.push(self.inlined_edge()?);
        }
        Ok(clause("ELEMENT TABLE", parts))
    }

    /// `inlined_edge_definition`: `EDGE AS name JOIN KEY ... REFERENCES ...` and its direction, labels and properties.
    fn inlined_edge(&mut self) -> Parsing<Expression> {
        self.at += 2;
        let mut parts: Vec<Expression> = vec![named(self.ident()?)];
        self.expect_kw("JOIN")?;
        self.expect_kw("KEY")?;
        parts.push(clause("JOIN KEY", self.key_reference()?));
        let direction: Option<String> = self
            .word_at(0)
            .filter(|word| matches!(word.as_str(), "FORWARDS" | "BACKWARDS"));
        if direction.is_some() {
            self.at += 1;
        }
        parts.push(slot(direction.map(|word| var(&word))));
        parts.extend(self.options_clause()?);
        parts.extend(self.labels_and_properties()?);
        parts.extend(self.dynamic_labels()?);
        Ok(clause("EDGE", parts))
    }

    /// `( column, ... )` as names.
    fn column_names(&mut self) -> Parsing<Vec<Expression>> {
        Ok(self.identifier_list()?.into_iter().map(named).collect())
    }

    /// `( column, ... ) REFERENCES table [( column, ... )]`.
    fn key_reference(&mut self) -> Parsing<Vec<Expression>> {
        let columns: Expression = tuple(self.column_names()?);
        self.expect_kw("REFERENCES")?;
        let referenced: Expression = named(self.ident()?);
        let referenced_columns: Option<Expression> = match self.is_char('(') {
            true => Some(tuple(self.column_names()?)),
            false => None,
        };
        Ok(vec![columns, referenced, slot(referenced_columns)])
    }

    /// `opt_label_and_properties_clause`: a properties clause alone, or labels each with optional properties.
    fn labels_and_properties(&mut self) -> Parsing<Vec<Expression>> {
        if let Some(properties) = self.properties_clause()? {
            return Ok(vec![properties]);
        }
        let mut parts: Vec<Expression> = Vec::new();
        loop {
            let label: Expression = if self.kw("DEFAULT") && self.kw_at(1, "LABEL") {
                self.at += 2;
                clause(
                    "DEFAULT LABEL",
                    self.options_clause()?.into_iter().collect(),
                )
            } else if self.eat_kw("LABEL") {
                clause("LABEL", vec![named(self.ident()?)])
            } else {
                return Ok(parts);
            };
            parts.push(label);
            parts.extend(self.properties_clause()?);
        }
    }

    /// `properties_clause`, when written.
    fn properties_clause(&mut self) -> Parsing<Option<Expression>> {
        if self.kw("NO") && self.kw_at(1, "PROPERTIES") {
            self.at += 2;
            return Ok(Some(clause("NO PROPERTIES", Vec::new())));
        }
        if !self.kw("PROPERTIES") {
            return Ok(None);
        }
        self.at += 1;
        if self.is_char('(') {
            let properties: Vec<Expression> = self.parenthesized(|parser| {
                let value: Expression = parser.expression()?;
                let value: Expression = match parser.eat_kw("AS") {
                    true => alias(value, parser.ident()?, true),
                    false => value,
                };
                let options: Option<Expression> = parser.options_clause()?;
                Ok(tuple(vec![value, slot(options)]))
            })?;
            return Ok(Some(clause("PROPERTIES", properties)));
        }
        let words: &str = match self.eat_kw("ARE") {
            true => "PROPERTIES ARE ALL COLUMNS",
            false => "PROPERTIES ALL COLUMNS",
        };
        self.expect_kw("ALL")?;
        self.expect_kw("COLUMNS")?;
        let except: Option<Expression> = match self.eat_kw("EXCEPT") {
            true => Some(clause("EXCEPT", self.column_names()?)),
            false => None,
        };
        Ok(Some(clause(words, except.into_iter().collect())))
    }

    /// `dynamic_label_and_properties`: `DYNAMIC LABEL (...)` and `DYNAMIC PROPERTIES (...)`, each at most once.
    fn dynamic_labels(&mut self) -> Parsing<Vec<Expression>> {
        let mut parts: Vec<Expression> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        while self.kw("DYNAMIC") && self.kw_in(1, &["LABEL", "PROPERTIES"]) {
            let kind: String = self.word_at(1).unwrap_or_default();
            if seen.contains(&kind) {
                return Err(self.error());
            }
            self.at += 2;
            self.expect_char('(')?;
            let value: Expression = self.expression()?;
            self.expect_char(')')?;
            parts.push(clause(&format!("DYNAMIC {kind}"), vec![value]));
            seen.push(kind);
        }
        Ok(parts)
    }
}
