//! Parser ddl: a Snowflake CREATE TABLE the table model cannot hold, such as one with column or table policies, checked against its grammar.

use crate::parser::_helpers::ddl::snowflake_alter::named_property;
use crate::parser::_helpers::ddl::snowflake_alter::property;
use crate::parser::_helpers::ddl::snowflake_alter::with_keyword;
use crate::parser::_helpers::ddl::snowflake_external_table::{lacks_property, policy_property};
use crate::parser::constants::{
    COMMENT, FOREIGN_KEY, PARTITION_BY, SNOWFLAKE_DYNAMIC_TABLE_KEYS,
    SNOWFLAKE_DYNAMIC_TABLE_REQUIRED, SNOWFLAKE_ICEBERG_TABLE_KEYS, SNOWFLAKE_TABLE_PROPERTY_KEYS,
};
use crate::parser::models::{Constraint, Parser};
use sqlbabel_syntax::expressions::columns::models::{
    ColumnConstraint, ColumnDef, ComputedColumn, ConstraintModifiers, ForeignKeyRef,
    MaskingPolicyColumnConstraint, MatchType, ProjectionPolicyColumnConstraint, ReferentialAction,
    TableConstraint,
};
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::operators::models::BinaryOp;
use sqlbabel_syntax::expressions::schema_objects::models::{CreateObject, ObjectProperty};
use sqlbabel_syntax::expressions::statements::models::Var;
use sqlbabel_syntax::expressions::tables::models::{ConstraintType, Tags};
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::expressions::types::models::{DataType, Tuple};
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;
use sqlbabel_syntax::traversal::types::ExpressionWalk;

/// The Snowflake table kinds the table grammar checks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SnowflakeTableKind {
    Table,
    Iceberg,
    Dynamic,
}

impl SnowflakeTableKind {
    fn name(self) -> &'static str {
        match self {
            Self::Table => "TABLE",
            Self::Iceberg => "ICEBERG TABLE",
            Self::Dynamic => "DYNAMIC TABLE",
        }
    }

    /// Whether `key` is a `<key> = <value>` property of this kind.
    fn takes_key(self, key: &str) -> bool {
        let own: &[&str] = match self {
            Self::Table => &[],
            Self::Iceberg => SNOWFLAKE_ICEBERG_TABLE_KEYS,
            Self::Dynamic => SNOWFLAKE_DYNAMIC_TABLE_KEYS,
        };
        SNOWFLAKE_TABLE_PROPERTY_KEYS.contains(&key) || own.contains(&key)
    }
}

impl Parser {
    /// A Snowflake CREATE TABLE (CREATE and TABLE at the given positions) the table parser could not finish, or any CREATE OR ALTER TABLE (the table model has no OR ALTER), built from its grammar when that holds.
    pub(crate) fn keep_snowflake_create_table(
        &mut self,
        parsed: Result<Expression>,
        (create_start, table_start): (usize, usize),
        or_replace: bool,
        checkable: bool,
    ) -> Result<Expression> {
        let finished = self.is_at_end() || self.check(TokenType::Semicolon);
        let or_alter = self.tokens[create_start..table_start]
            .windows(2)
            .any(|pair| {
                pair[0].text.eq_ignore_ascii_case("OR")
                    && pair[1].text.eq_ignore_ascii_case("ALTER")
            });
        let parsed = match parsed {
            Ok(table) if finished && (!checkable || !holds_raw(&table)) && !or_alter => {
                return Ok(table)
            }
            _ if !self.is_snowflake() || !checkable => return parsed,
            parsed => parsed,
        };
        let end = self.current;
        self.current = table_start;
        let Ok(table) = self.parse_snowflake_create_table(
            or_replace,
            SnowflakeTableKind::Table,
            self.tokens[create_start].token_type == TokenType::Define,
        ) else {
            self.current = table_start;
            if let Ok(Some(table)) = self.parse_located_table(or_replace) {
                return Ok(self.finish_snowflake_table(table, (create_start, table_start)));
            }
            self.current = end;
            return parsed;
        };
        Ok(self.finish_snowflake_table(table, (create_start, table_start)))
    }

    /// A Snowflake CREATE ICEBERG TABLE or DYNAMIC TABLE, or a DEFINE of a table (CREATE or DEFINE and TABLE at the given positions), checked against its grammar; None for any other modifier and outside the faithful Snowflake modes.
    pub(crate) fn parse_snowflake_modified_table(
        &mut self,
        (create_start, table_start): (usize, usize),
        or_replace: bool,
        (modifier, define): (Option<&str>, bool),
    ) -> Option<Result<Expression>> {
        let kind = match modifier {
            Some("ICEBERG") => SnowflakeTableKind::Iceberg,
            Some("DYNAMIC") => SnowflakeTableKind::Dynamic,
            None | Some("TRANSIENT") if define => SnowflakeTableKind::Table,
            _ => return None,
        };
        if !self.applies_snowflake_context_rules()
            || self.check_next_identifier("CLONE")
            || self.tokens.get(self.current + 2).is_some_and(|token| {
                token.text.eq_ignore_ascii_case("CLONE") || token.text.eq_ignore_ascii_case("FROM")
            })
        {
            return None;
        }
        let or_alter = self.tokens[create_start..table_start]
            .iter()
            .any(|token| token.text.eq_ignore_ascii_case("ALTER"));
        if or_alter && kind == SnowflakeTableKind::Iceberg {
            return Some(Err(
                self.parse_error("CREATE OR ALTER ICEBERG TABLE is not supported")
            ));
        }
        Some(
            self.parse_snowflake_create_table(or_replace, kind, define)
                .map(|table| self.finish_snowflake_table(table, (create_start, table_start))),
        )
    }

