//! Statements: dispatch on the leading words, control of flow, variables, transactions and `EXEC`.

use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::scripting::main::scripting_sql::scripting_sql;
use sqlbabel_syntax::expressions::scripting::models::{
    ScriptingBlock, ScriptingBranch, ScriptingCursor, ScriptingCursorSource, ScriptingDeclaration,
    ScriptingElse, ScriptingIf, ScriptingJump, ScriptingJumpKeyword, ScriptingLoopKeyword,
    ScriptingRaise, ScriptingStatement, ScriptingWhile,
};
use sqlbabel_syntax::expressions::statements::models::{
    Commit, Declare, DeclareItem, ExecuteParameter, ExecuteStatement, Rollback, SetItem,
    SetStatement, Transaction, TryCatch, Use,
};
use sqlbabel_syntax::tokens::models::SourceSpan;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::parse::_helpers::statements::results::{has_browse, xml_or_json_clause_name};
use crate::parse::_helpers::tree::cursor::{
    Parser, Parsing, ReturnValue, identifier, is_any_name, is_name,
};
use crate::parse::_helpers::tree::nodes::{column_from, paren, var};
use crate::parse::_helpers::values::primary::variable;
use crate::parse::constants::{
    MAX_DEPTH, NESTING_DEPTH_GAP, STATISTICS_SWITCH, THROW_OUTSIDE_CATCH, UNREAD_STATEMENTS,
};
use crate::scan::models::{Token, TokenKind};

/// Statements that must be the first of their batch and take the rest of it as their body.
pub(crate) const BATCH_FIRST: [&str; 8] = [
    "VIEW",
    "FUNCTION",
    "PROCEDURE",
    "PROC",
    "TRIGGER",
    "SCHEMA",
    "DEFAULT",
    "RULE",
];

const QUOTED_IDENTIFIER: &str = "QUOTED_IDENTIFIER";

/// The `SET` options that take `ON` or `OFF`.
const SET_SWITCHES: [&str; 24] = [
    "ANSI_DEFAULTS",
    "ANSI_NULL_DFLT_OFF",
    "ANSI_NULL_DFLT_ON",
    "ANSI_NULLS",
    "ANSI_PADDING",
    "ANSI_WARNINGS",
    "ARITHABORT",
    "ARITHIGNORE",
    "CONCAT_NULL_YIELDS_NULL",
    "CURSOR_CLOSE_ON_COMMIT",
    "FMTONLY",
    "FORCEPLAN",
    "IMPLICIT_TRANSACTIONS",
    "NOCOUNT",
    "NOEXEC",
    "NUMERIC_ROUNDABORT",
    "PARSEONLY",
    QUOTED_IDENTIFIER,
    "REMOTE_PROC_TRANSACTIONS",
    "SHOWPLAN_ALL",
    "SHOWPLAN_TEXT",
    "SHOWPLAN_XML",
    "STATISTICS",
    "XACT_ABORT",
];
/// Words that can follow a cursor's name in `DECLARE name ... CURSOR`.
const CURSOR_WORDS: [&str; 14] = [
    "CURSOR",
    "INSENSITIVE",
    "SCROLL",
    "FORWARD_ONLY",
    "LOCAL",
    "GLOBAL",
    "STATIC",
    "KEYSET",
    "DYNAMIC",
    "FAST_FORWARD",
    "READ_ONLY",
    "SCROLL_LOCKS",
    "OPTIMISTIC",
    "TYPE_WARNING",
];

pub(crate) fn block(body: Vec<ScriptingStatement>) -> ScriptingBlock {
    ScriptingBlock {
        begin_label_clause: None,
        span: SourceSpan(None),
        declarations: Vec::new(),
        body,
        exception_handlers: Vec::new(),
        label: None,
        begin_label: None,
        atomic: None,
    }
}

