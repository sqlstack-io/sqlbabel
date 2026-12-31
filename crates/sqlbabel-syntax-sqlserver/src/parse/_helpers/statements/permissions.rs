//! SQL Server GRANT and REVOKE on a named securable or the current database or server.

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::schema_objects::models::{
    Grant, GrantPrincipal, Privilege, Revoke,
};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing, identifier};
use crate::parse::_helpers::tree::nodes::joined;
use crate::parse::constants::{ALL_PRIVILEGES, DATABASE_KIND, OBJECT_CLASS, PERMISSIONS};

fn permits(class: &str, privileges: &[Privilege]) -> bool {
    let Some((_, names)) = PERMISSIONS
        .iter()
        .find(|(classes, _)| classes.contains(&class))
    else {
        return false;
    };
    privileges.iter().all(|privilege| {
        let name = match privilege.name.as_str() {
            "EXEC" => "EXECUTE",
            "ALL PRIVILEGES" => ALL_PRIVILEGES,
            name => name,
        };
        if !privilege.columns.is_empty() {
            return class == OBJECT_CLASS
                && matches!(name, "ALL" | "REFERENCES" | "SELECT" | "UNMASK" | "UPDATE");
        }
        name == ALL_PRIVILEGES || names.contains(&name)
    })
}

impl Parser<'_> {
    fn permission_word_group(&mut self) -> Parsing<String> {
        let mut words: Vec<String> = Vec::new();
        while !self.kw_in(0, &["ON", "TO", "FROM"]) {
            let Some(word) = self.word_at(0) else { break };
            words.push(word);
            self.at += 1;
        }
        if words.is_empty() {
            return Err(self.error());
        }
        Ok(words.join(" "))
    }

    fn privilege(&mut self) -> Parsing<Privilege> {
        let name = self.permission_word_group()?;
        let columns = if self.is_char('(') {
            self.parenthesized(|parser| {
                let col = parser.name()?;
                if col.quoted {
                    return Err(parser.gap("quoted_permission_column", parser.offset()));
                }
                Ok(col.name)
            })?
        } else {
            Vec::new()
        };
        Ok(Privilege {
            name,
            columns,
            class: None,
        })
    }

    fn principal(&mut self) -> Parsing<Identifier> {
        if self.kw("PUBLIC") {
            return Ok(identifier(&self.advance()?));
        }
        self.name()
    }

    fn securable(&mut self) -> Parsing<(Option<String>, Option<Identifier>)> {
        if !self.eat_kw("ON") {
            return Ok((None, None));
        }
        let start = self.offset();
        let kind = if (1..=3).any(|n| self.op_at(n, "::")) {
            let class = self.permission_word_group()?;
            if !self.is_op("::") {
                return Err(self.error());
            }
            self.at += 1;
            Some(class)
        } else {
            None
        };
        let parts = self.multipart(3)?;
        if (parts.len() > 1 && parts.iter().any(|part| part.quoted)) || self.is_char('(') {
            return Err(self.gap("permission_target", start));
        }
        Ok((kind, Some(joined(parts))))
    }

    pub(crate) fn permission_statement(&mut self) -> Parsing<Expression> {
        let start = self.offset();
        let revoke = self.kw("REVOKE");
        self.at += 1;
        let grant_option = revoke && self.eat_kws(&["GRANT", "OPTION", "FOR"]);
        let privileges = self.comma_list(Self::privilege)?;
        let (kind, securable) = self.securable()?;
        let allowed = match &securable {
            Some(_) => permits(kind.as_deref().unwrap_or(OBJECT_CLASS), &privileges),
            None => permits("SERVER", &privileges) || permits(DATABASE_KIND, &privileges),
        };
        if !allowed {
            return Err(self.error());
        }
        if !self.eat_kw("TO") {
            if !revoke {
                return Err(self.error());
            }
            self.expect_kw("FROM")?;
        }
        let principals = self.comma_list(|parser| {
            Ok(GrantPrincipal {
                name: parser.principal()?,
                is_role: false,
                is_group: false,
                is_share: false,
                kind: None,
                written: None,
            })
        })?;
        if revoke {
            let cascade = self.eat_kw("CASCADE");
            if self.eat_kw("AS") {
                self.principal()?;
                return Err(self.gap("revoke_grantor", start));
            }
            return Ok(Expression::Revoke(Box::new(Revoke {
                privileges,
                kind,
                securable,
                principals,
                grant_option,
                cascade,
                restrict: false,
                caller: None,
                bulk: None,
                container: None,
                function_params: Vec::new(),
                objects: Vec::new(),
                granted_by: None,
                options: Vec::new(),
                class: None,
                service: None,
            })));
        }
        let grant_option = self.eat_kws(&["WITH", "GRANT", "OPTION"]);
        let as_principal = if self.eat_kw("AS") {
            Some(self.principal()?)
        } else {
            None
        };
        Ok(Expression::Grant(Box::new(Grant {
            privileges,
            kind,
            securable,
            principals,
            grant_option,
            as_principal,
            caller: None,
            bulk: None,
            container: None,
            function_params: Vec::new(),
            current_grants: None,
            objects: Vec::new(),
            granted_by: None,
            options: Vec::new(),
            class: None,
            service: None,
        })))
    }
}
