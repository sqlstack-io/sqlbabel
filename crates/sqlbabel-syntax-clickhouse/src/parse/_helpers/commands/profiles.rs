//! Role and settings profile definitions and their ordered setting changes.

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{call, var};
use crate::scan::models::TokenKind;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::statements::models::UtilityStatement;

impl Parser<'_> {
    pub(crate) fn access_definition(&mut self, verb: &str) -> Parsing<Expression> {
        self.at += 1;
        let entity = self.statement_words(&["ROLE", "SETTINGS PROFILE", "PROFILE"])?;
        let profile = entity != "ROLE";
        let alter = verb == "ALTER";
        let mut options = Vec::new();
        if alter && self.eat_kws(&["IF", "EXISTS"]) {
            options.push(var("IF EXISTS"));
        } else if !alter && self.eat_kws(&["IF", "NOT", "EXISTS"]) {
            options.push(var("IF NOT EXISTS"));
        } else if !alter && self.eat_kws(&["OR", "REPLACE"]) {
            options.push(var("OR REPLACE"));
        }
        let operands = self.comma_list(Self::access_name)?;
        let mut storage = false;
        let mut cluster = false;
        let mut renamed = false;
        loop {
            if !cluster && let Some(c) = self.on_cluster()? {
                options.push(Expression::OnCluster(Box::new(c)));
                cluster = true;
            } else if !storage && self.eat_kw("IN") {
                options.push(call("IN", vec![Expression::Identifier(self.ident()?)]));
                storage = true;
            } else if alter && !renamed && operands.len() == 1 && self.eat_kws(&["RENAME", "TO"]) {
                options.push(call("RENAME TO", vec![self.access_name()?]));
                renamed = true;
            } else if profile && self.eat_kw("TO") {
                options.push(call("TO", self.role_set(true, true)?));
                if !cluster && let Some(c) = self.on_cluster()? {
                    options.push(Expression::OnCluster(Box::new(c)));
                }
                break;
            } else if self.kw_in(0, &["SETTING", "SETTINGS", "PROFILE", "PROFILES"])
                || profile && self.kw("INHERIT")
                || alter && self.kw_in(0, &["ADD", "MODIFY", "DROP"])
            {
                self.profile_changes(alter, profile, &mut options)?;
            } else {
                break;
            }
        }
        Ok(Expression::UtilityStatement(Box::new(UtilityStatement {
            kind: format!("{verb} {entity}"),
            operands,
            options,
            into: None,
        })))
    }

    fn profile_changes(
        &mut self,
        alter: bool,
        profile: bool,
        options: &mut Vec<Expression>,
    ) -> Parsing<()> {
        // Commas carry the action and target forward. A new action resets the target.
        const ACTIONS: &[&str] = &["DROP", "MODIFY", "ADD"];
        const MODES: &[&str] = &["CONST", "READONLY", "WRITABLE", "CHANGEABLE_IN_READONLY"];
        let explicit = alter && self.kw_in(0, ACTIONS);
        let mut action = "";
        let mut group = "";
        let mut dropped = Vec::new();
        loop {
            if explicit && self.kw_in(0, ACTIONS) {
                if self.kw("DROP") && matches!(action, "ADD" | "MODIFY") {
                    return Err(self.error());
                }
                action = self.statement_words(ACTIONS)?;
                group = "";
            }
            if action == "DROP" && self.eat_kw("ALL") {
                let target = self.statement_words(&["PROFILES", "SETTINGS"])?;
                if dropped.contains(&target) {
                    return Err(self.error());
                }
                dropped.push(target);
                options.push(var(&format!("DROP ALL {target}")));
                group = "";
                if self.eat(TokenKind::Comma) {
                    continue;
                }
                break;
            }
            let setting_keyword = self.kw_in(0, &["SETTING", "SETTINGS"]);
            if setting_keyword {
                group = self.statement_words(&["SETTING", "SETTINGS"])?;
            }
            if !explicit && profile && self.eat_kw("INHERIT") {
                group = if self.eat_kw("PROFILES") {
                    "INHERIT PROFILES"
                } else if self.eat_kw("PROFILE") {
                    "INHERIT PROFILE"
                } else {
                    "INHERIT"
                };
            } else if !(explicit && setting_keyword) && self.kw_in(0, &["PROFILE", "PROFILES"]) {
                group = self.statement_words(&["PROFILE", "PROFILES"])?;
            }
            if group.is_empty() {
                return Err(self.error());
            }
            let value = if !explicit && self.eat_kw("NONE") {
                var("NONE")
            } else if !matches!(group, "SETTING" | "SETTINGS") {
                if action == "MODIFY" {
                    return Err(self.error());
                }
                self.access_name()?
            } else {
                let mut parts = vec![call(
                    "NAME",
                    self.compound_identifier()?
                        .into_iter()
                        .map(Expression::Identifier)
                        .collect(),
                )];
                if action != "DROP" {
                    loop {
                        if self.eat(TokenKind::Equals) {
                            parts.push(call("=", vec![self.literal_value()?]));
                        } else if self.kw_in(0, &["MIN", "MAX"]) {
                            let bound = self.statement_words(&["MIN", "MAX"])?;
                            self.eat(TokenKind::Equals);
                            parts.push(call(bound, vec![self.literal_value()?]));
                        } else if self.kw_in(0, MODES) {
                            parts.push(var(self.statement_words(MODES)?));
                        } else {
                            break;
                        }
                    }
                    if parts.len() == 1 {
                        return Err(self.error());
                    }
                }
                call("SETTING", parts)
            };
            options.push(call(format!("{action} {group}").trim(), vec![value]));
            if !self.eat(TokenKind::Comma) {
                break;
            }
        }
        Ok(())
    }
}