impl<'sql> Parser<'sql> {
    /// Every statement of the batch; a batch-first `CREATE` is read only as the first.
    pub(crate) fn batch(&mut self) -> Parsing<Vec<Expression>> {
        let mut statements: Vec<Expression> = Vec::new();
        loop {
            while self.eat_char(';') {}
            if self.at_end() {
                return Ok(statements);
            }
            if self.batch_first_at() {
                if !statements.is_empty() {
                    return Err(self.batch_first_error());
                }
                self.has_executable = true;
                let start: usize = self.offset();
                let statement: Expression = self.ranged(|parser| match parser.kw("ALTER") {
                    true => parser.alter_statement(),
                    false => parser.create_statement(),
                })?;
                statements.push(self.within_depth(statement, start)?);
                while self.eat_char(';') {}
                if !self.at_end() && !self.gapped() {
                    return Err(self.error());
                }
                return Ok(statements);
            }
            let start: usize = self.offset();
            let statement: Expression = self.statement()?;
            statements.push(self.within_depth(statement, start)?);
        }
    }

    /// `statement`, or the gap `NESTING_DEPTH_GAP` from `start` when its tree is deeper than the limit.
    fn within_depth(&mut self, statement: Expression, start: usize) -> Parsing<Expression> {
        match statement.tree_depth() > MAX_DEPTH {
            true => Err(self.gap(NESTING_DEPTH_GAP, start)),
            false => Ok(statement),
        }
    }

    /// Whether `CREATE [OR ALTER] kind` or `ALTER kind` of a batch-first kind is next.
    pub(crate) fn batch_first_at(&self) -> bool {
        let offset: usize = match (self.word_at(0).as_deref(), self.kw_at(1, "OR")) {
            (Some("CREATE"), true) if self.kw_at(2, "ALTER") => 3,
            (Some("CREATE" | "ALTER"), _) => 1,
            _ => return false,
        };
        let kind: Option<String> = self.word_at(offset);
        let alter_schema: bool = self.kw("ALTER") && kind.as_deref() == Some("SCHEMA");
        kind.is_some_and(|kind| BATCH_FIRST.contains(&kind.as_str())) && !alter_schema
    }

    /// The engine's error 111 for a batch-first statement after another statement.
    fn batch_first_error(&self) -> crate::parse::errors::ParseError {
        let kind: String = (1..4)
            .filter_map(|offset| self.word_at(offset))
            .find(|word| BATCH_FIRST.contains(&word.as_str()))
            .unwrap_or_default();
        let head: String = self.word_at(0).unwrap_or_default();
        self.error_with(&format!(
            "'{head} {kind}' must be the first statement in a query batch."
        ))
    }

    /// One statement, with a `;` after it if one is written.
    pub(crate) fn statement(&mut self) -> Parsing<Expression> {
        self.ranged(|parser| parser.deeper(|parser| parser.statement_body()))
    }

