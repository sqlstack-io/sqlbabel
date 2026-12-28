//! SHOW metadata, access entities and grants, including their output clauses.

use crate::parse::constants::FUNCTIONS_KEYWORD;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::statements::models::UtilityStatement;

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{call, var};

impl Parser<'_> {
    pub(crate) fn show_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("SHOW")?;
        let mut options: Vec<Expression> = Vec::new();
        let mut operands: Vec<Expression> = Vec::new();
        let extended = self.eat_kw("EXTENDED");
        let full = self.eat_kw("FULL");
        if extended {
            options.push(var("EXTENDED"));
        }
        if full {
            options.push(var("FULL"));
        }
        let kind = self.statement_words(&[
            "CREATE TEMPORARY TABLE",
            "CREATE TABLE",
            "CREATE DATABASE",
            "CREATE VIEW",
            "CREATE DICTIONARY",
            "CREATE MASKING POLICY",
            "CREATE ROW POLICY",
            "CREATE POLICY",
            "CREATE SETTINGS PROFILE",
            "CREATE PROFILE",
            "CREATE USER",
            "CREATE ROLE",
            "CREATE QUOTA",
            "CREATE",
            "TABLE",
            "TEMPORARY TABLE",
            "VIEW",
            "DICTIONARY",
            "DATABASE",
            "SETTINGS PROFILES",
            "CHANGED SETTINGS",
            "SETTINGS",
            "SETTING",
            "ACCESS",
            "PRIVILEGES",
            "CLUSTER",
            "CLUSTERS",
            "DATABASES",
            "DICTIONARIES",
            "ENGINES",
            "FUNCTIONS",
            "MERGES",
            "FILESYSTEM CACHES",
            "PROCESSLIST",
            "TEMPORARY TABLES",
            "TABLES",
            "COLUMNS",
            "FIELDS",
            "INDEX",
            "INDEXES",
            "INDICES",
            "KEYS",
            "GRANTS",
            "ROW POLICIES",
            "MASKING POLICIES",
            "POLICIES",
            "PROFILES",
            "CURRENT ROLES",
            "ENABLED ROLES",
            "CURRENT QUOTA",
            "ROLES",
            "QUOTA",
            "QUOTAS",
            "USERS",
        ])?;
        let columns = matches!(kind, "COLUMNS" | "FIELDS");
        let indexes = matches!(kind, "INDEX" | "INDEXES" | "INDICES" | "KEYS");
        let tables = matches!(kind, "TEMPORARY TABLES" | "TABLES" | "DICTIONARIES");
        let lists = matches!(kind, "CLUSTERS" | "DATABASES" | "MERGES");
        let settings = matches!(kind, "SETTINGS" | "CHANGED SETTINGS");
        if (extended && !columns && !indexes)
            || (full
                && !(columns
                    || tables
                    || lists
                    || settings
                    || matches!(kind, "CLUSTER" | "FILESYSTEM CACHES")))
        {
            return Err(self.error());
        }
        if columns || indexes {
            let from = self.statement_words(&["FROM", "IN"])?;
            let table = self.table_name()?;
            let qualified = table.schema.is_some();
            operands.push(call(from, vec![Expression::Table(Box::new(table))]));
            if !qualified {
                operands.extend(self.show_database()?);
            }
        } else if tables {
            operands.extend(self.show_database()?);
        } else {
            match kind {
                "CLUSTER" => operands.push(self.access_name()?),
                "SETTING" | "CREATE DATABASE" | "DATABASE" => {
                    operands.push(Expression::Identifier(self.ident()?))
                }
                "TABLE"
                | "TEMPORARY TABLE"
                | "DICTIONARY"
                | "VIEW"
                | "CREATE"
                | "CREATE TABLE"
                | "CREATE TEMPORARY TABLE"
                | "CREATE DICTIONARY"
                | "CREATE VIEW" => operands.push(Expression::Table(Box::new(self.table_name()?))),
                "GRANTS" => {
                    if self.eat_kw("FOR") {
                        operands.push(call("FOR", self.role_set(true, true)?));
                    }
                    let first = self.eat_kw("FINAL");
                    if first {
                        options.push(var("FINAL"));
                    }
                    if self.eat_kws(&["WITH", "IMPLICIT"]) {
                        options.push(var("WITH IMPLICIT"));
                    }
                    if !first && self.eat_kw("FINAL") {
                        options.push(var("FINAL"));
                    }
                }
                "CREATE USER" | "CREATE QUOTA" if self.at_end() => {}
                "CREATE USER" if self.eat_kw("CURRENT_USER") => operands.push(var("CURRENT_USER")),
                "CREATE USER"
                | "CREATE ROLE"
                | "CREATE QUOTA"
                | "CREATE PROFILE"
                | "CREATE SETTINGS PROFILE" => operands = self.comma_list(Self::access_name)?,
                "CREATE ROW POLICY"
                | "CREATE MASKING POLICY"
                | "CREATE POLICY"
                | "ROW POLICIES"
                | "MASKING POLICIES"
                | "POLICIES" => {
                    if kind.starts_with("CREATE ") {
                        operands.push(self.access_name()?);
                    }
                    if self.eat_kw("ON") {
                        let targets =
                            self.comma_list(|p| Ok(Expression::Table(Box::new(p.table_name()?))))?;
                        options.push(call("ON", targets));
                    }
                }
                _ => {}
            }
        }
        if lists || tables || columns || settings || kind == FUNCTIONS_KEYWORD {
            let not = !settings && kind != FUNCTIONS_KEYWORD && self.eat_kw("NOT");
            if not {
                options.push(var("NOT"));
            }
            if not || settings || self.kw_in(0, &["LIKE", "ILIKE"]) {
                let op = self.statement_words(&["LIKE", "ILIKE"])?;
                options.push(call(op, vec![self.string_expression()?]));
            } else if (tables || columns) && self.eat_kw("WHERE") {
                options.push(call("WHERE", vec![self.expression()?]));
            }
            if (lists || tables || columns) && self.eat_kw("LIMIT") {
                options.push(call("LIMIT", vec![self.expression()?]));
            }
        } else if indexes && self.eat_kw("WHERE") {
            options.push(call("WHERE", vec![self.expression()?]));
        }
        self.utility_with_output(&format!("SHOW {kind}"), operands, options)
    }

    pub(crate) fn utility_with_output(
        &mut self,
        kind: &str,
        operands: Vec<Expression>,
        mut options: Vec<Expression>,
    ) -> Parsing<Expression> {
        if self.eat_kws(&["INTO", "OUTFILE"]) {
            let target = self.outfile_target()?;
            let mut args = vec![target.this];
            args.extend(target.expressions);
            options.push(call("INTO OUTFILE", args));
        }
        let settings_first = self.eat_kw("SETTINGS");
        if settings_first {
            options.push(call("SETTINGS", self.settings_list()?));
        }
        if self.eat_kw("FORMAT") {
            options.push(call("FORMAT", vec![self.format_name()?]));
        }
        if !settings_first && self.eat_kw("SETTINGS") {
            options.push(call("SETTINGS", self.settings_list()?));
        }
        Ok(Expression::UtilityStatement(Box::new(UtilityStatement {
            kind: kind.to_owned(),
            options,
            operands,
            into: None,
        })))
    }

    pub(crate) fn access_name(&mut self) -> Parsing<Expression> {
        if self.string_next() {
            self.string_expression()
        } else {
            Ok(Expression::Identifier(self.ident()?))
        }
    }

    fn show_database(&mut self) -> Parsing<Vec<Expression>> {
        let mut operands: Vec<Expression> = Vec::new();
        if self.kw_in(0, &["FROM", "IN"]) {
            let from = self.statement_words(&["FROM", "IN"])?;
            operands.push(call(from, vec![Expression::Identifier(self.ident()?)]));
        }
        Ok(operands)
    }
}
