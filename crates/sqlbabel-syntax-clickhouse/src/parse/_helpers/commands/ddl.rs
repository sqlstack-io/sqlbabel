//! `ParserCreateQuery`, `ParserDropQuery` and `ParserAlterQuery`, for the forms SQLBuild emits.

use crate::parse::constants::{
    ADD_CONSTRAINT_KEYWORD, ADD_STATISTICS_KEYWORD, ATTACH_PART_KEYWORD, CHECK_KEYWORD,
    COMMENT_COLUMN_KEYWORD, EVERY_KEYWORD, HYPHENATED_UUID_LENGTH, MATERIALIZE_COLUMN_KEYWORD,
    MATERIALIZED_KEYWORD, OFFSET_KEYWORD, TEMPORARY_KEYWORD, TO_TABLE_KEYWORD, UNFREEZE_KEYWORD,
    UPDATE_KEYWORD, WINDOW_KEYWORD,
};
use sqlbabel_syntax::DataType;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::columns::models::{
    AlterTableAction, ColumnDef, ColumnPosition, MergeTreeTTL, TableConstraint,
};
use sqlbabel_syntax::expressions::names::models::Identifier;
use sqlbabel_syntax::expressions::operators::models::PrimaryKey;
use sqlbabel_syntax::expressions::queries::models::{OrderBy, Ordered};
use sqlbabel_syntax::expressions::schema_objects::models::{
    CreateDatabase, CreateFunction, CreateView, FunctionBody, FunctionParameter, ViewColumn,
};
use sqlbabel_syntax::expressions::statements::models::Schema;
use sqlbabel_syntax::expressions::tables::models::{
    CreateTable, EngineProperty, OnCluster, PartitionedByProperty, SampleProperty,
    SchemaCommentProperty, SettingsProperty,
};
use sqlbabel_syntax::tokens::models::SourceSpan;

use crate::parse::_helpers::commands::statements::alter;
use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::{binary, call, function, string, table, var};
use crate::scan::models::TokenKind;

fn boxed(this: Expression) -> Box<Expression> {
    Box::new(this)
}