    fn statement_body(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        if self.batch_first_at() {
            return Err(self.error_at(self.at + 1));
        }
        let Some(token) = self.peek().cloned() else {
            return Err(self.error());
        };
        if token.kind == TokenKind::Char('(') {
            self.has_executable = true;
            return self.query_statement(true);
        }
        if token.kind != TokenKind::Word {
            return Err(self.error());
        }
        if self.char_at(1, ':') {
            return Err(self.gap("label", start));
        }
        let word: String = token.value.to_ascii_uppercase();
        self.has_executable |= match word.as_str() {
            "BEGIN" => self.kw_in(1, &["TRY", "TRAN", "TRANSACTION"]),
            "DECLARE" => !self
                .peek_at(1)
                .is_some_and(|t| t.kind == TokenKind::Variable),
            "SET" => false,
            _ => true,
        };
        match word.as_str() {
            "READTEXT" | "WRITETEXT" | "UPDATETEXT" => self.text_statement(&word),
            "ENABLE" | "DISABLE" if self.kw_at(1, "TRIGGER") => self.trigger_state(&word),
            "CREATE" | "UPDATE" if self.kw_at(1, "STATISTICS") => self.statistics(&word),
            "ALTER" if self.kw_at(1, "PARTITION") && self.kw_at(2, "SCHEME") => {
                self.partition_scheme()
            }
            "EXEC" | "EXECUTE" if self.kw_at(1, "AS") => self.impersonation(),
            "REVERT" => self.revert(),
            "WAITFOR" if self.kw_in(1, &["DELAY", "TIME"]) => self.wait_for(),
            "SELECT" => self.query_statement(true),
            "WITH" => {
                let with = self.with_clause()?;
                match with {
                    Some(with) => self.dml_with(with),
                    None => Err(self.error()),
                }
            }
            "INSERT" => self.insert_statement(),
            "UPDATE" if !self.char_at(1, '(') => self.update_statement(),
            "DELETE" => self.delete_statement(),
            "MERGE" => self.merge_statement(),
            "CREATE" => self.create_statement(),
            "ALTER" => self.alter_statement(),
            "DROP" => self.drop_statement(),
            "GRANT" | "REVOKE" => self.permission_statement(),
            "TRUNCATE" => self.truncate_statement(),
            "IF" => self.if_statement(),
            "WHILE" => self.while_statement(),
            "BEGIN" => self.begin_statement(),
            "COMMIT" => self.commit_statement(),
            "ROLLBACK" => self.rollback_statement(),
            "SAVE" | "PRINT" | "CHECKPOINT" | "KILL" | "SHUTDOWN" | "RECONFIGURE" | "SETUSER"
            | "DEALLOCATE" | "OPEN" | "CLOSE" | "FETCH" | "DBCC" => self.utility_statement(&word),
            "DECLARE" => self.declare_statement(),
            "SET" => self.set_statement(),
            "EXEC" | "EXECUTE" => self.execute_statement(),
            "USE" => {
                self.at += 1;
                let name: Identifier = self
                    .expect_token(is_any_name)
                    .map(|token| identifier(&token))?;
                Ok(Expression::Use(Box::new(Use {
                    name_written: None,
                    kind: None,
                    this: name,
                    roles: Vec::new(),
                    parts: Vec::new(),
                    string_name: false,
                    keyword: None,
                })))
            }
            "RETURN" => {
                self.at += 1;
                let value: Expression = match (self.return_value, self.statement_ends()) {
                    (ReturnValue::Required, true) => return Err(self.error_with("A scalar function must return a value.")),
                    (ReturnValue::Forbidden, false) => return Err(self.error_with("A RETURN with a value is only valid inside a procedure or scalar function.")),
                    (_, true) => var("RETURN"),
                    (_, false) => self.scalar()?,
                };
                Ok(Expression::ReturnStmt(Box::new(value)))
            }
            "BREAK" | "CONTINUE" if self.loops == 0 => Err(self.error_with(&format!(
                "Cannot use a {word} statement outside the scope of a WHILE statement."
            ))),
            "BREAK" | "CONTINUE" => {
                self.at += 1;
                let keyword: ScriptingJumpKeyword = match word.as_str() {
                    "BREAK" => ScriptingJumpKeyword::Break,
                    _ => ScriptingJumpKeyword::Continue,
                };
                let jump: ScriptingJump = ScriptingJump {
                    span: SourceSpan(None),
                    keyword,
                    label: None,
                };
                Ok(Expression::ScriptingBlock(Box::new(block(vec![
                    match keyword {
                        ScriptingJumpKeyword::Break => ScriptingStatement::Break(jump),
                        _ => ScriptingStatement::Continue(jump),
                    },
                ]))))
            }
            "THROW" => {
                self.at += 1;
                if !self.statement_ends() {
                    return self.throw_payload();
                }
                if self.catches == 0 {
                    return Err(self.error_with(THROW_OUTSIDE_CATCH));
                }
                Ok(Expression::ScriptingBlock(Box::new(block(vec![
                    ScriptingStatement::Raise(ScriptingRaise {
                        span: SourceSpan(None),
                        exception: None,
                        message: None,
                    }),
                ]))))
            }
            "RAISERROR" if self.char_at(1, '(') => self.raise_error(),
            "RAISERROR" => Err(self.gap("raiserror", start)),
            word if UNREAD_STATEMENTS.contains(&word) => Err(self.gap("statement", start)),
            "END" if self.kw_at(1, "CONVERSATION") => Err(self.gap("statement", start)),
            _ if self.at == 0 && is_name(&token) => Err(self.gap("implicit_exec", start)),
            _ => Err(self.error()),
        }
    }

