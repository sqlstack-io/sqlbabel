//! Snowflake ALTER DYNAMIC TABLE.

use crate::parser::_helpers::ddl::snowflake_alter::alter_object;
use crate::parser::_helpers::ddl::snowflake_alter::parameter_property;
use crate::parser::_helpers::ddl::snowflake_alter::property;
use crate::parser::_helpers::ddl::snowflake_alter_governance::column_property;
use crate::parser::_helpers::ddl::snowflake_alter_objects::tuple;
use crate::parser::constants::DROP_ROW_ACCESS_POLICY;
use crate::parser::constants::REFRESH_COPY_SESSION;
use crate::parser::constants::SET;
use crate::parser::constants::SET_MASKING_POLICY;
use crate::parser::constants::SET_TAG;
use crate::parser::constants::UNSET_COMMENT;
use crate::parser::models::Parser;
use sqlbabel_syntax::expressions::columns::models::AlterColumn;
use sqlbabel_syntax::expressions::functions::models::Function;
use sqlbabel_syntax::expressions::schema_objects::models::ObjectProperty;
use sqlbabel_syntax::expressions::statements::models::Var;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;

/// The operands and properties of one ALTER action.
type Parts = (Vec<Expression>, Vec<ObjectProperty>);

/// The actions of an ALTER DYNAMIC TABLE, as their leading words; longer sequences come first.
const ACTIONS: &[&[&str]] = &[
    &["REFRESH", "COPY", "SESSION"],
    &["REFRESH"],
    &["RENAME", "TO"],
    &["SWAP", "WITH"],
    &["SUSPEND", "RECLUSTER"],
    &["RESUME", "RECLUSTER"],
    &["SUSPEND", "SEARCH", "OPTIMIZATION"],
    &["RESUME", "SEARCH", "OPTIMIZATION"],
    &["SUSPEND"],
    &["RESUME"],
    &["CLUSTER", "BY"],
    &["DROP", "CLUSTERING", "KEY"],
    &["ADD", "SEARCH", "OPTIMIZATION"],
    &["DROP", "SEARCH", "OPTIMIZATION"],
    &["ADD", "STORAGE", "LIFECYCLE", "POLICY"],
    &["DROP", "STORAGE", "LIFECYCLE", "POLICY"],
    &["ADD", "ROW", "ACCESS", "POLICY"],
    &["DROP", "ALL", "ROW", "ACCESS", "POLICIES"],
    &["DROP", "ROW", "ACCESS", "POLICY"],
    &["SET", "AGGREGATION", "POLICY"],
    &["UNSET", "AGGREGATION", "POLICY"],
    &["SET", "TAG"],
    &["UNSET", "TAG"],
    &["SET"],
    &["UNSET"],
    &["ALTER"],
    &["MODIFY"],
];

impl Parser {
    /// Parse ALTER DYNAMIC TABLE after its kind.
    pub(super) fn parse_alter_dynamic_table(&mut self) -> Result<Expression> {
        let head = if self.omits_dynamic_table_name() {
            (
                sqlbabel_syntax::expressions::names::models::TableRef::new(""),
                false,
            )
        } else {
            self.parse_alter_object_head()?
        };
        let mut names: Vec<Expression> = Vec::new();
        while self.match_token(TokenType::Comma) {
            names.push(Expression::Table(Box::new(self.parse_object_name()?)));
        }
        let mut action = self.expect_alter_words(if names.is_empty() {
            ACTIONS
        } else {
            &[&["REFRESH", "COPY", "SESSION"], &["REFRESH"]]
        })?;
        let (operands, mut properties) = self.parse_dynamic_table_action(&action)?;
        if action == REFRESH_COPY_SESSION {
            action = "REFRESH".to_string();
            properties.push(property("COPY SESSION", None, None));
        }
        names.extend(operands);
        Ok(alter_object(
            "DYNAMIC TABLE",
            head,
            action,
            (names, properties),
        ))
    }

    /// Whether the table name is omitted before `SET <property> =` which Snowflake parses and refuses by name check.
    fn omits_dynamic_table_name(&self) -> bool {
        let follows = |offset: usize, types: &[TokenType]| {
            self.tokens
                .get(self.current + offset)
                .is_some_and(|token| types.contains(&token.token_type))
        };
        (self.check_identifier("SET") || self.check(TokenType::Set)) && follows(2, &[TokenType::Eq])
    }

