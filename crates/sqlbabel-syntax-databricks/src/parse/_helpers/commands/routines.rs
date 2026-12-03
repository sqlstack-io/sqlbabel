//! `CREATE` and `DROP` of schemas and functions, with Databricks' routine characteristics.

use sqlbabel_syntax::DataType;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::{Identifier, Literal};
use sqlbabel_syntax::expressions::operators::models::OperatorSpelling;
use sqlbabel_syntax::expressions::schema_objects::models::{
    CreateFunction, CreateSchema, DropFunction, DropSchema, FunctionBody, FunctionParameter,
    FunctionSecurity, FunctionUsingResource, SqlDataAccess,
};
use sqlbabel_syntax::expressions::tables::models::{LocationProperty, SchemaCommentProperty};
use sqlbabel_syntax::tokens::models::SourceSpan;

use crate::parse::_helpers::commands::creates::{Head, property};
use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{joined, string, table};
use crate::parse::constants::{
    DROP_TEMPORARY_FUNCTION, SCALA_LANGUAGE, SCHEMA_SYNONYMS, SQL_LANGUAGE,
};
use crate::scan::models::TokenKind;

impl Parser<'_> {
    /// `createNamespace` after `CREATE`: `SCHEMA [IF NOT EXISTS] name` and its clauses.
    pub(crate) fn create_schema(&mut self) -> Parsing<Expression> {
        let keyword: Option<String> = self.schema_synonym();
        self.at += 1;
        let mut node: CreateSchema = CreateSchema::new(String::new());
        node.keyword = keyword;
        node.if_not_exists = self.eat_kws(&["IF", "NOT", "EXISTS"]);
        node.name = self.multipart_identifier()?;
        loop {
            if self.eat_kw("COMMENT") {
                let text: Expression = self.string_literal()?;
                node.properties
                    .push(Expression::SchemaCommentProperty(Box::new(
                        SchemaCommentProperty {
                            this: Box::new(text),
                        },
                    )));
            } else if self.eat_kw("LOCATION") {
                let path: Expression = self.string_literal()?;
                node.properties
                    .push(Expression::LocationProperty(Box::new(LocationProperty {
                        this: Box::new(path),
                    })));
            } else if self.eat_kws(&["MANAGED", "LOCATION"]) {
                let path: Expression = self.string_literal()?;
                node.properties.push(property("MANAGED LOCATION", path));
            } else if self.eat_kws(&["DEFAULT", "COLLATION"]) {
                let name: Identifier = self.ident()?;
                node.properties
                    .push(property("DEFAULT COLLATION", Expression::Identifier(name)));
            } else if self.kw("WITH") && self.kw_in(1, &["DBPROPERTIES", "PROPERTIES"]) {
                if self.kw_at(1, "PROPERTIES") {
                    node.properties_keyword = Some("PROPERTIES".to_owned());
                }
                self.at += 2;
                let properties: Expression = self.properties_node(false)?;
                node.properties.push(properties);
            } else if self.eat_kws(&["RETAIN", "DROPPED", "FOR"]) {
                let period: Expression = self.retention_period()?;
                node.properties.push(property("RETAIN DROPPED FOR", period));
            } else {
                return Ok(Expression::CreateSchema(Box::new(node)));
            }
        }
    }

    /// `dropNamespace` after `DROP`: `SCHEMA [IF EXISTS] name [RESTRICT | CASCADE]`.
    pub(crate) fn drop_schema(&mut self) -> Parsing<Expression> {
        let keyword: Option<String> = self.schema_synonym();
        self.at += 1;
        let mut node: DropSchema = DropSchema::new(String::new());
        node.keyword = keyword;
        node.if_exists = self.eat_kws(&["IF", "EXISTS"]);
        node.name = joined(self.multipart_identifier()?);
        node.cascade = self.eat_kw("CASCADE");
        node.restrict = !node.cascade && self.eat_kw("RESTRICT");
        Ok(Expression::DropSchema(Box::new(node)))
    }

    /// DATABASE or NAMESPACE when the word at the cursor writes one for SCHEMA.
    fn schema_synonym(&self) -> Option<String> {
        self.word_at(0)
            .filter(|word| SCHEMA_SYNONYMS.contains(&word.as_str()))
    }

    /// `dropFunction` after `DROP [TEMPORARY]`; a temporary function's drop is a gap.
    pub(crate) fn drop_function(&mut self, temporary: bool) -> Parsing<Expression> {
        let first: usize = self.at.saturating_sub(1 + usize::from(temporary));
        let start: usize = self.tokens[first].start;
        self.expect_kw("FUNCTION")?;
        let mut node: DropFunction = DropFunction::new(String::new());
        node.if_exists = self.eat_kws(&["IF", "EXISTS"]);
        node.name = self.table_reference()?;
        if !temporary {
            return Ok(Expression::DropFunction(Box::new(node)));
        }
        match self.tree_within(first, self.at, 3, DROP_TEMPORARY_FUNCTION) {
            Some(tree) => {
                self.treed("drop_temporary_function", start);
                Ok(tree)
            }
            None => {
                self.gap("drop_temporary_function", start);
                Ok(Expression::DropFunction(Box::new(node)))
            }
        }
    }

    /// `colDefinition` as a routine parameter: `name type [NOT NULL] [DEFAULT expr] [COMMENT 'x']`.
    fn function_parameter(&mut self) -> Parsing<FunctionParameter> {
        let name: Identifier = self.ident()?;
        let data_type: DataType = self.data_type()?;
        let mut default: Option<Expression> = None;
        let mut comment: Option<(String, Option<Literal>)> = None;
        let mut not_null: Option<bool> = None;
        loop {
            if not_null.is_none() && (self.kw("NOT") || self.is_char('!')) && self.kw_at(1, "NULL")
            {
                not_null = Some(self.is_char('!'));
                self.at += 2;
            } else if (self.kw("NOT") || self.is_char('!')) && self.kw_at(1, "NULL") {
                let start: usize = self.offset();
                self.at += 2;
                self.gap("function_parameter_not_null", start);
            } else if self.eat_kw("DEFAULT") {
                default = Some(self.expression()?);
            } else if self.eat_kw("COMMENT") {
                comment = Some(self.written_string()?);
            } else {
                break;
            }
        }
        Ok(FunctionParameter {
            not_null: not_null.is_some(),
            not_written_as: not_null
                .filter(|bang| *bang)
                .map(|_| OperatorSpelling::Bang),
            name: Some(name),
            data_type,
            mode: None,
            default,
            mode_text: None,
            comment_written: comment.as_ref().and_then(|(_, written)| written.clone()),
            comment: comment.map(|(text, _)| text),
            span: SourceSpan::default(),
        })
    }

    /// `createFunction` and `createUserDefinedFunction` after `CREATE [OR REPLACE] [TEMPORARY]`.
    pub(crate) fn create_function(&mut self, head: Head) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("FUNCTION")?;
        let mut node: CreateFunction = CreateFunction::new(String::new());
        node.or_replace = head.or_replace;
        node.temporary = head.temporary;
        node.temporary_spelling = head.temporary_spelling;
        node.if_not_exists = self.eat_kws(&["IF", "NOT", "EXISTS"]);
        if node.or_replace && node.if_not_exists {
            return Err(self.error_with(
                "CREATE FUNCTION with both IF NOT EXISTS and REPLACE is not allowed",
                self.offset(),
                true,
            ));
        }
        node.name = table(self.multipart_identifier()?);
        if self.eat_kw("AS") {
            node.has_parens = false;
            let (body, written) = self.written_string()?;
            node.body = Some(FunctionBody::StringLiteral(body));
            node.body_written = written;
            if self.eat_kw("USING") {
                node.using_resources = self.comma_list(|parser| {
                    let kind: Identifier = parser.ident()?;
                    let (uri, uri_written) = parser.written_string()?;
                    Ok(FunctionUsingResource {
                        uri_written,
                        kind: kind.name.to_ascii_uppercase(),
                        kind_quoted: kind.quoted,
                        uri,
                    })
                })?;
            }
            self.held("create_function", start);
            return Ok(Expression::CreateFunction(Box::new(node)));
        }
        self.held("create_sql_function", start);
        self.expect_char('(')?;
        if !self.is_char(')') {
            node.parameters = self.comma_list(|parser| parser.function_parameter())?;
        }
        self.expect_char(')')?;
        if self.eat_kw("RETURNS") {
            if self.eat_kw("TABLE") {
                node.is_table_function = true;
                if self.is_char('(') {
                    node.returns_table_parameters =
                        self.parenthesized(|parser| parser.function_parameter())?;
                }
            } else {
                node.return_type = Some(self.data_type()?);
            }
        }
        let mut foreign_only: Option<(&'static str, usize)> = None;
        node = self.routine_characteristics(node, &mut foreign_only)?;
        let returns: usize = self.offset();
        if self.eat_kw("RETURN") {
            let body: Expression = match self.starts_query_at(0) {
                true => self.query()?,
                false => self.expression()?,
            };
            node.body = Some(FunctionBody::Return(body));
        } else {
            let foreign: bool = node
                .language
                .as_deref()
                .is_some_and(|language| language != SQL_LANGUAGE);
            if foreign && self.kw("HANDLER") {
                let handler: usize = self.offset();
                self.at += 1;
                let (handler_text, written) = self.written_string()?;
                node.handler = Some(handler_text);
                node.handler_written = written;
                let scala: bool = node
                    .language
                    .as_deref()
                    .is_some_and(|language| language.eq_ignore_ascii_case(SCALA_LANGUAGE));
                if scala && node.environment.is_empty() {
                    return Err(self.error_with(
                        "Operation not allowed: ENVIRONMENT is required for Scala UDF",
                        handler,
                        true,
                    ));
                }
                if !self.kw("AS") {
                    return Ok(Expression::CreateFunction(Box::new(node)));
                }
            }
            self.expect_kw("AS")?;
            let token = self.expect_token(|token| token.kind == TokenKind::DollarString)?;
            node.body = Some(FunctionBody::DollarQuoted {
                content: token.value,
                tag: None,
            });
        }
        node = self.routine_characteristics(node, &mut foreign_only)?;
        self.sql_function_check(&node, foreign_only, returns)?;
        Ok(Expression::CreateFunction(Box::new(node)))
    }

    /// Refuses a `RETURN` body in another language, and a Python-only clause on a SQL function.
    fn sql_function_check(
        &self,
        node: &CreateFunction,
        foreign_only: Option<(&'static str, usize)>,
        returns: usize,
    ) -> Parsing<()> {
        if !matches!(node.body, Some(FunctionBody::Return(_))) {
            return Ok(());
        }
        let language: Option<&str> = node.language.as_deref();
        let named: Option<&str> = match language {
            Some("PYTHON") => Some("Python"),
            Some(SCALA_LANGUAGE) => Some("Scala"),
            Some("JAVA") => Some("Java"),
            _ => None,
        };
        if let Some(named) = named {
            return Err(self.error_with(
                &format!(
                    "Operation not allowed: Cannot return a SQL function for {named} user defined \
                     functions."
                ),
                returns,
                true,
            ));
        }
        match (
            language.is_none_or(|language| language == SQL_LANGUAGE),
            foreign_only,
        ) {
            (true, Some((clause, at))) => Err(self.error_with(
                &format!(
                    "Operation not allowed: {clause} clause is not supported for SQL user defined \
                     functions."
                ),
                at,
                true,
            )),
            _ => Ok(()),
        }
    }

    /// `routineCharacteristics` and Databricks' own; `foreign_only` keeps the first non-SQL clause.
    fn routine_characteristics(
        &mut self,
        mut node: CreateFunction,
        foreign_only: &mut Option<(&'static str, usize)>,
    ) -> Parsing<CreateFunction> {
        loop {
            let start: usize = self.offset();
            if self.eat_kw("LANGUAGE") {
                let language: String = self
                    .expect_token(|token| token.kind == TokenKind::Word)?
                    .value
                    .to_ascii_uppercase();
                node.language = Some(language);
            } else if self.eat_kw("DETERMINISTIC") {
                node.deterministic = Some(true);
            } else if self.kw("NOT") && self.kw_at(1, "DETERMINISTIC") {
                self.at += 2;
                node.deterministic = Some(false);
            } else if self.eat_kw("COMMENT") {
                let text: Expression = self.string_literal()?;
                node.options.push(property("COMMENT", text));
            } else if self.eat_kws(&["CONTAINS", "SQL"]) {
                node.sql_data_access = Some(SqlDataAccess::ContainsSql);
            } else if self.eat_kws(&["READS", "SQL", "DATA"]) {
                node.sql_data_access = Some(SqlDataAccess::ReadsSqlData);
            } else if self.eat_kws(&["MODIFIES", "SQL", "DATA"]) {
                node.sql_data_access = Some(SqlDataAccess::ModifiesSqlData);
            } else if self.eat_kws(&["NO", "SQL"]) {
                node.sql_data_access = Some(SqlDataAccess::NoSql);
            } else if self.eat_kws(&["DEFAULT", "COLLATION"]) {
                let name: Identifier = self.ident()?;
                node.options
                    .push(property("DEFAULT COLLATION", Expression::Identifier(name)));
            } else if self.eat_kws(&["PARAMETER", "STYLE"]) {
                foreign_only.get_or_insert(("PARAMETER STYLE", start));
                node.parameter_style = Some(self.ident()?.name.to_ascii_uppercase());
            } else if self.eat_kw("SPECIFIC") {
                let name: Identifier = self.ident()?;
                node.options.push(property("SPECIFIC", string(&name.name)));
            } else if self.eat_kws(&["RETURNS", "NULL", "ON", "NULL", "INPUT"]) {
                node.returns_null_on_null_input = Some(true);
            } else if self.eat_kws(&["CALLED", "ON", "NULL", "INPUT"]) {
                node.returns_null_on_null_input = Some(false);
            } else if self.eat_kws(&["SQL", "SECURITY"]) {
                node.security = Some(match self.word_at(0).as_deref() {
                    Some("DEFINER") => FunctionSecurity::Definer,
                    Some("INVOKER") => FunctionSecurity::Invoker,
                    _ => return Err(self.error()),
                });
                self.at += 1;
            } else if self.kw("ENVIRONMENT") && self.char_at(1, '(') {
                self.at += 1;
                node.environment = self.property_list()?;
            } else if self.kw("CREDENTIALS") && self.char_at(1, '(') {
                foreign_only.get_or_insert(("CREDENTIALS", start));
                self.at += 1;
                self.parenthesized(|parser| {
                    parser.multipart_identifier()?;
                    if parser.eat_kw("AS") {
                        parser.ident()?;
                    } else {
                        parser.eat_kw("DEFAULT");
                    }
                    Ok(())
                })?;
                self.gap("function_credentials", start);
            } else if self.kw("SECRETS") && self.char_at(1, '(') {
                foreign_only.get_or_insert(("SECRETS", start));
                self.at += 1;
                self.parenthesized(|parser| parser.multipart_identifier())?;
                self.gap("function_secrets", start);
            } else {
                return Ok(node);
            }
        }
    }
}