    /// Whether the statement ends here: the input's end, a `;`, or a word that starts another.
    pub(crate) fn statement_ends(&self) -> bool {
        self.at_end()
            || self.is_char(';')
            || self.kw_in(
                0,
                &[
                    "END", "ELSE", "SELECT", "INSERT", "UPDATE", "DELETE", "IF", "BEGIN", "SET",
                    "DECLARE", "EXEC", "EXECUTE", "RETURN", "COMMIT", "ROLLBACK", "PRINT", "WHILE",
                    "FETCH", "OPEN", "CLOSE", "THROW", "BREAK", "CONTINUE",
                ],
            )
    }

    /// The statement after `IF`, `ELSE` or `WHILE`, which may not be a batch-first `CREATE`.
    fn branch(&mut self) -> Parsing<Vec<ScriptingStatement>> {
        while self.eat_char(';') {}
        Ok(vec![scripting_sql(self.statement()?)])
    }

    /// `IF condition statement [ELSE statement]`.
    fn if_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("IF")?;
        let condition: Expression = self.condition()?;
        let body: Vec<ScriptingStatement> = self.branch()?;
        let mut look: usize = 0;
        while self.char_at(look, ';') {
            look += 1;
        }
        let else_branch: Option<ScriptingElse> = match self.kw_at(look, "ELSE") {
            true => {
                self.at += look + 1;
                Some(ScriptingElse {
                    span: SourceSpan(None),
                    body: self.branch()?,
                })
            }
            false => None,
        };
        let node: ScriptingIf = ScriptingIf {
            span: SourceSpan(None),
            branches: vec![ScriptingBranch {
                span: SourceSpan(None),
                condition,
                body,
            }],
            else_branch,
        };
        Ok(Expression::ScriptingBlock(Box::new(block(vec![
            ScriptingStatement::If(node),
        ]))))
    }

    /// `WHILE condition statement`.
    fn while_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("WHILE")?;
        let condition: Expression = self.condition()?;
        self.loops += 1;
        let body: Parsing<Vec<ScriptingStatement>> = self.branch();
        self.loops -= 1;
        let body: Vec<ScriptingStatement> = body?;
        Ok(Expression::ScriptingBlock(Box::new(block(vec![
            ScriptingStatement::While(ScriptingWhile {
                begin_label_clause: None,
                span: SourceSpan(None),
                condition,
                keyword: ScriptingLoopKeyword::Do,
                body,
                label: None,
                begin_label: None,
            }),
        ]))))
    }

    /// The statements of a block up to its `END`, at least one.
    pub(crate) fn block_body(&mut self, end: &[&str]) -> Parsing<Vec<Expression>> {
        let mut statements: Vec<Expression> = Vec::new();
        loop {
            while self.eat_char(';') {}
            if end
                .iter()
                .enumerate()
                .all(|(offset, word)| self.kw_at(offset, word))
            {
                if statements.is_empty() {
                    return Err(self.error());
                }
                self.at += end.len();
                return Ok(statements);
            }
            if self.at_end() {
                return Err(self.error());
            }
            statements.push(self.statement()?);
        }
    }

    /// `BEGIN ... END`, `BEGIN TRY ... END TRY BEGIN CATCH ... END CATCH`, or `BEGIN TRAN`.
    fn begin_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("BEGIN")?;
        match self.word_at(0).as_deref() {
            Some("TRAN" | "TRANSACTION") => {
                self.at += 1;
                let name: Option<Box<Expression>> = self.transaction_name()?;
                if self.kw("WITH") {
                    return Err(self.gap("transaction_mark", start));
                }
                Ok(Expression::Transaction(Box::new(Transaction {
                    behavior: None,
                    transaction_keyword: false,
                    this: name,
                    modes: None,
                    mark: None,
                })))
            }
            Some("DISTRIBUTED") => {
                self.at += 1;
                if !self.eat_kw("TRAN") {
                    self.expect_kw("TRANSACTION")?;
                }
                let name = self.transaction_name()?;
                if self.kw("WITH") {
                    return Err(self.gap("transaction_mark", start));
                }
                Ok(Expression::Transaction(Box::new(Transaction {
                    this: name,
                    modes: Some(Box::new(var("DISTRIBUTED"))),
                    mark: None,
                    behavior: None,
                    transaction_keyword: false,
                })))
            }
            Some("TRY") => {
                self.at += 1;
                let try_body: Vec<Expression> = self.block_body(&["END", "TRY"])?;
                self.expect_kws(&["BEGIN", "CATCH"])?;
                let catch_body: Vec<Expression> = self.catch_body()?;
                Ok(Expression::TryCatch(Box::new(TryCatch {
                    try_body,
                    catch_body: Some(catch_body),
                })))
            }
            Some("DIALOG" | "CONVERSATION") => Err(self.gap("statement", start)),
            _ => {
                let body: Vec<Expression> = self.block_body(&["END"])?;
                Ok(Expression::ScriptingBlock(Box::new(block(
                    body.into_iter().map(scripting_sql).collect(),
                ))))
            }
        }
    }

    /// A `CATCH` block may be empty, unlike every other block.
    fn catch_body(&mut self) -> Parsing<Vec<Expression>> {
        self.catches += 1;
        let statements: Parsing<Vec<Expression>> = self.catch_statements();
        self.catches -= 1;
        statements
    }

    fn catch_statements(&mut self) -> Parsing<Vec<Expression>> {
        let mut statements: Vec<Expression> = Vec::new();
        loop {
            while self.eat_char(';') {}
            if self.kw("END") && self.kw_at(1, "CATCH") {
                self.at += 2;
                return Ok(statements);
            }
            if self.at_end() {
                return Err(self.error());
            }
            statements.push(self.statement()?);
        }
    }

    /// A transaction name or `@variable`, when one follows.
    pub(crate) fn transaction_name(&mut self) -> Parsing<Option<Box<Expression>>> {
        let Some(token) = self.peek().cloned() else {
            return Ok(None);
        };
        Ok(match token.kind {
            TokenKind::Variable => {
                self.at += 1;
                Some(Box::new(variable(&token)))
            }
            TokenKind::Word | TokenKind::Quoted(_)
                if crate::parse::_helpers::tree::cursor::is_name(&token)
                    && !self.statement_ends() =>
            {
                self.at += 1;
                Some(Box::new(column_from(vec![identifier(&token)])))
            }
            _ => None,
        })
    }

    fn commit_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("COMMIT")?;
        let named: bool = self.eat_kw("TRAN") || self.eat_kw("TRANSACTION");
        let this: Option<Box<Expression>> = match named {
            true => self.transaction_name()?,
            false => {
                self.eat_kw("WORK");
                None
            }
        };
        if self.kw("WITH") {
            return Err(self.gap("commit_durability", self.offset()));
        }
        Ok(Expression::Commit(Box::new(Commit {
            transaction_keyword: false,
            chain: None,
            this,
            durability: None,
        })))
    }

    fn rollback_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("ROLLBACK")?;
        let named: bool = self.eat_kw("TRAN") || self.eat_kw("TRANSACTION");
        let this: Option<Box<Expression>> = match named {
            true => self.transaction_name()?,
            false => {
                self.eat_kw("WORK");
                None
            }
        };
        Ok(Expression::Rollback(Box::new(Rollback {
            savepoint_keyword: false,
            transaction_keyword: false,
            savepoint: None,
            this,
        })))
    }

    /// A column or table constraint in the type text of a table variable.
    fn table_variable_item(&mut self) -> Parsing<()> {
        if self.kw_in(0, &["INDEX", "CONSTRAINT"]) || self.kw_at(1, "AS") {
            return Err(self.gap("table_variable_constraint", self.offset()));
        }
        let table_level = self.kw_in(0, &["PRIMARY", "UNIQUE", "CHECK"]);
        if !table_level {
            self.name()?;
            self.column_type()?;
        }
        loop {
            if self.eat_kw("CHECK") {
                self.expect_char('(')?;
                self.condition()?;
                self.expect_char(')')?;
            } else if self.kw_in(0, &["PRIMARY", "UNIQUE"]) {
                if !self.eat_kw("UNIQUE") {
                    self.expect_kws(&["PRIMARY", "KEY"])?;
                }
                if self.kw_in(0, &["CLUSTERED", "NONCLUSTERED"]) {
                    self.at += 1;
                }
                if table_level {
                    self.parenthesized(|parser| {
                        parser.name()?;
                        if parser.kw_in(0, &["ASC", "DESC"]) {
                            parser.at += 1;
                        }
                        Ok(())
                    })?;
                }
            } else if self.kw_in(0, &["NOT", "NULL"]) {
                self.eat_kw("NOT");
                self.expect_kw("NULL")?;
            } else if self.kw_in(
                0,
                &[
                    "COLLATE",
                    "DEFAULT",
                    "IDENTITY",
                    "INDEX",
                    "ROWGUIDCOL",
                    "WITH",
                ],
            ) {
                return Err(self.gap("table_variable_option", self.offset()));
            } else {
                return Ok(());
            }
            if table_level {
                return Ok(());
            }
        }
    }

    /// `DECLARE @name [AS] type [= value], ...`, including table variables.
    fn declare_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("DECLARE")?;
        if self.is(is_name) && self.kw_in(1, &CURSOR_WORDS) {
            if self.kw_at(1, "CURSOR") && self.kw_at(2, "FOR") {
                let name = self.name()?;
                self.at += 2;
                if self.kw("WITH") {
                    return Err(self.gap("declare_cursor", start));
                }
                let query: Expression = self.query_statement(true)?;
                if has_browse(&query) {
                    return Err(
                        self.error_with("'FOR BROWSE' is not allowed in cursor statements.")
                    );
                }
                if let Some(mode) = xml_or_json_clause_name(&query) {
                    return Err(self.error_with(&format!(
                        "The FOR {mode} clause is not allowed in a CURSOR statement."
                    )));
                }
                if self.kw("FOR") {
                    return Err(self.gap("declare_cursor", start));
                }
                let cursor = ScriptingCursor {
                    span: SourceSpan(None),
                    name,
                    source: ScriptingCursorSource::Query(query),
                };
                return Ok(Expression::ScriptingBlock(Box::new(block(vec![
                    ScriptingStatement::Declare(ScriptingDeclaration::Cursor(cursor)),
                ]))));
            }
            if self.kw_at(1, "CURSOR") && self.kw_at(2, "SELECT") {
                return Err(self.error_at(self.at + 2));
            }
            return Err(self.gap("declare_cursor", start));
        }
        let declaration_start = self.at;
        let expressions: Vec<Expression> = self.comma_list(|parser| {
            let first: usize = parser.at;
            let name: Token = parser.expect_token(|token| token.kind == TokenKind::Variable)?;
            let has_as: bool = parser.eat_kw("AS");
            let type_start: usize = parser.offset();
            if parser.eat_kw("CURSOR") {
                if parser.is_char('(') || parser.is_char('=') {
                    return Err(parser.error());
                }
            } else if parser.eat_kw("TABLE") {
                parser.has_executable = true;
                if first != declaration_start {
                    return Err(parser.error());
                }
                parser.parenthesized(Self::table_variable_item)?;
                if parser.is_char(',') || parser.is_char('=') {
                    return Err(parser.error());
                }
            } else {
                parser.declaration_type()?;
            }
            let kind: String = parser.sql[type_start..parser.last_end()].to_owned();
            let default: Option<Box<Expression>> = match parser.eat_char('=') {
                true => Some(Box::new(parser.scalar()?)),
                false => None,
            };
            parser.has_executable |= default.is_some();
            Ok(Expression::DeclareItem(Box::new(DeclareItem {
                this: Box::new(variable(&name)),
                kind: Some(kind),
                default,
                has_as,
                additional_names: Vec::new(),
                span: parser.range_from(first),
                equals: false,
            })))
        })?;
        Ok(Expression::Declare(Box::new(Declare {
            keyword: None,
            expressions,
            replace: false,
        })))
    }

    /// `SET @v = value` (or a compound assignment) and `SET option {ON|OFF}`.
    fn set_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("SET")?;
        if self.kw_in(0, &["OFFSETS", "IDENTITY_INSERT"]) {
            return self.target_setting();
        }
        if let Some(token) = self
            .peek()
            .cloned()
            .filter(|token| token.kind == TokenKind::Variable)
        {
            self.has_executable = true;
            self.at += 1;
            if self.is_char('.')
                && self
                    .peek_at(1)
                    .is_some_and(|name| name.value.eq_ignore_ascii_case("modify"))
                && self.char_at(2, '(')
            {
                return self.set_mutation(variable(&token));
            }
            let operator: String = match self.peek() {
                Some(next) if next.kind == TokenKind::Char('=') => "=".to_owned(),
                _ if self.assignment_at(0) => self
                    .peek()
                    .map(|next| next.value.clone())
                    .unwrap_or_default(),
                _ => return Err(self.gap("set_variable", start)),
            };
            self.at += 1;
            if self.kw("CURSOR") {
                return Err(self.gap("cursor", start));
            }
            let value: Expression = self.scalar()?;
            return Ok(Expression::SetStatement(Box::new(SetStatement {
                items: vec![SetItem {
                    name: variable(&token),
                    value,
                    kind: (operator != "=").then_some(operator),
                    no_equals: false,
                }],
            })));
        }
        if !self.kw_in(0, &SET_SWITCHES) {
            self.has_executable = true;
            return self.session_setting(start);
        }
        let statistics = self.eat_kw(STATISTICS_SWITCH);
        let mut names: Vec<String> = Vec::new();
        loop {
            match self.word_at(0) {
                Some(word)
                    if statistics && matches!(word.as_str(), "IO" | "PROFILE" | "TIME" | "XML") =>
                {
                    self.at += 1;
                    names.push(format!("STATISTICS {word}"));
                }
                Some(word)
                    if !statistics
                        && word != STATISTICS_SWITCH
                        && SET_SWITCHES.contains(&word.as_str()) =>
                {
                    self.at += 1;
                    names.push(word);
                }
                _ => return Err(self.error()),
            }
            if !self.eat_char(',') {
                break;
            }
        }
        if let Some(mode) = names.iter().find(|name| name.starts_with("SHOWPLAN_"))
            && (self.has_executable || names.iter().any(|name| name != mode))
        {
            return Err(self.error_with(
                "The SET SHOWPLAN statements must be the only statements in the batch.",
            ));
        }
        self.has_executable |= names.iter().any(|name| name != QUOTED_IDENTIFIER);
        let value: String = match self.word_at(0).as_deref() {
            Some(value @ ("ON" | "OFF")) => value.to_owned(),
            _ => return Err(self.error()),
        };
        self.at += 1;
        Ok(Expression::SetStatement(Box::new(SetStatement {
            items: names
                .iter()
                .map(|name| SetItem {
                    name: var(name),
                    value: var(&value),
                    kind: None,
                    no_equals: true,
                })
                .collect(),
        })))
    }

    /// `EXEC [@status =] procedure [args]` or `EXEC ('text' [+ ...])`.
    pub(crate) fn execute_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.at += 1;
        if self.is_char('(') {
            self.at += 1;
            let text: Expression = self.execute_text()?;
            if self.is_char(',') {
                return Err(self.gap("exec_context", start));
            }
            self.expect_char(')')?;
            if self.kw_in(0, &["AS", "AT"]) {
                return Err(self.gap("exec_context", start));
            }
            return Ok(execute(paren(text), None, Vec::new()));
        }
        let mut return_status: Option<String> = None;
        if self
            .peek()
            .is_some_and(|token| token.kind == TokenKind::Variable)
            && self.char_at(1, '=')
        {
            return_status = Some(self.advance()?.value);
            self.at += 1;
        }
        if self
            .peek()
            .is_some_and(|token| token.kind == TokenKind::Variable)
        {
            return Err(self.gap("exec_variable_module", start));
        }
        let name: Vec<Identifier> = self.multipart(4)?;
        if self.is_char(';')
            && self
                .peek_at(1)
                .is_some_and(|token| matches!(token.kind, TokenKind::Number(_)))
        {
            return Err(self.gap("procedure_number", start));
        }
        let mut parameters: Vec<ExecuteParameter> = Vec::new();
        if !self.statement_ends() && !self.kw("WITH") {
            let mut named: bool = false;
            parameters = self.comma_list(|parser| {
                let first: usize = parser.at;
                let mut name: String = String::new();
                if parser
                    .peek()
                    .is_some_and(|token| token.kind == TokenKind::Variable)
                    && parser.char_at(1, '=')
                {
                    name = parser.advance()?.value;
                    parser.at += 1;
                    named = true;
                } else if named {
                    return Err(parser.error());
                }
                let value: Expression = match parser.kw("DEFAULT") {
                    true => {
                        parser.at += 1;
                        var("DEFAULT")
                    }
                    false => parser.execute_argument()?,
                };
                let output: bool = parser.eat_kw("OUTPUT") || parser.eat_kw("OUT");
                Ok(ExecuteParameter {
                    positional: name.is_empty(),
                    name,
                    value,
                    output,
                    span: parser.range_from(first),
                })
            })?;
        }
        if self.kw("WITH") {
            if !self.is_at(1, |token| token.kind == TokenKind::Word) {
                return Err(self.error());
            }
            return Err(self.gap("exec_options", start));
        }
        Ok(execute(column_from(name), return_status, parameters))
    }

    /// `EXEC`'s dynamic text: string literals and variables joined by `+`, nothing else.
    fn execute_text(&mut self) -> Parsing<Expression> {
        let first: usize = self.at;
        let mut text: Expression = self.execute_text_part()?;
        while self.eat_char('+') {
            let right: Expression = self.execute_text_part()?;
            text = self.binary(first, Expression::Add, text, right);
        }
        Ok(text)
    }

    fn execute_text_part(&mut self) -> Parsing<Expression> {
        match self.peek() {
            Some(token) if matches!(token.kind, TokenKind::String { .. } | TokenKind::Variable) => {
                self.primary_value()
            }
            _ => Err(self.error()),
        }
    }

    /// An `EXEC` argument: a constant, a variable, or a bare word read as a string.
    fn execute_argument(&mut self) -> Parsing<Expression> {
        let Some(token) = self.peek().cloned() else {
            return Err(self.error());
        };
        match token.kind {
            TokenKind::Word | TokenKind::Quoted(_) if is_name(&token) => {
                self.at += 1;
                Ok(column_from(vec![identifier(&token)]))
            }
            TokenKind::Char('-')
            | TokenKind::Char('+')
            | TokenKind::Number(_)
            | TokenKind::String { .. }
            | TokenKind::Variable
            | TokenKind::Word => {
                let value: Expression = self.primary_or_signed()?;
                Ok(value)
            }
            _ => Err(self.error()),
        }
    }

    fn primary_or_signed(&mut self) -> Parsing<Expression> {
        if self.is_char('-') || self.is_char('+') {
            let first: usize = self.at;
            let negative: bool = self.is_char('-');
            self.at += 1;
            let this: Expression = self.primary()?;
            return Ok(match negative {
                true => self.unary(first, Expression::Neg, this),
                false => this,
            });
        }
        self.primary()
    }
}

fn execute(
    this: Expression,
    return_status: Option<String>,
    parameters: Vec<ExecuteParameter>,
) -> Expression {
    Expression::Execute(Box::new(ExecuteStatement {
        this,
        return_status,
        parameters,
        arguments: Vec::new(),
        prepared: false,
        suffix: None,
    }))
}
