//! Role, quota and settings profile definitions.

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{binary, call, string, var};
use crate::parse::_helpers::values::primary::interval_unit;
use crate::parse::constants::{
    ALTER_KEYWORD, DROP_KEYWORD, MODIFY_KEYWORD, QUOTA_KEYWORD, ROLE_KEYWORD, USER_KEYWORD,
};
use crate::scan::models::TokenKind;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::statements::models::UtilityStatement;

impl Parser<'_> {
    pub(crate) fn access_definition(&mut self, verb: &str) -> Parsing<Expression> {
        self.at += 1;
        let entity = self.statement_words(&[
            USER_KEYWORD,
            "ROLE",
            "SETTINGS PROFILE",
            "PROFILE",
            "QUOTA",
            "ROW POLICY",
            "POLICY",
            "MASKING POLICY",
        ])?;
        let profile = matches!(entity, "SETTINGS PROFILE" | "PROFILE");
        let alter = verb == ALTER_KEYWORD;
        let mut options: Vec<Expression> = Vec::new();
        if alter && self.eat_kws(&["IF", "EXISTS"]) {
            options.push(var("IF EXISTS"));
        } else if !alter && self.eat_kws(&["IF", "NOT", "EXISTS"]) {
            options.push(var("IF NOT EXISTS"));
        } else if !alter && self.eat_kws(&["OR", "REPLACE"]) {
            options.push(var("OR REPLACE"));
        }
        if entity == USER_KEYWORD {
            return self.user_definition(verb, options);
        }
        if matches!(entity, "MASKING POLICY") {
            return self.masking_policy(verb, options);
        }
        let policy = matches!(entity, "ROW POLICY" | "POLICY");
        let (operands, single) = if policy {
            let (targets, single, cluster) = self.policy_names(true)?;
            options.extend(cluster);
            (targets, single)
        } else {
            let names = self.comma_list(Self::access_name)?;
            let single = names.len() == 1;
            (names, single)
        };
        let mut storage = false;
        let mut cluster = matches!(options.last(), Some(Expression::OnCluster(_)));
        let mut restricted = false;
        let mut renamed = false;
        let mut keyed = false;
        loop {
            if !cluster && let Some(c) = self.on_cluster()? {
                options.push(Expression::OnCluster(Box::new(c)));
                cluster = true;
            } else if !storage && self.eat_kw("IN") {
                options.push(call("IN", vec![Expression::Identifier(self.ident()?)]));
                storage = true;
            } else if alter && !renamed && single && self.eat_kws(&["RENAME", "TO"]) {
                options.push(call("RENAME TO", vec![self.access_name()?]));
                renamed = true;
            } else if entity != ROLE_KEYWORD && self.eat_kw("TO") {
                options.push(call("TO", self.role_set(true, true)?));
                if !cluster && let Some(c) = self.on_cluster()? {
                    options.push(Expression::OnCluster(Box::new(c)));
                }
                break;
            } else if policy {
                if !restricted && self.eat_kw("AS") {
                    options.push(call(
                        "AS",
                        vec![var(self.statement_words(&["RESTRICTIVE", "PERMISSIVE"])?)],
                    ));
                    restricted = true;
                } else if self.kw_in(0, &["FOR", "USING", "WITH"]) {
                    options.extend(self.comma_list(Self::policy_filter)?);
                } else {
                    break;
                }
            } else if entity == QUOTA_KEYWORD {
                if !keyed && self.eat_kws(&["NOT", "KEYED"]) {
                    options.push(var("NOT KEYED"));
                    keyed = true;
                } else if !keyed && self.kw_in(0, &["KEY", "KEYED"]) {
                    let op = self.statement_words(&["KEY BY", "KEYED BY"])?;
                    let mut keys: Vec<String> = Vec::new();
                    let names = self.comma_list(|p| {
                        if p.string_next() {
                            let text = p.string_literal()?;
                            keys.push(text.clone());
                            Ok(string(&text))
                        } else {
                            let id = p.ident()?;
                            keys.push(id.name.clone());
                            Ok(Expression::Identifier(id))
                        }
                    })?;
                    let key = keys.join("_or_").replace(' ', "_").to_ascii_lowercase();
                    if !matches!(
                        key.as_str(),
                        "none"
                            | "user_name"
                            | "ip_address"
                            | "forwarded_ip_address"
                            | "client_key"
                            | "client_key_or_user_name"
                            | "client_key_or_ip_address"
                    ) {
                        return Err(self.error());
                    }
                    options.push(call(op, names));
                    keyed = true;
                } else if self.kw("FOR") {
                    options.extend(self.comma_list(Self::quota_interval)?);
                } else {
                    break;
                }
            } else if self.kw_in(0, &["SETTING", "SETTINGS", "PROFILE", "PROFILES"])
                || profile && self.kw("INHERIT")
                || alter && self.kw_in(0, &["ADD", "MODIFY", "DROP"])
            {
                options.extend(self.profile_changes(alter, profile)?);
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

    fn policy_filter(&mut self) -> Parsing<Expression> {
        let mut parts: Vec<Expression> = Vec::new();
        if self.eat_kw("FOR") {
            parts.push(call(
                "FOR",
                self.comma_list(|p| Ok(var(p.statement_words(&["ALL", "SELECT"])?)))?,
            ));
        }
        let start = parts.len();
        for (words, label) in [
            (&["USING"][..], "USING"),
            (&["WITH", "CHECK"][..], "WITH CHECK"),
        ] {
            if self.eat_kws(words) {
                let predicate = if self.eat_kw("NONE") {
                    var("NONE")
                } else {
                    self.expression()?
                };
                parts.push(call(label, vec![predicate]));
            }
        }
        if parts.len() == start {
            return Err(self.error());
        }
        Ok(call("FILTER", parts))
    }

    fn masking_policy(&mut self, verb: &str, mut options: Vec<Expression>) -> Parsing<Expression> {
        let name = self.access_name()?;
        self.expect_kw("ON")?;
        let table = Expression::Table(Box::new(self.table_name()?));
        let mut seen: Vec<&str> = Vec::new();
        let mut clustered = false;
        loop {
            if !clustered && let Some(cluster) = self.on_cluster()? {
                options.push(Expression::OnCluster(Box::new(cluster)));
                clustered = true;
                continue;
            }
            let Some(clause) = self.optional(|p| {
                p.statement_words(&["UPDATE", "WHERE", "TO", "PRIORITY", "RENAME TO", "IN"])
            }) else {
                break;
            };
            if seen.contains(&clause) {
                return Err(self.error());
            }
            seen.push(clause);
            let args = match clause {
                "UPDATE" => self.comma_list(|p| {
                    let column = Expression::Identifier(p.ident()?);
                    p.expect_kind(TokenKind::Equals)?;
                    Ok(binary(Expression::Eq, column, p.expression()?))
                })?,
                "WHERE" => vec![self.expression()?],
                "PRIORITY" => {
                    self.unsigned_number()?;
                    vec![self.operand()?]
                }
                "TO" => self.role_set(true, true)?,
                "RENAME TO" if verb != ALTER_KEYWORD => return Err(self.error()),
                _ => vec![self.access_name()?],
            };
            options.push(call(clause, args));
        }
        if verb != ALTER_KEYWORD && !seen.contains(&"UPDATE") {
            return Err(self.error());
        }
        Ok(Expression::UtilityStatement(Box::new(UtilityStatement {
            kind: format!("{verb} MASKING POLICY"),
            operands: vec![name, call("ON", vec![table])],
            options,
            into: None,
        })))
    }

    fn quota_interval(&mut self) -> Parsing<Expression> {
        self.expect_kw("FOR")?;
        let mut args: Vec<Expression> = Vec::new();
        if self.eat_kw("RANDOMIZED") {
            args.push(var("RANDOMIZED"));
        }
        if self.eat_kw("INTERVAL") {
            args.push(var("INTERVAL"));
        }
        if !self.is(TokenKind::Number) && !self.is(TokenKind::Minus) && !self.is(TokenKind::Plus) {
            return Err(self.error());
        }
        let count = self.literal_value()?;
        let unit = self.word_at(0).unwrap_or_default();
        if interval_unit(&unit).is_none() {
            return Err(self.error());
        }
        self.at += 1;
        args.push(call(&unit, vec![count]));
        if self.kw_in(0, &["NO", "TRACKING"]) {
            args.push(var(self.statement_words(&["NO LIMITS", "TRACKING ONLY"])?));
        } else {
            let mut prefixed = false;
            loop {
                let max = self.eat_kw("MAX");
                prefixed |= max;
                let resources = &[
                    "QUERIES",
                    "QUERY SELECTS",
                    "QUERY INSERTS",
                    "ERRORS",
                    "RESULT ROWS",
                    "RESULT BYTES",
                    "READ ROWS",
                    "READ BYTES",
                    "EXECUTION TIME",
                    "WRITTEN BYTES",
                    "FAILED SEQUENTIAL AUTHENTICATIONS",
                ];
                let resource = if let Some(keyword) =
                    self.optional(|p| p.statement_words(resources))
                {
                    var(keyword)
                } else {
                    let id = self.ident()?;
                    if !resources.contains(&id.name.replace('_', " ").to_ascii_uppercase().as_str())
                        || id.name.contains(' ')
                        || id.name != id.name.to_ascii_lowercase()
                    {
                        return Err(self.error());
                    }
                    Expression::Identifier(id)
                };
                if prefixed {
                    self.eat(TokenKind::Equals);
                } else {
                    self.expect_kw("MAX")?;
                }
                let value = if self.string_next() {
                    let text = self.string_literal()?;
                    let size = text.trim();
                    let digits = ["Ki", "ki", "Mi", "Gi", "Ti", "k", "K", "M", "G", "T"]
                        .iter()
                        .find_map(|suffix| size.strip_suffix(suffix))
                        .unwrap_or(size);
                    if digits.parse::<u64>().is_err() {
                        return Err(self.error());
                    }
                    string(&text)
                } else if self.is(TokenKind::Number)
                    || self.is(TokenKind::Minus)
                    || self.is(TokenKind::Plus)
                {
                    self.literal_value()?
                } else {
                    return Err(self.error());
                };
                args.push(call(
                    if max {
                        "MAX"
                    } else if prefixed {
                        "LIMIT"
                    } else {
                        "POSTFIX MAX"
                    },
                    vec![resource, value],
                ));
                if self.kw_at(1, "FOR") || !self.eat(TokenKind::Comma) {
                    break;
                }
            }
        }
        Ok(call("FOR", args))
    }

    pub(super) fn profile_changes(
        &mut self,
        alter: bool,
        profile: bool,
    ) -> Parsing<Vec<Expression>> {
        let mut options: Vec<Expression> = Vec::new();
        const ACTIONS: &[&str] = &["DROP", "MODIFY", "ADD"];
        const MODES: &[&str] = &["CONST", "READONLY", "WRITABLE", "CHANGEABLE_IN_READONLY"];
        let explicit = alter && self.kw_in(0, ACTIONS);
        let mut action = "";
        let mut group = "";
        let mut dropped: Vec<&str> = Vec::new();
        loop {
            if explicit && self.kw_in(0, ACTIONS) {
                if self.kw("DROP") && matches!(action, "ADD" | "MODIFY") {
                    return Err(self.error());
                }
                action = self.statement_words(ACTIONS)?;
                group = "";
            }
            if action == DROP_KEYWORD && self.eat_kw("ALL") {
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
                if action == MODIFY_KEYWORD {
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
                if action != DROP_KEYWORD {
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
        Ok(options)
    }
}
