//! Parser statements: dml.

use crate::parser::constants::ALGORITHM;
use crate::parser::constants::DEFINER;
use crate::parser::constants::MERGE_ALL_BY_NAME;
use crate::parser::constants::MERGE_INSERT;
use crate::parser::constants::MERGE_UPDATE;
use crate::parser::constants::SQL;
use crate::parser::constants::TABLE_KEYWORD;
use crate::parser::constants::VOLATILE;
use crate::parser::models::Parser;
use crate::parser::models::ViewModifiers;
use sqlbabel_syntax::expressions::names::models::BooleanLiteral;
use sqlbabel_syntax::expressions::names::models::DefaultKeyword;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::names::models::TableRef;
use sqlbabel_syntax::expressions::operators::models::ConditionalInsert;
use sqlbabel_syntax::expressions::operators::models::MergeAction;
use sqlbabel_syntax::expressions::operators::models::MultitableInserts;
use sqlbabel_syntax::expressions::queries::models::Join;
use sqlbabel_syntax::expressions::queries::models::Subquery;
use sqlbabel_syntax::expressions::queries::models::Where;
use sqlbabel_syntax::expressions::schema_objects::models::FunctionSecurity;
use sqlbabel_syntax::expressions::statements::models::Delete;
use sqlbabel_syntax::expressions::statements::models::Insert;
use sqlbabel_syntax::expressions::statements::models::Paren;
use sqlbabel_syntax::expressions::statements::models::Raw;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::expressions::types::models::Tuple;
use sqlbabel_syntax::tokens::models::SourceSpan;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;

impl Parser {
    /// Parses DELETE, including USING forms and MySQL multi-table deletes.
    pub(crate) fn parse_delete(&mut self) -> Result<Expression> {
        let keyword_span = self.token_range(self.current);
        let delete_token = self.expect_token(TokenType::Delete)?;
        let leading_comments = delete_token.comments;
        let hint = if self.check(TokenType::Hint) {
            Some(self.parse_hint()?)
        } else {
            None
        };

        let mut tables: Vec<TableRef> = Vec::new();
        let mut early_output = None;
        self.check_snowflake_delete_head()?;
        let _has_from = if self.check(TokenType::From) {
            self.skip();
            true
        } else {
            loop {
                let tref = self.parse_table_ref()?;
                tables.push(tref);
                if !self.match_token(TokenType::Comma) {
                    break;
                }
            }
            if self.match_token(TokenType::Output) {
                early_output = Some(self.parse_output_clause()?);
            }
            if self.check(TokenType::From) {
                self.skip();
                true
            } else {
                false
            }
        };

        let has_only = self.match_token(TokenType::Only);
        let mut table = if _has_from {
            self.parse_table_ref()?
        } else {
            if !tables.is_empty() {
                tables.remove(0)
            } else {
                return Err(self.parse_error("Expected table name in DELETE statement"));
            }
        };
        if has_only {
            table.only = true;
        }

        let on_cluster = self.parse_on_cluster_clause()?;

        let mut extra_from_tables: Vec<TableRef> = Vec::new();
        if _has_from
            && tables.is_empty()
            && self.check(TokenType::Comma)
            && !self.check(TokenType::Where)
        {
            while self.match_token(TokenType::Comma) {
                let extra_name = self.expect_identifier_with_quoted()?;
                let extra_ref = TableRef::from_identifier(extra_name);
                extra_from_tables.push(extra_ref);
            }
        }

        let mut tables_from_using = false;
        if !extra_from_tables.is_empty() {
            tables.push(table.clone());
            tables.append(&mut extra_from_tables);
            tables_from_using = true;
        }

        let force_index = if self.match_text_seq(&["FORCE", "INDEX"]) {
            self.expect_token(TokenType::LParen)?;
            let idx_name = self.expect_identifier_with_quoted()?;
            self.expect_token(TokenType::RParen)?;
            Some(idx_name.name)
        } else {
            None
        };

        let (alias, alias_explicit_as) = self.parse_delete_alias(&force_index)?;

        let mut joins = self.parse_joins()?;

        let (using, using_items);
        (using, using_items, joins) = self.parse_delete_using(joins)?;

        let output = if early_output.is_some() {
            early_output
        } else if self.match_token(TokenType::Output) {
            Some(self.parse_output_clause()?)
        } else {
            None
        };

        let where_clause = if self.match_token(TokenType::Where) {
            Some(Where {
                this: self.parse_expression()?,
            })
        } else {
            None
        };

        let order_by = if self.match_keywords(&[TokenType::Order, TokenType::By]) {
            Some(self.parse_order_by()?)
        } else {
            None
        };

        let limit = if self.match_token(TokenType::Limit) {
            Some(self.parse_expression()?)
        } else {
            None
        };

        let returning = if self.match_token(TokenType::Returning) {
            self.parse_select_expressions()?
        } else {
            Vec::new()
        };

        Ok(Expression::Delete(Box::new(Delete {
            top: None,
            in_partition: None,
            keyword_span,
            using_items,
            using_joins: Vec::new(),
            table,
            hint,
            on_cluster,
            alias,
            alias_explicit_as,
            using,
            where_clause,
            output,
            leading_comments,
            with: None,
            limit,
            order_by,
            returning,
            tables,
            tables_from_using,
            joins,
            force_index,
            no_from: !_has_from,
            current_of: None,
            returning_aliases: Vec::new(),
            settings: Vec::new(),
        })))
    }

