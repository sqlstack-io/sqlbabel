//! Object names, paired names, and the modifiers of object lifecycle statements.

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_identifier};
use crate::parse::_helpers::tree::nodes::{call, var};
use crate::parse::constants::{
    ATTACH_KEYWORD, DATABASE_KEYWORD, DETACH_KEYWORD, DROP_KEYWORD, EXCHANGE_KEYWORD,
    MASKING_POLICY_KEYWORD, TABLE_KEYWORD, UNDROP_KEYWORD,
};
use crate::scan::models::TokenKind;
use sqlbabel_syntax::Expression;

impl Parser<'_> {
    fn object_name(&mut self, database: bool) -> Parsing<Expression> {
        if database {
            Ok(Expression::Identifier(self.ident()?))
        } else {
            Ok(Expression::Table(Box::new(self.table_name()?)))
        }
    }

    pub(crate) fn rename_objects(&mut self, word: &str) -> Parsing<Expression> {
        self.at += 1;
        let exchange = word == EXCHANGE_KEYWORD;
        let object = if exchange {
            self.statement_words(&["TABLES", "DICTIONARIES"])?
        } else if self.kw_in(0, &["TABLE", "DATABASE", "DICTIONARY"]) {
            self.statement_words(&["TABLE", "DATABASE", "DICTIONARY"])?
        } else {
            ""
        };
        let database = object == DATABASE_KEYWORD;
        let join = if exchange { "AND" } else { "TO" };
        let mut pairs: Vec<Expression> = Vec::new();
        loop {
            let exists = !exchange && self.eat_kws(&["IF", "EXISTS"]);
            let mut from = self.object_name(database)?;
            if exists {
                from = call("IF EXISTS", vec![from]);
            }
            self.expect_kw(join)?;
            pairs.push(call(join, vec![from, self.object_name(database)?]));
            if database || !self.eat(TokenKind::Comma) {
                break;
            }
        }
        let mut options: Vec<Expression> = Vec::new();
        if let Some(c) = self.on_cluster()? {
            options.push(Expression::OnCluster(Box::new(c)));
        }
        self.utility_with_output(format!("{word} {object}").trim_end(), pairs, options)
    }

    pub(crate) fn object_statement(&mut self, word: &str) -> Parsing<Expression> {
        self.at += 1;
        let mut options: Vec<Expression> = Vec::new();
        let object = match word {
            "UNDROP" => self.statement_words(&["TABLE"])?,
            "ATTACH" => self.statement_words(&["TABLE", "DICTIONARY", "DATABASE"])?,
            "TRUNCATE" if self.kw_in(0, &["TABLES", "ALL"]) => {
                self.statement_words(&["ALL TABLES FROM", "TABLES FROM"])?
            }
            "DROP"
                if self.kw_in(
                    0,
                    &[
                        "FUNCTION", "NAMED", "USER", "ROLE", "POLICY", "ROW", "MASKING",
                        "SETTINGS", "PROFILE", "QUOTA",
                    ],
                ) =>
            {
                self.statement_words(&[
                    "FUNCTION",
                    "NAMED COLLECTION",
                    "USER",
                    "ROLE",
                    "POLICY",
                    "ROW POLICY",
                    "MASKING POLICY",
                    "SETTINGS PROFILE",
                    "PROFILE",
                    "QUOTA",
                ])?
            }
            _ => {
                if self.eat_kw("TEMPORARY") {
                    options.push(var("TEMPORARY"));
                }
                self.statement_words(&["TABLE", "DATABASE", "DICTIONARY", "VIEW"])?
            }
        };
        let kind = format!("{word} {object}");
        let attach = word == ATTACH_KEYWORD;
        let tables = object.ends_with("TABLES FROM");
        let data = matches!(object, "DATABASE" | "TABLE" | "DICTIONARY" | "VIEW");
        if attach && self.eat_kws(&["IF", "NOT", "EXISTS"]) {
            options.push(var("IF NOT EXISTS"));
        }
        if !attach && word != UNDROP_KEYWORD && self.eat_kws(&["IF", "EXISTS"]) {
            options.push(var("IF EXISTS"));
        }
        if data && matches!(word, "DROP" | "DETACH" | "TRUNCATE") && self.eat_kws(&["IF", "EMPTY"])
        {
            options.push(var("IF EMPTY"));
        }
        let operands = if tables
            || object == DATABASE_KEYWORD
            || matches!(object, "FUNCTION" | "NAMED COLLECTION")
        {
            vec![self.object_name(true)?]
        } else if matches!(object, "ROW POLICY" | "POLICY") {
            self.policy_names(false)?.0
        } else if !data {
            let names = self.comma_list(Self::access_name)?;
            if object == MASKING_POLICY_KEYWORD {
                self.expect_kw("ON")?;
                options.push(call("ON", self.comma_list(|p| p.object_name(false))?));
            }
            names
        } else if word == DROP_KEYWORD {
            self.comma_list(|p| p.object_name(false))?
        } else {
            vec![self.object_name(false)?]
        };
        if tables {
            if self.eat_kw("NOT") {
                options.push(var("NOT"));
            }
            if self.kw_in(0, &["LIKE", "ILIKE"]) {
                let op = self.statement_words(&["LIKE", "ILIKE"])?;
                options.push(call(op, vec![self.string_expression()?]));
            }
        }
        if (attach || word == UNDROP_KEYWORD) && self.eat_kw("UUID") {
            options.push(call("UUID", vec![self.string_expression()?]));
        }
        if !data
            && !tables
            && !matches!(object, "FUNCTION" | "NAMED COLLECTION")
            && self.eat_kw("FROM")
        {
            options.push(call("FROM", vec![self.access_name()?]));
        }
        if let Some(cluster) = self.on_cluster()? {
            options.push(Expression::OnCluster(Box::new(cluster)));
        }
        if attach {
            if object == DATABASE_KEYWORD && self.eat_kw("ENGINE") {
                self.expect_kind(TokenKind::Equals)?;
                options.push(call("ENGINE", vec![self.engine()?]));
            }
            if object == TABLE_KEYWORD {
                if self.eat_kw("FROM") {
                    options.push(call("FROM", vec![self.string_expression()?]));
                }
                if self.eat(TokenKind::OpeningRoundBracket) {
                    let columns = self
                        .comma_list(|p| Ok(Expression::ColumnDef(Box::new(p.table_column()?))))?;
                    self.expect_kind(TokenKind::ClosingRoundBracket)?;
                    options.push(call("COLUMNS", columns));
                    options = self.storage(options)?;
                }
                if self.eat_kw("AS") {
                    options.push(var(self.statement_words(&["NOT REPLICATED", "REPLICATED"])?));
                }
            }
        } else if word == DETACH_KEYWORD && self.eat_kw("PERMANENTLY") {
            options.push(var("PERMANENTLY"));
        }
        if (data || tables)
            && matches!(word, "DROP" | "DETACH" | "TRUNCATE")
            && self.kw_in(0, &["SYNC", "NO"])
        {
            options.push(var(self.statement_words(&["SYNC", "NO DELAY"])?));
        }
        self.utility_with_output(&kind, operands, options)
    }

    fn policy_table(&mut self) -> Parsing<Expression> {
        if self.eat(TokenKind::Asterisk) {
            return Ok(var("*"));
        }
        if self.kind_at(1, TokenKind::Dot) && self.kind_at(2, TokenKind::Asterisk) {
            let db = self.ident()?;
            self.at += 2;
            return Ok(call("DATABASE WILDCARD", vec![Expression::Identifier(db)]));
        }
        let table = self.object_name(false)?;
        Ok(if self.eat(TokenKind::Asterisk) {
            call("PREFIX", vec![table])
        } else {
            table
        })
    }

    pub(crate) fn policy_names(
        &mut self,
        definition: bool,
    ) -> Parsing<(Vec<Expression>, bool, Option<Expression>)> {
        let mut groups: Vec<Expression> = Vec::new();
        let mut cluster = None;
        loop {
            let names = if groups.is_empty() {
                self.comma_list(Self::access_name)?
            } else {
                vec![self.access_name()?]
            };
            if definition && self.kw_at(3, "ON") {
                cluster = self
                    .on_cluster()?
                    .map(|c| Expression::OnCluster(Box::new(c)));
            }
            self.expect_kw("ON")?;
            let mut tables = vec![self.policy_table()?];
            while groups.is_empty() && names.len() == 1 && self.is(TokenKind::Comma) {
                let cluster_clause = self.kw_at(3, "CLUSTER")
                    && (self.is_at(4, is_identifier) || self.kind_at(4, TokenKind::StringLiteral));
                if self.kw_at(2, "ON") && !cluster_clause {
                    break;
                }
                self.at += 1;
                tables.push(self.policy_table()?);
            }
            let singleton = names.len() == 1 && tables.len() == 1;
            groups.push(call(
                "ON",
                vec![call("POLICIES", names), call("TABLES", tables)],
            ));
            if cluster.is_some() || !singleton || !self.eat(TokenKind::Comma) {
                let single = singleton && groups.len() == 1;
                return Ok((groups, single, cluster));
            }
        }
    }
}
