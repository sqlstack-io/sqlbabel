//! Parser ddl: Snowflake ALTER of schemas, stages, file formats, routines, services and project objects.

use crate::parser::_helpers::ddl::snowflake_alter::alter_object;
use crate::parser::_helpers::ddl::snowflake_alter::keyed_pair;
use crate::parser::_helpers::ddl::snowflake_alter::named_property;
use crate::parser::_helpers::ddl::snowflake_alter::parameter_property;
use crate::parser::_helpers::ddl::snowflake_alter::property;
use crate::parser::constants::{UNQUOTED_URL_SCHEME, URL_PROPERTY};
use crate::parser::models::Parser;
use sqlbabel_syntax::expressions::names::models::Literal;
use sqlbabel_syntax::expressions::names::models::TableRef;
use sqlbabel_syntax::expressions::schema_objects::models::ObjectProperty;
use sqlbabel_syntax::expressions::stages::main::stage_name_fields::stage_name_fields;
use sqlbabel_syntax::expressions::stages::models::StageReference;
use sqlbabel_syntax::expressions::statements::models::Var;
use sqlbabel_syntax::expressions::tree::models::Expression;
use sqlbabel_syntax::expressions::types::models::Tuple;
use sqlbabel_syntax::tokens::models::TokenType;
use sqlbabel_syntax::tokens::types::Result;

/// The object kinds this module parses, as the words that follow ALTER.
const RESOURCE_KINDS: &[&[&str]] = &[
    &["MULTI", "PARTY", "APPROVAL", "POLICY"],
    &["ROW", "ACCESS", "POLICY"],
    &["STORAGE", "LIFECYCLE", "POLICY"],
    &["DATA", "MOVEMENT", "POLICY"],
    &["DATA", "MOVEMENT", "RULE"],
    &["AGGREGATION", "POLICY"],
    &["AUTHENTICATION", "POLICY"],
    &["BACKUP", "POLICY"],
    &["FEATURE", "POLICY"],
    &["INGRESS", "POLICY"],
    &["JOIN", "POLICY"],
    &["MAINTENANCE", "POLICY"],
    &["MASKING", "POLICY"],
    &["NETWORK", "POLICY"],
    &["NETWORK", "RULE"],
    &["PACKAGES", "POLICY"],
    &["PASSWORD", "POLICY"],
    &["PRIVACY", "POLICY"],
    &["PROJECTION", "POLICY"],
    &["SESSION", "POLICY"],
    &["SNAPSHOT", "POLICY"],
    &["RESTRICTED", "SESSION", "SCOPE"],
    &["ARTIFACT", "REPOSITORY"],
    &["EXTERNAL", "VOLUME"],
    &["POSTGRES", "INSTANCE"],
    &["MATERIALIZED", "VIEW"],
    &["COMPUTE", "POOL"],
    &["DBT", "PROJECT"],
    &["DCM", "PROJECT"],
    &["EVENT", "ROUTING", "TABLE"],
    &["EXTERNAL", "AGENT"],
    &["EXTERNAL", "CONSUMER"],
    &["EXTERNAL", "TABLE"],
    &["FILE", "FORMAT"],
    &["GIT", "REPOSITORY"],
    &["MODEL", "MONITOR"],
    &["RESOURCE", "MONITOR"],
    &["AGENT"],
    &["DATASET"],
    &["PIPE"],
    &["RSS"],
    &["STREAM"],
    &["TYPE"],
    &["CONTACT"],
    &["GATEWAY"],
    &["LISTING"],
    &["MODEL"],
    &["NOTEBOOK"],
    &["PROCEDURE"],
    &["SCHEMA"],
    &["SECRET"],
    &["SERVICE"],
    &["STAGE"],
    &["VOLUME"],
];

/// The operands and properties of one ALTER action.
type ActionParts = (Vec<Expression>, Vec<ObjectProperty>);