    fn parse_delete_alias(
        &mut self,
        force_index: &Option<String>,
    ) -> Result<(Option<Identifier>, bool)> {
        Ok(
            if force_index.is_none() && self.match_token(TokenType::As) {
                (Some(self.expect_identifier_with_quoted()?), true)
            } else if self.is_snowflake()
                && self.check(TokenType::Using)
                && self
                    .tokens
                    .get(self.current + 1)
                    .is_none_or(|token| token.token_type == TokenType::Semicolon)
            {
                (Some(Identifier::new(self.advance_text()?)), false)
            } else if force_index.is_none()
                && self.is_identifier_token()
                && !self.check(TokenType::Using)
                && !self.check(TokenType::Where)
                && !self.check(TokenType::Inner)
                && !self.check(TokenType::Left)
                && !self.check(TokenType::Right)
                && !self.check(TokenType::Cross)
                && !self.check(TokenType::Full)
                && !self.check(TokenType::Join)
                && !self.check_identifier("FORCE")
            {
                (Some(self.expect_identifier_with_quoted()?), false)
            } else {
                (None, false)
            },
        )
    }

    /// The tables after DELETE's USING, or, when any is a derived table, every item instead; then the joins after them.
    fn parse_delete_using(
        &mut self,
        joins: Vec<Join>,
    ) -> Result<(Vec<TableRef>, Vec<Expression>, Vec<Join>)> {
        let (items, joins) = self.parse_delete_using_items(joins)?;
        let tables: Option<Vec<TableRef>> = items
            .iter()
            .map(|item| match item {
                Expression::Table(table) => Some((**table).clone()),
                _ => None,
            })
            .collect();
        Ok(match tables {
            Some(tables) => (tables, Vec::new(), joins),
            None => (Vec::new(), items, joins),
        })
    }

