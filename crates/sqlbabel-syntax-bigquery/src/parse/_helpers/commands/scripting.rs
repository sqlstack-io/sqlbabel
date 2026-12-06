//! `script` (googlesql.tm): blocks, labels, `IF`, `CASE`, loops, jumps, `RETURN` and `RAISE`, read as the shared scripting tree.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::scripting::main::scripting_sql::scripting_sql;
use sqlbabel_syntax::expressions::scripting::models::{
    ScriptingBlock, ScriptingBranch, ScriptingCase, ScriptingElse, ScriptingExceptionHandler,
    ScriptingFor, ScriptingForIteration, ScriptingHandledExceptions, ScriptingIf, ScriptingJump,
    ScriptingJumpKeyword, ScriptingLoop, ScriptingLoopKeyword, ScriptingRaise, ScriptingRepeat,
    ScriptingReturn, ScriptingStatement, ScriptingWhile,
};
use sqlbabel_syntax::tokens::models::SourceSpan;

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_identifier};

/// The words a label may stand before.
const LABELLED: [&str; 5] = ["BEGIN", "LOOP", "WHILE", "REPEAT", "FOR"];

/// The words that open a control statement at a statement's start, `BEGIN` aside.
pub(crate) const CONTROL_WORDS: [&str; 12] = [
    "IF", "CASE", "LOOP", "WHILE", "REPEAT", "FOR", "BREAK", "LEAVE", "CONTINUE", "ITERATE",
    "RETURN", "RAISE",
];

/// A scripting statement as a top-level statement: a block as itself, any other control statement wrapped.
pub(crate) fn top_level(statement: ScriptingStatement) -> Expression {
    match statement {
        ScriptingStatement::Block(block) => Expression::ScriptingBlock(Box::new(block)),
        ScriptingStatement::Sql(sql) => sql.statement,
        other => Expression::ScriptingStatement(Box::new(other)),
    }
}