    /// The table with OR ALTER and the modifier words between CREATE and TABLE, less its kind's own word.
    fn finish_snowflake_table(
        &self,
        mut table: CreateObject,
        (create_start, table_start): (usize, usize),
    ) -> Expression {
        let words: Vec<String> = self.tokens[create_start + 1..table_start]
            .iter()
            .map(|token| token.text.to_ascii_uppercase())
            .collect();
        let define = self.tokens[create_start].token_type == TokenType::Define;
        table.or_alter = define || words.windows(2).any(|pair| pair == ["OR", "ALTER"]);
        let modifier: Vec<&str> = words
            .iter()
            .map(String::as_str)
            .filter(|word| !matches!(*word, "OR" | "REPLACE" | "ALTER" | "ICEBERG" | "DYNAMIC"))
            .collect();
        table.modifier = (!modifier.is_empty()).then(|| modifier.join(" "));
        Expression::CreateObject(Box::new(table))
    }

    /// A Snowflake CREATE TABLE of `kind`, or a DEFINE when `define`, from its TABLE word to the end of the statement.
    fn parse_snowflake_create_table(
        &mut self,
        or_replace: bool,
        kind: SnowflakeTableKind,
        define: bool,
    ) -> Result<CreateObject> {
        self.expect_token(TokenType::Table)?;
        let if_not_exists = self.check(TokenType::If);
        if if_not_exists {
            if !self.match_keywords(&[TokenType::If, TokenType::Not, TokenType::Exists]) {
                return Err(self.parse_error("Expected IF NOT EXISTS"));
            }
            if or_replace && kind != SnowflakeTableKind::Iceberg {
                return Err(self.parse_error("OR REPLACE and IF NOT EXISTS cannot be combined"));
            }
        }
        let name = self.parse_iceberg_object_name()?;
        let dynamic = kind == SnowflakeTableKind::Dynamic;
        let like = !dynamic && self.match_token(TokenType::Like);
        let template = kind == SnowflakeTableKind::Table
            && !like
            && self.match_text_seq(&["USING", "TEMPLATE"]);
        let columns = !like && !template && self.check(TokenType::LParen);
        let mut untyped = false;
        let mut operands: Vec<Expression> = Vec::new();
        let mut properties: Vec<ObjectProperty> = Vec::new();
        let mut constraints: Vec<TableConstraint> = Vec::new();
        if like {
            let source = self.parse_iceberg_object_name()?;
            self.reject_reserved_table_ref(&source)?;
            operands.push(Expression::Table(Box::new(source)));
        } else if template {
            operands.push(self.parse_external_template()?);
        } else if columns {
            let (elements, table_constraints, missing_type) =
                self.parse_checked_table_elements(define)?;
            untyped = missing_type;
            operands.push(Expression::Tuple(Box::new(Tuple {
                expressions: elements,
            })));
            constraints = table_constraints;
        }
        while !self.is_at_end()
            && !self.check(TokenType::Semicolon)
            && !self.check(TokenType::As)
            && !(dynamic && self.check_text_seq(&["REFRESH", "USING"]))
        {
            properties.extend(self.parse_checked_table_property(kind)?);
        }
        if dynamic && lacks_property(&properties, SNOWFLAKE_DYNAMIC_TABLE_REQUIRED) {
            return Err(self.parse_error("Expected TARGET_LAG and WAREHOUSE"));
        }
        let refresh = dynamic && self.match_text_seq(&["REFRESH", "USING"]);
        if refresh {
            self.expect_token(TokenType::LParen)?;
            if !self.check(TokenType::Insert) {
                return Err(self.parse_error("Expected INSERT in REFRESH USING ( )"));
            }
            operands.push(self.parse_statement()?);
            self.expect_token(TokenType::RParen)?;
        }
        let query = !refresh && !like && !template && self.match_token(TokenType::As);
        if query {
            if !self.check(TokenType::Select) && !self.check(TokenType::With) {
                return Err(self.parse_error("Expected a query after AS"));
            }
            operands.push(self.parse_statement()?);
        }
        if dynamic && !query && !refresh {
            return Err(self.parse_error("Expected AS or REFRESH USING"));
        }
        let iceberg = kind == SnowflakeTableKind::Iceberg;
        let partitioned = properties
            .iter()
            .any(|property| property.kind == PARTITION_BY);
        if iceberg && partitioned && !columns {
            return Err(self.parse_error("PARTITION BY needs the table's columns"));
        }
        if !iceberg && !like && !template && !columns && !query && !refresh {
            return Err(self.parse_error("Expected columns, LIKE or AS"));
        }
        if untyped && !query {
            return Err(self.parse_error("Expected a data type"));
        }
        if !self.is_at_end() && !self.check(TokenType::Semicolon) {
            return Err(self.parse_error("Expected the end of the statement"));
        }
        let source = match (like, template, query, refresh) {
            (true, ..) => "LIKE",
            (_, true, ..) => "USING TEMPLATE",
            (_, _, true, _) => "AS",
            (.., true) => "REFRESH USING",
            _ => "",
        };
        Ok(CreateObject {
            kind: kind.name().to_owned(),
            modifier: None,
            or_replace,
            or_alter: false,
            if_not_exists,
            name,
            source: source.to_owned(),
            operands,
            properties,
            constraints,
            ..Default::default()
        })
    }

    /// `( <column or constraint> [ , ... ] )`: the columns, the typed out-of-line constraints, and whether a column has no data type; a DEFINE (`define`) also takes a reference without FOREIGN KEY.
    fn parse_checked_table_elements(
        &mut self,
        define: bool,
    ) -> Result<(Vec<Expression>, Vec<TableConstraint>, bool)> {
        self.expect_token(TokenType::LParen)?;
        let mut columns: Vec<Expression> = Vec::new();
        let mut constraints: Vec<TableConstraint> = Vec::new();
        let mut untyped = false;
        loop {
            let constraint = self.check(TokenType::Constraint)
                || self.check(TokenType::Unique)
                || self.check(TokenType::PrimaryKey)
                || self.check(TokenType::ForeignKey)
                || self.check(TokenType::Check);
            let keyless_reference =
                define && (self.check(TokenType::LParen) || self.check(TokenType::References));
            if constraint {
                constraints.push(table_constraint(self.parse_checked_constraint(false)?)?);
            } else if keyless_reference {
                constraints.push(table_constraint(self.parse_keyless_reference()?)?);
            } else {
                let column = self.parse_checked_table_column()?;
                untyped |= column.no_type;
                columns.push(Expression::ColumnDef(Box::new(column)));
            }
            if !self.match_token(TokenType::Comma) {
                break;
            }
        }
        self.expect_token(TokenType::RParen)?;
        Ok((columns, constraints, untyped))
    }

