//! `CREATE TRIGGER` and its program (parse.y's `trigger_decl` and `trigger_cmd`), and `DROP TRIGGER`.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::schema_objects::models::{
    CreateTrigger, DropTrigger, TriggerBody, TriggerEvent, TriggerForEach, TriggerTiming,
};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_nm};
use crate::parse::_helpers::tree::nodes::table;
use crate::parse::constants::{MAIN_SCHEMA, RESERVED_PREFIX, TEMP_SCHEMA, TEMP_TRIGGER_QUALIFIED};
use crate::scan::models::{Token, TokenKind};

impl Parser<'_> {
    /// `createkw temp TRIGGER ifnotexists nm dbnm trigger_time trigger_event ON fullname
    /// foreach_clause when_clause BEGIN trigger_cmd_list END`.
    pub(crate) fn create_trigger(&mut self, temporary: Option<Token>) -> Parsing<Expression> {
        self.at += 2 + usize::from(temporary.is_some());
        let if_not_exists: bool = self.if_not_exists()?;
        let mut name: Vec<Identifier> = self.full_name()?;
        let timing: Option<TriggerTiming> = self.trigger_time()?;
        let event: TriggerEvent = self.trigger_event()?;
        self.expect_kw("ON")?;
        let on = table(self.full_name()?);
        let for_each: Option<TriggerForEach> = match self.eat_kw("FOR") {
            true => {
                self.expect_kw("EACH")?;
                self.expect_kw("ROW")?;
                Some(TriggerForEach::Row)
            }
            false => None,
        };
        let when: Option<Expression> = match self.eat_kw("WHEN") {
            true => Some(self.expression()?),
            false => None,
        };
        self.begin_trigger(temporary.is_some(), &name);
        self.expect_kw("BEGIN")?;
        self.in_trigger = true;
        let mut program: Vec<Expression> = Vec::new();
        loop {
            program.push(self.trigger_command()?);
            self.expect_op("SEMI")?;
            if self.eat_kw("END") {
                break;
            }
        }
        self.in_trigger = false;
        let mut node: CreateTrigger = CreateTrigger::new(String::new(), String::new());
        node.name = name.pop().unwrap_or_else(Identifier::empty);
        node.schema = name.pop();
        node.table = on;
        node.timing = timing.unwrap_or(TriggerTiming::Before);
        node.timing_omitted = timing.is_none();
        node.events = vec![event];
        node.for_each = for_each;
        node.when = when;
        node.body = TriggerBody::Statements(program);
        node.temporary = temporary.is_some();
        node.temporary_spelling = self.temporary_spelling(&temporary);
        node.if_not_exists = if_not_exists;
        Ok(Expression::CreateTrigger(Box::new(node)))
    }

    /// `trigger_time`: `BEFORE`, `AFTER` or `INSTEAD OF`; none when left out, which SQLite reads as `BEFORE`.
    fn trigger_time(&mut self) -> Parsing<Option<TriggerTiming>> {
        Ok(match self.kind_at(0) {
            Some(TokenKind::Keyword("BEFORE")) => {
                self.at += 1;
                Some(TriggerTiming::Before)
            }
            Some(TokenKind::Keyword("AFTER")) => {
                self.at += 1;
                Some(TriggerTiming::After)
            }
            Some(TokenKind::Keyword("INSTEAD")) => {
                self.at += 1;
                self.expect_kw("OF")?;
                Some(TriggerTiming::InsteadOf)
            }
            _ => None,
        })
    }

    /// `trigger_event`: `DELETE`, `INSERT`, `UPDATE`, or `UPDATE OF idlist` without parentheses.
    fn trigger_event(&mut self) -> Parsing<TriggerEvent> {
        match self.kind_at(0) {
            Some(TokenKind::Keyword("DELETE")) => {
                self.at += 1;
                Ok(TriggerEvent::Delete)
            }
            Some(TokenKind::Keyword("INSERT")) => {
                self.at += 1;
                Ok(TriggerEvent::Insert)
            }
            Some(TokenKind::Keyword("UPDATE")) => {
                self.at += 1;
                Ok(TriggerEvent::Update(match self.eat_kw("OF") {
                    true => Some(self.comma_list(|parser| parser.name(is_nm))?),
                    false => None,
                }))
            }
            _ => Err(self.error()),
        }
    }

    /// `sqlite3BeginTrigger`'s checks of the name, as `trigger_decl` reduces at `BEGIN`: a temporary
    /// trigger's schema, an unknown schema, a reserved name.
    fn begin_trigger(&mut self, temporary: bool, name: &[Identifier]) {
        if let [schema, _] = name {
            if temporary {
                self.defer_latest(self.error_with(TEMP_TRIGGER_QUALIFIED, self.offset(), true));
                return;
            }
            let known: bool = schema.name.eq_ignore_ascii_case(MAIN_SCHEMA)
                || schema.name.eq_ignore_ascii_case(TEMP_SCHEMA);
            if !known {
                self.halt();
                return;
            }
        }
        let reserved: bool = name.last().is_some_and(|last| {
            last.name
                .get(..RESERVED_PREFIX.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_PREFIX))
        });
        if reserved {
            self.halt();
        }
    }

    /// `trigger_cmd`: an `UPDATE`, `INSERT`, `DELETE` or `SELECT`; `WITH` starts only a `SELECT`.
    fn trigger_command(&mut self) -> Parsing<Expression> {
        match self.kind_at(0) {
            Some(TokenKind::Keyword("UPDATE")) => self.update_statement(None),
            Some(TokenKind::Keyword("DELETE")) => self.delete_statement(None),
            Some(TokenKind::Keyword("INSERT" | "REPLACE")) => self.insert_statement(None),
            Some(TokenKind::Keyword("SELECT" | "VALUES" | "WITH")) => self.select(),
            _ => Err(self.error()),
        }
    }

    /// `DROP TRIGGER ifexists fullname`.
    pub(crate) fn drop_trigger(&mut self) -> Parsing<Expression> {
        self.expect_kw("DROP")?;
        self.expect_kw("TRIGGER")?;
        let if_exists: bool = self.if_exists()?;
        let mut name: Vec<Identifier> = self.full_name()?;
        let mut node: DropTrigger = DropTrigger::new(String::new());
        node.name = name.pop().unwrap_or_else(Identifier::empty);
        node.schema = name.pop();
        node.if_exists = if_exists;
        Ok(Expression::DropTrigger(Box::new(node)))
    }
}