/// The actions an ALTER of `kind` takes, each as its words.
fn resource_actions(kind: &str) -> &'static [&'static [&'static str]] {
    match kind {
        "AGENT" => &[&["MODIFY", "LIVE", "VERSION", "SET"], &["SET"], &["UNSET"]],
        "COMPUTE POOL" => &[
            &["STOP", "ALL"],
            &["SUSPEND"],
            &["RESUME"],
            &["SET"],
            &["UNSET"],
        ],
        "DBT PROJECT" => &[&["DEPLOY", "FROM"], &["RENAME", "TO"], &["SET"], &["UNSET"]],
        "DCM PROJECT" => &[&["DROP", "DEPLOYMENT"], &["SET"], &["UNSET"]],
        "SECRET" => &[&["SET"]],
        "POSTGRES INSTANCE" => &[
            &["RENAME"],
            &["RESET", "ACCESS", "FOR"],
            &["SUSPEND"],
            &["RESUME"],
            &["SET"],
            &["UNSET"],
        ],
        "EVENT ROUTING TABLE" => &[
            &["MODIFY", "RULE"],
            &["RENAME", "TO"],
            &["FORCE", "SET", "RULES"],
            &["FORCE", "SET", "RULE"],
            &["FORCE", "UNSET", "RULE"],
            &["SET", "RULES"],
            &["SET", "RULE"],
            &["UNSET", "RULE"],
        ],
        "EXTERNAL AGENT" => &[&["ADD", "VERSION"], &["SET"], &["UNSET"]],
        "EXTERNAL CONSUMER" => &[
            &["ADD"],
            &["MODIFY"],
            &["REMOVE"],
            &["ROTATE"],
            &["SET"],
            &["UNSET"],
        ],
        "EXTERNAL TABLE" => &[
            &["ADD", "FILES"],
            &["REMOVE", "FILES"],
            &["ADD", "PARTITION"],
            &["DROP", "PARTITION", "LOCATION"],
            &["REFRESH"],
            &["SET"],
            &["UNSET"],
        ],
        "GATEWAY" => &[&["FROM", "SPECIFICATION"]],
        "GIT REPOSITORY" => &[&["FETCH"], &["SET"], &["UNSET"]],
        "LISTING" => &[
            &["PUBLISH"],
            &["UNPUBLISH"],
            &["REVIEW"],
            &["ADD", "TARGETS"],
            &["REMOVE", "TARGETS"],
            &["ADD", "VERSION"],
            &["AS"],
            &["RENAME", "TO"],
            &["SET"],
            &["UNSET"],
        ],
        "MODEL" => &[
            &["ADD", "VERSION"],
            &["DROP", "VERSION"],
            &["MODIFY", "VERSION"],
            &["VERSION"],
            &["RENAME", "TO"],
            &["SET"],
            &["UNSET"],
        ],
        "MODEL MONITOR" => &[
            &["ADD"],
            &["DROP"],
            &["SUSPEND"],
            &["RESUME"],
            &["SET"],
            &["UNSET"],
        ],
        "PROCEDURE" => &[&["EXECUTE", "AS"], &["RENAME", "TO"], &["SET"], &["UNSET"]],
        "SCHEMA" => &[
            &["ENABLE", "MANAGED", "ACCESS"],
            &["DISABLE", "MANAGED", "ACCESS"],
            &["RENAME", "TO"],
            &["SWAP", "WITH"],
            &["SET"],
            &["UNSET"],
        ],
        "SERVICE" => &[
            &["FROM"],
            &["RESTORE", "VOLUME"],
            &["SUSPEND"],
            &["RESUME"],
            &["SET"],
            &["UNSET"],
        ],
        "STAGE" | "PIPE" => &[&["REFRESH"], &["RENAME", "TO"], &["SET"], &["UNSET"]],
        "RESTRICTED SESSION SCOPE" | "RSS" => &[
            &["ADD"],
            &["REMOVE"],
            &["AS"],
            &["RENAME", "TO"],
            &["SET"],
            &["UNSET"],
        ],
        "EXTERNAL VOLUME" => &[
            &["ADD", "STORAGE_LOCATION"],
            &["REMOVE", "STORAGE_LOCATION"],
            &["UPDATE", "STORAGE_LOCATION"],
            &["RENAME", "TO"],
            &["SET"],
            &["UNSET"],
        ],
        "DATASET" => &[&["ADD", "VERSION"], &["DROP", "VERSION"]],
        "VOLUME" => &[&["SET"]],
        "FEATURE POLICY" | "INGRESS POLICY" | "MULTI PARTY APPROVAL POLICY" => {
            &[&["AS"], &["RENAME", "TO"], &["SET"], &["UNSET"]]
        }
        "NETWORK POLICY" | "DATA MOVEMENT POLICY" => &[
            &["ADD"],
            &["REMOVE"],
            &["RENAME", "TO"],
            &["SET"],
            &["UNSET"],
        ],
        "MATERIALIZED VIEW" => &[
            &["CLUSTER", "BY"],
            &["DROP", "CLUSTERING", "KEY"],
            &["SUSPEND", "RECLUSTER"],
            &["RESUME", "RECLUSTER"],
            &["RECLUSTER"],
            &["SUSPEND"],
            &["RESUME"],
            &["RENAME", "TO"],
            &["SET"],
            &["UNSET"],
        ],
        _ => &[&["RENAME", "TO"], &["SET"], &["UNSET"]],
    }
}

impl Parser {
    /// A data movement rule's `MAX_ROWS AS ( ) RETURNS <type> -> <expression>`.
    pub(super) fn parse_max_rows_body(&mut self) -> Result<ObjectProperty> {
        self.skip();
        self.expect_token(TokenType::As)?;
        self.expect_token(TokenType::LParen)?;
        self.expect_token(TokenType::RParen)?;
        self.expect_token(TokenType::Returns)?;
        let returns = self.parse_data_type()?;
        self.expect_token(TokenType::Arrow)?;
        Ok(ObjectProperty {
            returns: Some(returns),
            ..property("MAX_ROWS", None, Some(self.parse_expression()?))
        })
    }