    /// Parse what follows the words of an ALTER DYNAMIC TABLE action.
    fn parse_dynamic_table_action(&mut self, action: &str) -> Result<Parts> {
        Ok(match action {
            "RENAME TO" | "SWAP WITH" | "DROP ROW ACCESS POLICY" => {
                let name = self.policy_operand()?;
                if action == DROP_ROW_ACCESS_POLICY && self.match_token(TokenType::Comma) {
                    self.expect_alter_words(&[&["ADD", "ROW", "ACCESS", "POLICY"]])?;
                    let added = self.policy_operand()?;
                    self.expect_token(TokenType::On)?;
                    let columns = self.row_access_columns()?;
                    let addition = tuple(vec![added, columns]);
                    return Ok((
                        vec![name],
                        vec![property("ADD ROW ACCESS POLICY", None, Some(addition))],
                    ));
                }
                (vec![name], vec![])
            }
            "CLUSTER BY" => {
                self.expect_token(TokenType::LParen)?;
                let mut keys = vec![self.parse_expression()?];
                while self.match_token(TokenType::Comma) {
                    keys.push(self.parse_expression()?);
                }
                self.expect_token(TokenType::RParen)?;
                (vec![tuple(keys)], vec![])
            }
            "ADD SEARCH OPTIMIZATION" | "DROP SEARCH OPTIMIZATION" => {
                (self.parse_search_targets(action)?, vec![])
            }
            "ADD STORAGE LIFECYCLE POLICY" => {
                let policy = self.policy_operand()?;
                self.expect_token(TokenType::On)?;
                (vec![policy, self.column_list_operand()?], vec![])
            }
            "ADD ROW ACCESS POLICY" => {
                let policy = self.policy_operand()?;
                self.expect_token(TokenType::On)?;
                (vec![policy, self.row_access_columns()?], vec![])
            }
            "SET AGGREGATION POLICY" => {
                let policy = self.policy_operand()?;
                let mut properties: Vec<ObjectProperty> = Vec::new();
                if self.match_text_seq(&["ENTITY"]) {
                    self.expect_alter_words(&[&["KEY"]])?;
                    properties.push(property(
                        "ENTITY KEY",
                        None,
                        Some(self.column_list_operand()?),
                    ));
                }
                if self.match_text_seq(&["FORCE"]) {
                    properties.push(property("FORCE", None, None));
                }
                (vec![policy], properties)
            }
            "UNSET TAG" if self.is_at_end() || self.check(TokenType::Semicolon) => (vec![], vec![]),
            "SET TAG" if self.check(TokenType::Eq) => {
                self.skip();
                let value = self.parse_object_value()?;
                (vec![], vec![property("TAG", None, Some(value))])
            }
            "SET TAG" | "UNSET TAG" => (vec![], self.parse_tag_list(action == SET_TAG)?),
            "SET" | "UNSET" => (vec![], self.parse_dynamic_table_properties(action == SET)?),
            "ALTER" => self.parse_dynamic_column_actions(false)?,
            "MODIFY" => self.parse_dynamic_column_actions(true)?,
            _ => (vec![], vec![]),
        })
    }

    /// Parse a policy, table or tag name operand.
    fn policy_operand(&mut self) -> Result<Expression> {
        Ok(Expression::Table(Box::new(self.parse_object_name()?)))
    }

    /// Parse the row access policy columns, which Snowflake parses even when empty.
    fn row_access_columns(&mut self) -> Result<Expression> {
        if self.check(TokenType::LParen) && self.check_next(TokenType::RParen) {
            self.current += 2;
            return Ok(tuple(vec![]));
        }
        self.column_list_operand()
    }

    /// Parse `( <col_name> [ , ... ] )`.
    fn column_list_operand(&mut self) -> Result<Expression> {
        self.expect_token(TokenType::LParen)?;
        let mut columns = vec![Expression::Identifier(self.parse_simple_name()?)];
        while self.match_token(TokenType::Comma) {
            columns.push(Expression::Identifier(self.parse_simple_name()?));
        }
        self.expect_token(TokenType::RParen)?;
        Ok(tuple(columns))
    }