    /// `<name> [<type>] [<column option> ...]`; `no_type` marks a missing type, and an untyped column takes no DEFAULT.
    pub(super) fn parse_checked_table_column(&mut self) -> Result<ColumnDef> {
        let name = self.parse_external_name()?;
        let untyped = self.check(TokenType::Comma)
            || self.check(TokenType::RParen)
            || self.check(TokenType::With)
            || self.check(TokenType::Comment)
            || self.check_text_seq(&["MASKING", "POLICY"])
            || self.check_text_seq(&["PROJECTION", "POLICY"])
            || self.check_text_seq(&["TAG"]);
        let mut column = ColumnDef::new("", DataType::Unknown);
        column.name = name;
        column.no_type = untyped;
        if !untyped {
            if self.check(TokenType::String) || self.check(TokenType::Default) {
                return Err(self.parse_error("Expected a data type"));
            }
            column.data_type = self.parse_data_type()?;
        }
        while !self.check(TokenType::Comma)
            && !self.check(TokenType::RParen)
            && !self.check(TokenType::Semicolon)
            && !self.is_at_end()
        {
            column = self.parse_checked_column_option(column)?;
        }
        Ok(column)
    }

    /// One column option on `column`, including an inline constraint.
    fn parse_checked_column_option(&mut self, mut column: ColumnDef) -> Result<ColumnDef> {
        if self.match_keywords(&[TokenType::Not, TokenType::Null]) {
            column.nullable = Some(false);
            column.constraint_order.push(ConstraintType::NotNull);
            return Ok(column);
        }
        if self.match_token(TokenType::Null) {
            column.nullable = Some(true);
            column.constraint_order.push(ConstraintType::Null);
            return Ok(column);
        }
        let constraint = self.check(TokenType::Constraint)
            || self.check(TokenType::Unique)
            || self.check(TokenType::PrimaryKey)
            || self.check(TokenType::ForeignKey)
            || self.check(TokenType::References)
            || self.check(TokenType::Check);
        if constraint {
            let constraint = self.parse_checked_constraint(true)?;
            return add_inline_constraint(column, constraint);
        }
        if self.match_token(TokenType::Collate) {
            let collation = self.expect_token(TokenType::String)?.text.to_string();
            column
                .constraints
                .push(ColumnConstraint::CollateString(collation));
            column.constraint_order.push(ConstraintType::Collate);
            return Ok(column);
        }
        if self.match_token(TokenType::Comment) {
            column.comment = Some(self.expect_token(TokenType::String)?.text.to_string());
            column.constraint_order.push(ConstraintType::Comment);
            return Ok(column);
        }
        if self.match_token(TokenType::Default) {
            column.default = Some(self.parse_unary()?);
            column.constraint_order.push(ConstraintType::Default);
            return Ok(column);
        }
        let autoincrement = self.match_token(TokenType::AutoIncrement);
        if autoincrement || self.match_text_seq(&["IDENTITY"]) {
            column.auto_increment = true;
            column.identity_spelling = !autoincrement;
            column.constraint_order.push(ConstraintType::AutoIncrement);
            return self.parse_checked_identity_options(column);
        }
        let generated = self.match_text_seq(&["GENERATED", "ALWAYS", "AS"]);
        if generated || self.match_token(TokenType::As) {
            let expression = match generated {
                true => {
                    self.expect_token(TokenType::LParen)?;
                    let expression = self.parse_expression()?;
                    self.expect_token(TokenType::RParen)?;
                    expression
                }
                false => self.parse_expression()?,
            };
            let virtual_kind = generated && self.match_text_seq(&["VIRTUAL"]);
            column
                .constraints
                .push(ColumnConstraint::ComputedColumn(ComputedColumn {
                    expression: Box::new(expression),
                    persisted: false,
                    not_null: false,
                    persistence_kind: virtual_kind.then(|| "VIRTUAL".to_owned()),
                    data_type: None,
                    generated_always: generated,
                }));
            column.constraint_order.push(ConstraintType::ComputedColumn);
            return Ok(column);
        }
        let with = self.match_token(TokenType::With);
        if self.match_text_seq(&["MASKING", "POLICY"]) {
            let policy = Expression::Table(Box::new(self.parse_iceberg_object_name()?));
            let mut expressions: Vec<Expression> = Vec::new();
            if self.match_text_seq(&["USING"]) {
                expressions.push(self.parse_iceberg_name_list(false)?);
            }
            column
                .options
                .push(Expression::MaskingPolicyColumnConstraint(Box::new(
                    MaskingPolicyColumnConstraint {
                        this: Box::new(policy),
                        expressions,
                        with,
                    },
                )));
            return Ok(column);
        }
        if self.match_text_seq(&["PROJECTION", "POLICY"]) {
            let policy = Expression::Table(Box::new(self.parse_iceberg_object_name()?));
            column
                .options
                .push(Expression::ProjectionPolicyColumnConstraint(Box::new(
                    ProjectionPolicyColumnConstraint {
                        this: Box::new(policy),
                        with,
                    },
                )));
            return Ok(column);
        }
        if self.match_text_seq(&["TAG"]) {
            let expressions = self.parse_iceberg_tags()?;
            column
                .constraints
                .push(ColumnConstraint::Tags(Tags { expressions, with }));
            column.constraint_order.push(ConstraintType::Tags);
            return Ok(column);
        }
        Err(self.parse_error("Expected a column option"))
    }