impl Parser<'_> {
    /// `CREATE [OR REPLACE] ...`: a database, a table (temporary or not), a view or a function.
    pub(crate) fn create_statement(&mut self) -> Parsing<Expression> {
        let at: usize = self.at;
        if self.eat_kw("REPLACE") {
            return self.create_table(false, false, true);
        }
        self.expect_kw("CREATE")?;
        let or_replace: bool = self.eat_kws(&["OR", "REPLACE"]);
        if self.kw_in(0, &["MATERIALIZED", "WINDOW"]) || self.kws(&["TEMPORARY", "VIEW"]) {
            if or_replace {
                return Err(self.error());
            }
            let kind = self.statement_words(&["TEMPORARY", "MATERIALIZED", "WINDOW"])?;
            return self.create_view(false, kind);
        }
        if self.eat_kw("TEMPORARY") {
            return self.create_table(or_replace, true, false);
        }
        match self.word_at(0).as_deref() {
            Some("DATABASE") => self.create_database(or_replace),
            Some("TABLE") => self.create_table(or_replace, false, false),
            Some("VIEW") => self.create_view(or_replace, "VIEW"),
            Some("FUNCTION") => self.create_function(or_replace),
            Some("DICTIONARY") => self.create_dictionary(if or_replace {
                "CREATE OR REPLACE DICTIONARY"
            } else {
                "CREATE DICTIONARY"
            }),
            Some(
                "LIVE" | "USER" | "ROLE" | "ROW" | "MASKING" | "POLICY" | "QUOTA" | "SETTINGS"
                | "PROFILE" | "WORKLOAD" | "RESOURCE" | "NAMED" | "INDEX" | "UNIQUE",
            ) => {
                self.at = at;
                self.unsupported_statement()
            }
            _ => Err(self.error()),
        }
    }

    /// `IF NOT EXISTS`, if next.
    fn if_not_exists(&mut self) -> bool {
        self.eat_kws(&["IF", "NOT", "EXISTS"])
    }

    /// `DATABASE [IF NOT EXISTS] name [ON CLUSTER c] [ENGINE = e] [COMMENT 'c']`.
    fn create_database(&mut self, or_replace: bool) -> Parsing<Expression> {
        self.expect_kw("DATABASE")?;
        let if_not_exists: bool = self.if_not_exists();
        let name: Identifier = self.ident()?;
        let mut node: CreateDatabase = CreateDatabase::new(String::new());
        node.name = name;
        node.or_replace = or_replace;
        node.if_not_exists = if_not_exists;
        if let Some(cluster) = self.on_cluster()? {
            node.properties
                .push(Expression::OnCluster(Box::new(cluster)));
        }
        if self.eat_kw("ENGINE") {
            self.eat(TokenKind::Equals);
            let engine: Expression = self.engine()?;
            node.properties
                .push(Expression::EngineProperty(Box::new(EngineProperty {
                    this: boxed(engine),
                })));
        }
        if self.eat_kw("COMMENT") {
            let comment: Expression = self.string_expression()?;
            node.properties
                .push(Expression::SchemaCommentProperty(Box::new(
                    SchemaCommentProperty {
                        this: boxed(comment),
                    },
                )));
        }
        Ok(Expression::CreateDatabase(Box::new(node)))
    }

    /// `ParserIdentifierWithOptionalParameters`: an engine name, with arguments in brackets.
    pub(crate) fn engine(&mut self) -> Parsing<Expression> {
        let parts: Vec<Identifier> = self.compound_identifier()?;
        match self.eat(TokenKind::OpeningRoundBracket) {
            true => self.function_layer(parts),
            false => Ok(crate::parse::_helpers::tree::nodes::column_from(parts)),
        }
    }

    /// `TABLE name [UUID] [ON CLUSTER] [(columns)] [AS source] [storage] [COMMENT] [AS query]`.
    fn create_table(
        &mut self,
        or_replace: bool,
        temporary: bool,
        replace_only: bool,
    ) -> Parsing<Expression> {
        self.expect_kw("TABLE")?;
        let mut node: CreateTable = CreateTable::new(String::new());
        node.replace_only = replace_only;
        node.or_replace = or_replace;
        node.temporary = temporary;
        node.if_not_exists = !or_replace && !replace_only && self.if_not_exists();
        node.name = self.table_name()?;
        if self.eat_kw("UUID") {
            node.uuid = Some(self.string_literal()?);
        }
        node.on_cluster = self.on_cluster()?;
        let declared = self.eat(TokenKind::OpeningRoundBracket);
        if declared {
            loop {
                if self.eat_kw("CONSTRAINT") {
                    let name = Some(self.ident()?);
                    let kind = self.statement_words(&["CHECK", "ASSUME"])?;
                    let expression = self.expression()?;
                    node.constraints.push(if kind == CHECK_KEYWORD {
                        TableConstraint::Check {
                            name,
                            expression,
                            modifiers: Default::default(),
                        }
                    } else {
                        TableConstraint::Assume { name, expression }
                    });
                } else if self.eat_kws(&["PRIMARY", "KEY"]) {
                    node.properties.push(self.storage_clause(1)?);
                } else {
                    node.columns.push(self.table_column()?);
                }
                if !self.eat(TokenKind::Comma) || self.is(TokenKind::ClosingRoundBracket) {
                    break;
                }
            }
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
        }
        let before_storage = node.properties.len();
        node.properties = self.storage(node.properties)?;
        let storage = node.properties.len() != before_storage;
        if self.kw_in(0, &["CLONE", "EMPTY"]) && self.kw_at(1, "AS") {
            node.properties
                .push(var(self.statement_words(&["CLONE", "EMPTY"])?));
        }
        if self.eat_kw("AS") {
            if declared && (storage || temporary) {
                node.as_select = Some(self.select_with_union()?);
            } else {
                if !declared && (self.kw_in(0, &["SELECT", "WITH", "FROM"]) || self.subquery_at(0))
                {
                    node.as_select = self.optional(Self::select_with_union);
                }
                if node.as_select.is_none() {
                    if !storage && self.kind_at(1, TokenKind::OpeningRoundBracket) {
                        node.as_select = Some(self.engine()?);
                    } else if !declared {
                        node.clone_source = Some(self.table_name()?);
                        if !storage {
                            node.properties = self.storage(node.properties)?;
                        }
                    } else {
                        return Err(self.error());
                    }
                }
            }
        }
        if self.eat_kw("COMMENT") {
            let comment: Expression = self.string_expression()?;
            node.properties
                .push(Expression::SchemaCommentProperty(Box::new(
                    SchemaCommentProperty {
                        this: boxed(comment),
                    },
                )));
        }
        Ok(Expression::CreateTable(Box::new(node)))
    }

    /// A mutation's WHERE clause does not accept an aliased expression.
    pub(crate) fn mutation_predicate(&mut self) -> Parsing<Expression> {
        self.expect_kw("WHERE")?;
        let predicate: Expression = self.expression()?;
        let mut inner: &Expression = &predicate;
        while let Expression::Paren(paren) = inner {
            inner = &paren.this;
        }
        if matches!(inner, Expression::Alias(_)) {
            return Err(self.error());
        }
        Ok(predicate)
    }

    /// `ParserStorage`: `ENGINE`, then the key and `TTL` clauses in any order, then `SETTINGS`.
    pub(crate) fn storage(&mut self, mut properties: Vec<Expression>) -> Parsing<Vec<Expression>> {
        if self.eat_kw("ENGINE") {
            self.eat(TokenKind::Equals);
            let engine: Expression = self.engine()?;
            properties.push(Expression::EngineProperty(Box::new(EngineProperty {
                this: boxed(engine),
            })));
        }
        let mut seen: [bool; 5] = [false; 5];
        loop {
            let clause: Option<usize> = [
                self.kws(&["PARTITION", "BY"]),
                self.kws(&["PRIMARY", "KEY"]),
                self.kws(&["ORDER", "BY"]),
                self.kws(&["SAMPLE", "BY"]),
                self.kw("TTL"),
            ]
            .iter()
            .enumerate()
            .position(|(index, found)| *found && !seen[index]);
            let Some(index) = clause else {
                break;
            };
            seen[index] = true;
            self.at += match index {
                4 => 1,
                _ => 2,
            };
            properties.push(self.storage_clause(index)?);
        }
        if self.eat_kw("SETTINGS") {
            let expressions: Vec<Expression> = self.settings_list()?;
            properties.push(Expression::SettingsProperty(Box::new(SettingsProperty {
                expressions,
            })));
        }
        Ok(properties)
    }

    /// The storage clause `index` names in `storage`, its words consumed.
    fn storage_clause(&mut self, index: usize) -> Parsing<Expression> {
        Ok(match index {
            0 => Expression::PartitionedByProperty(Box::new(PartitionedByProperty {
                this: boxed(self.expression()?),
            })),
            1 => Expression::PrimaryKey(Box::new(PrimaryKey {
                this: None,
                expressions: vec![self.expression()?],
                options: Vec::new(),
                include: None,
            })),
            2 => Expression::OrderBy(Box::new(OrderBy {
                keyword_span: Default::default(),
                expressions: vec![self.storage_order()?],
                siblings: false,
                comments: Vec::new(),
                all: None,
            })),
            3 => Expression::SampleProperty(Box::new(SampleProperty {
                this: boxed(self.expression()?),
            })),
            _ => Expression::MergeTreeTTL(Box::new(MergeTreeTTL {
                expressions: self.comma_list(|parser| parser.ttl_element())?,
                where_: None,
                group: None,
                aggregates: None,
            })),
        })
    }

    /// `ParserStorageOrderByClause`: one key with an optional direction, or `[tuple](...)`.
    fn storage_order(&mut self) -> Parsing<Ordered> {
        let this: Expression = self.expression()?;
        let desc: bool = self.eat_kw("DESC") || self.eat_kw("DESCENDING");
        let asc: bool = !desc && (self.eat_kw("ASC") || self.eat_kw("ASCENDING"));
        Ok(crate::parse::_helpers::tree::nodes::ordered(
            this, desc, asc, None,
        ))
    }

    /// `ParserTTLElement`, for the `expr [DELETE]` form; moves and recompression are gaps.
    fn ttl_element(&mut self) -> Parsing<Expression> {
        let this: Expression = self.expression()?;
        let start: usize = self.offset();
        if self.eat_kw("DELETE") {
            if self.eat_kw("WHERE") {
                self.expression()?;
                self.gap("ttl_action", start);
            }
            return Ok(this);
        }
        if self.kws(&["TO", "DISK"])
            || self.kws(&["TO", "VOLUME"])
            || self.kw("RECOMPRESS")
            || self.kws(&["GROUP", "BY"])
        {
            self.skip_ttl_action()?;
            self.gap("ttl_action", start);
        }
        Ok(this)
    }

    /// The rest of a TTL action, up to the next `,` at this depth or the clause's end.
    fn skip_ttl_action(&mut self) -> Parsing<()> {
        while !self.at_end()
            && !self.is(TokenKind::Comma)
            && !self.kw("SETTINGS")
            && !self.kw("AS")
            && !self.is(TokenKind::ClosingRoundBracket)
        {
            if self.eat(TokenKind::OpeningRoundBracket) {
                self.layer_elements(TokenKind::ClosingRoundBracket)?;
                continue;
            }
            self.advance()?;
        }
        Ok(())
    }

    /// CREATE and ATTACH need a type or an expression from which to infer it.
    pub(crate) fn table_column(&mut self) -> Parsing<ColumnDef> {
        let column = self.column_declaration(false)?;
        if column.no_type
            && column.default.is_none()
            && column.materialized_expr.is_none()
            && column.alias_expr.is_none()
            && !matches!(column.ephemeral, Some(Some(_)))
        {
            return Err(self.error());
        }
        Ok(column)
    }

    /// `ParserColumnDeclaration`; a table index, constraint or projection is a gap.
    fn column_declaration(&mut self, alter_type: bool) -> Parsing<ColumnDef> {
        if self.kw_in(0, &["INDEX", "CONSTRAINT", "PROJECTION"]) || self.kws(&["PRIMARY", "KEY"]) {
            let start: usize = self.offset();
            self.skip_element()?;
            self.gap("table_element", start);
            return Ok(ColumnDef::new(String::new(), DataType::Unknown));
        }
        let name: Identifier = self.ident()?;
        if alter_type {
            self.expect_kw("TYPE")?;
        }
        let typed: bool = !self.kw_in(
            0,
            &[
                "NULL",
                "NOT",
                "DEFAULT",
                "MATERIALIZED",
                "EPHEMERAL",
                "ALIAS",
                "COMMENT",
                "CODEC",
                "TTL",
            ],
        ) && !self.is(TokenKind::Comma)
            && !self.is(TokenKind::ClosingRoundBracket);
        let data_type: DataType = match typed {
            true => self.data_type()?,
            false => DataType::Unknown,
        };
        let mut column: ColumnDef = ColumnDef::new(String::new(), data_type);
        column.name = name;
        column.no_type = !typed;
        if self.eat_kws(&["NOT", "NULL"]) {
            column.nullable = Some(false);
        } else if self.eat_kw("NULL") {
            column.nullable = Some(true);
        }
        match self.word_at(0).as_deref() {
            Some("DEFAULT") => {
                self.at += 1;
                column.default = Some(self.expression()?);
            }
            Some("MATERIALIZED") => {
                self.at += 1;
                column.materialized_expr = Some(boxed(self.expression()?));
            }
            Some("ALIAS") => {
                self.at += 1;
                column.alias_expr = Some(boxed(self.expression()?));
            }
            Some("EPHEMERAL") => {
                self.at += 1;
                let value: Option<Box<Expression>> = match self.is(TokenKind::Comma)
                    || self.is(TokenKind::ClosingRoundBracket)
                    || self.kw_in(0, &["COMMENT", "CODEC", "TTL"])
                {
                    true => None,
                    false => Some(boxed(self.expression()?)),
                };
                column.ephemeral = Some(value);
            }
            _ => {}
        }
        if self.eat_kw("COMMENT") {
            column.comment = Some(self.string_literal()?);
        }
        if self.kw("CODEC") && self.kind_at(1, TokenKind::OpeningRoundBracket) {
            let start: usize = self.offset();
            self.at += 2;
            column.codecs = self.comma_list(|parser| {
                let name = parser.ident()?;
                if !parser.eat(TokenKind::OpeningRoundBracket) {
                    return Ok(Expression::Identifier(name));
                }
                let args = parser.layer_elements(TokenKind::ClosingRoundBracket)?;
                Ok(Expression::Function(Box::new(function(vec![name], args))))
            })?;
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
            column.codec = Some(self.text_from(start));
        }
        if self.eat_kw("TTL") {
            column.ttl_expr = Some(boxed(self.expression()?));
        }
        if self.kw("SETTINGS") && self.kind_at(1, TokenKind::OpeningRoundBracket) {
            self.at += 2;
            let expressions = self.settings_list()?;
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
            column
                .options
                .push(Expression::SettingsProperty(Box::new(SettingsProperty {
                    expressions,
                })));
        }
        Ok(column)
    }

    /// A table element this parser does not read, up to the next `,` or `)` at this depth.
    fn skip_element(&mut self) -> Parsing<()> {
        while !self.at_end()
            && !self.is(TokenKind::Comma)
            && !self.is(TokenKind::ClosingRoundBracket)
        {
            if self.eat(TokenKind::OpeningRoundBracket) {
                self.layer_elements(TokenKind::ClosingRoundBracket)?;
                continue;
            }
            self.advance()?;
        }
        Ok(())
    }

    fn create_view(&mut self, or_replace: bool, kind: &str) -> Parsing<Expression> {
        let materialized = kind == MATERIALIZED_KEYWORD;
        let window = kind == WINDOW_KEYWORD;
        self.expect_kw("VIEW")?;
        let if_not_exists = !or_replace && self.if_not_exists();
        let name = self.table_name()?;
        let mut options: Vec<Expression> = Vec::new();
        if self.eat_kw("UUID") {
            let uuid = self.string_literal()?;
            if !matches!(uuid.len(), 32 | 36)
                || !uuid.bytes().enumerate().all(|(i, b)| {
                    if uuid.len() == HYPHENATED_UUID_LENGTH && matches!(i, 8 | 13 | 18 | 23) {
                        b == b'-'
                    } else {
                        b.is_ascii_hexdigit()
                    }
                })
            {
                return Err(self.error());
            }
            options.push(call("UUID", vec![string(&uuid)]));
        }
        let on_cluster: Option<OnCluster> = self.on_cluster()?;
        let refresh = materialized && self.eat_kw("REFRESH");
        if refresh {
            options.push(call("REFRESH", self.refresh_schedule()?));
        }
        let to_table = if (materialized || window) && self.eat_kw("TO") {
            Some(self.table_name()?)
        } else {
            None
        };
        let mut columns: Vec<ViewColumn> = Vec::new();
        let mut schema = None;
        if self.eat(TokenKind::OpeningRoundBracket) {
            if !window
                && (self.kind_at(1, TokenKind::Comma)
                    || self.kind_at(1, TokenKind::ClosingRoundBracket))
            {
                columns = self.comma_list(|p| {
                    let mut column = ViewColumn::new(String::new());
                    column.name = p.ident()?;
                    Ok(column)
                })?;
            } else {
                schema = Some(Box::new(Schema {
                    this: None,
                    expressions: self
                        .comma_list(|p| Ok(Expression::ColumnDef(Box::new(p.table_column()?))))?,
                }));
            }
            self.expect_kind(TokenKind::ClosingRoundBracket)?;
        }
        let mut table_properties: Vec<Expression> = Vec::new();
        let mut population = None;
        if window {
            options.push(var("WINDOW"));
            if self.eat_kw("INNER") {
                if !self.kw("ENGINE") {
                    return Err(self.error());
                }
                options.push(call("INNER", self.storage(Vec::new())?));
            }
        }
        if (window || materialized) && to_table.is_none() {
            table_properties = self.storage(table_properties)?;
        }
        if window {
            for clause in ["WATERMARK", "ALLOWED_LATENESS"] {
                if self.eat_kw(clause) {
                    self.eat(TokenKind::Equals);
                    options.push(call(clause, vec![self.expression()?]));
                }
            }
        }
        if (window || materialized && to_table.is_none()) && self.eat_kw("POPULATE") {
            population = Some("POPULATE".to_owned());
        }
        if (window || materialized && (to_table.is_none() || refresh))
            && population.is_none()
            && self.eat_kw("EMPTY")
        {
            population = Some("EMPTY".to_owned());
        }
        if !window {
            options.extend(self.view_security()?);
        }
        self.expect_kw("AS")?;
        let query: Expression = self.select_with_union()?;
        let mut node: CreateView = CreateView::new(String::new(), query);
        if self.eat_kw("COMMENT") {
            node.comment = Some(self.string_literal()?);
        }
        node.temporary = kind == TEMPORARY_KEYWORD;
        node.materialized = materialized;
        node.columns = columns;
        node.schema = schema;
        node.to_table = to_table;
        node.table_properties = table_properties;
        node.clickhouse_population = population;
        node.options = options;
        node.name = name;
        node.or_replace = or_replace;
        node.if_not_exists = if_not_exists;
        node.on_cluster = on_cluster;
        Ok(Expression::CreateView(Box::new(node)))
    }

    fn view_security(&mut self) -> Parsing<Vec<Expression>> {
        let mut options: Vec<Expression> = Vec::new();
        let mut definer = false;
        let mut security = false;
        loop {
            if !definer && self.eat_kw("DEFINER") {
                self.expect_kind(TokenKind::Equals)?;
                let user = if self.eat_kw("CURRENT_USER") {
                    var("CURRENT_USER")
                } else {
                    self.access_name()?
                };
                options.push(call("DEFINER", vec![user]));
                definer = true;
            } else if !security && self.eat_kws(&["SQL", "SECURITY"]) {
                let mode = self.statement_words(&["DEFINER", "INVOKER", "NONE"])?;
                options.push(call("SQL SECURITY", vec![var(mode)]));
                security = true;
            } else {
                return Ok(options);
            }
        }
    }

    fn refresh_schedule(&mut self) -> Parsing<Vec<Expression>> {
        let mode = self.statement_words(&["EVERY", "AFTER"])?;
        let (period, minimum) = self.refresh_interval(mode)?;
        let mut schedule = vec![period];
        if mode == EVERY_KEYWORD && self.eat_kw("OFFSET") {
            let (offset, maximum) = self.refresh_interval("OFFSET")?;
            if maximum >= minimum {
                return Err(self.error());
            }
            schedule.push(offset);
        }
        if self.eat_kws(&["RANDOMIZE", "FOR"]) {
            schedule.push(self.refresh_interval("RANDOMIZE FOR")?.0);
        }
        if mode == EVERY_KEYWORD && self.eat_kws(&["DEPENDS", "ON"]) {
            schedule.push(call(
                "DEPENDS ON",
                self.comma_list(|p| Ok(Expression::Table(Box::new(p.table_name()?))))?,
            ));
        }
        if self.eat_kw("SETTINGS") {
            schedule.push(call("SETTINGS", self.settings_list()?));
        }
        if self.eat_kw("APPEND") {
            schedule.push(var("APPEND"));
        }
        Ok(schedule)
    }

    /// Compare the longest possible offset against the shortest possible period, as CalendarTimeInterval does for months and complete years.
    fn refresh_interval(&mut self, clause: &str) -> Parsing<(Expression, u128)> {
        use sqlbabel_syntax::expressions::types::models::IntervalUnit;
        let mut parts: Vec<Expression> = Vec::new();
        let mut seen: Vec<IntervalUnit> = Vec::new();
        let (mut months, mut seconds) = (0u128, 0u128);
        loop {
            let count = u128::from(self.unsigned_number()?);
            let value = self.literal_value()?;
            let unit = self.word_at(0).unwrap_or_default();
            let Some(kind) = crate::parse::_helpers::values::primary::interval_unit(&unit) else {
                return Err(self.error());
            };
            if seen.contains(&kind) {
                return Err(self.error());
            }
            seen.push(kind);
            match kind {
                IntervalUnit::Year => months += count * 12,
                IntervalUnit::Quarter => months += count * 3,
                IntervalUnit::Month => months += count,
                IntervalUnit::Week => seconds += count * 604800,
                IntervalUnit::Day => seconds += count * 86400,
                IntervalUnit::Hour => seconds += count * 3600,
                IntervalUnit::Minute => seconds += count * 60,
                IntervalUnit::Second => seconds += count,
                _ => return Err(self.error()),
            }
            self.at += 1;
            parts.push(call(&unit, vec![value]));
            if !self.is(TokenKind::Number) {
                break;
            }
        }
        if (matches!(clause, "EVERY" | "AFTER") && months == 0 && seconds == 0)
            || (clause == EVERY_KEYWORD && months != 0 && seconds != 0)
        {
            return Err(self.error());
        }
        let (year, month) = if clause == OFFSET_KEYWORD {
            (366, 31)
        } else {
            (365, 28)
        };
        let days = months / 12 * year + months % 12 * month;
        Ok((call(clause, parts), days * 86400 + seconds))
    }

    /// `ParserCreateFunctionQuery`: `FUNCTION [IF NOT EXISTS] name [ON CLUSTER c] AS lambda`.
    fn create_function(&mut self, or_replace: bool) -> Parsing<Expression> {
        self.expect_kw("FUNCTION")?;
        let if_not_exists: bool = self.if_not_exists();
        let name: Identifier = self.ident()?;
        let cluster = self.on_cluster()?;
        self.expect_kw("AS")?;
        let body: Expression = self.expression()?;
        let Expression::Lambda(lambda) = body else {
            return Err(self.error_with("Syntax error: the function body must be a lambda", true));
        };
        let mut node: CreateFunction = CreateFunction::new(String::new());
        node.name = table(vec![name]);
        if let Some(cluster) = cluster {
            node.options.push(Expression::OnCluster(Box::new(cluster)));
        }
        node.or_replace = or_replace;
        node.if_not_exists = if_not_exists;
        node.has_parens = true;
        node.parameters = lambda
            .parameters
            .iter()
            .map(|parameter| FunctionParameter {
                not_null: false,
                not_written_as: None,
                comment: None,
                comment_written: None,
                name: Some(parameter.clone()),
                data_type: DataType::Unknown,
                mode: None,
                default: None,
                mode_text: None,
                span: SourceSpan::default(),
            })
            .collect();
        node.body = Some(FunctionBody::Expression(Expression::Lambda(lambda)));
        Ok(Expression::CreateFunction(Box::new(node)))
    }

    /// `ParserAlterQuery` for a table: `ALTER TABLE name [ON CLUSTER c] action, ...`.
    pub(crate) fn alter_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("ALTER")?;
        let temporary = self.eat_kw("TEMPORARY");
        self.expect_kw("TABLE")?;
        let name = self.table_name()?;
        let on_cluster: Option<OnCluster> = self.on_cluster()?;
        let actions: Vec<AlterTableAction> = self.comma_list(|parser| parser.alter_action())?;
        self.output_clauses()?;
        Ok(alter(name, actions, on_cluster, temporary))
    }

    pub(crate) fn unsigned_number(&self) -> Parsing<u64> {
        let token = self
            .peek()
            .filter(|t| t.kind == TokenKind::Number)
            .ok_or_else(|| self.error())?;
        token.value.parse::<u64>().map_err(|_| self.error())
    }

    /// One action in a comma-separated ALTER TABLE statement.
    fn alter_action(&mut self) -> Parsing<AlterTableAction> {
        let start: usize = self.offset();
        if self.eat_kws(&["ADD", "COLUMN"]) {
            let if_not_exists: bool = self.if_not_exists();
            let column: ColumnDef = self.column_declaration(false)?;
            let position: Option<ColumnPosition> = self.column_position()?;
            return Ok(AlterTableAction::AddColumn {
                column,
                if_not_exists,
                position,
                column_keyword: false,
                keyword: None,
            });
        }
        if self.eat_kws(&["DROP", "COLUMN"]) {
            let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
            let name: Identifier = self.ident()?;
            return Ok(AlterTableAction::DropColumn {
                name,
                if_exists,
                cascade: false,
                column_keyword: false,
                keyword: None,
            });
        }
        if self.eat_kws(&["MODIFY", "COLUMN"]) {
            let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
            if self.kw_in(1, &["REMOVE", "MODIFY", "RESET"]) {
                let mut operands: Vec<Expression> = Vec::new();
                if if_exists {
                    operands.push(var("IF EXISTS"));
                }
                operands.push(Expression::Identifier(self.ident()?));
                let action =
                    self.statement_words(&["REMOVE", "MODIFY SETTING", "RESET SETTING"])?;
                let values = match action {
                    "REMOVE" => vec![var(self.statement_words(&[
                        "DEFAULT",
                        "MATERIALIZED",
                        "ALIAS",
                        "COMMENT",
                        "CODEC",
                        "TTL",
                        "SETTINGS",
                    ])?)],
                    "MODIFY SETTING" => self.settings_list()?,
                    _ => self.comma_list(|p| Ok(Expression::Identifier(p.ident()?)))?,
                };
                operands.push(call(action, values));
                return Ok(AlterTableAction::Operation {
                    kind: "MODIFY COLUMN".to_owned(),
                    operands,
                });
            }
            let column: ColumnDef = self.column_declaration(false)?;
            let position: Option<ColumnPosition> = self.column_position()?;
            return Ok(AlterTableAction::ModifyColumn {
                column,
                if_exists,
                position,
            });
        }
        if self.eat_kws(&["RENAME", "COLUMN"]) {
            let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
            let old_name: Identifier = self.ident()?;
            self.expect_kw("TO")?;
            let new_name: Identifier = self.ident()?;
            return Ok(AlterTableAction::RenameColumn {
                old_name,
                new_name,
                if_exists,
            });
        }
        if self.kw("DELETE") && !self.kw_at(1, "IN") {
            self.at += 1;
            let where_clause: Expression = self.mutation_predicate()?;
            return Ok(AlterTableAction::Delete { where_clause });
        }
        if self.eat_kws(&["REPLACE", "PARTITION"]) {
            let partition: Expression = self.partition()?;
            self.expect_kw("FROM")?;
            let source: Expression = Expression::Table(Box::new(self.table_name()?));
            return Ok(AlterTableAction::ReplacePartition {
                partition,
                source: Some(boxed(source)),
            });
        }
        self.alter_operation(start)
    }

    fn alter_operation(&mut self, start: usize) -> Parsing<AlterTableAction> {
        let kind = self.statement_words(&[
            "UPDATE",
            "DELETE",
            "MODIFY COMMENT",
            "MODIFY TTL",
            "REMOVE TTL",
            "MODIFY ORDER BY",
            "MODIFY SAMPLE BY",
            "REMOVE SAMPLE BY",
            "MODIFY SETTING",
            "RESET SETTING",
            "MODIFY QUERY",
            "FREEZE",
            "UNFREEZE",
            "REWRITE PARTS",
            "MATERIALIZE TTL",
            "APPLY DELETED MASK",
            "APPLY PATCHES",
            "DROP PARTITION",
            "DROP PART",
            "DROP DETACHED PARTITION",
            "DROP DETACHED PART",
            "ATTACH PARTITION",
            "ATTACH PART",
            "DETACH PARTITION",
            "DETACH PART",
            "FORGET PARTITION",
            "FETCH PARTITION",
            "FETCH PART",
            "MOVE PARTITION",
            "MOVE PART",
            "CLEAR COLUMN",
            "CLEAR INDEX",
            "CLEAR PROJECTION",
            "MATERIALIZE COLUMN",
            "MATERIALIZE INDEX",
            "MATERIALIZE PROJECTION",
            "DROP INDEX",
            "DROP PROJECTION",
            "DROP CONSTRAINT",
            "COMMENT COLUMN",
            "ADD CONSTRAINT",
            "ADD PROJECTION",
            "ADD INDEX",
            "ADD STATISTICS",
            "DROP STATISTICS",
            "MODIFY STATISTICS",
            "CLEAR STATISTICS",
            "MATERIALIZE STATISTICS",
            "ALTER COLUMN",
            "MODIFY REFRESH",
            "MODIFY",
            "UNLOCK SNAPSHOT",
        ])?;
        let mut operands: Vec<Expression> = Vec::new();
        match kind {
            "UPDATE" | "DELETE" => {
                if kind == UPDATE_KEYWORD {
                    operands = self.comma_list(|p| {
                        let column = Expression::Identifier(p.ident()?);
                        p.expect_kind(TokenKind::Equals)?;
                        Ok(binary(Expression::Eq, column, p.expression()?))
                    })?;
                }
                operands.extend(self.in_partition()?);
                operands.push(call("WHERE", vec![self.mutation_predicate()?]));
            }
            "MODIFY COMMENT" => operands.push(self.string_expression()?),
            "MODIFY TTL" => operands = self.comma_list(Self::ttl_element)?,
            "MODIFY SAMPLE BY" | "MODIFY ORDER BY" => operands.push(self.expression()?),
            "MODIFY QUERY" => operands.push(self.select_with_union()?),
            "MODIFY" => {
                operands.extend(self.view_security()?);
                if operands.is_empty() {
                    return Err(self.error());
                }
            }
            "MODIFY REFRESH" => operands = self.refresh_schedule()?,
            "MODIFY SETTING" => operands = self.settings_list()?,
            "RESET SETTING" => {
                operands = self.comma_list(|p| Ok(Expression::Identifier(p.ident()?)))?
            }
            "REMOVE TTL" | "REMOVE SAMPLE BY" => {}
            "ADD STATISTICS"
            | "MODIFY STATISTICS"
            | "DROP STATISTICS"
            | "CLEAR STATISTICS"
            | "MATERIALIZE STATISTICS" => {
                let scoped = matches!(kind, "CLEAR STATISTICS" | "MATERIALIZE STATISTICS");
                let typed = matches!(kind, "ADD STATISTICS" | "MODIFY STATISTICS");
                if scoped && self.eat_kw("ALL") {
                    operands.push(var("ALL"));
                } else {
                    if kind == ADD_STATISTICS_KEYWORD && self.if_not_exists() {
                        operands.push(var("IF NOT EXISTS"));
                    } else if !typed && self.eat_kws(&["IF", "EXISTS"]) {
                        operands.push(var("IF EXISTS"));
                    }
                    operands.extend(self.comma_list(|p| Ok(Expression::Identifier(p.ident()?)))?);
                    if typed {
                        self.expect_kw("TYPE")?;
                        operands.push(call("TYPE", self.comma_list(Self::engine)?));
                    } else if scoped {
                        operands.extend(self.in_partition()?);
                    }
                }
            }
            "ALTER COLUMN" => {
                if self.eat_kws(&["IF", "EXISTS"]) {
                    operands.push(var("IF EXISTS"));
                }
                let column = self.column_declaration(true)?;
                if column.no_type {
                    return Err(self.error());
                }
                operands.push(Expression::ColumnDef(Box::new(column)));
                operands.extend(self.alter_position()?);
            }
            "ADD CONSTRAINT" | "ADD INDEX" | "ADD PROJECTION" => {
                operands = self.add_table_element(kind)?;
            }
            "FREEZE" | "UNFREEZE" => {
                if self.eat_kw("PARTITION") {
                    operands.push(call("PARTITION", vec![self.partition()?]));
                }
                if kind == UNFREEZE_KEYWORD || self.kw("WITH") {
                    self.expect_kws(&["WITH", "NAME"])?;
                    operands.push(call("WITH NAME", vec![self.string_expression()?]));
                }
            }
            "REWRITE PARTS" | "MATERIALIZE TTL" | "APPLY DELETED MASK" | "APPLY PATCHES" => {
                operands.extend(self.in_partition()?)
            }
            "CLEAR COLUMN"
            | "CLEAR INDEX"
            | "CLEAR PROJECTION"
            | "MATERIALIZE COLUMN"
            | "MATERIALIZE INDEX"
            | "MATERIALIZE PROJECTION"
            | "DROP INDEX"
            | "DROP PROJECTION"
            | "DROP CONSTRAINT"
            | "COMMENT COLUMN" => {
                if kind != MATERIALIZE_COLUMN_KEYWORD && self.eat_kws(&["IF", "EXISTS"]) {
                    operands.push(var("IF EXISTS"));
                }
                operands.push(Expression::Identifier(self.ident()?));
                if kind == COMMENT_COLUMN_KEYWORD {
                    operands.push(self.string_expression()?);
                } else if !kind.starts_with("DROP ") {
                    operands.extend(self.in_partition()?);
                }
            }
            action if action.ends_with(" PARTITION") || action.ends_with(" PART") => {
                let part = action.ends_with(" PART");
                operands.push(if part {
                    self.string_expression()?
                } else {
                    self.partition()?
                });
                match action {
                    "ATTACH PARTITION" if self.eat_kw("FROM") => operands.push(call(
                        "FROM",
                        vec![Expression::Table(Box::new(self.table_name()?))],
                    )),
                    "FETCH PART" | "FETCH PARTITION" | "ATTACH PART"
                        if action != ATTACH_PART_KEYWORD || self.kw("FROM") =>
                    {
                        self.expect_kw("FROM")?;
                        operands.push(call("FROM", vec![self.string_expression()?]));
                    }
                    "MOVE PART" | "MOVE PARTITION" => {
                        let dest = if part {
                            self.statement_words(&["TO DISK", "TO VOLUME", "TO SHARD"])?
                        } else {
                            self.statement_words(&["TO DISK", "TO VOLUME", "TO TABLE"])?
                        };
                        let target = if dest == TO_TABLE_KEYWORD {
                            Expression::Table(Box::new(self.table_name()?))
                        } else {
                            self.string_expression()?
                        };
                        operands.push(call(dest, vec![target]));
                    }
                    _ => {}
                }
            }
            _ => {
                self.skip_element()?;
                self.gap("alter_action", start);
                return Ok(AlterTableAction::Raw {
                    sql: self.text_from(start),
                });
            }
        }
        Ok(AlterTableAction::Operation {
            kind: kind.to_owned(),
            operands,
        })
    }

    fn add_table_element(&mut self, kind: &str) -> Parsing<Vec<Expression>> {
        let mut operands: Vec<Expression> = Vec::new();
        if self.if_not_exists() {
            operands.push(var("IF NOT EXISTS"));
        }
        operands.push(Expression::Identifier(self.ident()?));
        match kind {
            "ADD CONSTRAINT" => {
                let check = self.statement_words(&["CHECK", "ASSUME"])?;
                operands.push(call(check, vec![self.expression()?]));
            }
            "ADD INDEX" => {
                operands.push(self.expression()?);
                self.expect_kw("TYPE")?;
                operands.push(call("TYPE", vec![self.engine()?]));
                if self.eat_kw("GRANULARITY") {
                    self.unsigned_number()?;
                    operands.push(call("GRANULARITY", vec![self.operand()?]));
                }
            }
            _ => {
                self.expect_kind(TokenKind::OpeningRoundBracket)?;
                if self.eat_kw("WITH") {
                    operands.push(call("WITH", self.comma_list(Self::expression)?));
                }
                self.expect_kw("SELECT")?;
                operands.push(call("SELECT", self.comma_list(Self::aliased)?));
                if self.eat_kws(&["GROUP", "BY"]) {
                    operands.push(call("GROUP BY", self.comma_list(Self::expression)?));
                }
                if self.eat_kws(&["ORDER", "BY"]) {
                    operands.push(call("ORDER BY", self.comma_list(Self::expression)?));
                }
                self.expect_kind(TokenKind::ClosingRoundBracket)?;
                if self.eat_kws(&["WITH", "SETTINGS"]) {
                    self.expect_kind(TokenKind::OpeningRoundBracket)?;
                    operands.push(call("WITH SETTINGS", self.settings_list()?));
                    self.expect_kind(TokenKind::ClosingRoundBracket)?;
                }
            }
        }
        if kind != ADD_CONSTRAINT_KEYWORD {
            operands.extend(self.alter_position()?);
        }
        Ok(operands)
    }

    fn alter_position(&mut self) -> Parsing<Vec<Expression>> {
        let mut operands: Vec<Expression> = Vec::new();
        match self.column_position()? {
            Some(ColumnPosition::First) => operands.push(var("FIRST")),
            Some(ColumnPosition::After(name)) => {
                operands.push(call("AFTER", vec![Expression::Identifier(name)]))
            }
            None => {}
        }
        Ok(operands)
    }

    fn in_partition(&mut self) -> Parsing<Vec<Expression>> {
        let mut operands: Vec<Expression> = Vec::new();
        if self.eat_kws(&["IN", "PARTITION"]) {
            operands.push(call("IN PARTITION", vec![self.partition()?]));
        }
        Ok(operands)
    }

    /// `FIRST` or `AFTER name`, if next.
    fn column_position(&mut self) -> Parsing<Option<ColumnPosition>> {
        if self.eat_kw("FIRST") {
            return Ok(Some(ColumnPosition::First));
        }
        if self.eat_kw("AFTER") {
            return Ok(Some(ColumnPosition::After(self.ident()?)));
        }
        Ok(None)
    }
}
