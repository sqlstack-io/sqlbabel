//! Privilege lists, role grants and access entity operations.

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{call, star, var};
use crate::parse::constants::ACCESS_TYPES;
use crate::parse::constants::{EXECUTE_KEYWORD, MAX_TABLE_NAME_PARTS, REVOKE_KEYWORD};
use crate::scan::models::TokenKind;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::statements::models::UtilityStatement;

impl Parser<'_> {
    pub(crate) fn check_grant(&mut self) -> Parsing<Expression> {
        self.expect_kws(&["CHECK", "GRANT"])?;
        let rights = self.comma_list(Self::access_rights)?;
        self.utility_with_output("CHECK GRANT", rights, Vec::new())
    }

    fn access_rights(&mut self) -> Parsing<Expression> {
        let mut source = false;
        let mut has_columns = false;
        let mut rights = self.comma_list(|p| {
            let action = p.statement_words(ACCESS_TYPES)?;
            source |= matches!(action, "READ" | "WRITE" | "SOURCE READ" | "SOURCE WRITE");
            if !p.eat(TokenKind::OpeningRoundBracket) {
                return Ok(var(action));
            }
            has_columns = true;
            let columns = p.comma_list(|p| Ok(Expression::Identifier(p.ident()?)))?;
            p.expect_kind(TokenKind::ClosingRoundBracket)?;
            Ok(call(action, columns))
        })?;
        rights.push(if source {
            self.source_target()?
        } else {
            self.access_target(!has_columns)?
        });
        Ok(call("PRIVILEGES", rights))
    }

    fn source_target(&mut self) -> Parsing<Expression> {
        self.expect_kw("ON")?;
        if self.eat(TokenKind::Asterisk) {
            return Ok(call(
                "ON",
                vec![Expression::Star(Box::new(star(None, None)))],
            ));
        }
        let name = self.statement_words(&[
            "FILE",
            "URL",
            "REMOTE",
            "DISTRIBUTED",
            "MONGO",
            "MONGODB",
            "REDIS",
            "MYSQL",
            "POSTGRES",
            "POSTGRESQL",
            "SQLITE",
            "ODBC",
            "JDBC",
            "HDFS",
            "S3",
            "HIVE",
            "AZURE",
            "AZUREBLOBSTORAGE",
            "KAFKA",
            "NATS",
            "RABBITMQ",
            "YTSAURUS",
            "ARROW_FLIGHT",
            "ARROWFLIGHT",
        ])?;
        let mut target = vec![var(name)];
        if self.eat(TokenKind::OpeningRoundBracket) {
            target.push(self.string_expression()?);
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
        }
        Ok(call("ON", target))
    }

    fn access_target(&mut self, allow_wildcards: bool) -> Parsing<Expression> {
        self.expect_kw("ON")?;
        let mut target: Vec<Expression> = Vec::new();
        let mut global = false;
        loop {
            if allow_wildcards && self.eat(TokenKind::Asterisk) {
                target.push(Expression::Star(Box::new(star(None, None))));
                global = true;
            } else if global {
                return Err(self.error());
            } else {
                let name = Expression::Identifier(self.ident()?);
                target.push(if allow_wildcards && self.eat(TokenKind::Asterisk) {
                    call("PREFIX", vec![name])
                } else {
                    name
                });
            }
            if target.len() == MAX_TABLE_NAME_PARTS || !self.eat(TokenKind::Dot) {
                break;
            }
        }
        Ok(call("ON", target))
    }

    pub(crate) fn grant_statement(&mut self, word: &str) -> Parsing<Expression> {
        self.at += 1;
        let revoke = word == REVOKE_KEYWORD;
        let mut options: Vec<Expression> = Vec::new();
        let mut cluster = self.on_cluster()?;
        let grant = revoke && self.eat_kws(&["GRANT", "OPTION", "FOR"]);
        let admin = revoke && self.eat_kws(&["ADMIN", "OPTION", "FOR"]);
        let (operands, roles) = if !revoke && self.eat_kws(&["CURRENT", "GRANTS"]) {
            let rights = if self.eat(TokenKind::OpeningRoundBracket) {
                let rights = self.comma_list(Self::access_rights)?;
                self.expect_kind(TokenKind::ClosingRoundBracket)?;
                rights
            } else {
                vec![self.access_target(true)?]
            };
            (vec![call("CURRENT GRANTS", rights)], false)
        } else if let Some(rights) = self.optional(|p| p.comma_list(Self::access_rights)) {
            (rights, false)
        } else {
            (self.role_set(false, revoke)?, true)
        };
        if grant && roles || admin && !roles {
            return Err(self.error());
        }
        if grant {
            options.push(var("GRANT OPTION FOR"));
        }
        if admin {
            options.push(var("ADMIN OPTION FOR"));
        }
        if cluster.is_none() {
            cluster = self.on_cluster()?;
        }
        let to = if revoke { "FROM" } else { "TO" };
        self.expect_kw(to)?;
        options.push(call(to, self.role_set(true, revoke)?));
        if cluster.is_none() {
            cluster = self.on_cluster()?;
        }
        if !revoke {
            if roles && self.eat_kws(&["WITH", "ADMIN", "OPTION"]) {
                options.push(var("WITH ADMIN OPTION"));
            }
            if !roles && self.eat_kws(&["WITH", "GRANT", "OPTION"]) {
                options.push(var("WITH GRANT OPTION"));
            }
            if self.eat_kws(&["WITH", "REPLACE", "OPTION"]) {
                options.push(var("WITH REPLACE OPTION"));
            }
            if cluster.is_none() {
                cluster = self.on_cluster()?;
            }
        }
        if let Some(c) = cluster {
            options.push(Expression::OnCluster(Box::new(c)));
        }
        Ok(Expression::UtilityStatement(Box::new(UtilityStatement {
            kind: word.to_owned(),
            options,
            operands,
            into: None,
        })))
    }

    pub(crate) fn access_statement(&mut self, word: &str) -> Parsing<Expression> {
        self.at += 1;
        let mut options: Vec<Expression> = Vec::new();
        let (kind, operands) = if word == EXECUTE_KEYWORD {
            self.expect_kw("AS")?;
            let mut args = vec![self.access_name()?];
            if !self.at_end() {
                args.push(self.query_with_output()?);
            }
            ("EXECUTE AS".to_owned(), args)
        } else {
            let entity = self.statement_words(&[
                "USER",
                "ROLE",
                "ROW POLICY",
                "POLICY",
                "MASKING POLICY",
                "QUOTA",
                "SETTINGS PROFILE",
                "PROFILE",
            ])?;
            let names = self.comma_list(Self::access_name)?;
            if matches!(entity, "ROW POLICY" | "POLICY") {
                if self.kind_at(1, TokenKind::Asterisk) && self.kind_at(2, TokenKind::Dot) {
                    return Err(self.error());
                }
                options.push(self.access_target(true)?);
            }
            self.expect_kw("TO")?;
            options.push(call("TO", vec![self.access_name()?]));
            if let Some(c) = self.on_cluster()? {
                options.push(Expression::OnCluster(Box::new(c)));
            }
            (format!("MOVE {entity}"), names)
        };
        Ok(Expression::UtilityStatement(Box::new(UtilityStatement {
            kind,
            options,
            operands,
            into: None,
        })))
    }
}