    /// The items after DELETE's USING, each a table or a derived table, and the joins after them.
    fn parse_delete_using_items(
        &mut self,
        mut joins: Vec<Join>,
    ) -> Result<(Vec<Expression>, Vec<Join>)> {
        let mut using: Vec<Expression> = Vec::new();
        if self.match_token(TokenType::Using) {
            loop {
                if self.check(TokenType::LParen) {
                    let is_values = self.current + 1 < self.tokens.len()
                        && self.tokens[self.current + 1].token_type == TokenType::Values;
                    let subquery = if is_values {
                        self.skip();
                        let values = self.parse_values()?;
                        self.expect_token(TokenType::RParen)?;
                        Expression::Paren(Box::new(Paren {
                            this: values,
                            trailing_comments: Vec::new(),
                            span: SourceSpan::default(),
                        }))
                    } else if self.is_snowflake()
                        && !matches!(
                            self.tokens
                                .get(self.current + 1)
                                .map(|token| token.token_type),
                            Some(TokenType::Select | TokenType::With | TokenType::LParen)
                        )
                    {
                        return Err(self.parse_error("Expected a query in DELETE USING ( )"));
                    } else {
                        self.parse_primary()?
                    };
                    let using_alias = if self.match_token(TokenType::As) {
                        let token = self.previous();
                        let keyword = match self.source.is_some() {
                            true => self.source_text_range(token.span.start, token.span.end),
                            false => token.text.to_string(),
                        };
                        let alias_name = self.expect_identifier_with_quoted()?;
                        let col_aliases = if self.match_token(TokenType::LParen) {
                            let aliases = self.parse_identifier_list()?;
                            self.expect_token(TokenType::RParen)?;
                            aliases
                        } else {
                            Vec::new()
                        };
                        Some((keyword, alias_name, col_aliases))
                    } else {
                        None
                    };
                    let mut derived = match subquery {
                        Expression::Subquery(derived) => *derived,
                        Expression::Paren(values) => Subquery {
                            row_limit_span: Default::default(),
                            this: values.this,
                            alias: None,
                            column_aliases: Vec::new(),
                            alias_explicit_as: false,
                            alias_keyword: None,
                            order_by: None,
                            limit: None,
                            offset: None,
                            distribute_by: None,
                            sort_by: None,
                            cluster_by: None,
                            lateral: false,
                            modifiers_inside: false,
                            trailing_comments: values.trailing_comments,
                            inferred_type: None,
                            span: values.span,
                            table_sample: None,
                            watermark: None,
                            ctes_outside: false,
                            windows: None,
                        },
                        _ => return Err(self.parse_error("Expected a query in DELETE USING ( )")),
                    };
                    if let Some((keyword, alias_name, col_aliases)) = using_alias {
                        derived.alias = Some(alias_name);
                        derived.alias_explicit_as = true;
                        derived.alias_keyword = Some(keyword);
                        derived.column_aliases = col_aliases;
                    }
                    using.push(Expression::Subquery(Box::new(derived)));
                } else {
                    let using_table = self.expect_identifier_with_quoted()?;
                    let mut using_ref = TableRef::from_identifier(using_table);

                    if self.check_join_keyword() {
                        using.push(Expression::Table(Box::new(using_ref)));
                        let mut using_joins = self.parse_joins()?;
                        joins.append(&mut using_joins);
                        break;
                    }

                    if self.match_token(TokenType::As) {
                        using_ref.alias = Some(self.expect_identifier_with_quoted()?);
                        using_ref.alias_explicit_as = true;
                    } else if self.is_identifier_token()
                        && !self.check(TokenType::Comma)
                        && !self.check(TokenType::Where)
                    {
                        using_ref.alias = Some(self.expect_identifier_with_quoted()?);
                    }
                    using.push(Expression::Table(Box::new(using_ref)));
                }
                if !self.match_token(TokenType::Comma) {
                    break;
                }
            }
        }
        Ok((using, joins))
    }

    /// Skips LOCAL or GLOBAL before TEMP, TEMPORARY or VOLATILE, then VOLATILE before TABLE or FILE FORMAT; whether it skipped VOLATILE, which makes the object temporary.
    fn match_snowflake_temporary_scope(&mut self) -> bool {
        let scoped = matches!(
            self.snowflake_word_at(0).as_deref(),
            Some("LOCAL" | "GLOBAL")
        ) && matches!(
            self.snowflake_word_at(1).as_deref(),
            Some("TEMP" | "TEMPORARY" | "VOLATILE")
        );
        if scoped {
            self.skip();
        }
        let volatile = self.snowflake_word_at(0).as_deref() == Some(VOLATILE)
            && (self.snowflake_word_at(1).as_deref() == Some(TABLE_KEYWORD)
                || (self.snowflake_word_at(1).as_deref() == Some("FILE")
                    && self.snowflake_word_at(2).as_deref() == Some("FORMAT")));
        if volatile {
            self.skip();
        }
        volatile
    }

    /// The uppercase text of the token `offset` tokens ahead, if there is one.
    fn snowflake_word_at(&self, offset: usize) -> Option<String> {
        self.tokens
            .get(self.current + offset)
            .map(|token| token.text.to_ascii_uppercase())
    }