    /// Whether `MODEL MONITOR` here starts `ALTER MODEL <name>` with a name or schema called monitor: a dot or a whole ALTER MODEL action follows.
    fn alters_model_named_monitor(&self) -> bool {
        if !(self.check_identifier("MODEL") && self.check_next_identifier("MONITOR")) {
            return false;
        }
        match self.text_at(2).as_deref() {
            Some("." | "SET" | "UNSET") => true,
            Some("RENAME") => self.text_at(3).as_deref() == Some("TO"),
            Some("MODIFY" | "ADD" | "DROP") => self.text_at(3).as_deref() == Some("VERSION"),
            Some("VERSION") => {
                matches!(self.text_at(4).as_deref(), Some("SET" | "UNSET"))
                    && self.text_at(5).as_deref() == Some("ALIAS")
            }
            _ => false,
        }
    }

    /// Parse a Snowflake ALTER of a kind in RESOURCE_KINDS, or None when the next words name another kind.
    pub(super) fn parse_alter_snowflake_resource(&mut self) -> Result<Option<Expression>> {
        let words: &[&str] = if self.alters_model_named_monitor() && self.match_identifier("MODEL")
        {
            &["MODEL"]
        } else if let Some(words) = RESOURCE_KINDS
            .iter()
            .find(|words| self.match_text_seq(words))
        {
            words
        } else if let Some(kind) = self.partial_resource_kind() {
            return Err(self.parse_error(format!("Snowflake has no ALTER {kind}")));
        } else {
            return Ok(None);
        };
        let kind = words.join(" ");
        let head = self.parse_alter_head_or_omitted(&kind)?;
        if matches!(kind.as_str(), "RESOURCE MONITOR") {
            return self.parse_alter_resource_monitor(head).map(Some);
        }
        let arguments = match kind.as_str() {
            "PROCEDURE" => self.parse_routine_signature()?,
            _ => Vec::new(),
        };
        let action = self.expect_alter_words(resource_actions(&kind))?;
        let (action, parts) = self.parse_resource_action(&kind, action)?;
        let Expression::AlterObject(mut alter) = alter_object(&kind, head, action, parts) else {
            return Err(self.parse_error("Expected an ALTER statement"));
        };
        alter.arguments = arguments;
        Ok(Some(Expression::AlterObject(alter)))
    }

    /// ALTER RESOURCE MONITOR after its name: `[ SET <property> ... ] [ TRIGGERS ON <n> PERCENT DO <action> ... ]`.
    fn parse_alter_resource_monitor(&mut self, head: (TableRef, bool)) -> Result<Expression> {
        let mut words: Vec<&str> = Vec::new();
        let mut properties: Vec<ObjectProperty> = Vec::new();
        if self.match_text_seq(&["SET"]) {
            words.push("SET");
            while !self.is_statement_end_at(0) && !self.check_identifier("TRIGGERS") {
                properties.extend(self.parse_create_property_item()?);
            }
            if properties.is_empty() {
                return Err(self.parse_error("Expected a property to set"));
            }
        }
        if self.check_identifier("TRIGGERS") {
            words.push("TRIGGERS");
            properties.extend(self.parse_create_property_item()?);
        }
        if !self.is_statement_end_at(0) {
            return Err(self.parse_error("Expected SET, TRIGGERS or the end of the statement"));
        }
        Ok(alter_object(
            "RESOURCE MONITOR",
            head,
            words.join(" "),
            (vec![], properties),
        ))
    }

    /// The words of an incomplete multi-word kind, such as `COMPUTE` without `POOL`, if the next words are one.
    fn partial_resource_kind(&self) -> Option<String> {
        let first = self.text_at(0)?;
        let second = self.text_at(1).unwrap_or_default();
        let complete = match (first.as_str(), second.as_str()) {
            ("COMPUTE", "POOL")
            | ("DBT" | "DCM", "PROJECT")
            | ("GIT", "REPOSITORY")
            | ("FILE", "FORMAT")
            | ("ARTIFACT", "REPOSITORY")
            | ("MATERIALIZED", "VIEW")
            | ("EXTERNAL", "AGENT" | "TABLE" | "VOLUME" | "CONSUMER" | "ACCESS") => true,
            ("EVENT", "ROUTING") => matches!(self.text_at(2).as_deref(), Some("TABLE")),
            ("RESTRICTED", "SESSION") => matches!(self.text_at(2).as_deref(), Some("SCOPE")),
            ("STORAGE", "INTEGRATION") => return None,
            ("STORAGE", "LIFECYCLE") => matches!(self.text_at(2).as_deref(), Some("POLICY")),
            ("STORAGE", _) => false,
            ("BACKUP", "SET") => return None,
            (
                "COMPUTE" | "DBT" | "DCM" | "GIT" | "FILE" | "EXTERNAL" | "EVENT" | "ARTIFACT"
                | "MATERIALIZED" | "RESTRICTED" | "VOLUME" | "AGGREGATION" | "AUTHENTICATION"
                | "BACKUP" | "DATA" | "INGRESS" | "JOIN" | "MAINTENANCE" | "MASKING" | "MULTI"
                | "NETWORK" | "PACKAGES" | "PASSWORD" | "PRIVACY" | "PROJECTION" | "RESOURCE"
                | "ROW",
                _,
            ) => false,
            _ => return None,
        };
        (!complete).then(|| format!("{first} {second}").trim_end().to_owned())
    }

