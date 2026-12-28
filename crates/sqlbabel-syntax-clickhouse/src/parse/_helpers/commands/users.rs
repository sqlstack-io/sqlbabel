//! User definitions, authentication methods and host restrictions.

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{call, string, var};
use crate::parse::constants::{ALTER_KEYWORD, HTTP_KEYWORD, IDENTIFIED_KEYWORD, IP_KEYWORD};
use crate::scan::models::TokenKind;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::statements::models::UtilityStatement;
use std::net::IpAddr;

impl Parser<'_> {
    pub(super) fn user_definition(
        &mut self,
        verb: &str,
        mut options: Vec<Expression>,
    ) -> Parsing<Expression> {
        let alter = verb == ALTER_KEYWORD;
        let operands = self.comma_list(|p| {
            let name = p.access_name()?;
            if p.eat(TokenKind::At) {
                Ok(call("@", vec![name, p.access_name()?]))
            } else {
                Ok(name)
            }
        })?;
        let start = self.at;
        let mut seen: Vec<&str> = Vec::new();
        while !self.at_end() {
            if self.kw("HOST") || alter && self.kw_in(0, &["ADD", "DROP"]) && self.kw_at(1, "HOST")
            {
                let op = self.statement_words(&["ADD HOST", "DROP HOST", "HOST"])?;
                options.push(call(op, self.comma_list(Self::user_host)?));
                continue;
            }
            let (key, option) = if let Some(cluster) = self.on_cluster()? {
                ("ON CLUSTER", Expression::OnCluster(Box::new(cluster)))
            } else if self.eat_kw("IN") {
                (
                    "IN",
                    call("IN", vec![Expression::Identifier(self.ident()?)]),
                )
            } else if alter && operands.len() == 1 && self.eat_kws(&["RENAME", "TO"]) {
                ("RENAME", call("RENAME TO", vec![self.access_name()?]))
            } else if self.eat_kws(&["DEFAULT", "ROLE"]) {
                (
                    "DEFAULT ROLE",
                    call("DEFAULT ROLE", self.role_set(false, true)?),
                )
            } else if self.eat_kws(&["DEFAULT", "DATABASE"]) {
                (
                    "DEFAULT DATABASE",
                    call(
                        "DEFAULT DATABASE",
                        vec![Expression::Identifier(self.ident()?)],
                    ),
                )
            } else if self.eat_kw("GRANTEES") {
                ("GRANTEES", call("GRANTEES", self.role_set(true, false)?))
            } else if self.eat_kws(&["NOT", IDENTIFIED_KEYWORD]) {
                let method = match self.method_expiry()? {
                    Some(expiry) => call("NOT IDENTIFIED", vec![expiry]),
                    None => var("NOT IDENTIFIED"),
                };
                ("AUTH", method)
            } else if alter && self.eat_kws(&["RESET", "AUTHENTICATION", "METHODS", "TO", "NEW"]) {
                ("AUTH", var("RESET AUTHENTICATION METHODS TO NEW"))
            } else if self.kw(IDENTIFIED_KEYWORD)
                || alter && self.kw("ADD") && self.kw_at(1, IDENTIFIED_KEYWORD)
            {
                let op = self.statement_words(&["ADD IDENTIFIED", IDENTIFIED_KEYWORD])?;
                let typed = self.eat_kw("WITH");
                let mut methods = vec![self.user_method(typed, op == IDENTIFIED_KEYWORD)?];
                while self.eat(TokenKind::Comma) {
                    methods.push(self.user_method(!self.kw("BY"), op == IDENTIFIED_KEYWORD)?);
                }
                ("AUTH", call(op, methods))
            } else if !seen.contains(&"AUTH") && self.eat_kws(&["VALID", "UNTIL"]) {
                (
                    "VALID UNTIL",
                    call("VALID UNTIL", vec![self.string_expression()?]),
                )
            } else if self.kw_in(0, &["SETTING", "SETTINGS", "PROFILE", "PROFILES"])
                || alter && self.kw_in(0, &["ADD", "DROP", "MODIFY"])
            {
                options.extend(self.profile_changes(alter, false)?);
                continue;
            } else {
                return Err(self.error());
            };
            if seen.contains(&key) {
                return Err(self.error());
            }
            seen.push(key);
            options.push(option);
        }
        if alter && start == self.at {
            return Err(self.error());
        }
        Ok(Expression::UtilityStatement(Box::new(UtilityStatement {
            kind: format!("{verb} USER"),
            operands,
            options,
            into: None,
        })))
    }

    fn user_host(&mut self) -> Parsing<Expression> {
        let kind =
            self.statement_words(&["ANY", "NONE", "LOCAL", "NAME", "REGEXP", IP_KEYWORD, "LIKE"])?;
        if matches!(kind, "ANY" | "NONE" | "LOCAL") {
            return Ok(var(kind));
        }
        Ok(call(kind, self.user_strings(kind == IP_KEYWORD)?))
    }

    /// The next comma may introduce a new host kind or authentication method.
    fn user_strings(&mut self, subnet: bool) -> Parsing<Vec<Expression>> {
        let mut values = vec![self.string_literal()?];
        while let Some(value) = self.optional(|p| {
            p.expect_kind(TokenKind::Comma)?;
            p.string_literal()
        }) {
            values.push(value);
        }
        if subnet {
            for value in &values {
                let (address, mask) = value
                    .split_once('/')
                    .map_or((value.as_str(), None), |(ip, mask)| (ip, Some(mask)));
                let ip = address.parse::<IpAddr>().map_err(|_| self.error())?;
                if let Some(mask) = mask {
                    let width = if ip.is_ipv4() { 32 } else { 128 };
                    if !mask.parse::<u8>().is_ok_and(|bits| bits <= width)
                        && !mask
                            .parse::<IpAddr>()
                            .is_ok_and(|m| m.is_ipv4() == ip.is_ipv4())
                    {
                        return Err(self.error());
                    }
                }
            }
        }
        Ok(values.iter().map(|v| string(v)).collect())
    }

    fn user_method(&mut self, typed: bool, allow_none: bool) -> Parsing<Expression> {
        let kind = if typed {
            self.statement_words(&[
                "NO_PASSWORD",
                "LDAP",
                HTTP_KEYWORD,
                "KERBEROS",
                "SSL_CERTIFICATE",
                "SSH_KEY",
                "PLAINTEXT_PASSWORD",
                "SHA256_PASSWORD",
                "SHA256_HASH",
                "DOUBLE_SHA1_PASSWORD",
                "DOUBLE_SHA1_HASH",
                "BCRYPT_PASSWORD",
                "BCRYPT_HASH",
                "SCRAM_SHA256_PASSWORD",
                "SCRAM_SHA256_HASH",
            ])?
        } else {
            "BY"
        };
        let mut parts: Vec<Expression> = Vec::new();
        match kind {
            "NO_PASSWORD" if !allow_none => return Err(self.error()),
            "NO_PASSWORD" => (),
            "LDAP" | HTTP_KEYWORD => {
                self.expect_kw("SERVER")?;
                parts.push(self.string_expression()?);
                if kind == HTTP_KEYWORD && self.eat_kw("SCHEME") {
                    parts.push(call("SCHEME", vec![self.string_expression()?]));
                }
            }
            "KERBEROS" => {
                if self.eat_kw("REALM") {
                    parts.push(call("REALM", vec![self.string_expression()?]));
                }
            }
            "SSL_CERTIFICATE" => {
                let subject = self.statement_words(&["CN", "SAN"])?;
                parts.push(call(subject, self.user_strings(false)?));
            }
            "SSH_KEY" => {
                self.expect_kw("BY")?;
                loop {
                    self.expect_kw("KEY")?;
                    let key = self.string_expression()?;
                    self.expect_kw("TYPE")?;
                    parts.push(call("KEY", vec![key, self.string_expression()?]));
                    if !(self.is(TokenKind::Comma) && self.kw_at(1, "KEY")) {
                        break;
                    }
                    self.at += 1;
                }
            }
            _ => {
                self.expect_kw("BY")?;
                parts.push(self.string_expression()?);
                if matches!(kind, "SHA256_HASH" | "SCRAM_SHA256_HASH") && self.eat_kw("SALT") {
                    parts.push(call("SALT", vec![self.string_expression()?]));
                }
            }
        }
        parts.extend(self.method_expiry()?);
        Ok(call(kind, parts))
    }

    fn method_expiry(&mut self) -> Parsing<Option<Expression>> {
        if !self.eat_kws(&["VALID", "UNTIL"]) {
            return Ok(None);
        }
        Ok(Some(call("VALID UNTIL", vec![self.string_expression()?])))
    }
}