    /// `[ ( <start> , <step> ) | START <start> INCREMENT <step> ] [ ORDER | NOORDER ]` on `column`.
    fn parse_checked_identity_options(&mut self, mut column: ColumnDef) -> Result<ColumnDef> {
        if self.match_token(TokenType::LParen) {
            column.auto_increment_start = Some(Box::new(self.parse_checked_identity_number()?));
            self.expect_token(TokenType::Comma)?;
            column.auto_increment_increment = Some(Box::new(self.parse_checked_identity_number()?));
            self.expect_token(TokenType::RParen)?;
        } else if self.match_text_seq(&["START"]) {
            column.identity_start_keyword = true;
            column.auto_increment_start = Some(Box::new(self.parse_checked_identity_number()?));
            if !self.match_text_seq(&["INCREMENT"]) {
                return Err(self.parse_error("Expected INCREMENT"));
            }
            column.auto_increment_increment = Some(Box::new(self.parse_checked_identity_number()?));
        }
        if self.match_token(TokenType::Order) {
            column.auto_increment_order = Some(true);
        } else if self.match_text_seq(&["NOORDER"]) {
            column.auto_increment_order = Some(false);
        }
        Ok(column)
    }

    /// A number, possibly negative.
    fn parse_checked_identity_number(&mut self) -> Result<Expression> {
        if self.check(TokenType::Dash) {
            if !self.check_next(TokenType::Number) {
                self.skip();
                return Err(self.parse_error("Expected a number"));
            }
            return self.parse_unary();
        }
        if !self.check(TokenType::Number) {
            return Err(self.parse_error("Expected a number"));
        }
        self.parse_primary()
    }

    /// A hybrid table's `INDEX <name> ( <col> [ , ... ] ) [ INCLUDE ( <col> [ , ... ] ) ]`.
    pub(super) fn parse_snowflake_table_index(&mut self) -> Result<TableConstraint> {
        self.expect_token(TokenType::Index)?;
        let name = self.parse_external_name()?;
        let columns = tuple_names(Some(self.parse_iceberg_name_list(false)?));
        let include_columns = match self.match_identifier("INCLUDE") {
            true => tuple_names(Some(self.parse_iceberg_name_list(false)?)),
            false => Vec::new(),
        };
        Ok(TableConstraint::Index {
            name: Some(name),
            columns,
            key_parts: Vec::new(),
            kind: None,
            modifiers: ConstraintModifiers::default(),
            use_key_keyword: false,
            expression: None,
            index_type: None,
            granularity: None,
            include_columns,
        })
    }

    /// `[CONSTRAINT <name>]` and a constraint with its properties; `inline` takes no column list.
    pub(super) fn parse_checked_constraint(&mut self, inline: bool) -> Result<Constraint> {
        let name = match self.match_token(TokenType::Constraint) {
            true => Some(self.parse_external_name()?),
            false => None,
        };
        let (kind, references) = if self.match_token(TokenType::Unique) {
            ("UNIQUE", false)
        } else if self.match_keywords(&[TokenType::PrimaryKey, TokenType::Key]) {
            ("PRIMARY KEY", false)
        } else if self.match_keywords(&[TokenType::ForeignKey, TokenType::Key]) {
            ("FOREIGN KEY", true)
        } else if inline && self.check(TokenType::References) {
            ("REFERENCES", true)
        } else if self.match_token(TokenType::Check) {
            self.expect_token(TokenType::LParen)?;
            let condition = self.parse_expression()?;
            self.expect_token(TokenType::RParen)?;
            return Ok(Constraint {
                kind: "CHECK",
                name,
                operand: Some(condition),
                references: None,
                properties: self.parse_checked_constraint_properties(false, true)?,
            });
        } else {
            return Err(self.parse_error("Expected UNIQUE, PRIMARY KEY, FOREIGN KEY or CHECK"));
        };
        let operand = match inline {
            true => None,
            false => Some(self.parse_iceberg_name_list(false)?),
        };
        let references = match references {
            true => {
                self.expect_token(TokenType::References)?;
                let table = Expression::Table(Box::new(self.parse_iceberg_object_name()?));
                let columns = match self.check(TokenType::LParen) {
                    true => Some(self.parse_iceberg_name_list(false)?),
                    false => None,
                };
                Some((table, columns))
            }
            false => None,
        };
        let properties = self.parse_checked_constraint_properties(references.is_some(), true)?;
        Ok(Constraint {
            kind,
            name,
            operand,
            references,
            properties,
        })
    }

    /// A DEFINE's out-of-line `[ ( <column> , ... ) ] REFERENCES <table>` without FOREIGN KEY, which Snowflake parses only without columns after the table; its kind REFERENCES keeps the omitted keyword visible.
    fn parse_keyless_reference(&mut self) -> Result<Constraint> {
        let operand = match self.check(TokenType::LParen) {
            true => Some(self.parse_iceberg_name_list(false)?),
            false => None,
        };
        self.expect_token(TokenType::References)?;
        let table = Expression::Table(Box::new(self.parse_iceberg_object_name()?));
        if self.check(TokenType::LParen) {
            return Err(self
                .parse_error("A reference without FOREIGN KEY names no columns after its table"));
        }
        Ok(Constraint {
            kind: "REFERENCES",
            name: None,
            operand,
            references: Some((table, None)),
            properties: self.parse_checked_constraint_properties(true, true)?,
        })
    }