    /// Parse a CREATE statement
    pub(crate) fn parse_create(&mut self) -> Result<Expression> {
        let create_pos = self.current;
        let define = self.is_snowflake() && self.check(TokenType::Define);
        let create_token = if define {
            self.advance()?
        } else {
            self.expect_token(TokenType::Create)?
        };
        let leading_comments = create_token.comments;

        let or_replace = !define && self.match_keywords(&[TokenType::Or, TokenType::Replace]);
        let or_alter = define || (!or_replace && self.match_text_seq(&["OR", "ALTER"]));
        if self.is_snowflake() && self.check(TokenType::Or) {
            return Err(self.parse_error("Expected REPLACE or ALTER after CREATE OR"));
        }
        if self.is_snowflake() {
            if let Some(create) = self.parse_snowflake_create_properties(or_replace, or_alter)? {
                return Ok(create);
            }
            if let Some(create) = self.parse_snowflake_create_body_policy(or_replace, or_alter)? {
                return Ok(create);
            }
            if let Some(create) = self.parse_snowflake_create_data_metric_function(
                if define { "DEFINE" } else { "CREATE" },
                or_replace,
                or_alter && !define,
            )? {
                return Ok(create);
            }
            if let Some(view) = self.parse_snowflake_create_view(or_replace, or_alter)? {
                return Ok(view);
            }
        }

        let hana_modifier: Option<String> = None;
        let volatile = self.is_snowflake() && self.match_snowflake_temporary_scope();
        let temporary = volatile
            || hana_modifier
                .as_ref()
                .is_some_and(|m| m.contains("TEMPORARY"))
            || self.match_token(TokenType::Temporary);

        let materialized = self.match_token(TokenType::Materialized);

        let (algorithm, definer, security) = self.parse_create_view_options()?;

        let secure = self.match_identifier("SECURE");
        let aggregate = self.is_snowflake()
            && self.check_identifier("AGGREGATE")
            && self.check_next(TokenType::Function)
            && self.match_identifier("AGGREGATE");

        let table_modifier: Option<String> = self.parse_create_table_modifier(hana_modifier);

        if table_modifier.as_deref() == Some("DICTIONARY") {
            return self.parse_create_table(
                or_replace,
                temporary,
                leading_comments,
                table_modifier.as_deref(),
            );
        }

        if self.is_snowflake() && !or_alter && !temporary && !materialized && !secure {
            if let Some(create) =
                self.parse_snowflake_create_from(or_replace, table_modifier.as_deref())?
            {
                return Ok(create);
            }
        }
        if self.is_snowflake() && !or_alter && !materialized && !secure {
            if let Some(create) =
                self.parse_snowflake_create_clone(or_replace, temporary, table_modifier.as_deref())?
            {
                return Ok(create);
            }
        }
        let transient_kind = self.is_snowflake()
            && table_modifier.as_deref() == Some("TRANSIENT")
            && (self.check_identifier("ICEBERG") || self.check_identifier("DYNAMIC"))
            && self.check_next(TokenType::Table);
        let table_modifier = match transient_kind {
            true => Some(self.advance_text()?.to_ascii_uppercase()),
            false => table_modifier,
        };

        match self.peek().token_type {
            TokenType::Table => {
                if self.current + 2 < self.tokens.len()
                    && self.tokens[self.current + 1].token_type == TokenType::Function
                    && matches!(
                        self.tokens[self.current + 2].token_type,
                        TokenType::Var | TokenType::Identifier | TokenType::QuotedIdentifier
                    )
                {
                    self.skip();
                    return self.parse_create_function(or_replace, or_alter, temporary, true);
                }
                let modifier = if materialized {
                    Some("MATERIALIZED")
                } else {
                    table_modifier.as_deref()
                };
                let table_start = self.current;
                if self.is_snowflake() && !secure && !materialized {
                    if let Some(table) = self.parse_snowflake_modified_table(
                        (create_pos, table_start),
                        or_replace,
                        (modifier, define),
                    ) {
                        return table;
                    }
                }
                let mut parsed =
                    self.parse_create_table(or_replace, temporary, leading_comments, modifier);
                self.keep_temporary_spelling(&mut parsed, temporary, table_start);
                let checkable =
                    !define && !secure && matches!(modifier, None | Some("TRANSIENT" | "HYBRID"));
                self.keep_snowflake_create_table(
                    parsed,
                    (create_pos, table_start),
                    or_replace,
                    checkable,
                )
            }
            TokenType::Dictionary => {
                self.parse_create_table(or_replace, temporary, leading_comments, Some("DICTIONARY"))
            }
            TokenType::View => self.parse_create_view(ViewModifiers {
                or_replace,
                or_alter,
                materialized,
                temporary,
                algorithm,
                definer,
                security,
                secure,
            }),
            TokenType::Unique => {
                self.skip();
                let clustered = if self.check_identifier("CLUSTERED") {
                    self.skip();
                    Some("CLUSTERED".to_string())
                } else if self.check_identifier("NONCLUSTERED") {
                    self.skip();
                    Some("NONCLUSTERED".to_string())
                } else {
                    None
                };
                if self.check_identifier("COLUMNSTORE") {
                    self.skip();
                    let clustered = clustered
                        .map(|c| format!("{} COLUMNSTORE", c))
                        .or_else(|| Some("COLUMNSTORE".to_string()));
                    self.parse_create_index_with_clustered(true, clustered)
                } else {
                    self.parse_create_index_with_clustered(true, clustered)
                }
            }
            TokenType::Index => self
                .parse_create_index_with_clustered(false, None)
                .map(|index| match index {
                    Expression::CreateIndex(mut created) => {
                        created.or_replace = or_replace;
                        Expression::CreateIndex(created)
                    }
                    other => other,
                }),
            TokenType::Schema => self.parse_create_schema(leading_comments, or_replace),
            TokenType::Database => self.parse_create_database(or_replace),
            TokenType::Function => self
                .parse_create_function(or_replace, or_alter, temporary, false)
                .map(|function| {
                    let external = table_modifier.as_deref() == Some("EXTERNAL");
                    let mut function =
                        with_routine_modifiers(function, secure, temporary, external);
                    if let Expression::CreateFunction(create) = &mut function {
                        create.aggregate = aggregate;
                    }
                    function
                }),
            TokenType::Procedure => match self.parse_scoped_temp_table(or_replace, or_alter)? {
                Some(table) => Ok(table),
                None => self
                    .parse_create_procedure(or_replace, or_alter)
                    .map(|procedure| with_routine_modifiers(procedure, secure, temporary, false)),
            },
            TokenType::Sequence => self.parse_create_sequence(temporary, or_replace, or_alter),
            TokenType::Trigger => {
                self.parse_create_trigger(or_replace, or_alter, false, create_pos)
            }
            TokenType::Constraint => {
                self.skip();
                self.parse_create_trigger(or_replace, or_alter, true, create_pos)
            }
            TokenType::Type => self.parse_create_type(or_replace),
            TokenType::Domain => self.parse_create_domain(),
            _ => self.parse_create_other_object(materialized, or_replace, or_alter, temporary),
        }
    }