    /// Parse `[ ON <target> [ , ... ] ]` after the words of a search optimization `action`; a DROP also takes a string.
    pub(super) fn parse_search_targets(&mut self, action: &str) -> Result<Vec<Expression>> {
        let mut targets: Vec<Expression> = Vec::new();
        if self.match_token(TokenType::On) {
            loop {
                if action.starts_with("DROP") && self.check(TokenType::String) {
                    targets.push(self.parse_primary()?);
                } else {
                    targets.push(self.search_target(action.starts_with("ADD"))?);
                }
                if !self.match_token(TokenType::Comma) {
                    break;
                }
            }
        }
        Ok(targets)
    }

    /// Parse one search optimization target: `<method> ( <target> )`, or, unless `add`, a column name or an expression ID.
    fn search_target(&mut self, add: bool) -> Result<Expression> {
        if !add && self.check(TokenType::Number) {
            return self.parse_primary();
        }
        let name = self.parse_simple_name()?;
        if add || self.check(TokenType::LParen) {
            let targets = match self.column_list_operand()? {
                Expression::Tuple(tuple) => tuple.expressions,
                target => vec![target],
            };
            let mut method = Function::new(name.name, targets);
            method.quoted = name.quoted;
            return Ok(Expression::Function(Box::new(method)));
        }
        Ok(Expression::Identifier(name))
    }

    /// Parse `<tag_name> = '<tag_value>' [ , ... ]` when `set`, else `<tag_name> [ , ... ]`, stopping before a comma that starts another column.
    pub(super) fn parse_tag_list(&mut self, set: bool) -> Result<Vec<ObjectProperty>> {
        let mut tags: Vec<ObjectProperty> = Vec::new();
        loop {
            let name = self.parse_simple_qualified_name()?;
            let value = if set {
                self.expect_token(TokenType::Eq)?;
                Some(self.parse_object_value()?)
            } else {
                None
            };
            tags.push(property("TAG", Some(name), value));
            let next_is_tag = self.check(TokenType::Comma)
                && self.tokens.get(self.current + 2).is_none_or(|token| {
                    if set {
                        matches!(token.token_type, TokenType::Eq | TokenType::Dot)
                    } else {
                        matches!(
                            token.token_type,
                            TokenType::Comma | TokenType::Semicolon | TokenType::Dot
                        )
                    }
                });
            if !next_is_tag {
                return Ok(tags);
            }
            self.skip();
        }
    }

    /// Parse the properties of a SET (`set`) or UNSET action; a SET of FROZEN WHERE or EXECUTE AS USER sets nothing else.
    fn parse_dynamic_table_properties(&mut self, set: bool) -> Result<Vec<ObjectProperty>> {
        let mut properties: Vec<ObjectProperty> = Vec::new();
        loop {
            let alone = set
                && (self.check_text_seq(&["FROZEN", "WHERE"]) || self.check_text_seq(&["EXECUTE"]));
            if alone && !properties.is_empty() {
                return Err(
                    self.parse_error("FROZEN WHERE and EXECUTE AS USER are set on their own")
                );
            }
            if self.match_text_seq(&["FROZEN", "WHERE"]) {
                let value = if set {
                    self.expect_token(TokenType::LParen)?;
                    let condition = self.parse_expression()?;
                    self.expect_token(TokenType::RParen)?;
                    Some(condition)
                } else {
                    None
                };
                properties.push(property("FROZEN WHERE", None, value));
            } else if self.match_text_seq(&["EXECUTE"]) {
                self.expect_alter_words(&[&["AS", "USER"]])?;
                let user = match set {
                    true => Some(self.policy_operand()?),
                    false => None,
                };
                properties.push(property("EXECUTE AS USER", None, user));
                if set && self.match_text_seq(&["USE", "SECONDARY", "ROLES"]) {
                    properties.push(self.parse_secondary_roles_property()?);
                }
            } else {
                let name = self.parse_simple_name()?;
                let value = if set {
                    self.expect_token(TokenType::Eq)?;
                    Some(self.parse_object_value()?)
                } else {
                    None
                };
                properties.push(parameter_property(&name, value));
            }
            if alone && !self.is_at_end() && !self.check(TokenType::Semicolon) {
                return Err(
                    self.parse_error("FROZEN WHERE and EXECUTE AS USER are set on their own")
                );
            }
            let comma = self.match_token(TokenType::Comma);
            let end = self.is_at_end() || self.check(TokenType::Semicolon);
            if comma && end {
                return Err(self.parse_error("Expected a property after the comma"));
            }
            if end || !set && !comma {
                return Ok(properties);
            }
        }
    }