    /// The property words after a constraint; MATCH and ON UPDATE or DELETE follow a foreign key, VALIDATE follows ENABLE or DISABLE (errno 1003), and COMMENT is read only where it is the constraint's.
    pub(super) fn parse_checked_constraint_properties(
        &mut self,
        references: bool,
        comment: bool,
    ) -> Result<Vec<String>> {
        let mut words: Vec<String> = Vec::new();
        loop {
            let start = self.current;
            let matched = if self.match_text_seq(&["ENABLE"]) || self.match_text_seq(&["DISABLE"]) {
                let _ = self.match_text_seq(&["VALIDATE"]) || self.match_text_seq(&["NOVALIDATE"]);
                true
            } else if self.match_text_seq(&["NOT", "ENFORCED"])
                || self.match_text_seq(&["NOT", "DEFERRABLE"])
                || self.match_text_seq(&["ENFORCED"])
                || self.match_text_seq(&["DEFERRABLE"])
                || self.match_text_seq(&["RELY"])
                || self.match_text_seq(&["NORELY"])
                || self.match_text_seq(&["INITIALLY", "DEFERRED"])
                || self.match_text_seq(&["INITIALLY", "IMMEDIATE"])
            {
                true
            } else if comment && self.match_token(TokenType::Comment) {
                self.expect_token(TokenType::String)?;
                true
            } else if references && self.match_token(TokenType::Match) {
                if !self.match_text_seq(&["FULL"])
                    && !self.match_text_seq(&["SIMPLE"])
                    && !self.match_text_seq(&["PARTIAL"])
                {
                    return Err(self.parse_error("Expected FULL, SIMPLE or PARTIAL"));
                }
                true
            } else if references
                && (self.match_keywords(&[TokenType::On, TokenType::Update])
                    || self.match_keywords(&[TokenType::On, TokenType::Delete]))
            {
                let action = self.match_token(TokenType::Cascade)
                    || self.match_token(TokenType::Restrict)
                    || self.match_text_seq(&["SET", "NULL"])
                    || self.match_text_seq(&["SET", "DEFAULT"])
                    || self.match_text_seq(&["NO", "ACTION"]);
                if !action {
                    return Err(self.parse_error("Expected a referential action"));
                }
                true
            } else {
                false
            };
            if !matched {
                return Ok(words);
            }
            let phrase: Vec<String> = self.tokens[start..self.current]
                .iter()
                .map(|token| match token.token_type {
                    TokenType::String => format!("'{}'", token.text.replace('\'', "''")),
                    _ => token.text.to_ascii_uppercase(),
                })
                .collect();
            words.push(phrase.join(" "));
        }
    }

    /// One property after the columns, the LIKE source or the name; a TAG or CONTACT list gives one per entry.
    pub(super) fn parse_checked_table_property(
        &mut self,
        kind: SnowflakeTableKind,
    ) -> Result<Vec<ObjectProperty>> {
        if let Some(found) = self.parse_kind_table_property(kind)? {
            return Ok(found);
        }
        if self.match_keywords(&[TokenType::Cluster, TokenType::By]) {
            self.expect_token(TokenType::LParen)?;
            let expressions = self.parse_expression_list()?;
            self.expect_token(TokenType::RParen)?;
            let value = Expression::Tuple(Box::new(Tuple { expressions }));
            return Ok(vec![property("CLUSTER BY", None, Some(value))]);
        }
        if self.check(TokenType::Copy) && !self.check_next(TokenType::Eq) {
            self.skip();
            if self.match_text_seq(&["GRANTS"]) {
                return Ok(vec![property("COPY GRANTS", None, None)]);
            }
            if self.match_text_seq(&["TAGS"]) {
                return Ok(vec![property("COPY TAGS", None, None)]);
            }
            return Err(self.parse_error("Expected GRANTS or TAGS after COPY"));
        }
        if self.match_token(TokenType::Copy) {
            self.expect_token(TokenType::Eq)?;
            self.expect_token(TokenType::LParen)?;
            let mut expressions: Vec<Expression> = Vec::new();
            while !self.check(TokenType::RParen) {
                let word = self.peek().text.to_ascii_uppercase();
                if !self.match_text_seq(&["COMMENTS"])
                    && !self.match_text_seq(&["TAGS"])
                    && !self.match_text_seq(&["GRANTS"])
                {
                    return Err(self.parse_error("Expected COMMENTS, TAGS or GRANTS"));
                }
                expressions.push(Expression::Var(Box::new(Var { this: word })));
                if !self.match_token(TokenType::Comma) {
                    break;
                }
                if self.check(TokenType::RParen) {
                    return Err(
                        self.parse_error("Expected COMMENTS, TAGS or GRANTS after the comma")
                    );
                }
            }
            self.expect_token(TokenType::RParen)?;
            let value = Expression::Tuple(Box::new(Tuple { expressions }));
            return Ok(vec![property("COPY", None, Some(value))]);
        }
        let key = self.peek().text.to_ascii_uppercase();
        if self.check_next(TokenType::Eq) && kind.takes_key(&key) {
            self.skip();
            self.skip();
            let value = if kind == SnowflakeTableKind::Dynamic
                && matches!(key.as_str(), "WAREHOUSE")
                && self.check(TokenType::Dollar)
            {
                self.parse_object_variable()?
            } else {
                self.parse_iceberg_value()?
            };
            return Ok(vec![property(&key, None, Some(value))]);
        }
        let with = self.match_token(TokenType::With);
        let found = self.parse_table_property_after_with(with)?;
        Ok(with_keyword(with, found))
    }

