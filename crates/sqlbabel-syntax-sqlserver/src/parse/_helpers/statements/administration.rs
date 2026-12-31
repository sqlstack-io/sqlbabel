//! CREATE and ALTER for named administrative objects.

use sqlbabel_syntax::expressions::operators::models::ParameterStyle;
use sqlbabel_syntax::expressions::schema_objects::models::{
    AlterObject, CreateObject, ObjectProperty,
};
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{table, var};
use crate::parse::constants::MAX_INTEGER_DIGITS;
use crate::scan::models::{NumberKind, TokenKind};

const RESOURCE_GOVERNOR: &str = "RESOURCE GOVERNOR";
const FULLTEXT_STOPLIST: &str = "FULLTEXT STOPLIST";
const ROUTE: &str = "ROUTE";
const ADDRESS: &str = "ADDRESS";
const LOGIN: &str = "LOGIN";
const QUEUE: &str = "QUEUE";
const WORKLOAD_GROUP: &str = "WORKLOAD GROUP";
const OBJECT_KINDS: &[&str] = &[
    "DATABASE SCOPED CONFIGURATION",
    "DATABASE",
    "SCHEMA",
    RESOURCE_GOVERNOR,
    "RESOURCE POOL",
    "EXTERNAL RESOURCE POOL",
    WORKLOAD_GROUP,
    "SERVER ROLE",
    "ROLE",
    "USER",
    LOGIN,
    "FULLTEXT CATALOG",
    FULLTEXT_STOPLIST,
    "SEARCH PROPERTY LIST",
    "CRYPTOGRAPHIC PROVIDER",
    "XML SCHEMA COLLECTION",
    "MESSAGE TYPE",
    QUEUE,
    ROUTE,
    "DEFAULT",
    "RULE",
];

