//! `ParserQuery`'s statements SQLBuild runs; every other statement is a named gap.

use crate::parse::constants::{CHECK_KEYWORD, EXISTS_KEYWORD, MODIFY_COMMENT_KEYWORD};
use sqlbabel_syntax::expressions::columns::models::{AlterTable, AlterTableAction};
use sqlbabel_syntax::expressions::names::models::{Identifier, TableRef};
use sqlbabel_syntax::expressions::queries::models::{SelectInto, Where};
use sqlbabel_syntax::expressions::statements::models::{Truncate, UtilityStatement};
use sqlbabel_syntax::expressions::tables::models::OnCluster;
use sqlbabel_syntax::{Expression, Gap};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{
    call, command, delete, insert, star, string, table, update, var,
};
use crate::parse::errors::ParseError;
use crate::scan::main::decoded_bytes::decoded_bytes;
use crate::scan::models::TokenKind;

impl Parser<'_> {
    /// Refuses a malformed `\x` escape in the literals and names read since token `start`; one spelling bytes that are not UTF-8 makes the input opaque.
    pub(crate) fn check_hex_escapes(&mut self, start: usize) -> Result<(), ParseError> {
        for token in &self.tokens[start..self.at] {
            if matches!(
                token.kind,
                TokenKind::StringLiteral | TokenKind::QuotedIdentifier
            ) && token.value.contains("\\x")
            {
                let bytes = decoded_bytes(&token.value).ok_or_else(|| ParseError {
                    message: "Syntax error: a hex escape needs two hexadecimal digits".to_owned(),
                    position: token.start,
                    syntax: true,
                })?;
                if std::str::from_utf8(&bytes).is_err() {
                    self.opaque = true;
                    self.gaps.push(Gap {
                        construct: "non_utf8_literal",
                        start: token.start,
                        end: token.end,
                    });
                }
            }
        }
        Ok(())
    }

    /// One statement of a multi-statement input and its `;`, as `splitMultipartQuery` reads it.
    pub(crate) fn top_level_statement(&mut self) -> Parsing<Expression> {
        let Some(first) = self.peek().cloned() else {
            return Err(self.empty_query());
        };
        if first.kind == TokenKind::Semicolon {
            return Err(self.empty_query());
        }
        if first.kind.is_error() {
            return Err(self.error());
        }
        self.opaque = false;
        let start = self.at;
        let parsed = self.parallel_statements();
        if let Some(error) = self.too_deep.take() {
            return Err(error);
        }
        let statement: Expression = parsed?;
        self.check_hex_escapes(start)?;
        if !self.at_end() {
            return Err(self.error());
        }
        let end: usize = self
            .at
            .checked_sub(1)
            .and_then(|last| self.tokens.get(last))
            .map_or(first.end, |token| token.end);
        self.eat(TokenKind::Semicolon);
        Ok(match self.opaque {
            true => command(&self.sql[first.start..end]),
            false => statement,
        })
    }

    /// The refusal of a statement with no tokens: a leading `;`, `;;` or an input of blanks.
    pub(crate) fn empty_query(&self) -> ParseError {
        self.error_with("Empty query", true)
    }

    /// Keep each statement as a separate operand. Whether they can run together is a semantic check made after ClickHouse has parsed the whole list.
    fn parallel_statements(&mut self) -> Parsing<Expression> {
        let first = self.statement()?;
        if !self.kws(&["PARALLEL", "WITH"]) {
            return Ok(first);
        }
        let mut operands = vec![first];
        while self.eat_kws(&["PARALLEL", "WITH"]) {
            operands.push(self.statement()?);
        }
        Ok(Expression::UtilityStatement(Box::new(UtilityStatement {
            kind: "PARALLEL WITH".to_owned(),
            operands,
            options: Vec::new(),
            into: None,
        })))
    }

    /// One statement, as `ParserQuery` tries its parsers.
    pub(crate) fn statement(&mut self) -> Parsing<Expression> {
        let word: String = self.word_at(0).unwrap_or_default();
        match word.as_str() {
            "SELECT" | "WITH" | "FROM" => self.query_with_output(),
            _ if self.is(TokenKind::OpeningRoundBracket) => self.query_with_output(),
            "" | "PARALLEL" => Err(self.error()),
            "EXPLAIN" => self.deeper(Self::explain_statement),
            "BEGIN" | "START" | "COMMIT" | "ROLLBACK" | "USE" | "SET" => {
                self.session_statement(&word)
            }
            "SYSTEM" => self.system_statement(),
            "SHOW" => self.show_statement(),
            "INSERT" => self.insert_statement(),
            "UPDATE" => self.update_statement(),
            "DELETE" => self.delete_statement(),
            "TRUNCATE" => self.truncate_statement(),
            "OPTIMIZE" => self.optimize_statement(),
            "KILL" => self.kill_statement(),
            "CHECK" if self.kw_at(1, "GRANT") => self.check_grant(),
            "GRANT" | "REVOKE" => self.grant_statement(&word),
            "EXECUTE" | "MOVE" => self.access_statement(&word),
            "DESCRIBE" | "DESC" | "CHECK" | "EXISTS" => self.table_utility(&word),
            "RENAME" | "EXCHANGE" => self.rename_objects(&word),
            "CREATE" | "ALTER" if self.kw_at(1, "NAMED") => self.named_collection(&word),
            "CREATE" | "ALTER"
                if self.kw_in(
                    1,
                    &[
                        "USER", "ROLE", "PROFILE", "SETTINGS", "QUOTA", "POLICY", "ROW", "MASKING",
                    ],
                ) =>
            {
                self.access_definition(&word)
            }
            "REPLACE" if self.kw_at(1, "DICTIONARY") => {
                self.at += 1;
                self.create_dictionary("REPLACE DICTIONARY")
            }
            "WATCH" => {
                self.at += 1;
                let table = Expression::Table(Box::new(self.table_name()?));
                let mut options: Vec<Expression> = Vec::new();
                if self.eat_kw("EVENTS") {
                    options.push(var("EVENTS"));
                }
                if self.eat_kw("LIMIT") {
                    let signed = self.is(TokenKind::Minus) || self.is(TokenKind::Plus);
                    if !self.kind_at(usize::from(signed), TokenKind::Number) {
                        return Err(self.error());
                    }
                    options.push(call("LIMIT", vec![self.literal_value()?]));
                }
                self.utility_with_output("WATCH", vec![table], options)
            }
            "CREATE" | "REPLACE" => self.create_statement(),
            "TABLE" | "UNION" | "EXCEPT" | "INTERSECT" => Err(self.error()),
            "DROP" | "DETACH" | "UNDROP" | "ATTACH" => self.object_statement(&word),
            "ALTER" if self.kw_in(1, &["TABLE", "TEMPORARY"]) => self.alter_statement(),
            "ALTER" if self.kw_at(1, "DATABASE") => {
                self.at += 2;
                let name = Expression::Identifier(self.ident()?);
                let mut options: Vec<Expression> = Vec::new();
                if let Some(cluster) = self.on_cluster()? {
                    options.push(Expression::OnCluster(Box::new(cluster)));
                }
                options.extend(self.comma_list(|p| {
                    let kind = p.statement_words(&["MODIFY COMMENT", "MODIFY SETTING"])?;
                    let args = if kind == MODIFY_COMMENT_KEYWORD {
                        vec![p.string_expression()?]
                    } else {
                        p.settings_list()?
                    };
                    Ok(call(kind, args))
                })?);
                self.utility_with_output("ALTER DATABASE", vec![name], options)
            }
            "ALTER"
                if !self.kw_in(
                    1,
                    &[
                        "USER", "ROLE", "ROW", "MASKING", "POLICY", "QUOTA", "SETTINGS", "PROFILE",
                        "NAMED",
                    ],
                ) =>
            {
                Err(self.error())
            }
            _ if self.kw_at(1, "FROM") => Err(self.error()),
            _ => self.unsupported_statement(),
        }
    }

    fn explain_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("EXPLAIN")?;
        let mode = self.optional(|p| {
            p.statement_words(&[
                "AST",
                "SYNTAX",
                "QUERY TREE",
                "PLAN",
                "PIPELINE",
                "ESTIMATE",
                "TABLE OVERRIDE",
                "CURRENT TRANSACTION",
            ])
        });
        let mut options: Vec<Expression> = Vec::new();
        if let Some(mode) = mode {
            options.push(var(mode));
        }
        if self.kind_at(1, TokenKind::Equals) {
            options.extend(self.settings_list()?);
        }
        if mode == Some("CURRENT TRANSACTION") {
            return self.utility_with_output("EXPLAIN", Vec::new(), options);
        }
        let subject = if mode == Some("TABLE OVERRIDE") {
            let function = self.ident()?;
            self.expect_kind(TokenKind::OpeningRoundBracket)?;
            let source = self.function_layer(vec![function])?;
            if self.eat_kw("COLUMNS") {
                self.expect_kind(TokenKind::OpeningRoundBracket)?;
                let columns =
                    self.comma_list(|p| Ok(Expression::ColumnDef(Box::new(p.table_column()?))))?;
                self.expect_kind(TokenKind::ClosingRoundBracket)?;
                options.push(call("COLUMNS", columns));
            }
            while self.kw_in(0, &["PARTITION", "PRIMARY", "ORDER", "SAMPLE", "TTL"]) {
                let clause = self.statement_words(&[
                    "PARTITION BY",
                    "PRIMARY KEY",
                    "ORDER BY",
                    "SAMPLE BY",
                    "TTL",
                ])?;
                options.push(call(clause, vec![self.expression()?]));
            }
            source
        } else if self.kw_in(0, &["SELECT", "WITH", "FROM"])
            || self.is(TokenKind::OpeningRoundBracket)
        {
            self.select_with_union()?
        } else if (mode == Some("AST")
            && self.kw_in(
                0,
                &[
                    "EXPLAIN", "SHOW", "DROP", "ALTER", "UPDATE", "DELETE", "CREATE", "SET", "USE",
                ],
            ))
            || (mode != Some("QUERY TREE")
                && (self.kw_in(0, &["INSERT", "SYSTEM"])
                    || self.kws(&["CREATE", "TABLE"])
                    || self.kws(&["CREATE", "TEMPORARY", "TABLE"])
                    || self.kws(&["CREATE", "OR", "REPLACE", "TABLE"])))
        {
            self.statement()?
        } else {
            return Err(self.error());
        };
        self.utility_with_output("EXPLAIN", vec![subject], options)
    }

    /// A statement this parser does not read: its tokens up to the `;`, as a gap.
    pub(crate) fn unsupported_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        if self.at_end() {
            return Err(self.error());
        }
        self.skip_statement_rest()?;
        self.gap("unsupported_statement", start);
        Ok(var(""))
    }

    /// `ParserQueryWithOutput`: `INTO OUTFILE`, then `FORMAT` and `SETTINGS` in either order.
    pub(crate) fn query_with_output(&mut self) -> Parsing<Expression> {
        let mut query: Expression = self.select_with_union()?;
        if self.kws(&["INTO", "OUTFILE"]) {
            let start: usize = self.offset();
            self.at += 2;
            let into: SelectInto = self.outfile_target()?;
            match &mut query {
                Expression::Select(select) => select.into = Some(into),
                _ => self.gap("into_outfile", start),
            }
        }
        loop {
            let start: usize = self.offset();
            if self.eat_kw("FORMAT") {
                let format: Expression = self.format_name()?;
                match &mut query {
                    Expression::Select(select) if select.format.is_none() => {
                        select.format = Some(format)
                    }
                    _ => self.gap("query_output_format", start),
                }
                continue;
            }
            if self.eat_kw("SETTINGS") {
                let settings: Vec<Expression> = self.settings_list()?;
                match &mut query {
                    Expression::Select(select) => select
                        .settings
                        .get_or_insert_with(Vec::new)
                        .extend(settings),
                    _ => self.gap("query_output_settings", start),
                }
                continue;
            }
            return Ok(query);
        }
    }

    /// An `INTO OUTFILE` target: the file, its modifiers as words and its compression as a call.
    pub(crate) fn outfile_target(&mut self) -> Parsing<SelectInto> {
        let this: Expression = self.string_expression()?;
        let mut expressions: Vec<Expression> = Vec::new();
        for words in [&["APPEND"][..], &["TRUNCATE"], &["AND", "STDOUT"]] {
            if self.eat_kws(words) {
                expressions.push(var(&words.join(" ")));
            }
        }
        if self.eat_kw("COMPRESSION") {
            let mut args: Vec<Expression> = vec![self.string_expression()?];
            if self.eat_kw("LEVEL") {
                let signed: bool = self.is(TokenKind::Minus) || self.is(TokenKind::Plus);
                if !self.kind_at(usize::from(signed), TokenKind::Number) {
                    return Err(self.error());
                }
                args.push(self.literal_value()?);
            }
            expressions.push(call("COMPRESSION", args));
        }
        Ok(SelectInto {
            this,
            temporary: false,
            unlogged: false,
            bulk_collect: false,
            expressions,
        })
    }

    /// `TRUNCATE [TABLE] [IF EXISTS] name [ON CLUSTER c] [SYNC]`; other TRUNCATE forms are gaps.
    fn truncate_statement(&mut self) -> Parsing<Expression> {
        let at: usize = self.at;
        self.expect_kw("TRUNCATE")?;
        let other: &[&str] = &[
            "ALL",
            "DATABASE",
            "TABLES",
            "TEMPORARY",
            "VIEW",
            "DICTIONARY",
        ];
        if self.kw_in(0, other) {
            self.at = at;
            return self.object_statement("TRUNCATE");
        }
        let table_keyword = self.eat_kw("TABLE");
        let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
        if self.kws(&["IF", "EMPTY"]) {
            self.at = at;
            return self.unsupported_statement();
        }
        let mut node: Truncate = Truncate::new(String::new());
        node.table_keyword = table_keyword;
        node.table = self.table_name()?;
        node.if_exists = if_exists;
        if self.is(TokenKind::Comma) {
            return Err(self.error_with("Only Support DROP multiple tables currently", true));
        }
        node.on_cluster = self.on_cluster()?;
        let start: usize = self.offset();
        if self.eat_kws(&["NO", "DELAY"]) {
            self.gap("truncate_no_delay", start);
        } else {
            node.sync = self.eat_kw("SYNC");
        }
        self.output_clauses()?;
        Ok(Expression::Truncate(Box::new(node)))
    }

    /// `ParserOptimizeQuery` permits EXCEPT but no other column transformations.
    fn optimize_statement(&mut self) -> Parsing<Expression> {
        self.expect_kws(&["OPTIMIZE", "TABLE"])?;
        let table = Expression::Table(Box::new(self.table_name()?));
        let mut options: Vec<Expression> = Vec::new();
        if let Some(cluster) = self.on_cluster()? {
            options.push(Expression::OnCluster(Box::new(cluster)));
        }
        if self.eat_kw("PARTITION") {
            options.push(call("PARTITION", vec![self.partition()?]));
        }
        if self.kw_in(0, &["FINAL", "FORCE"]) {
            options.push(var(self.statement_words(&["FINAL", "FORCE"])?));
        }
        let deduplicate: bool = self.eat_kw("DEDUPLICATE");
        if deduplicate {
            options.push(var("DEDUPLICATE"));
        }
        if self.eat_kw("CLEANUP") {
            options.push(var("CLEANUP"));
        }
        if deduplicate && self.eat_kw("BY") {
            options.push(call("BY", self.comma_list(Self::deduplicate_column)?));
        }
        self.utility_with_output("OPTIMIZE TABLE", vec![table], options)
    }

    fn deduplicate_column(&mut self) -> Parsing<Expression> {
        let mut column = if self.eat(TokenKind::Asterisk) {
            Expression::Star(Box::new(star(None, None)))
        } else if self.kw("COLUMNS") && self.kind_at(1, TokenKind::OpeningRoundBracket) {
            self.at += 2;
            let args = if self.string_next() {
                vec![self.string_expression()?]
            } else {
                self.comma_list(|p| Ok(Expression::Identifier(p.ident()?)))?
            };
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
            call("COLUMNS", args)
        } else {
            return Ok(Expression::Identifier(self.ident()?));
        };
        while self.eat_kw("EXCEPT") {
            let strict = self.eat_kw("STRICT");
            let parens = self.eat(TokenKind::OpeningRoundBracket);
            let mut args = vec![column];
            if self.string_next() {
                args.push(self.string_expression()?);
            } else if parens {
                args.extend(self.comma_list(|p| Ok(Expression::Identifier(p.ident()?)))?);
            } else {
                args.push(Expression::Identifier(self.ident()?));
            }
            if parens {
                self.expect_kind(TokenKind::ClosingRoundBracket)?;
            }
            column = call(if strict { "EXCEPT STRICT" } else { "EXCEPT" }, args);
        }
        Ok(column)
    }

    /// `INTO OUTFILE`, `FORMAT` or `SETTINGS` after a statement that is not a query, as a gap.
    pub(crate) fn output_clauses(&mut self) -> Parsing<()> {
        let start: usize = self.offset();
        if self.kws(&["INTO", "OUTFILE"]) || self.kw_in(0, &["FORMAT", "SETTINGS"]) {
            self.skip_statement_rest()?;
            self.gap("statement_output", start);
        }
        Ok(())
    }

    /// `[db.]name` as a table reference, leaving any third part for the caller to refuse.
    pub(crate) fn table_name(&mut self) -> Parsing<TableRef> {
        let mut parts: Vec<Identifier> = vec![self.ident()?];
        if self.eat(TokenKind::Dot) {
            parts.push(self.ident()?);
        }
        Ok(table(parts))
    }

    /// `ON CLUSTER name`, if next.
    pub(crate) fn on_cluster(&mut self) -> Parsing<Option<OnCluster>> {
        if !self.kws(&["ON", "CLUSTER"]) {
            return Ok(None);
        }
        self.at += 2;
        let name: Expression = match self.is(TokenKind::StringLiteral) {
            true => self.string_expression()?,
            false => Expression::Identifier(self.ident()?),
        };
        Ok(Some(OnCluster {
            this: Box::new(name),
        }))
    }

    /// `ParserInsertQuery`: a table, columns and settings, then `VALUES`, `FORMAT` or a query.
    fn insert_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("INSERT")?;
        let keyword_span = self.token_range(self.at - 1);
        self.expect_kw("INTO")?;
        let table_keyword = self.eat_kw("TABLE");
        let mut node = if self.eat_kw("FUNCTION") {
            let mut target = insert(TableRef::new(String::new()));
            let name = self.ident()?;
            self.expect_kind(TokenKind::OpeningRoundBracket)?;
            target.function_target = Some(Box::new(self.function_layer(vec![name])?));
            if self.eat_kws(&["PARTITION", "BY"]) {
                target.partition_by = Some(Box::new(self.expression()?));
            }
            target
        } else {
            insert(self.table_name()?)
        };
        node.table_keyword = table_keyword;
        node.keyword_span = keyword_span;
        if self.eat(TokenKind::OpeningRoundBracket) {
            let mut targets: Vec<Expression> = Vec::new();
            loop {
                targets.push(self.deduplicate_column()?);
                if !self.eat(TokenKind::Comma) || self.is(TokenKind::ClosingRoundBracket) {
                    break;
                }
            }
            if targets
                .iter()
                .all(|t| matches!(t, Expression::Identifier(_)))
            {
                for target in targets {
                    if let Expression::Identifier(id) = target {
                        node.columns.push(id);
                    }
                }
            } else {
                node.column_targets = targets;
            }
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
        }
        if self.eat_kws(&["FROM", "INFILE"]) {
            let mut args = vec![self.string_expression()?];
            if self.eat_kw("COMPRESSION") {
                args.push(call("COMPRESSION", vec![self.string_expression()?]));
            }
            node.source = Some(Box::new(call("FROM INFILE", args)));
        }
        if self.eat_kw("SETTINGS") {
            node.settings = self.settings_list()?;
        }
        if self.eat_kw("FORMAT") {
            let mut args = vec![Expression::Identifier(self.ident()?)];
            if node.source.is_none() {
                let end = self.tokens[self.at - 1].end;
                let tail = &self.sql[end..];
                if tail.starts_with(';') {
                    return Err(self.error());
                }
                let tail = tail.trim_start_matches([' ', '\t', '\x0c']);
                let tail = tail.strip_prefix('\r').unwrap_or(tail);
                let data = tail.strip_prefix('\n').unwrap_or(tail);
                if !data.is_empty() {
                    args.push(string(data));
                }
                self.tokens.truncate(self.at);
                self.tokens[self.at - 1].end = self.sql.len();
            }
            node.query = Some(call("FORMAT", args));
        } else if node.source.is_none() && self.eat_kw("VALUES") {
            if let Some(rows) = self.optional(|p| {
                let rows = p.comma_list(|parser| {
                    parser.expect_kind(TokenKind::OpeningRoundBracket)?;
                    parser.layer_elements(TokenKind::ClosingRoundBracket)
                })?;
                if !p.at_end() {
                    return Err(p.error());
                }
                Ok(rows)
            }) {
                node.values = rows;
            } else {
                let start = self.tokens[self.at - 1].end;
                while !self.at_end() {
                    self.advance()?;
                }
                let end = self.peek().map_or(self.sql.len(), |token| token.start);
                node.query = Some(call("VALUES", vec![string(&self.sql[start..end])]));
            }
        } else if node.source.is_none() || !self.at_end() {
            node.query = Some(self.query_with_output()?);
        }
        Ok(Expression::Insert(Box::new(node)))
    }

    fn update_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("UPDATE")?;
        let keyword_span = self.token_range(self.at - 1);
        let mut node = update(self.table_name()?);
        node.keyword_span = keyword_span;
        node.on_cluster = self.on_cluster()?;
        self.expect_kw("SET")?;
        node.set = self.comma_list(|p| {
            let name = p.ident()?;
            p.expect_kind(TokenKind::Equals)?;
            Ok((name, p.expression()?).into())
        })?;
        if self.eat_kws(&["IN", "PARTITION"]) {
            node.in_partition = Some(Box::new(self.partition()?));
        }
        node.where_clause = Some(Where {
            this: self.mutation_predicate()?,
        });
        if self.eat_kw("SETTINGS") {
            node.settings = self.settings_list()?;
        }
        Ok(Expression::Update(Box::new(node)))
    }

    /// `ParserDeleteQuery`: `DELETE FROM name [ON CLUSTER c] [IN PARTITION p] WHERE e [SETTINGS ...]`.
    fn delete_statement(&mut self) -> Parsing<Expression> {
        self.expect_kws(&["DELETE", "FROM"])?;
        let keyword_span = self.token_range(self.at - 2);
        let mut node = delete(self.table_name()?);
        node.keyword_span = keyword_span;
        node.on_cluster = self.on_cluster()?;
        if self.eat_kws(&["IN", "PARTITION"]) {
            node.in_partition = Some(Box::new(self.partition()?));
        }
        self.expect_kw("WHERE")?;
        node.where_clause = Some(Where {
            this: self.expression()?,
        });
        if self.eat_kw("SETTINGS") {
            node.settings = self.settings_list()?;
        }
        Ok(Expression::Delete(Box::new(node)))
    }

    /// `ParserKillQueryQuery`: the target and execution mode are independent.
    fn kill_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("KILL")?;
        let kind =
            self.statement_words(&["QUERY", "MUTATION", "PART_MOVE_TO_SHARD", "TRANSACTION"])?;
        let mut options: Vec<Expression> = Vec::new();
        if let Some(cluster) = self.on_cluster()? {
            options.push(Expression::OnCluster(Box::new(cluster)));
        }
        self.expect_kw("WHERE")?;
        options.push(call("WHERE", vec![self.expression()?]));
        if self.kw_in(0, &["ASYNC", "SYNC", "TEST"]) {
            options.push(var(self.statement_words(&["ASYNC", "SYNC", "TEST"])?));
        }
        self.utility_with_output(&format!("KILL {kind}"), Vec::new(), options)
    }

    fn table_utility(&mut self, word: &str) -> Parsing<Expression> {
        self.at += 1;
        let mut options: Vec<Expression> = Vec::new();
        if word == CHECK_KEYWORD && self.eat_kws(&["ALL", "TABLES"]) {
            return self.utility_with_output("CHECK ALL TABLES", Vec::new(), options);
        }
        let target = if word == EXISTS_KEYWORD && self.eat_kw("DATABASE") {
            options.push(var("DATABASE"));
            Expression::Identifier(self.ident()?)
        } else {
            if word == EXISTS_KEYWORD && self.eat_kw("TEMPORARY") {
                options.push(var("TEMPORARY"));
            }
            if word == CHECK_KEYWORD || self.kw("TABLE") {
                self.expect_kw("TABLE")?;
                options.push(var("TABLE"));
            } else if word == EXISTS_KEYWORD && self.kw_in(0, &["DICTIONARY", "VIEW"]) {
                options.push(var(self.statement_words(&["DICTIONARY", "VIEW"])?));
            }
            if matches!(word, "DESC" | "DESCRIBE") && self.subquery_at(0) {
                self.table_expression(false)?
            } else {
                Expression::Table(Box::new(self.table_name()?))
            }
        };
        if word == CHECK_KEYWORD {
            if self.eat_kw("PARTITION") {
                options.push(call("PARTITION", vec![self.partition()?]));
            } else if self.eat_kw("PART") {
                options.push(call("PART", vec![self.string_expression()?]));
            }
        }
        self.utility_with_output(word, vec![target], options)
    }

    /// `ParserPartition` permits a tuple expression, but no other function at the root.
    pub(crate) fn partition(&mut self) -> Parsing<Expression> {
        fn literal(value: &Expression) -> bool {
            match value {
                Expression::Literal(_)
                | Expression::Boolean(_)
                | Expression::Null(_)
                | Expression::Heredoc(_) => true,
                Expression::Neg(n) => {
                    matches!(&n.this, Expression::Literal(l) if matches!(**l, sqlbabel_syntax::expressions::names::models::Literal::Number(_)))
                }
                Expression::Array(a) => {
                    !a.expressions.is_empty() && a.expressions.iter().all(literal)
                }
                Expression::Tuple(t) => {
                    !t.expressions.is_empty() && t.expressions.iter().all(literal)
                }
                _ => false,
            }
        }
        if self.eat_kw("ID") {
            let id = if self.is(TokenKind::OpeningCurlyBrace) {
                self.operand()?
            } else {
                self.string_expression()?
            };
            return Ok(call("ID", vec![id]));
        }
        if self.eat_kw("ALL") {
            return Ok(var("ALL"));
        }
        if self.is(TokenKind::OpeningCurlyBrace) {
            return self.operand();
        }
        let value = self.expression()?;
        let mut root = &value;
        while let Expression::Paren(p) = root {
            root = &p.this;
        }
        if matches!(root, Expression::Tuple(_)) || literal(root) {
            Ok(value)
        } else {
            Err(self.error())
        }
    }

    /// The source text from byte `start` to the last token consumed.
    pub(crate) fn text_from(&self, start: usize) -> String {
        let end: usize = self
            .at
            .checked_sub(1)
            .and_then(|last| self.tokens.get(last))
            .map_or(start, |token| token.end);
        self.sql[start..end.max(start)].to_owned()
    }
}

/// `ALTER TABLE name` with `actions`.
pub(crate) fn alter(
    name: TableRef,
    actions: Vec<AlterTableAction>,
    on_cluster: Option<OnCluster>,
    temporary: bool,
) -> Expression {
    let mut node: AlterTable = AlterTable::new(String::new());
    node.table_modifier = temporary.then(|| "TEMPORARY".to_owned());
    node.name = name;
    node.actions = actions;
    node.on_cluster = on_cluster;
    Expression::AlterTable(Box::new(node))
}