    /// A table property after an optional WITH, which `with` says was written.
    fn parse_table_property_after_with(&mut self, with: bool) -> Result<Vec<ObjectProperty>> {
        let key = self.peek().text.to_ascii_uppercase();
        if with && self.check_next(TokenType::Eq) && key == COMMENT {
            self.skip();
            self.skip();
            let value = self.parse_iceberg_value()?;
            return Ok(vec![property(&key, None, Some(value))]);
        }
        if with && self.match_text_seq(&["CONTACT"]) {
            return self.parse_checked_table_contacts();
        }
        if self.match_text_seq(&["ROW", "ACCESS", "POLICY"]) {
            let policy = self.parse_iceberg_object_name()?;
            self.expect_token(TokenType::On)?;
            let Expression::Tuple(columns) = self.parse_iceberg_name_list(true)? else {
                return Err(sqlbabel_syntax::tokens::errors::Error::internal(
                    "the parser reached a state its checks rule out",
                ));
            };
            return Ok(vec![policy_property(policy, columns.expressions)]);
        }
        if self.match_text_seq(&["AGGREGATION", "POLICY"]) {
            return self.parse_keyed_policy("AGGREGATION POLICY", &["ENTITY", "KEY"]);
        }
        if self.match_keywords(&[TokenType::Join]) && self.match_text_seq(&["POLICY"]) {
            return self.parse_keyed_policy("JOIN POLICY", &["ALLOWED", "JOIN", "KEYS"]);
        }
        if self.match_text_seq(&["STORAGE", "LIFECYCLE", "POLICY"]) {
            let policy = Expression::Table(Box::new(self.parse_iceberg_object_name()?));
            self.expect_token(TokenType::On)?;
            let columns = self.parse_iceberg_name_list(false)?;
            let value = Expression::Tuple(Box::new(Tuple {
                expressions: vec![policy, columns],
            }));
            return Ok(vec![property(
                "STORAGE LIFECYCLE POLICY",
                None,
                Some(value),
            )]);
        }
        if self.match_text_seq(&["TAG"]) {
            return Ok(tag_properties(self.parse_iceberg_tags()?));
        }
        Err(self.parse_error("Expected a table property"))
    }

    /// A property only an iceberg or a dynamic table takes; None when there is none at the cursor.
    fn parse_kind_table_property(
        &mut self,
        kind: SnowflakeTableKind,
    ) -> Result<Option<Vec<ObjectProperty>>> {
        if kind == SnowflakeTableKind::Iceberg {
            if self.match_keywords(&[TokenType::Partition, TokenType::By]) {
                let value = self.parse_iceberg_partitioning()?;
                return Ok(Some(vec![property("PARTITION BY", None, Some(value))]));
            }
            if self.match_text_seq(&["PURGE"]) {
                return Ok(Some(vec![property("PURGE", None, None)]));
            }
            return Ok(None);
        }
        if kind != SnowflakeTableKind::Dynamic {
            return Ok(None);
        }
        if self.match_text_seq(&["REQUIRE", "USER"]) {
            return Ok(Some(vec![property("REQUIRE USER", None, None)]));
        }
        if self.match_text_seq(&["FROZEN", "WHERE"]) {
            self.expect_token(TokenType::LParen)?;
            let condition = self.parse_expression()?;
            self.expect_token(TokenType::RParen)?;
            return Ok(Some(vec![property("FROZEN WHERE", None, Some(condition))]));
        }
        if self.match_text_seq(&["BACKFILL", "FROM"]) {
            let table = Expression::Table(Box::new(self.parse_iceberg_object_name()?));
            return Ok(Some(vec![property("BACKFILL FROM", None, Some(table))]));
        }
        if self.match_text_seq(&["START", "AT"]) {
            self.expect_token(TokenType::LParen)?;
            let point = self.parse_external_name()?;
            self.expect_token(TokenType::FArrow)?;
            let value = self.parse_unary()?;
            self.expect_token(TokenType::RParen)?;
            let value = Expression::PropertyEQ(Box::new(BinaryOp::new(
                Expression::Identifier(point),
                value,
            )));
            return Ok(Some(vec![property("START AT", None, Some(value))]));
        }
        if self.match_text_seq(&["EXECUTE", "AS", "USER"]) {
            let user = Expression::Table(Box::new(self.parse_iceberg_object_name()?));
            let mut properties = vec![property("EXECUTE AS USER", None, Some(user))];
            if self.match_text_seq(&["USE", "SECONDARY", "ROLES"]) {
                properties.push(self.parse_secondary_roles_property()?);
            }
            return Ok(Some(properties));
        }
        Ok(None)
    }

    /// `( <partition expression> [ , ... ] )`, where a transform such as `YEAR ( )` may take no arguments.
    fn parse_iceberg_partitioning(&mut self) -> Result<Expression> {
        self.expect_token(TokenType::LParen)?;
        let mut expressions: Vec<Expression> = Vec::new();
        loop {
            expressions.push(self.parse_partition_item()?);
            if !self.match_token(TokenType::Comma) {
                break;
            }
        }
        self.expect_token(TokenType::RParen)?;
        Ok(Expression::Tuple(Box::new(Tuple { expressions })))
    }

    /// One partition expression: a transform with no arguments, such as `YEAR ( )`, or any expression.
    pub(super) fn parse_partition_item(&mut self) -> Result<Expression> {
        let transform = matches!(
            self.peek().token_type,
            TokenType::Var | TokenType::Identifier
        ) || self.peek().token_type.is_keyword();
        let empty_call = transform
            && self.check_next(TokenType::LParen)
            && self
                .tokens
                .get(self.current + 2)
                .is_some_and(|token| token.token_type == TokenType::RParen);
        if !empty_call {
            return self.parse_expression();
        }
        let name = self.advance_text()?.to_ascii_uppercase();
        self.skip();
        self.skip();
        Ok(Expression::Function(Box::new(Function::new(
            name,
            Vec::new(),
        ))))
    }

    /// `<policy> [ <keys words> ( <names> ) ]` after an aggregation or join policy's keywords.
    fn parse_keyed_policy(&mut self, kind: &str, keys: &[&str]) -> Result<Vec<ObjectProperty>> {
        let mut expressions = vec![Expression::Table(Box::new(
            self.parse_iceberg_object_name()?,
        ))];
        if self.match_text_seq(keys) {
            expressions.push(self.parse_iceberg_name_list(false)?);
        }
        let value = Expression::Tuple(Box::new(Tuple { expressions }));
        Ok(vec![property(kind, None, Some(value))])
    }

