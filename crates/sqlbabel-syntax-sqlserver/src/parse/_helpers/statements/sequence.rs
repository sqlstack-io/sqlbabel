//! SQL Server sequence options shared by CREATE and ALTER.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::schema_objects::models::{
    AlterSequence, CreateSequence, SeqPropKind, SequenceBound,
};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::table;
use crate::scan::models::{NumberKind, TokenKind};

impl Parser<'_> {
    pub(crate) fn sequence_statement(&mut self, alter: bool) -> Parsing<Expression> {
        let mut node = CreateSequence::new("");
        node.name = table(self.multipart(2)?);
        let mut restart = None;
        let first = self.at;
        loop {
            if !alter && node.as_type.is_none() && self.eat_kw("AS") {
                node.as_type = Some(self.data_type()?);
            } else if alter && restart.is_none() && self.eat_kw("RESTART") {
                restart = Some(if self.eat_kw("WITH") {
                    Some(self.sequence_number()?)
                } else {
                    None
                });
            } else if !alter && node.start.is_none() && self.eat_kw("START") {
                self.expect_kw("WITH")?;
                node.spelling.start_with = true;
                node.start = Some(self.sequence_number()?);
                node.property_order.push(SeqPropKind::Start);
            } else if node.increment.is_none() && self.eat_kw("INCREMENT") {
                self.expect_kw("BY")?;
                node.spelling.increment_by = true;
                node.increment = Some(self.sequence_number()?);
                node.property_order.push(SeqPropKind::Increment);
            } else if self.kw_in(0, &["NO", "MINVALUE", "MAXVALUE", "CYCLE", "CACHE"]) {
                node = self.sequence_bound_or_flag(node, alter)?;
            } else {
                break;
            }
        }
        if !alter {
            return Ok(Expression::CreateSequence(Box::new(node)));
        }
        if first == self.at {
            return Err(self.error());
        }
        let mut change = AlterSequence::new("");
        change.name = node.name;
        change.restart = restart;
        change.increment = node.increment;
        change.spelling = node.spelling;
        change.minvalue = node.minvalue;
        change.maxvalue = node.maxvalue;
        change.cache = node.cache;
        change.cycle = node
            .property_order
            .iter()
            .any(|p| matches!(p, SeqPropKind::Cycle | SeqPropKind::NoCycle))
            .then_some(node.cycle);
        Ok(Expression::AlterSequence(Box::new(change)))
    }

    fn sequence_bound_or_flag(
        &mut self,
        mut node: CreateSequence,
        alter: bool,
    ) -> Parsing<CreateSequence> {
        let no = self.eat_kw("NO");
        let option = if self.kw_in(0, &["MINVALUE", "MAXVALUE"]) {
            let minimum = self.eat_kw("MINVALUE");
            if !minimum {
                self.expect_kw("MAXVALUE")?;
            }
            let slot = if minimum {
                &mut node.minvalue
            } else {
                &mut node.maxvalue
            };
            if slot.is_some() {
                return Err(self.error());
            }
            *slot = Some(if no {
                SequenceBound::None
            } else {
                SequenceBound::Value(self.sequence_number()?)
            });
            if minimum {
                SeqPropKind::Minvalue
            } else {
                SeqPropKind::Maxvalue
            }
        } else if self.eat_kw("CYCLE") {
            if node
                .property_order
                .iter()
                .any(|p| matches!(p, SeqPropKind::Cycle | SeqPropKind::NoCycle))
            {
                return Err(self.error());
            }
            node.cycle = !no;
            if no {
                SeqPropKind::NoCycle
            } else {
                SeqPropKind::Cycle
            }
        } else {
            self.expect_kw("CACHE")?;
            if node
                .property_order
                .iter()
                .any(|p| matches!(p, SeqPropKind::Cache | SeqPropKind::NoCache))
            {
                return Err(self.error());
            }
            if !no && self.is(|t| t.kind == TokenKind::Number(NumberKind::Integer)) {
                let size = self
                    .advance()?
                    .value
                    .parse::<i32>()
                    .map_err(|_| self.error())?;
                node.cache = Some(i64::from(size));
            } else if alter {
                return Err(self.gap("alter_sequence_cache", self.offset()));
            }
            if no {
                SeqPropKind::NoCache
            } else {
                SeqPropKind::Cache
            }
        };
        node.property_order.push(option);
        Ok(node)
    }

    fn sequence_number(&mut self) -> Parsing<i64> {
        let negative = self.eat_char('-');
        if !negative {
            self.eat_char('+');
        }
        let token = self.advance()?;
        if token.kind == TokenKind::Number(NumberKind::Decimal) {
            return Err(self.gap("sequence_decimal", self.offset()));
        }
        if token.kind != TokenKind::Number(NumberKind::Integer) {
            return Err(self.error());
        }
        let value = if negative {
            format!("-{}", token.value)
        } else {
            token.value.to_string()
        };
        value
            .parse()
            .map_err(|_| self.gap("sequence_range", self.offset()))
    }
}