    /// Parse the operands and properties of `action` on `kind`, extending `action` with its later keywords.
    pub(super) fn parse_resource_action(
        &mut self,
        kind: &str,
        action: String,
    ) -> Result<(String, ActionParts)> {
        let key = action.clone();
        let parts = match (kind, key.as_str()) {
            ("MATERIALIZED VIEW", "SET") if self.check_identifier("SECURE") => {
                self.skip();
                let mut properties = vec![property("SECURE", None, None)];
                properties.extend(self.parse_resource_properties()?);
                (vec![], properties)
            }
            ("VIEW", "SET" | "UNSET") if self.check_identifier("SECURE") => {
                self.skip();
                if !self.is_statement_end_at(0) {
                    return Err(self.parse_error("A view's SECURE is set or unset on its own"));
                }
                (vec![], vec![property("SECURE", None, None)])
            }
            ("DATASET", "DROP VERSION") | (_, "REMOVE STORAGE_LOCATION") => {
                (vec![self.parse_string_value()?], vec![])
            }
            ("AGENT", "MODIFY LIVE VERSION SET") => {
                self.expect_alter_words(&[&["SPECIFICATION"]])?;
                self.expect_token(TokenType::Eq)?;
                let specification = self.parse_string_value()?;
                (
                    vec![],
                    vec![property("SPECIFICATION", None, Some(specification))],
                )
            }
            ("AGENT", "SET") if !self.check_identifier("TAG") => {
                (vec![], vec![self.parse_literal_property()?])
            }
            ("STORAGE LIFECYCLE POLICY", "SET") if self.check_identifier("BODY") => {
                self.skip();
                self.expect_token(TokenType::Arrow)?;
                (
                    vec![],
                    vec![property("BODY", None, Some(self.parse_expression()?))],
                )
            }
            ("DATA MOVEMENT RULE", "SET") if self.check_identifier("MAX_ROWS") => {
                (vec![], vec![self.parse_max_rows_body()?])
            }
            ("EXTERNAL CONSUMER", "ADD" | "MODIFY" | "REMOVE" | "ROTATE") => {
                return self.parse_consumer_token(action);
            }
            (_, "SET" | "MODIFY LIVE VERSION SET") => (vec![], self.parse_resource_set()?),
            (_, "UNSET") => (vec![], self.parse_resource_unset()?),
            (
                _,
                "RENAME TO" | "SWAP WITH" | "DROP DEPLOYMENT" | "DROP VERSION" | "UNSET RULE"
                | "FORCE UNSET RULE",
            )
            | ("EXTERNAL AGENT", "ADD VERSION")
            | ("POSTGRES INSTANCE", "RENAME") => (vec![self.parse_name_operand()?], vec![]),
            ("POSTGRES INSTANCE", "RESET ACCESS FOR") => (vec![self.parse_string_value()?], vec![]),
            (_, "DEPLOY FROM" | "DROP PARTITION LOCATION") => {
                (vec![self.parse_location_value()?], vec![])
            }
            ("LISTING", "AS") => {
                let manifest = self.parse_location_value()?;
                (vec![manifest], self.parse_resource_properties()?)
            }
            (_, "FROM SPECIFICATION") => (vec![self.parse_object_value()?], vec![]),
            (_, "ADD FILES" | "REMOVE FILES") => (vec![self.parse_string_list()?], vec![]),
            (_, "ADD TARGETS" | "REMOVE TARGETS") => (vec![self.parse_resource_value()?], vec![]),
            ("STAGE" | "PIPE", "REFRESH") => (vec![], self.parse_resource_properties()?),
            ("NETWORK POLICY" | "DATA MOVEMENT POLICY", "ADD" | "REMOVE") => {
                (vec![], self.parse_resource_set()?)
            }
            (
                "RESTRICTED SESSION SCOPE"
                | "RSS"
                | "FEATURE POLICY"
                | "INGRESS POLICY"
                | "MULTI PARTY APPROVAL POLICY",
                "AS",
            )
            | ("RESTRICTED SESSION SCOPE" | "RSS", "ADD" | "REMOVE") => {
                (vec![self.parse_text_value()?], vec![])
            }
            ("DATASET", "ADD VERSION") => return self.parse_dataset_version(action),
            (_, "ADD STORAGE_LOCATION") => {
                self.expect_token(TokenType::Eq)?;
                (vec![self.parse_value_list()?], vec![])
            }
            (_, "UPDATE STORAGE_LOCATION") => {
                self.expect_token(TokenType::Eq)?;
                let location = self.parse_object_value()?;
                (vec![location], self.parse_resource_set()?)
            }
            (_, "CLUSTER BY") => (vec![self.parse_expression_list_in_parens()?], vec![]),
            (_, "REFRESH") if self.check(TokenType::String) => {
                (vec![self.parse_string_value()?], vec![])
            }
            ("LISTING", "ADD VERSION") => return self.parse_listing_version(action),
            (_, "ADD VERSION" | "MODIFY VERSION" | "VERSION") => {
                return self.parse_model_version(action)
            }
            (_, "FROM") => self.parse_service_from()?,
            (
                _,
                "MODIFY RULE" | "SET RULE" | "FORCE SET RULE" | "SET RULES" | "FORCE SET RULES",
            ) => return self.parse_routing_rule(action),
            _ => return self.parse_resource_clause(action),
        };
        Ok((action, parts))
    }