    /// Parse the column actions of `{ ALTER | MODIFY } [ ( ] [ COLUMN ] <col> <action> [ , ... ] [ ) ]`: a comment as an ALTER COLUMN operand, every other action as properties named for its column, as ALTER TABLE has them; without COLUMN, no column unsets a tag and ALTER (`modify` false) unsets no masking policy.
    fn parse_dynamic_column_actions(
        &mut self,
        modify: bool,
    ) -> Result<(Vec<Expression>, Vec<ObjectProperty>)> {
        let parenthesized = self.match_token(TokenType::LParen);
        let mut columns: Vec<Expression> = Vec::new();
        let mut column_properties: Vec<ObjectProperty> = Vec::new();
        loop {
            let column_word = self.match_token(TokenType::Column);
            let name = self.parse_simple_name()?;
            let column = Expression::Identifier(name.clone());
            if !column_word && self.check_text_seq(&["UNSET", "TAG"]) {
                return Err(self.parse_error("Expected COLUMN before a column that unsets a tag"));
            }
            if !column_word && !modify && self.check_text_seq(&["UNSET", "MASKING", "POLICY"]) {
                return Err(self.parse_error(
                    "Expected COLUMN before a column that ALTER unsets a masking policy on",
                ));
            }
            let action = self.expect_alter_words(&[
                &["COMMENT"],
                &["UNSET", "COMMENT"],
                &["SET", "MASKING", "POLICY"],
                &["UNSET", "MASKING", "POLICY"],
                &["SET", "PROJECTION", "POLICY"],
                &["UNSET", "PROJECTION", "POLICY"],
                &["SET", "TAG"],
                &["UNSET", "TAG"],
            ])?;
            match action.as_str() {
                "COMMENT" | "UNSET COMMENT" => {
                    let set = action != UNSET_COMMENT;
                    let comment = if set {
                        Some(Box::new(self.parse_string_value()?))
                    } else {
                        None
                    };
                    columns.push(Expression::AlterColumn(Box::new(AlterColumn {
                        this: Box::new(column),
                        dtype: None,
                        collate: None,
                        using: None,
                        default: None,
                        drop: (!set).then(|| {
                            Box::new(Expression::Var(Box::new(Var {
                                this: "COMMENT".to_owned(),
                            })))
                        }),
                        comment,
                        allow_null: None,
                        visible: None,
                        rename_to: None,
                    })));
                    if !self.match_token(TokenType::Comma) {
                        break;
                    }
                    continue;
                }
                "SET MASKING POLICY" | "SET PROJECTION POLICY" => {
                    let mut policy = vec![self.policy_operand()?];
                    if action == SET_MASKING_POLICY && self.match_token(TokenType::Using) {
                        policy.push(self.column_list_operand()?);
                    }
                    let force = self.match_text_seq(&["FORCE"]);
                    column_properties.push(column_property(
                        &action,
                        &name,
                        Some(tuple(policy)),
                        column_word,
                    ));
                    if force {
                        column_properties.push(column_property("FORCE", &name, None, column_word));
                    }
                }
                "SET TAG" | "UNSET TAG" => {
                    let tags: Vec<Expression> = self
                        .parse_tag_list(action == SET_TAG)?
                        .into_iter()
                        .flat_map(|tag| {
                            tag.name
                                .map(Expression::Identifier)
                                .into_iter()
                                .chain(tag.value)
                        })
                        .collect();
                    column_properties.push(column_property(
                        &action,
                        &name,
                        Some(tuple(tags)),
                        column_word,
                    ));
                }
                _ => column_properties.push(column_property(&action, &name, None, column_word)),
            }
            if !self.match_token(TokenType::Comma) {
                break;
            }
        }
        if parenthesized {
            self.expect_token(TokenType::RParen)?;
        }
        Ok((columns, column_properties))
    }
}