    fn parse_create_other_object(
        &mut self,
        materialized: bool,
        or_replace: bool,
        or_alter: bool,
        temporary: bool,
    ) -> Result<Expression> {
        if self.is_snowflake() && !materialized {
            if let Some(create) =
                self.parse_snowflake_create_stage_or_format(or_replace, or_alter, temporary)?
            {
                return Ok(create);
            }
        }
        if self.check_identifier("CLUSTERED") || self.check_identifier("NONCLUSTERED") {
            let clustered_text = self.advance_text()?.to_ascii_uppercase();
            let clustered = if self.check_identifier("COLUMNSTORE") {
                self.skip();
                Some(format!("{} COLUMNSTORE", clustered_text))
            } else {
                Some(clustered_text)
            };
            return self.parse_create_index_with_clustered(false, clustered);
        }
        if self.check_identifier("COLUMNSTORE") && {
            let pos = self.current;

            pos + 1 < self.tokens.len() && self.tokens[pos + 1].token_type == TokenType::Index
        } {
            self.skip();
            return self.parse_create_index_with_clustered(
                false,
                Some("NONCLUSTERED COLUMNSTORE".to_string()),
            );
        }
        if self.check_identifier("TAG") {
            return self.parse_create_tag(or_replace);
        }
        if self.check_identifier("STAGE") {
            return self.parse_create_stage(or_replace, temporary);
        }
        if self.check_identifier("STREAM") {
            return self.parse_create_stream(or_replace);
        }
        if self.check_identifier("TASK") {
            return self.parse_create_task(or_replace, or_alter);
        }
        if (self.check_identifier("FILE") || self.check(TokenType::File)) && {
            let next = self.current + 1;
            next < self.tokens.len() && (self.tokens[next].text.eq_ignore_ascii_case("FORMAT"))
        } {
            return self.parse_create_file_format(or_replace, temporary);
        }
        if self.check_identifier("SYNONYM") {
            self.skip();
            let name = self.parse_table_ref()?;
            self.expect_token(TokenType::For)?;
            let target = self.parse_table_ref()?;
            return Ok(Expression::CreateSynonym(Box::new(
                sqlbabel_syntax::expressions::schema_objects::models::CreateSynonym {
                    name,
                    target,
                },
            )));
        }
        if self.check_identifier("STREAMING") || self.check_identifier("LIVE") {
            let start = self.current;
            while !self.is_at_end() && !self.check(TokenType::Semicolon) {
                self.skip();
            }
            let sql = self.tokens_to_sql(start, self.current);
            let mut prefix = String::from("CREATE");
            if or_replace {
                prefix.push_str(" OR REPLACE");
            }
            prefix.push(' ');
            prefix.push_str(&sql);
            return Ok(Expression::Raw(Raw { sql: prefix }));
        }
        {
            if self.is_snowflake()
                && self.tokens.get(self.current + 1).is_some_and(|t| {
                    ["CLONE", "FROM", "AS", "USING", "LIKE", "ON", "("]
                        .iter()
                        .any(|word| t.text.eq_ignore_ascii_case(word))
                })
            {
                return Err(self.parse_error("Expected an object kind and a name"));
            }
            if self.is_snowflake() {
                self.check_snowflake_create_kind()?;
                self.check_opaque_statement(true)?;
                if let Some(create) = self.parse_opaque_create(or_replace, or_alter)? {
                    return Ok(create);
                }
            }
            let start = self.current;
            while !self.is_at_end() && !self.check(TokenType::Semicolon) {
                self.skip();
            }
            let sql = self.tokens_to_sql(start, self.current);
            let mut prefix = String::from("CREATE");
            if or_replace {
                prefix.push_str(" OR REPLACE");
            }
            if temporary {
                prefix.push_str(" TEMPORARY");
            }
            if materialized {
                prefix.push_str(" MATERIALIZED");
            }
            prefix.push(' ');
            prefix.push_str(&sql);
            Ok(Expression::Raw(Raw { sql: prefix }))
        }
    }