    /// Parse a dataset's ADD VERSION after its keywords: `'<version>' FROM ( <query> ) [ PARTITION BY <expr> ]` and properties.
    fn parse_dataset_version(&mut self, mut action: String) -> Result<(String, ActionParts)> {
        let mut operands = vec![self.parse_string_value()?];
        self.expect_token(TokenType::From)?;
        self.expect_token(TokenType::LParen)?;
        if !self.check(TokenType::Select) && !self.check(TokenType::With) {
            return Err(self.parse_error("Expected a query"));
        }
        operands.push(self.parse_statement()?);
        self.expect_token(TokenType::RParen)?;
        if self.match_keywords(&[TokenType::Partition, TokenType::By]) {
            action.push_str(" PARTITION BY");
            operands.push(self.parse_expression()?);
        }
        Ok((action, (operands, self.parse_resource_properties()?)))
    }

    /// An external consumer's token action after its keyword: `{ PROGRAMMATIC ACCESS TOKEN | PAT } <name>`, then MODIFY's `SET <property> ...` or `UNSET COMMENT`, or ADD and ROTATE's properties, with no IF [ NOT ] EXISTS.
    fn parse_consumer_token(&mut self, mut action: String) -> Result<(String, ActionParts)> {
        let verb = action.clone();
        let kind = self.expect_alter_words(&[&["PROGRAMMATIC", "ACCESS", "TOKEN"], &["PAT"]])?;
        action.push(' ');
        action.push_str(&kind);
        let operands = vec![self.parse_name_operand()?];
        let properties = match verb.as_str() {
            "MODIFY" if self.match_text_seq(&["UNSET"]) => {
                if !self.check_text_seq(&["COMMENT"]) {
                    return Err(self.parse_error("Expected COMMENT"));
                }
                action.push_str(" UNSET");
                vec![parameter_property(&self.parse_simple_name()?, None)]
            }
            "MODIFY" => {
                if !self.match_token(TokenType::Set) {
                    return Err(self.parse_error("Expected SET or UNSET"));
                }
                action.push_str(" SET");
                self.parse_resource_set()?
            }
            "REMOVE" => Vec::new(),
            _ => self.parse_resource_properties()?,
        };
        Ok((action, (operands, properties)))
    }

    /// Parse `( <expr> [ , ... ] )` as one tuple.
    fn parse_expression_list_in_parens(&mut self) -> Result<Expression> {
        self.expect_token(TokenType::LParen)?;
        let mut expressions = vec![self.parse_expression()?];
        while self.match_token(TokenType::Comma) {
            expressions.push(self.parse_expression()?);
        }
        self.expect_token(TokenType::RParen)?;
        Ok(Expression::Tuple(Box::new(Tuple { expressions })))
    }

    /// Parse an agent's SET: one property with a literal value.
    fn parse_literal_property(&mut self) -> Result<ObjectProperty> {
        let name = self.parse_simple_name()?;
        self.expect_token(TokenType::Eq)?;
        if !self.is_literal_value() {
            return Err(self.parse_error("Expected a literal value"));
        }
        let value = self.parse_object_value()?;
        Ok(parameter_property(&name, Some(value)))
    }

    /// Parse a listing's ADD VERSION after its keywords: `[ [ IF NOT EXISTS ] <version> ] FROM <location>` and properties.
    fn parse_listing_version(&mut self, mut action: String) -> Result<(String, ActionParts)> {
        if self.match_keywords(&[TokenType::If, TokenType::Not, TokenType::Exists]) {
            action.push_str(" IF NOT EXISTS");
        }
        let mut operands: Vec<Expression> = Vec::new();
        if !self.check(TokenType::From) {
            operands.push(self.parse_name_operand()?);
        }
        self.expect_token(TokenType::From)?;
        operands.push(self.parse_location_value()?);
        Ok((action, (operands, self.parse_resource_properties()?)))
    }

    /// Parse a model's ADD VERSION, MODIFY VERSION or VERSION after its keywords.
    fn parse_model_version(&mut self, mut action: String) -> Result<(String, ActionParts)> {
        let mut operands = vec![self.parse_name_operand()?];
        match action.as_str() {
            "MODIFY VERSION" => {
                self.expect_alter_words(&[&["SET"]])?;
                action.push_str(" SET");
                return Ok((action, (operands, self.parse_resource_set()?)));
            }
            "VERSION" => {
                let alias = self.expect_alter_words(&[&["SET", "ALIAS"], &["UNSET", "ALIAS"]])?;
                if let "SET ALIAS" = alias.as_str() {
                    self.expect_token(TokenType::Eq)?;
                    operands.push(self.parse_name_operand()?);
                }
                action.push(' ');
                action.push_str(&alias);
            }
            _ => {
                self.expect_token(TokenType::From)?;
                if self.match_identifier("MODEL") {
                    action.push_str(" FROM MODEL");
                    operands.push(self.parse_name_operand()?);
                    if self.match_identifier("VERSION") {
                        operands.push(self.parse_name_operand()?);
                    }
                } else if self.check(TokenType::String) && self.peek_text().starts_with('@') {
                    operands.push(self.parse_stage_location()?);
                } else {
                    operands.push(self.parse_location_value()?);
                }
            }
        }
        Ok((action, (operands, vec![])))
    }

