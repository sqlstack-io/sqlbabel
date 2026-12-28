//! `ParserSystemQuery`: the action determines which targets and options may follow.

use crate::parse::constants::{
    DROP_DATABASE_REPLICA_KEYWORD, DROP_REPLICA_KEYWORD, FILESYSTEM_CACHE_KEYWORD,
    FLUSH_DISTRIBUTED_KEYWORD, INSTRUMENT_REMOVE_KEYWORD, SYNC_DATABASE_REPLICA_KEYWORD,
    SYNC_REPLICA_KEYWORD,
};
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::statements::models::UtilityStatement;

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, is_identifier};
use crate::parse::_helpers::tree::nodes::{call, var};
use crate::scan::models::TokenKind;

impl Parser<'_> {
    /// A multiword keyword, leaving the cursor alone if none of the alternatives fits.
    pub(crate) fn statement_words(&mut self, choices: &[&'static str]) -> Parsing<&'static str> {
        for &choice in choices {
            if choice
                .split_ascii_whitespace()
                .enumerate()
                .all(|(i, part)| self.kw_at(i, part))
            {
                self.at += choice.split_ascii_whitespace().count();
                return Ok(choice);
            }
        }
        Err(self.error())
    }

    pub(crate) fn system_statement(&mut self) -> Parsing<Expression> {
        self.at += 1;
        let prefix = if self.kw_in(0, &["START", "STOP"])
            || self.kw("CLEAR")
            || (self.kw("DROP") && !self.kw_in(1, &["DATABASE", "REPLICA"]))
        {
            self.advance()?.value.to_ascii_uppercase()
        } else {
            String::new()
        };
        let action = match prefix.as_str() {
            "CLEAR" | "DROP" => self.statement_words(&[
                "DNS CACHE",
                "COMPILED EXPRESSION CACHE",
                "FORMAT SCHEMA CACHE",
                "FILESYSTEM CACHE",
                "ICEBERG METADATA CACHE",
                "MARK CACHE",
                "QUERY CACHE",
                "QUERY CONDITION CACHE",
                "TEXT INDEX CACHES",
                "TEXT INDEX HEADER CACHE",
                "TEXT INDEX DICTIONARY CACHE",
                "TEXT INDEX POSTINGS CACHE",
                "UNCOMPRESSED CACHE",
                "CONNECTIONS CACHE",
                "PRIMARY INDEX CACHE",
                "INDEX MARK CACHE",
                "INDEX UNCOMPRESSED CACHE",
                "VECTOR SIMILARITY INDEX CACHE",
                "MMAP CACHE",
                "PAGE CACHE",
                "S3 CLIENT CACHE",
            ])?,
            "START" | "STOP" => self.statement_words(&[
                "DISTRIBUTED SENDS",
                "FETCHES",
                "LISTEN",
                "MERGES",
                "MOVES",
                "PULLING REPLICATION LOG",
                "REPLICATED SENDS",
                "REPLICATION QUEUES",
                "TTL MERGES",
                "VIEW",
                "VIEWS",
                "REPLICATED VIEW",
            ])?,
            _ => self.statement_words(&[
                "CANCEL VIEW",
                "DROP DATABASE REPLICA",
                "DROP REPLICA",
                "FLUSH DISTRIBUTED",
                "FLUSH LOGS",
                "INSTRUMENT ADD",
                "INSTRUMENT REMOVE",
                "KILL",
                "LOAD PRIMARY KEY",
                "REFRESH VIEW",
                "RELOAD ASYNCHRONOUS METRICS",
                "RELOAD CONFIG",
                "RELOAD DICTIONARIES",
                "RELOAD DICTIONARY",
                "RELOAD EMBEDDED DICTIONARIES",
                "RELOAD FUNCTION",
                "RELOAD FUNCTIONS",
                "RELOAD MODEL",
                "RELOAD MODELS",
                "RELOAD USERS",
                "RESTART REPLICA",
                "RESTART REPLICAS",
                "RESTORE DATABASE REPLICA",
                "RESTORE REPLICA",
                "SHUTDOWN",
                "SYNC DATABASE REPLICA",
                "SYNC FILE CACHE",
                "SYNC FILESYSTEM CACHE",
                "SYNC REPLICA",
                "UNFREEZE",
                "UNLOAD PRIMARY KEY",
                "WAIT LOADING PARTS",
                "WAIT VIEW",
            ])?,
        };
        let mut utility = UtilityStatement {
            kind: if prefix.is_empty() {
                format!("SYSTEM {action}")
            } else {
                format!("SYSTEM {prefix} {action}")
            },
            options: Vec::new(),
            operands: Vec::new(),
            into: None,
        };
        self.system_target(action, &mut utility)?;
        Ok(Expression::UtilityStatement(Box::new(utility)))
    }

    fn system_target(&mut self, action: &str, utility: &mut UtilityStatement) -> Parsing<()> {
        let args = &mut utility.operands;
        let options = &mut utility.options;
        match action {
            "VIEW" | "REPLICATED VIEW" | "REFRESH VIEW" | "CANCEL VIEW" | "WAIT VIEW" => {
                args.push(Expression::Table(Box::new(self.table_name()?)));
                return Ok(());
            }
            "VIEWS" => return Ok(()),
            "UNFREEZE" => {
                self.expect_kws(&["WITH", "NAME"])?;
                args.push(self.string_expression()?);
                return Ok(());
            }
            "FORMAT SCHEMA CACHE" => {
                if self.eat_kw("FOR") {
                    options.push(var(self.statement_words(&["PROTOBUF", "FILES"])?));
                }
                return Ok(());
            }
            "QUERY CACHE" if self.eat_kw("TAG") => {
                options.push(call("TAG", vec![self.string_expression()?]))
            }
            "FILESYSTEM CACHE" | "SYNC FILESYSTEM CACHE" if self.string_next() => {
                args.push(self.string_expression()?);
                if action == FILESYSTEM_CACHE_KEYWORD && self.eat_kw("KEY") {
                    options.push(call("KEY", vec![Expression::Identifier(self.ident()?)]));
                    if self.eat_kw("OFFSET") {
                        options.push(call("OFFSET", vec![self.literal_value()?]));
                    }
                }
            }
            "INSTRUMENT ADD" | "INSTRUMENT REMOVE" => {
                args.extend(self.instrument(action)?);
                return Ok(());
            }
            _ => {}
        }
        let cluster = self.on_cluster()?;
        let trailing = cluster.is_none()
            && matches!(
                action,
                "RELOAD DICTIONARY"
                    | "RELOAD FUNCTION"
                    | "RELOAD MODEL"
                    | "FLUSH DISTRIBUTED"
                    | "RESTORE REPLICA"
                    | "DISTRIBUTED SENDS"
                    | "LOAD PRIMARY KEY"
                    | "UNLOAD PRIMARY KEY"
            );
        if let Some(cluster) = cluster {
            options.push(Expression::OnCluster(Box::new(cluster)));
        }
        match action {
            "DROP REPLICA" | "DROP DATABASE REPLICA" => {
                args.push(self.string_expression()?);
                if self.eat_kws(&["FROM", "SHARD"]) {
                    options.push(call("FROM SHARD", vec![self.string_expression()?]));
                }
                if self.eat_kw("FROM") {
                    let kind = self.statement_words(&["DATABASE", "TABLE", "ZKPATH"])?;
                    let source = match kind {
                        "DATABASE" => Expression::Identifier(self.ident()?),
                        "TABLE" if action == DROP_REPLICA_KEYWORD => {
                            Expression::Table(Box::new(self.table_name()?))
                        }
                        "ZKPATH" => self.string_expression()?,
                        _ => return Err(self.error()),
                    };
                    options.push(call(&format!("FROM {kind}"), vec![source]));
                    if action == DROP_DATABASE_REPLICA_KEYWORD && self.eat_kws(&["WITH", "TABLES"])
                    {
                        options.push(var("WITH TABLES"));
                    }
                }
            }
            "SYNC DATABASE REPLICA" | "RESTORE DATABASE REPLICA" => {
                args.push(Expression::Identifier(self.ident()?));
                if action == SYNC_DATABASE_REPLICA_KEYWORD && self.eat_kw("STRICT") {
                    options.push(var("STRICT"));
                }
            }
            "RELOAD MODEL" | "RELOAD FUNCTION" => args.push(if self.string_next() {
                self.string_expression()?
            } else {
                Expression::Identifier(self.ident()?)
            }),
            "RELOAD DICTIONARY" if self.string_next() => args.push(self.string_expression()?),
            "RELOAD DICTIONARY" | "RESTART REPLICA" | "RESTORE REPLICA" | "FLUSH DISTRIBUTED"
            | "WAIT LOADING PARTS" | "SYNC REPLICA" => {
                args.push(Expression::Table(Box::new(self.table_name()?)));
                if action == SYNC_REPLICA_KEYWORD {
                    if self.eat_kws(&["IF", "EXISTS"]) {
                        options.push(var("IF EXISTS"));
                    }
                    if self.eat_kw("LIGHTWEIGHT") {
                        options.push(var("LIGHTWEIGHT"));
                        if self.eat_kw("FROM") {
                            options.push(call("FROM", self.comma_list(Self::string_expression)?));
                        }
                    } else if self.kw_in(0, &["STRICT", "PULL"]) {
                        options.push(var(self.statement_words(&["STRICT", "PULL"])?));
                    }
                }
            }
            "FLUSH LOGS" if !self.at_end() => {
                *args = self.comma_list(|p| Ok(Expression::Table(Box::new(p.table_name()?))))?;
            }
            "MERGES" if self.eat_kws(&["ON", "VOLUME"]) => {
                let policy = self.ident()?;
                self.expect_kind(TokenKind::Dot)?;
                options.push(call(
                    "ON VOLUME",
                    vec![
                        Expression::Identifier(policy),
                        Expression::Identifier(self.ident()?),
                    ],
                ));
            }
            "MERGES"
            | "FETCHES"
            | "MOVES"
            | "TTL MERGES"
            | "REPLICATION QUEUES"
            | "PULLING REPLICATION LOG"
            | "REPLICATED SENDS"
            | "DISTRIBUTED SENDS"
            | "LOAD PRIMARY KEY"
            | "UNLOAD PRIMARY KEY"
                if self.is_at(0, is_identifier) =>
            {
                args.push(Expression::Table(Box::new(self.table_name()?)));
            }
            "LISTEN" => {
                let protocol = self.protocol()?;
                if self.eat_kw("EXCEPT") {
                    if !matches!(&protocol, Expression::Var(v) if v.this.starts_with("QUERIES ")) {
                        return Err(self.error());
                    }
                    options.push(call("EXCEPT", self.comma_list(Self::protocol)?));
                }
                args.push(protocol);
            }
            _ => {}
        }
        if trailing && let Some(cluster) = self.on_cluster()? {
            options.push(Expression::OnCluster(Box::new(cluster)));
        }
        if action == FLUSH_DISTRIBUTED_KEYWORD && self.eat_kw("SETTINGS") {
            options.push(call("SETTINGS", self.settings_list()?));
        }
        Ok(())
    }

    fn protocol(&mut self) -> Parsing<Expression> {
        if self.eat_kw("CUSTOM") {
            return Ok(call("CUSTOM", vec![self.string_expression()?]));
        }
        Ok(var(self.statement_words(&[
            "QUERIES ALL",
            "QUERIES DEFAULT",
            "QUERIES CUSTOM",
            "TCP WITH PROXY",
            "TCP SECURE",
            "TCP",
            "HTTP",
            "HTTPS",
            "MYSQL",
            "GRPC",
            "POSTGRESQL",
            "PROMETHEUS",
        ])?))
    }

    fn instrument(&mut self, action: &str) -> Parsing<Vec<Expression>> {
        let mut args: Vec<Expression> = Vec::new();
        if action == INSTRUMENT_REMOVE_KEYWORD {
            args.push(if self.eat_kw("ALL") {
                var("ALL")
            } else if self.subquery_at(0) {
                self.operand()?
            } else if self.is(TokenKind::Number) || self.string_next() {
                self.literal_value()?
            } else {
                return Err(self.error());
            });
        } else {
            args.push(self.string_expression()?);
            let handler = self.ident()?;
            let profile = handler.name.eq_ignore_ascii_case("profile");
            args.push(Expression::Identifier(handler));
            if !profile {
                args.push(var(self.statement_words(&["ENTRY", "EXIT"])?));
                args.push(self.literal_value()?);
                while !self.at_end() {
                    args.push(self.literal_value()?);
                }
            }
        }
        Ok(args)
    }
}