impl Parser<'_> {
    fn admin_kind(&self, kind: &str) -> bool {
        kind.split_whitespace()
            .enumerate()
            .all(|(i, word)| self.kw_at(i, word))
    }

    pub(crate) fn admin_object(&mut self, alter: bool, start: usize) -> Parsing<Expression> {
        if self.eat_kw("SEQUENCE") {
            return self.sequence_statement(alter);
        }
        let Some(&kind) = OBJECT_KINDS.iter().find(|kind| self.admin_kind(kind)) else {
            return Err(self.gap(
                if alter {
                    "alter_object"
                } else {
                    "create_object"
                },
                start,
            ));
        };
        self.at += kind.split_whitespace().count();
        if alter && matches!(kind, RESOURCE_GOVERNOR | "DATABASE SCOPED CONFIGURATION") {
            return self.server_configuration(kind);
        }
        if !alter && kind == RESOURCE_GOVERNOR {
            return Err(self.error());
        }
        if alter && matches!(kind, "DATABASE") && self.eat_kw("CURRENT") {
            if self.eat_kw("SET") {
                self.comma_list(Self::database_setting)?;
            }
            return Err(self.gap("current_database", self.offset()));
        }
        let limit = match kind {
            QUEUE => 3,
            "XML SCHEMA COLLECTION" | "DEFAULT" | "RULE" => 2,
            _ => 1,
        };
        let name = table(self.multipart(limit)?);
        if alter {
            let node = AlterObject {
                kind: kind.to_owned(),
                name: Some(name),
                ..Default::default()
            };
            let node = self.admin_action(node)?;
            Ok(Expression::AlterObject(Box::new(node)))
        } else {
            let node = CreateObject {
                kind: kind.to_owned(),
                name,
                ..Default::default()
            };
            let node = self.admin_source(node)?;
            Ok(Expression::CreateObject(Box::new(node)))
        }
    }

    fn admin_source(&mut self, mut node: CreateObject) -> Parsing<CreateObject> {
        let kind = node.kind.as_str();
        match kind {
            "RESOURCE POOL" | "EXTERNAL RESOURCE POOL" | WORKLOAD_GROUP => {
                node.properties = self.resource_options(kind, false)?;
            }
            "RULE" | "DEFAULT" | "XML SCHEMA COLLECTION" => {
                self.expect_kw("AS")?;
                node.body = Some(Box::new(match kind {
                    "RULE" => {
                        let condition = self.condition()?;
                        let mut variable = None;
                        for expr in condition.dfs() {
                            match expr {
                                Expression::Parameter(p) if p.style == ParameterStyle::At => {
                                    if let Some(previous) = variable
                                        && !p
                                            .name
                                            .as_deref()
                                            .is_some_and(|name| name.eq_ignore_ascii_case(previous))
                                    {
                                        return Err(self
                                            .error_with("Rule contains more than one variable."));
                                    }
                                    variable = p.name.as_deref();
                                }
                                Expression::Column(_) | Expression::Select(_) => {
                                    return Err(self.error());
                                }
                                _ => {}
                            }
                        }
                        if variable.is_none() {
                            return Err(self.error_with("Rule does not contain a variable."));
                        }
                        condition
                    }
                    "DEFAULT" => {
                        let value = self.scalar()?;
                        let mut pending = vec![&value];
                        while let Some(expr) = pending.pop() {
                            match expr {
                                Expression::ScopeResolution(member) => {
                                    pending.push(&member.expression);
                                }
                                Expression::Function(call) if !call.qualified_name.is_empty() => {
                                    return Err(self.gap("default_qualified_call", self.offset()));
                                }
                                Expression::Select(_) | Expression::Column(_) => {
                                    return Err(self.error_with(
                                        "A default cannot reference columns or subqueries.",
                                    ));
                                }
                                _ => pending.extend(expr.children()),
                            }
                        }
                        value
                    }
                    _ => self.schema_value()?,
                }));
            }
            "CRYPTOGRAPHIC PROVIDER" => {
                self.expect_kw("FROM")?;
                self.expect_kw("FILE")?;
                self.expect_char('=')?;
                node.source = "FROM FILE".to_owned();
                node.operands.push(self.rowset_string()?);
            }
            LOGIN | "USER" => node = self.principal_source(node)?,
            FULLTEXT_STOPLIST | "SEARCH PROPERTY LIST" if self.eat_kw("FROM") => {
                if kind == FULLTEXT_STOPLIST && self.eat_kws(&["SYSTEM", "STOPLIST"]) {
                    node.source = "FROM SYSTEM STOPLIST".to_owned();
                } else {
                    node.source = "FROM".to_owned();
                    node.operands
                        .push(Expression::Table(Box::new(table(self.multipart(2)?))));
                }
            }
            "FULLTEXT CATALOG" if self.eat_kws(&["AS", "DEFAULT"]) => {
                node.properties.push(ObjectProperty {
                    kind: "AS DEFAULT".to_owned(),
                    ..Default::default()
                });
            }
            _ => {}
        }
        let kind = node.kind.as_str();
        if matches!(
            kind,
            "ROLE"
                | "SERVER ROLE"
                | "MESSAGE TYPE"
                | "FULLTEXT CATALOG"
                | ROUTE
                | FULLTEXT_STOPLIST
                | "SEARCH PROPERTY LIST"
        ) && self.eat_kw("AUTHORIZATION")
        {
            node.properties.push(ObjectProperty {
                kind: "AUTHORIZATION".to_owned(),
                value: Some(Expression::Identifier(self.name()?)),
                ..Default::default()
            });
        }
        match kind {
            FULLTEXT_STOPLIST | "SEARCH PROPERTY LIST" if !self.is_char(';') => {
                return Err(self.error());
            }
            "MESSAGE TYPE" if self.kw("VALIDATION") => {
                node.properties.push(self.validation_property()?)
            }
            ROUTE | QUEUE | "USER" | LOGIN if self.kw("WITH") || kind == ROUTE => {
                let options = self.admin_options(kind, false)?;
                if kind == ROUTE && !options.iter().any(|p| p.kind == ADDRESS) {
                    return Err(self.error());
                }
                node.properties.extend(options);
            }
            "FULLTEXT CATALOG" if self.kw_in(0, &["ON", "IN", "WITH"]) => {
                return Err(self.gap("catalog_options", self.offset()));
            }
            _ => {}
        }
        if kind == QUEUE && self.eat_kw("ON") {
            let start = self.offset();
            if self.is(|t| matches!(t.kind, TokenKind::String { .. })) {
                self.rowset_string()?;
            } else {
                self.name()?;
            }
            return Err(self.gap("queue_storage", start));
        }
        Ok(node)
    }

    fn principal_source(&mut self, mut node: CreateObject) -> Parsing<CreateObject> {
        let login = node.kind == LOGIN;
        if login && self.kw("WITH") {
            return Err(self.gap("login_options", self.offset()));
        }
        if !login && self.eat_kws(&["WITHOUT", LOGIN]) {
            node.source = "WITHOUT LOGIN".to_owned();
            return Ok(node);
        }
        let prefix = if self.eat_kw("FROM") {
            "FROM"
        } else if !login && self.eat_kw("FOR") {
            "FOR"
        } else if login {
            return Err(self.error());
        } else {
            return Ok(node);
        };
        if login && self.eat_kw("WINDOWS") {
            node.source = "FROM WINDOWS".to_owned();
            return Ok(node);
        }
        let source = if self.eat_kw("CERTIFICATE") {
            "CERTIFICATE"
        } else if self.eat_kws(&["ASYMMETRIC", "KEY"]) {
            "ASYMMETRIC KEY"
        } else if !login && self.eat_kw(LOGIN) {
            LOGIN
        } else if self.kw("EXTERNAL") {
            return Err(self.gap("external_principal", self.offset()));
        } else {
            return Err(self.error());
        };
        node.source = format!("{prefix} {source}");
        node.operands.push(Expression::Identifier(self.name()?));
        Ok(node)
    }

    fn schema_value(&mut self) -> Parsing<Expression> {
        if self.is(|t| t.kind == TokenKind::Variable) {
            return Err(self.gap("xml_schema_variable", self.offset()));
        }
        self.rowset_string()
    }

    fn admin_action(&mut self, mut node: AlterObject) -> Parsing<AlterObject> {
        let kind = node.kind.as_str();
        match kind {
            FULLTEXT_STOPLIST | "SEARCH PROPERTY LIST" => {
                if self.kw("ADD") {
                    return Err(self.gap("list_add", self.offset()));
                }
                self.expect_kw("DROP")?;
                if self.eat_kw("ALL") {
                    node.action = "DROP ALL".to_owned();
                } else {
                    node.action = "DROP".to_owned();
                    node.operands.push(self.rowset_string()?);
                }
                if kind == FULLTEXT_STOPLIST {
                    if self.kw("LANGUAGE") {
                        return Err(self.gap("stoplist_language", self.offset()));
                    }
                    if !node.operands.is_empty() {
                        return Err(self.error());
                    }
                }
                if !self.is_char(';') {
                    return Err(self.error());
                }
            }
            "RESOURCE POOL" | "EXTERNAL RESOURCE POOL" | WORKLOAD_GROUP => {
                node.properties = self.resource_options(kind, true)?;
            }
            "DATABASE" if self.eat_kws(&["MODIFY", "NAME"]) => {
                self.expect_char('=')?;
                node.action = "MODIFY NAME".to_owned();
                node.operands.push(Expression::Identifier(self.name()?));
            }
            "DATABASE" if self.eat_kw("SET") => {
                node.action = "SET".to_owned();
                node.properties = self.comma_list(Self::database_setting)?;
                if self.kw("WITH") {
                    return Err(self.gap("database_termination", self.offset()));
                }
            }
            "DATABASE" if self.word_at(0).is_some() => {
                return Err(self.gap("database_action", self.offset()));
            }
            "SCHEMA" => {
                self.expect_kw("TRANSFER")?;
                node.action = "TRANSFER".to_owned();
                if self.kw_in(0, &["OBJECT", "TYPE"]) && self.op_at(1, "::") {
                    node.action.push(' ');
                    node.action
                        .push_str(&self.advance()?.value.to_ascii_uppercase());
                    self.at += 1;
                } else if self.eat_kws(&["XML", "SCHEMA", "COLLECTION"]) {
                    if !self.is_op("::") {
                        return Err(self.error());
                    }
                    self.at += 1;
                    node.action.push_str(" XML SCHEMA COLLECTION");
                }
                node.operands
                    .push(Expression::Table(Box::new(table(self.multipart(2)?))));
            }
            "ROLE" | "SERVER ROLE" if self.kw_in(0, &["ADD", "DROP"]) => {
                node.action = format!("{} MEMBER", self.advance()?.value.to_ascii_uppercase());
                self.expect_kw("MEMBER")?;
                node.operands.push(Expression::Identifier(self.name()?));
            }
            LOGIN | "CRYPTOGRAPHIC PROVIDER" if self.kw_in(0, &["ENABLE", "DISABLE"]) => {
                node.action = self.advance()?.value.to_ascii_uppercase()
            }
            "FULLTEXT CATALOG" if self.eat_kws(&["AS", "DEFAULT"]) => {
                node.action = "AS DEFAULT".to_owned()
            }
            "FULLTEXT CATALOG" if self.kw_in(0, &["REBUILD", "REORGANIZE"]) => {
                node.action = self.advance()?.value.to_ascii_uppercase();
                if self.kw("WITH") {
                    return Err(self.gap("catalog_options", self.offset()));
                }
            }
            "XML SCHEMA COLLECTION" => {
                self.expect_kw("ADD")?;
                node.action = "ADD".to_owned();
                node.operands.push(self.schema_value()?);
            }
            "MESSAGE TYPE" => node.properties.push(self.validation_property()?),
            "ROLE" | "SERVER ROLE" | "USER" | LOGIN | QUEUE | ROUTE => {
                node.properties = self.admin_options(kind, true)?
            }
            "CRYPTOGRAPHIC PROVIDER" if self.kw("FROM") => {
                return Err(self.gap("provider_file", self.offset()));
            }
            _ => return Err(self.error()),
        }
        Ok(node)
    }

    fn validation_property(&mut self) -> Parsing<ObjectProperty> {
        self.expect_kw("VALIDATION")?;
        self.expect_char('=')?;
        if self.kw("VALID_XML") {
            return Err(self.gap("validation_schema", self.offset()));
        }
        if !self.kw_in(0, &["EMPTY", "NONE", "WELL_FORMED_XML"]) {
            return Err(self.error());
        }
        Ok(ObjectProperty {
            kind: "VALIDATION".to_owned(),
            eq: true,
            value: Some(var(&self.advance()?.value.to_ascii_uppercase())),
            ..Default::default()
        })
    }

    fn admin_options(&mut self, kind: &str, alter: bool) -> Parsing<Vec<ObjectProperty>> {
        self.expect_kw("WITH")?;
        let mut options: Vec<ObjectProperty> = Vec::new();
        loop {
            let key = self.word_at(0).ok_or_else(|| self.error())?;
            if options.iter().any(|p| p.kind == key) {
                return Err(self.error());
            }
            let start = self.offset();
            self.at += 1;
            if kind == QUEUE && matches!(key.as_str(), "ACTIVATION" | "POISON_MESSAGE_HANDLING") {
                return Err(self.gap("queue_options", start));
            }
            self.expect_char('=')?;
            let value = match (kind, key.as_str()) {
                (QUEUE, "STATUS" | "RETENTION") if self.kw_in(0, &["ON", "OFF"]) => {
                    var(&self.advance()?.value.to_ascii_uppercase())
                }
                (ROUTE, ADDRESS | "BROKER_INSTANCE" | "MIRROR_ADDRESS" | "SERVICE_NAME") => {
                    self.rowset_string()?
                }
                (ROUTE, "LIFETIME") => self.setting_integer(i32::MAX)?,
                ("USER", "DEFAULT_LANGUAGE")
                    if self.is(|t| t.kind == TokenKind::Number(NumberKind::Integer)) =>
                {
                    self.setting_integer(i32::MAX)?
                }
                ("USER", "DEFAULT_SCHEMA") if alter && self.kw("NULL") => self.primary_value()?,
                ("USER", "DEFAULT_SCHEMA")
                | (LOGIN, "DEFAULT_DATABASE")
                | (LOGIN | "USER", "DEFAULT_LANGUAGE") => Expression::Identifier(self.name()?),
                ("ROLE" | "SERVER ROLE" | "USER" | LOGIN, "NAME") | ("USER", LOGIN) if alter => {
                    Expression::Identifier(self.name()?)
                }
                (
                    "USER" | LOGIN,
                    "PASSWORD"
                    | "SID"
                    | "CHECK_POLICY"
                    | "CHECK_EXPIRATION"
                    | "CREDENTIAL"
                    | "TYPE"
                    | "ALLOW_ENCRYPTED_VALUE_MODIFICATIONS",
                ) => return Err(self.gap("principal_options", start)),
                _ => return Err(self.error()),
            };
            let comma = self.eat_char(',');
            options.push(ObjectProperty {
                kind: key,
                value: Some(value),
                eq: true,
                with: options.is_empty(),
                comma,
                ..Default::default()
            });
            if !comma {
                return Ok(options);
            }
        }
    }

    fn setting_integer(&mut self, maximum: i32) -> Parsing<Expression> {
        let token = self.peek().ok_or_else(|| self.error())?;
        if token.value.len() > MAX_INTEGER_DIGITS
            || token.value.parse::<i32>().map_err(|_| self.error())? > maximum
        {
            return Err(self.error());
        }
        self.integer()
    }

    fn database_setting(&mut self) -> Parsing<ObjectProperty> {
        let key = self.word_at(0).ok_or_else(|| self.error())?;
        self.at += 1;
        let mut property = ObjectProperty {
            kind: key.clone(),
            ..Default::default()
        };
        property.value = match key.as_str() {
            "READ_ONLY" | "READ_WRITE" | "SINGLE_USER" | "MULTI_USER" | "RESTRICTED_USER" => None,
            "AUTO_CLOSE" | "AUTO_SHRINK" => Some(self.setting_word(&["ON", "OFF"])?),
            "RECOVERY" => Some(self.setting_word(&["SIMPLE", "FULL", "BULK_LOGGED"])?),
            "COMPATIBILITY_LEVEL" => {
                self.expect_char('=')?;
                property.eq = true;
                Some(self.setting_integer(i32::MAX)?)
            }
            _ => return Err(self.gap("database_setting", self.offset())),
        };
        property.comma = self.is_char(',');
        Ok(property)
    }

    fn setting_word(&mut self, words: &[&str]) -> Parsing<Expression> {
        if !self.kw_in(0, words) {
            return Err(self.error());
        }
        Ok(var(&self.advance()?.value.to_ascii_uppercase()))
    }

    fn server_configuration(&mut self, kind: &str) -> Parsing<Expression> {
        let mut node = AlterObject {
            kind: kind.to_owned(),
            ..Default::default()
        };
        if kind == RESOURCE_GOVERNOR {
            node.action = if self.eat_kws(&["RESET", "STATISTICS"]) {
                "RESET STATISTICS".to_owned()
            } else if self.kw_in(0, &["RECONFIGURE", "DISABLE"]) {
                self.advance()?.value.to_ascii_uppercase()
            } else if self.kw("WITH") {
                return Err(self.gap("governor_options", self.offset()));
            } else {
                return Err(self.error());
            };
        } else if self.eat_kws(&["CLEAR", "PROCEDURE_CACHE"]) {
            node.action = "CLEAR PROCEDURE_CACHE".to_owned();
            if self.is_char('(') {
                return Err(self.gap("plan_handle", self.offset()));
            }
        } else {
            if self.kw("FOR") {
                return Err(self.gap("secondary_configuration", self.offset()));
            }
            self.expect_kw("SET")?;
            node.action = "SET".to_owned();
            let key = self.word_at(0).ok_or_else(|| self.error())?;
            self.at += 1;
            self.expect_char('=')?;
            let value = match key.as_str() {
                "MAXDOP" => self.setting_integer(i32::from(i16::MAX))?,
                "PARAMETER_SNIFFING" => self.setting_word(&["ON", "OFF"])?,
                _ => return Err(self.gap("scoped_configuration", self.offset())),
            };
            node.properties.push(ObjectProperty {
                kind: key,
                eq: true,
                value: Some(value),
                ..Default::default()
            });
        }
        Ok(Expression::AlterObject(Box::new(node)))
    }

    fn resource_options(&mut self, kind: &str, alter: bool) -> Parsing<Vec<ObjectProperty>> {
        let mut options: Vec<ObjectProperty> = Vec::new();
        if self.eat_kw("WITH") {
            self.expect_char('(')?;
            let mut percentages: std::collections::HashMap<String, i32> =
                std::collections::HashMap::new();
            loop {
                let key = self.word_at(0).ok_or_else(|| self.error())?;
                if options.iter().any(|p| p.kind == key) {
                    return Err(self.error());
                }
                self.at += 1;
                self.expect_char('=')?;
                let value = match (kind, key.as_str()) {
                    (WORKLOAD_GROUP, "IMPORTANCE") => {
                        self.setting_word(&["HIGH", "MEDIUM", "LOW"])?
                    }
                    (WORKLOAD_GROUP, "MAX_DOP" | "GROUP_MAX_REQUESTS")
                    | ("EXTERNAL RESOURCE POOL", "MAX_PROCESSES") => {
                        self.setting_integer(i32::MAX)?
                    }
                    (WORKLOAD_GROUP, "REQUEST_MAX_MEMORY_GRANT_PERCENT")
                        if self.is(|t| t.kind == TokenKind::Number(NumberKind::Decimal)) =>
                    {
                        return Err(self.gap("decimal_grant", self.offset()));
                    }
                    (
                        "RESOURCE POOL" | "EXTERNAL RESOURCE POOL",
                        "MAX_CPU_PERCENT" | "MAX_MEMORY_PERCENT",
                    )
                    | (
                        "RESOURCE POOL",
                        "CAP_CPU_PERCENT" | "MIN_CPU_PERCENT" | "MIN_MEMORY_PERCENT",
                    )
                    | (WORKLOAD_GROUP, "REQUEST_MAX_MEMORY_GRANT_PERCENT") => {
                        let number = self
                            .peek()
                            .ok_or_else(|| self.error())?
                            .value
                            .parse::<i32>()
                            .map_err(|_| self.error())?;
                        if number == 0 && (key.starts_with("MAX_") || key.starts_with("CAP_")) {
                            return Err(self.error());
                        }
                        percentages.insert(key.clone(), number);
                        self.setting_integer(100)?
                    }
                    (
                        _,
                        "AFFINITY"
                        | "MIN_IOPS_PER_VOLUME"
                        | "MAX_IOPS_PER_VOLUME"
                        | "REQUEST_MAX_CPU_TIME_SEC"
                        | "REQUEST_MEMORY_GRANT_TIMEOUT_SEC",
                    ) => return Err(self.gap("resource_option", self.offset())),
                    _ => return Err(self.error()),
                };
                let comma = self.eat_char(',');
                options.push(ObjectProperty {
                    kind: key,
                    value: Some(value),
                    eq: true,
                    with: options.is_empty(),
                    comma,
                    ..Default::default()
                });
                if !comma {
                    break;
                }
            }
            self.expect_char(')')?;
            for (min, max) in [
                ("MIN_CPU_PERCENT", "MAX_CPU_PERCENT"),
                ("MIN_CPU_PERCENT", "CAP_CPU_PERCENT"),
                ("MIN_MEMORY_PERCENT", "MAX_MEMORY_PERCENT"),
            ] {
                if let (Some(low), Some(high)) = (percentages.get(min), percentages.get(max))
                    && low > high
                {
                    return Err(self.error());
                }
            }
        }
        if kind == WORKLOAD_GROUP && self.eat_kw("USING") {
            options.push(ObjectProperty {
                kind: "USING".to_owned(),
                value: Some(Expression::Identifier(self.name()?)),
                ..Default::default()
            });
            if self.kw("EXTERNAL") {
                return Err(self.gap("external_pool", self.offset()));
            }
        }
        if alter && options.is_empty() {
            return Err(self.error());
        }
        Ok(options)
    }
}