    /// Parse a service's FROM: an inline specification, or an optional stage path and the source's properties.
    fn parse_service_from(&mut self) -> Result<ActionParts> {
        let staged = self.is_stage_path();
        if !staged && !self.check(TokenType::Identifier) && !self.check(TokenType::Var) {
            return Ok((vec![self.parse_object_value()?], vec![]));
        }
        let operands = if staged {
            vec![self.parse_stage_path()?]
        } else {
            Vec::new()
        };
        let properties = self.parse_service_source()?;
        if properties.is_empty() && operands.is_empty() {
            return Err(self.parse_error("Expected a specification"));
        }
        Ok((operands, properties))
    }

    /// Parse an event routing table's rule action after its keywords.
    fn parse_routing_rule(&mut self, mut action: String) -> Result<(String, ActionParts)> {
        if action.ends_with("RULES") {
            let mut properties: Vec<ObjectProperty> = Vec::new();
            loop {
                let rule = self.parse_simple_name()?;
                self.expect_token(TokenType::Eq)?;
                self.expect_token(TokenType::LParen)?;
                let fields = self.parse_routing_rule_fields(true)?;
                self.expect_token(TokenType::RParen)?;
                properties.push(property("RULE", Some(rule), Some(fields)));
                if !self.match_token(TokenType::Comma) {
                    return Ok((action, (vec![], properties)));
                }
            }
        }
        let mut operands = vec![self.parse_name_operand()?];
        if action.starts_with("MODIFY") {
            action.push(' ');
            action.push_str(&self.expect_alter_words(&[&["RENAME", "TO"]])?);
            operands.push(self.parse_name_operand()?);
            return Ok((action, (operands, vec![])));
        }
        operands.push(self.parse_routing_rule_fields(false)?);
        Ok((action, (operands, vec![])))
    }

    /// Parse the rest of the remaining actions: STOP ALL, EXECUTE AS, segment columns, partitions and volumes.
    fn parse_resource_clause(&mut self, mut action: String) -> Result<(String, ActionParts)> {
        let mut operands: Vec<Expression> = Vec::new();
        let mut properties: Vec<ObjectProperty> = Vec::new();
        match action.as_str() {
            "STOP ALL" if self.match_text_seq(&["OF", "TYPE"]) => {
                let types = Tuple {
                    expressions: self.parse_object_name_list()?,
                };
                properties.push(property(
                    "OF TYPE",
                    None,
                    Some(Expression::Tuple(Box::new(types))),
                ));
            }
            "EXECUTE AS" => {
                let caller =
                    self.expect_alter_words(&[&["OWNER"], &["CALLER"], &["RESTRICTED", "CALLER"]])?;
                operands.push(Expression::Var(Box::new(Var { this: caller })));
            }
            "ADD" | "DROP" => {
                self.expect_alter_words(&[&["SEGMENT_COLUMN"]])?;
                action.push_str(" SEGMENT_COLUMN");
                self.expect_token(TokenType::Eq)?;
                operands.push(self.parse_object_value()?);
            }
            "ADD PARTITION" => {
                self.expect_token(TokenType::LParen)?;
                loop {
                    let column = self.parse_simple_name()?;
                    self.expect_token(TokenType::Eq)?;
                    let value = self.parse_object_value()?;
                    properties.push(property("PARTITION", Some(column), Some(value)));
                    if !self.match_token(TokenType::Comma) {
                        break;
                    }
                }
                self.expect_token(TokenType::RParen)?;
                self.expect_alter_words(&[&["LOCATION"]])?;
                action.push_str(" LOCATION");
                operands.push(self.parse_location_value()?);
            }
            "RESTORE VOLUME" => {
                operands.push(self.parse_name_operand()?);
                self.expect_alter_words(&[&["INSTANCES"]])?;
                let mut instances = vec![self.parse_object_value()?];
                while self.match_token(TokenType::Comma) {
                    instances.push(self.parse_object_value()?);
                }
                operands.push(Expression::Tuple(Box::new(Tuple {
                    expressions: instances,
                })));
                self.expect_alter_words(&[&["FROM", "SNAPSHOT"]])?;
                operands.push(self.parse_name_operand()?);
            }
            _ => {}
        }
        Ok((action, (operands, properties)))
    }

    /// Parse an object name operand.
    fn parse_name_operand(&mut self) -> Result<Expression> {
        Ok(Expression::Table(Box::new(self.parse_object_name()?)))
    }

    /// Parse a location: a stage path or a string.
    pub(crate) fn parse_location_value(&mut self) -> Result<Expression> {
        if self.is_stage_path() {
            return self.parse_stage_path();
        }
        self.parse_string_value()
    }