    /// `( <purpose> = <contact> [ , ... ] )`, one CONTACT property per purpose.
    fn parse_checked_table_contacts(&mut self) -> Result<Vec<ObjectProperty>> {
        self.expect_token(TokenType::LParen)?;
        let mut contacts: Vec<ObjectProperty> = Vec::new();
        loop {
            let purpose = self.parse_contact_purpose(Self::parse_external_name)?;
            self.expect_token(TokenType::Eq)?;
            let contact = Expression::Table(Box::new(self.parse_iceberg_object_name()?));
            contacts.push(named_property("CONTACT", purpose, Some(contact)));
            if !self.match_token(TokenType::Comma) {
                break;
            }
        }
        self.expect_token(TokenType::RParen)?;
        Ok(contacts)
    }
}

/// Whether the parsed table keeps any of its text as a raw or command node.
fn holds_raw(table: &Expression) -> bool {
    table.contains(|node| matches!(node, Expression::Raw(_) | Expression::Command(_)))
}

/// One TAG property per `<tag> = <value>`.
pub(super) fn tag_properties(tags: Vec<Expression>) -> Vec<ObjectProperty> {
    tags.into_iter()
        .map(|tag| property("TAG", None, Some(tag)))
        .collect()
}

/// An inline constraint on `column`, with its property words recorded against it.
fn add_inline_constraint(mut column: ColumnDef, constraint: Constraint) -> Result<ColumnDef> {
    let kind = match constraint.kind {
        "UNIQUE" => {
            column.unique = true;
            ConstraintType::Unique
        }
        "PRIMARY KEY" => {
            column.primary_key = true;
            ConstraintType::PrimaryKey
        }
        "CHECK" => {
            let condition = constraint.operand.ok_or_else(|| {
                sqlbabel_syntax::tokens::errors::Error::internal(
                    "the parser reached a state its checks rule out",
                )
            })?;
            column.constraints.push(ColumnConstraint::Check(condition));
            ConstraintType::Check
        }
        _ => {
            let (table, columns) = constraint.references.ok_or_else(|| {
                sqlbabel_syntax::tokens::errors::Error::internal(
                    "the parser reached a state its checks rule out",
                )
            })?;
            let Expression::Table(table) = table else {
                return Err(sqlbabel_syntax::tokens::errors::Error::internal(
                    "the parser reached a state its checks rule out",
                ));
            };
            let (mut reference, rest) = set_reference_words(
                ForeignKeyRef {
                    written_order: Vec::new(),
                    table: *table,
                    columns: tuple_names(columns),
                    on_delete: None,
                    on_update: None,
                    on_update_first: false,
                    match_type: None,
                    match_after_actions: false,
                    constraint_name: None,
                    deferrable: None,
                    has_foreign_key_keywords: constraint.kind == FOREIGN_KEY,
                },
                constraint.properties,
            );
            let mut words: Vec<String> = Vec::new();
            for word in rest {
                match (word.as_str(), reference.deferrable) {
                    ("DEFERRABLE", None) => reference.deferrable = Some(true),
                    ("NOT DEFERRABLE", None) => reference.deferrable = Some(false),
                    _ => words.push(word),
                }
            }
            column
                .constraints
                .push(ColumnConstraint::References(Box::new(reference)));
            column.constraint_order.push(ConstraintType::References);
            return Ok(record_inline_constraint(column, constraint.name, words));
        }
    };
    column.constraint_order.push(kind);
    Ok(record_inline_constraint(
        column,
        constraint.name,
        constraint.properties,
    ))
}

/// The name and modifier words of the inline constraint just pushed onto `column`.
fn record_inline_constraint(
    mut column: ColumnDef,
    name: Option<Identifier>,
    words: Vec<String>,
) -> ColumnDef {
    let index = column.constraint_order.len() - 1;
    column
        .constraint_names
        .extend(name.map(|name| (index, name)));
    with_modifier_words(column, index, words)
}

/// `column` with `words` applied to the modifiers of its inline constraint at `index`, merged with any recorded there.
pub(super) fn with_modifier_words(
    mut column: ColumnDef,
    index: usize,
    words: Vec<String>,
) -> ColumnDef {
    if words.is_empty() {
        return column;
    }
    match column.constraint_modifiers.pop() {
        Some((last, modifiers)) if last == index => column
            .constraint_modifiers
            .push((index, apply_modifier_words(modifiers, words))),
        last => {
            column.constraint_modifiers.extend(last);
            column
                .constraint_modifiers
                .push((index, constraint_modifiers(words)));
        }
    }
    column
}

/// `reference` with its MATCH, ON UPDATE and ON DELETE property words set, and the other words, and any repeat, in order.
pub(super) fn set_reference_words(
    mut reference: ForeignKeyRef,
    words: Vec<String>,
) -> (ForeignKeyRef, Vec<String>) {
    let mut rest: Vec<String> = Vec::new();
    for word in words {
        if let Some(kind) = word.strip_prefix("MATCH ") {
            if reference.match_type.is_none() {
                reference.match_type = match kind {
                    "FULL" => Some(MatchType::Full),
                    "PARTIAL" => Some(MatchType::Partial),
                    _ => Some(MatchType::Simple),
                };
                reference.match_after_actions =
                    reference.on_delete.is_some() || reference.on_update.is_some();
                continue;
            }
        } else if let Some(action) = word.strip_prefix("ON UPDATE ") {
            if reference.on_update.is_none() {
                reference.on_update_first = reference.on_delete.is_none();
                reference.on_update = Some(referential_action(action));
                continue;
            }
        } else if let Some(action) = word.strip_prefix("ON DELETE ") {
            if reference.on_delete.is_none() {
                reference.on_delete = Some(referential_action(action));
                continue;
            }
        }
        rest.push(word);
    }
    (reference, rest)
}