    /// Refuse a Snowflake CREATE with no kind before its name, a partial kind, IF not starting IF NOT EXISTS after the kind, or an APPLICATION with no source, as recorded syntax errors (errno 1003).
    fn check_snowflake_create_kind(&self) -> Result<()> {
        let token_type_at = |offset: usize| {
            self.tokens
                .get(self.current + offset)
                .map(|token| token.token_type)
        };
        let ends_at = |offset: usize| {
            token_type_at(offset).is_none_or(|token_type| token_type == TokenType::Semicolon)
        };
        if ends_at(1) {
            return Err(self.parse_error("Expected an object kind and a name"));
        }
        if token_type_at(1) == Some(TokenType::If)
            && !matches!(token_type_at(2), Some(TokenType::Not | TokenType::Exists))
        {
            return Err(self.parse_error("Expected IF NOT EXISTS after the object kind"));
        }
        if token_type_at(2) == Some(TokenType::Eq) {
            let property = self.tokens[self.current + 1].text.to_ascii_uppercase();
            return Err(self.parse_error(format!(
                "Expected an object kind and its name before the property {property}"
            )));
        }
        let partial = self.check_identifier("PROFILE")
            || self.check_identifier("METRIC")
            || self.check_identifier("POLICY")
            || self.check_identifier("PROJECT")
            || (self.check_identifier("PACKAGES") && !self.check_next_identifier("POLICY"));
        if partial {
            return Err(self.parse_error("Expected a complete object kind"));
        }
        if self.check_identifier("APPLICATION")
            && !self.check_next_identifier("PACKAGE")
            && !self.check_next_identifier("ROLE")
            && ends_at(2)
        {
            return Err(self.parse_error("Expected FROM after the application name"));
        }
        Ok(())
    }