    /// Parse a string or dollar-quoted string.
    fn parse_text_value(&mut self) -> Result<Expression> {
        if !self.check(TokenType::String) && !self.check(TokenType::DollarString) {
            return Err(self.parse_error("Expected a string"));
        }
        self.parse_primary()
    }

    /// Whether an unquoted `s3://` URL starts here, the only scheme Snowflake parses without quotes.
    fn is_unquoted_s3_url(&self) -> bool {
        let adjacent = |offset: usize, token_type: TokenType| {
            matches!(
                (self.peek_nth(offset - 1), self.peek_nth(offset)),
                (Some(before), Some(token)) if token.token_type == token_type && token.span.start == before.span.end
            )
        };
        !self.is_at_end()
            && self.peek_text().eq_ignore_ascii_case(UNQUOTED_URL_SCHEME)
            && adjacent(1, TokenType::Colon)
            && adjacent(2, TokenType::Slash)
            && adjacent(3, TokenType::Slash)
    }

    /// An unquoted URL up to the first whitespace, kept as written.
    fn parse_unquoted_url(&mut self) -> Expression {
        let start = self.peek().span.start;
        let mut end = self.peek().span.end;
        self.skip();
        while !self.is_at_end()
            && self.peek().span.start == end
            && !matches!(
                self.peek().token_type,
                TokenType::Semicolon | TokenType::Comma | TokenType::LParen | TokenType::RParen
            )
        {
            end = self.peek().span.end;
            self.skip();
        }
        Expression::Var(Box::new(Var {
            this: self.source_text_range(start, end),
        }))
    }

    /// Whether the current token starts a stage path.
    pub(crate) fn is_stage_path(&self) -> bool {
        !self.is_at_end() && self.peek_text().starts_with('@')
    }

    /// Parse a stage path, which like Snowflake's ends at the first whitespace; a quoted string that starts with @ stays a string.
    pub(crate) fn parse_stage_path(&mut self) -> Result<Expression> {
        if self.check(TokenType::String) || self.check(TokenType::DollarString) {
            let text = self.peek_text().to_owned();
            self.skip();
            return Ok(Expression::Literal(Box::new(Literal::String(text))));
        }
        let start = self.peek().span.start;
        let mut end = self.peek().span.end;
        self.skip();
        while !self.is_at_end()
            && self.peek().span.start == end
            && !matches!(
                self.peek().token_type,
                TokenType::Semicolon | TokenType::Comma | TokenType::LParen | TokenType::RParen
            )
        {
            if self.check(TokenType::String) || self.peek_text().chars().any(char::is_whitespace) {
                return Err(self.parse_error("A stage path ends at whitespace"));
            }
            end = self.peek().span.end;
            self.skip();
        }
        let text = self.source_text_range(start, end);
        let (stage_name, rest) = stage_name_fields(&text);
        Ok(Expression::StageReference(Box::new(StageReference {
            name: text[..text.len() - rest.len()].to_owned(),
            path: (!rest.is_empty()).then(|| rest.to_owned()),
            file_format: None,
            pattern: None,
            quoted: false,
            stage_name: Some(stage_name),
        })))
    }

    /// Parse a service's source after FROM: SPECIFICATION or SPECIFICATION_TEMPLATE with a value, `<name> = <value>` and USING ( ... ).
    fn parse_service_source(&mut self) -> Result<Vec<ObjectProperty>> {
        let mut properties: Vec<ObjectProperty> = Vec::new();
        while !self.is_at_end() && !self.check(TokenType::Semicolon) {
            if self.check(TokenType::Using) || self.check_identifier("USING") {
                self.skip();
                properties.push(property("USING", None, Some(self.parse_value_list()?)));
                continue;
            }
            let name = self.parse_simple_name()?;
            let upper = name.name.to_ascii_uppercase();
            let bare = matches!(upper.as_str(), "SPECIFICATION" | "SPECIFICATION_TEMPLATE")
                && !self.check(TokenType::Eq);
            if !bare {
                self.expect_token(TokenType::Eq)?;
            }
            properties.push(property(&upper, None, Some(self.parse_object_value()?)));
        }
        Ok(properties)
    }

    /// Whether the current token is a literal: a string, a number, TRUE or FALSE.
    fn is_literal_value(&self) -> bool {
        self.check(TokenType::String)
            || self.check(TokenType::DollarString)
            || self.check(TokenType::Number)
            || self.check(TokenType::True)
            || self.check(TokenType::False)
    }