/// The action an `ON UPDATE` or `ON DELETE` property word names.
fn referential_action(action: &str) -> ReferentialAction {
    match action {
        "CASCADE" => ReferentialAction::Cascade,
        "RESTRICT" => ReferentialAction::Restrict,
        "SET NULL" => ReferentialAction::SetNull,
        "SET DEFAULT" => ReferentialAction::SetDefault,
        _ => ReferentialAction::NoAction,
    }
}

/// A constraint's modifiers: ENFORCED, DEFERRABLE, INITIALLY, RELY, NORELY, ENABLE or DISABLE with VALIDATE or NOVALIDATE, and COMMENT each set their field once; other words and repeats stay in `properties` in order.
pub(super) fn constraint_modifiers(words: Vec<String>) -> ConstraintModifiers {
    apply_modifier_words(ConstraintModifiers::default(), words)
}

/// `modifiers` with `words` applied as `constraint_modifiers` applies them.
fn apply_modifier_words(
    mut modifiers: ConstraintModifiers,
    words: Vec<String>,
) -> ConstraintModifiers {
    for word in words {
        let set = match word.as_str() {
            "ENFORCED" if modifiers.enforced.is_none() => {
                modifiers.enforced = Some(true);
                true
            }
            "NOT ENFORCED" if modifiers.enforced.is_none() => {
                modifiers.enforced = Some(false);
                true
            }
            "DEFERRABLE" if modifiers.deferrable.is_none() => {
                modifiers.deferrable = Some(true);
                true
            }
            "NOT DEFERRABLE" if modifiers.deferrable.is_none() => {
                modifiers.deferrable = Some(false);
                true
            }
            "INITIALLY DEFERRED" if modifiers.initially_deferred.is_none() => {
                modifiers.initially_deferred = Some(true);
                true
            }
            "INITIALLY IMMEDIATE" if modifiers.initially_deferred.is_none() => {
                modifiers.initially_deferred = Some(false);
                true
            }
            "RELY" if !modifiers.rely && !modifiers.norely => {
                modifiers.rely = true;
                true
            }
            "NORELY" if !modifiers.rely && !modifiers.norely => {
                modifiers.norely = true;
                true
            }
            "ENABLE" if modifiers.enabled.is_none() => {
                modifiers.enabled = Some(true);
                true
            }
            "DISABLE" if modifiers.enabled.is_none() => {
                modifiers.enabled = Some(false);
                true
            }
            "ENABLE VALIDATE" if modifiers.enabled.is_none() => {
                modifiers.enabled = Some(true);
                modifiers.validated = Some(true);
                true
            }
            "ENABLE NOVALIDATE" if modifiers.enabled.is_none() => {
                modifiers.enabled = Some(true);
                modifiers.validated = Some(false);
                true
            }
            "DISABLE VALIDATE" if modifiers.enabled.is_none() => {
                modifiers.enabled = Some(false);
                modifiers.validated = Some(true);
                true
            }
            "DISABLE NOVALIDATE" if modifiers.enabled.is_none() => {
                modifiers.enabled = Some(false);
                modifiers.validated = Some(false);
                true
            }
            _ => match word.strip_prefix("COMMENT '") {
                Some(text) if modifiers.comment.is_none() => {
                    let text = text.strip_suffix('\'').unwrap_or(text);
                    modifiers.comment = Some(text.replace("''", "'"));
                    true
                }
                _ => false,
            },
        };
        if !set {
            modifiers.properties.push(word);
        }
    }
    modifiers
}

/// The names in a parsed `( <name> [ , ... ] )`, or none.
pub(super) fn tuple_names(names: Option<Expression>) -> Vec<Identifier> {
    match names {
        Some(Expression::Tuple(tuple)) => tuple
            .expressions
            .into_iter()
            .filter_map(|name| match name {
                Expression::Table(table) => Some(table.name),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// An out-of-line constraint as a typed table constraint, its property words set on their typed fields; a keyless REFERENCES keeps that FOREIGN KEY was omitted.
pub(super) fn table_constraint(constraint: Constraint) -> Result<TableConstraint> {
    let Constraint {
        kind,
        name,
        operand,
        references,
        properties,
    } = constraint;
    let has_constraint_keyword = name.is_some();
    if let Some((table, columns)) = references {
        let Expression::Table(table) = table else {
            return Err(sqlbabel_syntax::tokens::errors::Error::internal(
                "the parser reached a state its checks rule out",
            ));
        };
        let (reference, properties) = set_reference_words(
            ForeignKeyRef {
                written_order: Vec::new(),
                table: *table,
                columns: tuple_names(columns),
                on_delete: None,
                on_update: None,
                on_update_first: false,
                match_type: None,
                match_after_actions: false,
                constraint_name: None,
                deferrable: None,
                has_foreign_key_keywords: kind == FOREIGN_KEY,
            },
            properties,
        );
        return Ok(TableConstraint::ForeignKey {
            name,
            columns: tuple_names(operand),
            references: Some(Box::new(reference)),
            on_delete: None,
            on_update: None,
            modifiers: constraint_modifiers(properties),
        });
    }
    let modifiers = constraint_modifiers(properties);
    Ok(match kind {
        "UNIQUE" => TableConstraint::Unique {
            name,
            columns: tuple_names(operand),
            key_parts: Vec::new(),
            columns_parenthesized: true,
            modifiers,
            has_constraint_keyword,
            nulls_not_distinct: false,
        },
        "PRIMARY KEY" => TableConstraint::PrimaryKey {
            name,
            columns: tuple_names(operand),
            key_parts: Vec::new(),
            timeseries_columns: Vec::new(),
            include_columns: Vec::new(),
            modifiers,
            has_constraint_keyword,
            autoincrement: false,
        },
        _ => TableConstraint::Check {
            name,
            expression: operand.ok_or_else(|| {
                sqlbabel_syntax::tokens::errors::Error::internal(
                    "the parser reached a state its checks rule out",
                )
            })?,
            modifiers,
        },
    })
}