    fn parse_create_view_options(
        &mut self,
    ) -> Result<(Option<String>, Option<String>, Option<FunctionSecurity>)> {
        let mut algorithm: Option<String> = None;
        let mut definer: Option<String> = None;
        let mut security: Option<FunctionSecurity> = None;

        while self.match_identifier("ALGORITHM")
            || self.match_identifier("DEFINER")
            || self.match_identifier("SQL")
        {
            let option_name = self.previous_text().to_ascii_uppercase();

            if option_name == ALGORITHM && self.match_token(TokenType::Eq) {
                let value = self.expect_identifier_or_keyword()?;
                algorithm = Some(value.to_ascii_uppercase());
            } else if option_name == DEFINER && self.match_token(TokenType::Eq) {
                let mut definer_value = String::new();
                while !self.is_at_end()
                    && !self.check(TokenType::View)
                    && !self.check_identifier("ALGORITHM")
                    && !self.check_identifier("DEFINER")
                    && !self.check_identifier("SQL")
                    && !self.check_identifier("SECURITY")
                {
                    definer_value.push_str(&self.advance_text()?);
                }
                definer = Some(definer_value);
            } else if option_name == SQL && self.match_identifier("SECURITY") {
                if self.match_identifier("DEFINER") {
                    security = Some(FunctionSecurity::Definer);
                } else if self.match_identifier("INVOKER") {
                    security = Some(FunctionSecurity::Invoker);
                }
            }
        }
        Ok((algorithm, definer, security))
    }

    fn parse_create_table_modifier(&mut self, hana_modifier: Option<String>) -> Option<String> {
        if hana_modifier.is_some() {
            hana_modifier
        } else if self.check_identifier("DYNAMIC") {
            self.skip();
            Some("DYNAMIC".to_string())
        } else if self.check_identifier("ICEBERG") {
            self.skip();
            Some("ICEBERG".to_string())
        } else if self.check_identifier("EXTERNAL")
            && (!self.is_snowflake()
                || self.check_next(TokenType::Table)
                || self.check_next(TokenType::Function))
        {
            self.skip();
            Some("EXTERNAL".to_string())
        } else if self.check_identifier("HYBRID") {
            self.skip();
            Some("HYBRID".to_string())
        } else if self.check_identifier("TRANSIENT") {
            self.skip();
            Some("TRANSIENT".to_string())
        } else if self.check_identifier("UNLOGGED") {
            self.skip();
            Some("UNLOGGED".to_string())
        } else if self.check_identifier("DICTIONARY") || self.check(TokenType::Dictionary) {
            self.skip();
            Some("DICTIONARY".to_string())
        } else {
            None
        }
    }

    /// In Snowflake every DECLARE opens a scripting block; there is no standalone DECLARE.
    pub(crate) fn check_snowflake_scripting_block(&self) -> bool {
        self.check(TokenType::Declare)
    }

    /// The structured block, parsed by its own owner.
    pub(crate) fn parse_raw_scripting_block(&mut self) -> Result<Expression> {
        self.parse_scripting_block()
    }

    /// Parses Oracle INSERT ALL|FIRST [WHEN cond THEN] INTO table ... multi-table inserts.
    pub(crate) fn parse_multitable_inserts(
        &mut self,
        leading_comments: Vec<String>,
        overwrite: bool,
    ) -> Result<Option<Expression>> {
        let kind = self.previous_text().to_ascii_uppercase();

        let mut expressions: Vec<Expression> = Vec::new();

        loop {
            let condition = if self.match_token(TokenType::When) {
                if self.check(TokenType::Then) {
                    return Err(self.parse_error("Expected a condition after WHEN"));
                }
                let cond = self.parse_or()?;
                self.expect_token(TokenType::Then)?;
                Some(cond)
            } else {
                None
            };

            let is_else = self.match_token(TokenType::Else);

            if !self.match_token(TokenType::Into) {
                if condition.is_some() || is_else || expressions.is_empty() {
                    return Err(self.parse_error("Expected INTO and a target table"));
                }
                break;
            }

            let table_ref = if self.is_snowflake() {
                self.parse_object_name()?
            } else if let Some(Expression::Table(t)) = self.parse_table_parts()? {
                *t
            } else {
                TableRef::new("")
            };

            let columns = if self.match_token(TokenType::LParen) {
                let cols = self.parse_identifier_list()?;
                self.expect_token(TokenType::RParen)?;
                cols
            } else {
                Vec::new()
            };

            let values = if self.match_token(TokenType::Values) {
                self.expect_token(TokenType::LParen)?;
                let row = self.parse_into_clause_values()?;
                self.expect_token(TokenType::RParen)?;
                vec![row]
            } else {
                Vec::new()
            };

            let insert_expr = Expression::Insert(Box::new(Insert {
                top: None,
                no_into: false,
                keyword_span: Default::default(),
                column_targets: Vec::new(),
                table: table_ref,
                columns,
                values,
                query: None,
                overwrite: false,
                partition: Vec::new(),
                directory: None,
                returning: Vec::new(),
                output: None,
                on_conflict: None,
                leading_comments: Vec::new(),
                if_exists: false,
                with: None,
                ignore: false,
                source_alias: None,
                alias: None,
                alias_explicit_as: false,
                default_values: false,
                by_name: false,
                conflict_action: None,
                is_replace: false,
                replace_where: None,
                source: None,
                hint: None,
                function_target: None,
                partition_by: None,
                settings: Vec::new(),
                overriding: None,
                returning_aliases: Vec::new(),
                schema_evolution: false,
                replace_on: None,
                replace_using: Vec::new(),
                table_keyword: false,
                on_conflict_chain: Vec::new(),
                by_position: false,
            }));

            let conditional_insert = Expression::ConditionalInsert(Box::new(ConditionalInsert {
                this: Box::new(insert_expr),
                expression: condition.map(Box::new),
                else_: if is_else {
                    Some(Box::new(Expression::Boolean(BooleanLiteral {
                        value: true,
                    })))
                } else {
                    None
                },
            }));

            expressions.push(conditional_insert);
        }

        let source = self.parse_statement()?;

        Ok(Some(Expression::MultitableInserts(Box::new(
            MultitableInserts {
                kind,
                expressions,
                source: Some(Box::new(source)),
                leading_comments,
                overwrite,
            },
        ))))
    }