    /// Parse the properties of a SET: at least one TAG pair, CONTACT pair or `<name> = <value>`.
    fn parse_resource_set(&mut self) -> Result<Vec<ObjectProperty>> {
        let properties = self.parse_resource_properties()?;
        if properties.is_empty() {
            return Err(self.parse_error("Expected a property to set"));
        }
        let pairs = properties
            .iter()
            .filter(|item| item.name.is_some())
            .map(|item| item.kind.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        if !pairs.is_empty()
            && (pairs.len() > 1 || properties.iter().any(|item| item.name.is_none()))
        {
            return Err(self.parse_error("A SET of TAG or CONTACT pairs sets nothing else"));
        }
        Ok(properties)
    }

    /// Parse zero or more TAG pairs, CONTACT pairs and `<name> = <value>` properties, optionally comma-separated with a property after each comma; a policy's `AS` body only follows another property.
    fn parse_resource_properties(&mut self) -> Result<Vec<ObjectProperty>> {
        let mut properties: Vec<ObjectProperty> = Vec::new();
        while !self.is_at_end() && !self.check(TokenType::Semicolon) {
            let pairs = ["TAG", "CONTACT"]
                .into_iter()
                .find(|word| self.check_identifier(word) && !self.check_next(TokenType::Eq));
            if let Some(word) = pairs {
                self.skip();
                loop {
                    let name = match word {
                        "CONTACT" => {
                            self.parse_contact_purpose(Self::parse_simple_qualified_name)?
                        }
                        _ => (self.parse_simple_qualified_name()?, false),
                    };
                    self.expect_token(TokenType::Eq)?;
                    let value = match word {
                        "CONTACT" => self.parse_name_operand()?,
                        _ => self.parse_object_value()?,
                    };
                    properties.push(named_property(word, name, Some(value)));
                    if !self.match_token(TokenType::Comma) {
                        break;
                    }
                }
            } else if !properties.is_empty() && self.match_token(TokenType::As) {
                properties.push(property("AS", None, Some(self.parse_text_value()?)));
            } else {
                let name = self.parse_simple_name()?;
                let value = if self.match_token(TokenType::Arrow) {
                    self.parse_expression()?
                } else {
                    self.expect_token(TokenType::Eq)?;
                    match name.name.eq_ignore_ascii_case(URL_PROPERTY) && self.is_unquoted_s3_url()
                    {
                        true => self.parse_unquoted_url(),
                        false => self.parse_resource_value()?,
                    }
                };
                properties.push(parameter_property(&name, Some(value)));
                if self.match_property_comma(&mut properties)
                    && (self.is_at_end() || self.check(TokenType::Semicolon))
                {
                    return Err(self.parse_error("Expected a property after the comma"));
                }
            }
        }
        Ok(properties)
    }

    /// Parse the names an UNSET removes: TAG names, CONTACT purposes or properties, comma-separated.
    fn parse_resource_unset(&mut self) -> Result<Vec<ObjectProperty>> {
        let mut properties: Vec<ObjectProperty> = Vec::new();
        loop {
            let pairs = ["TAG", "CONTACT"].into_iter().find(|word| {
                self.check_identifier(word)
                    && !self.check_next(TokenType::Comma)
                    && !self.check_next(TokenType::Semicolon)
                    && self.current + 1 < self.tokens.len()
            });
            if let Some(word) = pairs {
                self.skip();
                loop {
                    let name = match word {
                        "CONTACT" => {
                            self.parse_contact_purpose(Self::parse_simple_qualified_name)?
                        }
                        _ => (self.parse_simple_qualified_name()?, false),
                    };
                    properties.push(named_property(word, name, None));
                    if !self.match_token(TokenType::Comma) {
                        break;
                    }
                }
            } else {
                let name = self.parse_simple_name()?;
                properties.push(parameter_property(&name, None));
            }
            if !self.match_token(TokenType::Comma) {
                return Ok(properties);
            }
        }
    }

    /// Parse a property value: a parenthesized list, a stage path or a single value.
    fn parse_resource_value(&mut self) -> Result<Expression> {
        if self.check(TokenType::LParen) {
            return self.parse_value_list();
        }
        if self.is_stage_path() {
            return self.parse_stage_path();
        }
        self.parse_object_value()
    }

    /// Parse `( [ <item> [ , ] ... ] )`, each item a value or a `<key> = <value>` or `<key> => <value>` pair; a comma needs an item after it, and only a pair may go without one.
    fn parse_value_list(&mut self) -> Result<Expression> {
        self.expect_token(TokenType::LParen)?;
        let mut items: Vec<Expression> = Vec::new();
        while !self.match_token(TokenType::RParen) {
            let item = self.parse_resource_value()?;
            let arrow = self.match_token(TokenType::FArrow);
            let pair = arrow || self.check(TokenType::Eq);
            items.push(if arrow {
                keyed_pair(item, self.parse_resource_value()?, true)
            } else if self.match_token(TokenType::Eq) {
                keyed_pair(pair_key(item), self.parse_resource_value()?, false)
            } else {
                item
            });
            let comma = self.match_token(TokenType::Comma);
            if comma && self.check(TokenType::RParen) {
                return Err(self.parse_error("Expected a value after the comma"));
            }
            if !comma && !pair && !self.check(TokenType::RParen) && !self.is_at_end() {
                return Err(self.parse_error("Expected , between values"));
            }
            if self.is_at_end() {
                return Err(self.parse_error("Expected )"));
            }
        }
        Ok(Expression::Tuple(Box::new(Tuple { expressions: items })))
    }
}

/// The key of a `<key> = <value>` pair: an unqualified name is the key itself, not an object.
pub(super) fn pair_key(item: Expression) -> Expression {
    match item {
        Expression::Table(table) if table.schema.is_none() && table.catalog.is_none() => {
            Expression::Identifier(table.name)
        }
        other => other,
    }
}