impl Parser<'_> {
    /// Whether `BEGIN` here opens a block rather than a transaction.
    pub(crate) fn begins_block(&self) -> bool {
        self.kw("BEGIN") && !(self.kw_at(1, "TRANSACTION") || self.ends_at(1))
    }

    /// One statement of a script or a block body, control statements read as scripting nodes.
    pub(crate) fn scripting_statement(&mut self) -> Parsing<ScriptingStatement> {
        self.deeper(|parser| {
            if parser.is(is_identifier) && parser.char_at(1, ':') {
                let label: Identifier = parser.ident()?;
                parser.at += 1;
                return match parser.word_at(0).as_deref() {
                    Some("BEGIN") if parser.begins_block() => {
                        parser.block(Some(label)).map(ScriptingStatement::Block)
                    }
                    Some(word) if LABELLED[1..].contains(&word) => {
                        let word: String = word.to_owned();
                        parser.loop_statement(&word, Some(label))
                    }
                    _ => Err(parser.error()),
                };
            }
            if parser.begins_block() {
                return parser.block(None).map(ScriptingStatement::Block);
            }
            match parser.word_at(0).as_deref() {
                Some(word @ ("LOOP" | "WHILE" | "REPEAT" | "FOR")) => {
                    let word: String = word.to_owned();
                    parser.loop_statement(&word, None)
                }
                Some("IF") => parser.if_statement(),
                Some("CASE") => parser.case_statement(),
                Some(word @ ("BREAK" | "LEAVE" | "CONTINUE" | "ITERATE")) => {
                    let word: String = word.to_owned();
                    parser.jump(&word)
                }
                Some("RETURN") => {
                    parser.at += 1;
                    Ok(ScriptingStatement::Return(ScriptingReturn {
                        span: SourceSpan::default(),
                        value: None,
                    }))
                }
                Some("RAISE") => parser.raise(),
                _ => Ok(scripting_sql(parser.statement()?)),
            }
        })
    }

    /// `stmt ;` repeated, none at all included, up to one of `stops`.
    fn body(&mut self, stops: &[&str]) -> Parsing<Vec<ScriptingStatement>> {
        let mut body: Vec<ScriptingStatement> = Vec::new();
        while !(self.peek().is_none() || self.kw_in(0, stops)) {
            body.push(self.scripting_statement()?);
            self.expect_char(';')?;
        }
        Ok(body)
    }

    /// The label after a labelled statement's `END ...`, which must repeat `begin`.
    fn end_label(&mut self, begin: Option<&Identifier>) -> Parsing<Option<Identifier>> {
        let Some(begin) = begin else {
            return Ok(None);
        };
        if !self.is(is_identifier) {
            return Ok(None);
        }
        let position: usize = self.offset();
        let end: Identifier = self.ident()?;
        match end.name.eq_ignore_ascii_case(&begin.name) {
            true => Ok(Some(end)),
            false => Err(self.error_with(
                &format!(
                    "Syntax error: Mismatched end label; expected {}, got {}",
                    begin.name, end.name
                ),
                position,
                true,
            )),
        }
    }

    /// `[label :] BEGIN body [EXCEPTION WHEN ERROR THEN body] END [label]`.
    fn block(&mut self, begin_label: Option<Identifier>) -> Parsing<ScriptingBlock> {
        self.expect_kw("BEGIN")?;
        let body: Vec<ScriptingStatement> = self.body(&["EXCEPTION", "END"])?;
        let mut exception_handlers: Vec<ScriptingExceptionHandler> = Vec::new();
        if self.eat_kw("EXCEPTION") {
            self.expect_kws(&["WHEN", "ERROR", "THEN"])?;
            exception_handlers.push(ScriptingExceptionHandler {
                span: SourceSpan::default(),
                exceptions: ScriptingHandledExceptions::Error,
                action: None,
                body: self.body(&["END"])?,
            });
        }
        self.expect_kw("END")?;
        let label: Option<Identifier> = self.end_label(begin_label.as_ref())?;
        Ok(ScriptingBlock {
            span: SourceSpan::default(),
            declarations: Vec::new(),
            body,
            exception_handlers,
            label,
            begin_label,
            begin_label_clause: None,
            atomic: None,
        })
    }

    /// A `LOOP`, `WHILE`, `REPEAT` or (for any other `word`) `FOR` statement, from `word`.
    fn loop_statement(
        &mut self,
        word: &str,
        begin_label: Option<Identifier>,
    ) -> Parsing<ScriptingStatement> {
        self.at += 1;
        Ok(match word {
            "LOOP" => {
                let body: Vec<ScriptingStatement> = self.body(&["END"])?;
                self.expect_kws(&["END", "LOOP"])?;
                ScriptingStatement::Loop(ScriptingLoop {
                    begin_label_clause: None,
                    span: SourceSpan::default(),
                    body,
                    label: self.end_label(begin_label.as_ref())?,
                    begin_label,
                })
            }
            "WHILE" => {
                let condition: Expression = self.expression()?;
                self.expect_kw("DO")?;
                let body: Vec<ScriptingStatement> = self.body(&["END"])?;
                self.expect_kws(&["END", "WHILE"])?;
                ScriptingStatement::While(ScriptingWhile {
                    begin_label_clause: None,
                    span: SourceSpan::default(),
                    condition,
                    keyword: ScriptingLoopKeyword::Do,
                    body,
                    label: self.end_label(begin_label.as_ref())?,
                    begin_label,
                })
            }
            "REPEAT" => {
                let body: Vec<ScriptingStatement> = self.body(&["UNTIL"])?;
                self.expect_kw("UNTIL")?;
                let condition: Expression = self.expression()?;
                self.expect_kws(&["END", "REPEAT"])?;
                ScriptingStatement::Repeat(ScriptingRepeat {
                    begin_label_clause: None,
                    span: SourceSpan::default(),
                    body,
                    condition,
                    label: self.end_label(begin_label.as_ref())?,
                    begin_label,
                })
            }
            _ => {
                let variable: Identifier = self.ident()?;
                self.expect_kw("IN")?;
                self.expect_char('(')?;
                let query: Expression = self.query()?;
                self.expect_char(')')?;
                self.expect_kw("DO")?;
                let body: Vec<ScriptingStatement> = self.body(&["END"])?;
                self.expect_kws(&["END", "FOR"])?;
                ScriptingStatement::For(ScriptingFor {
                    begin_label_clause: None,
                    span: SourceSpan::default(),
                    variable: Some(variable),
                    iteration: ScriptingForIteration::Query(query),
                    keyword: ScriptingLoopKeyword::Do,
                    body,
                    label: self.end_label(begin_label.as_ref())?,
                    begin_label,
                })
            }
        })
    }

    /// `IF condition THEN body [ELSEIF condition THEN body]... [ELSE body] END IF`.
    fn if_statement(&mut self) -> Parsing<ScriptingStatement> {
        self.at += 1;
        let stops: [&str; 3] = ["ELSEIF", "ELSE", "END"];
        let mut branches: Vec<ScriptingBranch> = vec![self.branch(&stops)?];
        while self.eat_kw("ELSEIF") {
            branches.push(self.branch(&stops)?);
        }
        let else_branch: Option<ScriptingElse> = self.else_branch()?;
        self.expect_kws(&["END", "IF"])?;
        Ok(ScriptingStatement::If(ScriptingIf {
            span: SourceSpan::default(),
            branches,
            else_branch,
        }))
    }

    /// `CASE [value] WHEN condition THEN body... [ELSE body] END CASE`.
    fn case_statement(&mut self) -> Parsing<ScriptingStatement> {
        self.at += 1;
        let operand: Option<Expression> = match self.kw("WHEN") {
            true => None,
            false => Some(self.expression()?),
        };
        self.expect_kw("WHEN")?;
        let stops: [&str; 3] = ["WHEN", "ELSE", "END"];
        let mut branches: Vec<ScriptingBranch> = vec![self.branch(&stops)?];
        while self.eat_kw("WHEN") {
            branches.push(self.branch(&stops)?);
        }
        let else_branch: Option<ScriptingElse> = self.else_branch()?;
        self.expect_kws(&["END", "CASE"])?;
        Ok(ScriptingStatement::Case(ScriptingCase {
            span: SourceSpan::default(),
            operand,
            branches,
            else_branch,
            end_case: true,
        }))
    }

    /// `condition THEN body`, the body up to one of `stops`.
    fn branch(&mut self, stops: &[&str]) -> Parsing<ScriptingBranch> {
        let condition: Expression = self.expression()?;
        self.expect_kw("THEN")?;
        Ok(ScriptingBranch {
            span: SourceSpan::default(),
            condition,
            body: self.body(stops)?,
        })
    }

    /// `ELSE body`, when written.
    fn else_branch(&mut self) -> Parsing<Option<ScriptingElse>> {
        match self.eat_kw("ELSE") {
            true => Ok(Some(ScriptingElse {
                span: SourceSpan::default(),
                body: self.body(&["END"])?,
            })),
            false => Ok(None),
        }
    }

    /// `BREAK`, `LEAVE`, `CONTINUE` or `ITERATE` (`word`), each with its label when written.
    fn jump(&mut self, word: &str) -> Parsing<ScriptingStatement> {
        self.at += 1;
        let keyword: ScriptingJumpKeyword = match word {
            "BREAK" => ScriptingJumpKeyword::Break,
            "LEAVE" => ScriptingJumpKeyword::Leave,
            "CONTINUE" => ScriptingJumpKeyword::Continue,
            _ => ScriptingJumpKeyword::Iterate,
        };
        let label: Option<Identifier> = match self.is(is_identifier) {
            true => Some(self.ident()?),
            false => None,
        };
        let jump: ScriptingJump = ScriptingJump {
            span: SourceSpan::default(),
            keyword,
            label,
        };
        Ok(match keyword {
            ScriptingJumpKeyword::Break | ScriptingJumpKeyword::Leave => {
                ScriptingStatement::Break(jump)
            }
            _ => ScriptingStatement::Continue(jump),
        })
    }

    /// `RAISE [USING MESSAGE = message]`.
    fn raise(&mut self) -> Parsing<ScriptingStatement> {
        self.at += 1;
        let message: Option<Expression> = match self.eat_kw("USING") {
            true => {
                self.expect_kw("MESSAGE")?;
                self.expect_char('=')?;
                Some(self.expression()?)
            }
            false => None,
        };
        Ok(ScriptingStatement::Raise(ScriptingRaise {
            span: SourceSpan::default(),
            exception: None,
            message,
        }))
    }
}