    /// A multi-table intoClause's VALUES items: an expression or the DEFAULT keyword, each.
    fn parse_into_clause_values(&mut self) -> Result<Vec<Expression>> {
        let mut values: Vec<Expression> = Vec::new();
        loop {
            let ends_item = self.peek_nth(1).is_some_and(|next| {
                matches!(next.token_type, TokenType::Comma | TokenType::RParen)
            });
            if self.check(TokenType::Default) && ends_item {
                self.skip();
                values.push(Expression::DefaultKeyword(DefaultKeyword));
            } else {
                values.push(self.parse_expression()?);
            }
            if !self.match_token(TokenType::Comma) {
                return Ok(values);
            }
        }
    }
}

/// Records SECURE, TEMPORARY and EXTERNAL on a created function or procedure, which are read before its kind.
fn with_routine_modifiers(
    mut routine: Expression,
    secure: bool,
    temporary: bool,
    external: bool,
) -> Expression {
    match &mut routine {
        Expression::CreateFunction(create) => {
            create.secure = secure;
            create.external = external;
        }
        Expression::CreateProcedure(create) => {
            create.secure = secure;
            create.temporary = temporary;
        }
        _ => {}
    }
    routine
}

impl Parser {
    /// A MERGE action from its parts: typed in Snowflake, else the keyword alone or a tuple of parts.
    pub(crate) fn merge_action_node(
        &self,
        elements: Vec<Expression>,
        column_list: bool,
    ) -> Expression {
        let legacy = |mut elements: Vec<Expression>| match elements.len() {
            1 => elements.remove(0),
            _ => Expression::Tuple(Box::new(Tuple {
                expressions: elements,
            })),
        };
        if !self.is_snowflake() {
            return legacy(elements);
        }
        let mut action = MergeAction {
            kind: String::new(),
            all_by_name: false,
            columns: Vec::new(),
            values: Vec::new(),
            set: Vec::new(),
            condition: None,
            set_trailing_comma: false,
            by_name: false,
        };
        let mut column_list = column_list;
        for (position, element) in elements.iter().enumerate() {
            match element {
                Expression::Var(var) if position == 0 => action.kind = var.this.clone(),
                Expression::Var(var) if var.this == MERGE_ALL_BY_NAME => action.all_by_name = true,
                Expression::Where(clause) => action.condition = Some(clause.this.clone()),
                Expression::Tuple(tuple) if action.kind == MERGE_UPDATE => {
                    for assignment in &tuple.expressions {
                        let Expression::Eq(assignment) = assignment else {
                            return legacy(elements);
                        };
                        action
                            .set
                            .push((assignment.left.clone(), assignment.right.clone()));
                    }
                }
                Expression::Tuple(tuple) if column_list => {
                    action.columns = tuple.expressions.clone();
                    column_list = false;
                }
                Expression::Tuple(tuple) if action.kind == MERGE_INSERT => {
                    action.values = tuple.expressions.clone();
                }
                _ => return legacy(elements),
            }
        }
        Expression::MergeAction(Box::new(action))
    }
}
