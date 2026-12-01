//! `CREATE TABLE` (parse.y's `create_table`, `create_table_args`, `carglist`, `ccons` and `tcons`), with build.c's checks.

use sqlbabel_syntax::expressions::columns::models::{
    ColumnConstraint, ColumnDef, ComputedColumn, ConstraintModifiers, ForeignKeyRef, MatchType,
    ReferentialAction, TableConstraint,
};
use sqlbabel_syntax::expressions::names::models::{BooleanLiteral, Identifier, Literal, TableRef};
use sqlbabel_syntax::expressions::operators::models::UnaryOp;
use sqlbabel_syntax::expressions::queries::models::Ordered;
use sqlbabel_syntax::expressions::tables::models::{
    ConstraintType, CreateTable, IndexKeyPart, SortOrder,
};
use sqlbabel_syntax::{DataType, Expression, ExpressionWalk};

use crate::parse::_helpers::commands::creates::index_keys;
use crate::parse::_helpers::tree::cursor::{
    Parser, Parsing, identifier, is_id, is_id_or_indexed, is_ids, is_nm, written,
};
use crate::parse::_helpers::tree::nodes::{
    clause, column_definition, conflict_modifiers, literal, paren, table,
};
use crate::parse::constants::{
    ALWAYS_WORD, AUTOINCREMENT_TYPE, AUTOINCREMENT_WITHOUT_ROWID, BUILT_IN_COLLATIONS,
    DUPLICATE_COLUMN, EXPRESSION_KEY, FOREIGN_KEY_COUNT, GENERATED_ALWAYS_WORDS,
    GENERATED_PRIMARY_KEY, GENERATED_TYPE_LENGTH, GENERATED_WORD, INTEGER_TYPE, MAIN_SCHEMA,
    MAX_COLUMN, MISSING_DATATYPE, NO_NON_GENERATED, NO_SUCH_COLUMN, NOT_CONSTANT_DEFAULT,
    PRIMARY_KEY_MISSING, RESERVED_PREFIX, ROWID_NAMES, STANDARD_TYPE_LENGTH, STANDARD_TYPES,
    STORED_KIND, STRICT, STRICT_OPTION, TABLE_CONSTRAINT_STARTS, TEMP_SCHEMA, TOO_MANY_COLUMNS,
    UNKNOWN_TABLE_OPTION, UNQUALIFIED_TEMPORARY, VIRTUAL_KIND, WITHOUT_ROWID, WITHOUT_ROWID_OPTION,
};
use crate::scan::models::{Quote, Token, TokenKind};

/// Where a name is resolved: a `CHECK`, a generated column, or an index key of the new table.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Context {
    Check,
    Generated,
    Index,
}

/// How SQLite refuses a statement: with a message the referee classes as syntax, or with one it does not.
enum Refusal {
    Syntax(String),
    Halt,
}

/// One column as build.c knows it while the statement declares the table.
struct Declared {
    name: String,
    standard: Option<&'static str>,
    typed: bool,
    generated: Option<Expression>,
    primary: bool,
}

/// The table build.c builds while the statement declares it, for the checks its actions make.
pub(crate) struct Building {
    /// Whether the checks run: not for `ALTER TABLE ADD COLUMN`, whose table only the schema knows.
    checked: bool,
    name: String,
    columns: Vec<Declared>,
    primary_key: bool,
    autoincrement: bool,
    without_rowid: bool,
    strict: bool,
    checks: Vec<Expression>,
    /// Whether a `CONSTRAINT` name is in force, which a later unnamed `CHECK` takes.
    live_name: bool,
}

impl Building {
    /// A table named `name`; `checked` says whether build.c's checks run on it.
    pub(crate) fn new(name: &str, checked: bool) -> Self {
        Self {
            checked,
            name: name.to_owned(),
            columns: Vec::new(),
            primary_key: false,
            autoincrement: false,
            without_rowid: false,
            strict: false,
            checks: Vec::new(),
            live_name: false,
        }
    }

    fn column(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|column| column.name.eq_ignore_ascii_case(name))
    }
}

/// What `columnname`'s `typetoken` holds once `sqlite3AddColumn` has read it.
struct ColumnType {
    data_type: Option<DataType>,
    standard: Option<&'static str>,
    typed: bool,
    /// Whether a trailing `GENERATED ALWAYS`, read into the type, was stripped from it.
    generated_words: bool,
}

/// One `carglist` as it is read: the column, its table, its pending name, and the `REFERENCES` a deferral may follow.
struct Carglist {
    column: ColumnDef,
    building: Building,
    name: Option<Identifier>,
    reference: Option<usize>,
    generated_words: bool,
    start: usize,
}

/// `sqlite3AddColumn`'s type: `written` less a trailing `always` or `generated always` once 16 bytes long.
fn stripped_type(written: &str) -> &str {
    let bytes: &[u8] = written.as_bytes();
    let mut end: usize = bytes.len();
    let trim = |mut end: usize| {
        while end > 0 && bytes[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        end
    };
    if end >= GENERATED_TYPE_LENGTH
        && bytes[end - ALWAYS_WORD.len()..].eq_ignore_ascii_case(ALWAYS_WORD.as_bytes())
    {
        end = trim(end - ALWAYS_WORD.len());
        let generated: usize = GENERATED_WORD.len();
        if end >= generated
            && bytes[end - generated..end].eq_ignore_ascii_case(GENERATED_WORD.as_bytes())
        {
            end = trim(end - generated);
        }
    }
    &written[..end]
}

/// `sqlite3StdType`'s name for a type of at least three bytes, once `sqlite3DequoteToken` unquotes it.
fn standard_type(text: &str) -> Option<&'static str> {
    let bytes: &[u8] = text.as_bytes();
    if bytes.len() < STANDARD_TYPE_LENGTH {
        return None;
    }
    let is_quote = |byte: &u8| matches!(byte, b'"' | b'\'' | b'`' | b'[');
    let quoted: bool = is_quote(&bytes[0]) && !bytes[1..bytes.len() - 1].iter().any(is_quote);
    let inner: &str = match quoted {
        true => &text[1..text.len() - 1],
        false => text,
    };
    STANDARD_TYPES
        .iter()
        .copied()
        .find(|name| name.eq_ignore_ascii_case(inner))
}

/// `sqlite3ExprIsConstantOrFunction`: no column, subquery, parameter or window call.
fn is_constant(expression: &Expression) -> bool {
    let refused: bool = matches!(
        expression,
        Expression::Column(_)
            | Expression::Dot(_)
            | Expression::Subquery(_)
            | Expression::Select(_)
            | Expression::Union(_)
            | Expression::Intersect(_)
            | Expression::Except(_)
            | Expression::Exists(_)
            | Expression::Placeholder(_)
            | Expression::Parameter(_)
            | Expression::WindowFunction(_)
    );
    !refused && expression.children().into_iter().all(is_constant)
}

/// The name an index key names once `sqlite3StringToId` and `sqlite3ExprSkipCollate` read it.
fn key_name(expression: &Expression) -> Option<&str> {
    match expression {
        Expression::Collation(node) => key_name(&node.this),
        Expression::Paren(node) => key_name(&node.this),
        Expression::Column(column) if column.table.is_none() => Some(&column.name.name),
        Expression::Literal(value) => match value.as_ref() {
            Literal::String(text) => Some(text),
            _ => None,
        },
        _ => None,
    }
}

/// The string an index key is, past any `COLLATE`, which `sqlite3StringToId` reads as a name.
fn string_key(expression: &Expression) -> Option<&str> {
    match expression {
        Expression::Collation(node) => string_key(&node.this),
        Expression::Paren(node) => string_key(&node.this),
        Expression::Literal(value) => match value.as_ref() {
            Literal::String(text) => Some(text),
            _ => None,
        },
        _ => None,
    }
}

/// Whether an index key, past any `COLLATE`, resolves to a column of the new table.
fn is_column_key(expression: &Expression, building: &Building) -> bool {
    match expression {
        Expression::Collation(node) => is_column_key(&node.this, building),
        Expression::Paren(node) => is_column_key(&node.this, building),
        Expression::Column(column) if column.table.is_none() => {
            building.column(&column.name.name).is_some()
        }
        Expression::Column(_) | Expression::Dot(_) => true,
        _ => false,
    }
}

/// A `MATCH` name the tree has a kind for.
fn match_type(name: &Identifier) -> Option<MatchType> {
    match name.name.to_ascii_uppercase().as_str() {
        _ if name.quoted => None,
        "FULL" => Some(MatchType::Full),
        "PARTIAL" => Some(MatchType::Partial),
        "SIMPLE" => Some(MatchType::Simple),
        _ => None,
    }
}

impl Carglist {
    /// The constraint kind's place in the column's order, taking the pending `CONSTRAINT` name.
    fn record(&mut self, kind: ConstraintType) -> usize {
        let index: usize = self.column.constraint_order.len();
        self.column.constraint_order.push(kind);
        if let Some(name) = self.name.take() {
            self.column.constraint_names.push((index, name));
        }
        self.reference = None;
        index
    }

    /// The modifiers of the constraint at `index` in the column's order, added when it has none yet.
    fn modifiers(&mut self, index: usize) -> &mut ConstraintModifiers {
        let modifiers = &mut self.column.constraint_modifiers;
        let position: usize = match modifiers.iter().position(|(at, _)| *at == index) {
            Some(position) => position,
            None => {
                modifiers.push((index, ConstraintModifiers::default()));
                modifiers.len() - 1
            }
        };
        &mut modifiers[position].1
    }

    /// The conflict clause written after the constraint at `index`, when there is one.
    fn conflict(&mut self, index: usize, on_conflict: Option<String>) {
        if on_conflict.is_some() {
            self.modifiers(index).on_conflict = on_conflict;
        }
    }
}

/// A key `sortlist` as a constraint holds it: plain column names, or else every key as a key part.
fn constraint_keys(keys: Vec<Ordered>) -> (Vec<Identifier>, Vec<IndexKeyPart>) {
    let ordered: bool = keys
        .iter()
        .any(|key| key.desc || key.explicit_asc || key.nulls_first.is_some());
    let (columns, key_parts) = index_keys(keys.clone());
    match ordered || !key_parts.is_empty() {
        true => (
            Vec::new(),
            keys.into_iter()
                .map(|key| IndexKeyPart {
                    expression: Box::new(key.this),
                    prefix_length: None,
                    desc: key.desc,
                    asc: key.explicit_asc,
                    nulls_first: key.nulls_first,
                    opclass: None,
                })
                .collect(),
        ),
        false => (
            columns.into_iter().map(|column| column.column).collect(),
            Vec::new(),
        ),
    }
}

impl Parser<'_> {
    /// `create_table create_table_args`: `CREATE [TEMP] TABLE [IF NOT EXISTS] name (...) options` or `AS select`.
    pub(crate) fn create_table(&mut self, temporary: Option<Token>) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("CREATE")?;
        self.at += usize::from(temporary.is_some());
        self.expect_kw("TABLE")?;
        let mut node: CreateTable = CreateTable::new(String::new());
        node.if_not_exists = self.if_not_exists()?;
        node.name = table(self.full_name()?);
        node.temporary = temporary.is_some();
        node.temporary_spelling = self.temporary_spelling(&temporary);
        self.start_table(node.temporary, &node.name);
        if self.eat_kw("AS") {
            node.as_select = Some(self.select()?);
            return Ok(Expression::CreateTable(Box::new(node)));
        }
        self.expect_op("LP")?;
        let mut building: Building = Building::new(&node.name.name.name, true);
        loop {
            let (column, built) = self.column_def(building, start)?;
            node.columns.push(column);
            building = built;
            if !self.eat_op("COMMA") {
                break;
            }
            if self.kw_in(&TABLE_CONSTRAINT_STARTS) {
                (node.constraints, building) = self.table_constraints(building, start)?;
                break;
            }
        }
        self.expect_op("RP")?;
        (node, building) = self.table_options(node, building, start)?;
        self.end_table(&building);
        Ok(Expression::CreateTable(Box::new(node)))
    }

    /// `sqlite3StartTable`'s checks of the name: its schema, a temporary table's schema, a reserved name.
    pub(crate) fn start_table(&mut self, temporary: bool, name: &TableRef) {
        if let Some(schema) = &name.schema {
            let main: bool = schema.name.eq_ignore_ascii_case(MAIN_SCHEMA);
            if !main && !schema.name.eq_ignore_ascii_case(TEMP_SCHEMA) {
                self.halt();
                return;
            }
            if temporary && main {
                self.defer_latest(self.error_with(UNQUALIFIED_TEMPORARY, self.offset(), true));
                return;
            }
        }
        let reserved: bool = name
            .name
            .name
            .get(..RESERVED_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_PREFIX));
        if reserved {
            self.halt();
        }
    }

    /// A build.c check's refusal: a syntax-class message, held until its token is taken, or a halt.
    fn refuse(&mut self, refusal: Refusal) {
        match refusal {
            Refusal::Syntax(message) => {
                self.defer_latest(self.error_with(&message, self.offset(), true))
            }
            Refusal::Halt => self.halt(),
        }
    }

    /// `columnname carglist`: a column's name, type and constraints, with `sqlite3AddColumn`'s checks.
    pub(crate) fn column_def(
        &mut self,
        mut building: Building,
        start: usize,
    ) -> Parsing<(ColumnDef, Building)> {
        let name: Identifier = self.name(is_nm)?;
        let read: ColumnType = self.column_type(start)?;
        if building.checked {
            if building.columns.len() + 1 > MAX_COLUMN {
                let message: String = format!("{TOO_MANY_COLUMNS} {}", building.name);
                self.refuse(Refusal::Syntax(message));
            } else if building.column(&name.name).is_some() {
                let message: String = format!("{DUPLICATE_COLUMN}: {}", name.name);
                self.refuse(Refusal::Syntax(message));
            }
        }
        building.columns.push(Declared {
            name: name.name.clone(),
            standard: read.standard,
            typed: read.typed,
            generated: None,
            primary: false,
        });
        building.live_name = false;
        let mut list: Carglist = Carglist {
            column: column_definition(name, read.data_type),
            building,
            name: None,
            reference: None,
            generated_words: read.generated_words,
            start,
        };
        if read.generated_words && !self.kw("AS") {
            self.gap("column_type", start);
        }
        loop {
            let (next, found) = self.column_constraint(list)?;
            list = next;
            if !found {
                break;
            }
            list.generated_words = false;
        }
        if list.name.is_some() {
            self.gap("constraint_name", start);
        }
        Ok((list.column, list.building))
    }

    /// `typetoken` as `sqlite3AddColumn` reads it, a trailing `GENERATED ALWAYS` taken out of it.
    fn column_type(&mut self, start: usize) -> Parsing<ColumnType> {
        let first: usize = self.at;
        let data_type: DataType = self.type_token()?;
        let text: &str = self.text_from(first);
        let kept: &str = stripped_type(text);
        let mut read: ColumnType = ColumnType {
            data_type: (self.at > first).then_some(data_type),
            standard: standard_type(kept),
            typed: !kept.is_empty(),
            generated_words: false,
        };
        if kept.len() == text.len() {
            return Ok(read);
        }
        let words: usize = self.at - first;
        let end: usize = self.at;
        let generated_always: bool = words >= GENERATED_ALWAYS_WORDS
            && self.tokens[end - GENERATED_ALWAYS_WORDS].kind == TokenKind::Keyword("GENERATED")
            && self.tokens[end - 1].kind == TokenKind::Keyword("ALWAYS")
            && match words == GENERATED_ALWAYS_WORDS {
                true => kept.is_empty(),
                false => {
                    let last: &Token = &self.tokens[end - GENERATED_ALWAYS_WORDS - 1];
                    self.sql[self.tokens[first].start..last.end] == *kept
                }
            };
        if !generated_always {
            self.gap("column_type", start);
            return Ok(read);
        }
        self.at = first;
        read.data_type = match words - GENERATED_ALWAYS_WORDS {
            0 => None,
            kept_words => Some(self.type_words(kept_words)?),
        };
        self.at = end;
        read.generated_words = true;
        Ok(read)
    }

    /// One `ccons`, added to the column; false when no constraint comes next.
    fn column_constraint(&mut self, list: Carglist) -> Parsing<(Carglist, bool)> {
        let list: Carglist = match self.kind_at(0) {
            Some(TokenKind::Keyword("CONSTRAINT")) => self.constraint_name(list)?,
            Some(TokenKind::Keyword("DEFAULT")) => self.default_constraint(list)?,
            Some(TokenKind::Keyword("NULL")) => self.null_constraint(list, true)?,
            Some(TokenKind::Keyword("NOT")) if self.kw_at(1, "NULL") => {
                self.null_constraint(list, false)?
            }
            Some(TokenKind::Keyword("NOT" | "DEFERRABLE")) => self.deferral(list)?,
            Some(TokenKind::Keyword("PRIMARY")) => self.primary_key_constraint(list)?,
            Some(TokenKind::Keyword("UNIQUE")) => self.unique_constraint(list)?,
            Some(TokenKind::Keyword("CHECK")) => self.column_check(list)?,
            Some(TokenKind::Keyword("REFERENCES")) => self.reference_constraint(list)?,
            Some(TokenKind::Keyword("COLLATE")) => self.collate_constraint(list)?,
            Some(TokenKind::Keyword("GENERATED")) => {
                self.at += 1;
                self.expect_kw("ALWAYS")?;
                self.expect_kw("AS")?;
                self.generated(list, true)?
            }
            Some(TokenKind::Keyword("AS")) => {
                self.at += 1;
                let always: bool = list.generated_words;
                self.generated(list, always)?
            }
            _ => return Ok((list, false)),
        };
        Ok((list, true))
    }

    /// `ccons ::= CONSTRAINT nm`: the name of the constraint that follows.
    fn constraint_name(&mut self, mut list: Carglist) -> Parsing<Carglist> {
        self.expect_kw("CONSTRAINT")?;
        if list.name.is_some() {
            self.gap("constraint_name", list.start);
        }
        list.name = Some(self.name(is_nm)?);
        list.building.live_name = true;
        Ok(list)
    }

    /// `ccons ::= DEFAULT ...`, with `sqlite3AddDefaultValue`'s checks.
    fn default_constraint(&mut self, mut list: Carglist) -> Parsing<Carglist> {
        self.expect_kw("DEFAULT")?;
        let value: Expression = self.default_value()?;
        if list.building.checked {
            let last: Option<&Declared> = list.building.columns.last();
            if !is_constant(&value) {
                let name: &str = last.map_or("", |declared| declared.name.as_str());
                let message: String =
                    format!("default value of column [{name}] {NOT_CONSTANT_DEFAULT}");
                self.refuse(Refusal::Syntax(message));
            } else if last.is_some_and(|declared| declared.generated.is_some()) {
                self.halt();
            }
        }
        if list.column.default.is_some() {
            self.gap("default", list.start);
        }
        list.column.default = Some(value);
        list.record(ConstraintType::Default);
        Ok(list)
    }

    /// `ccons ::= NULL onconf` or `NOT NULL onconf`; a second nullability is a gap.
    fn null_constraint(&mut self, mut list: Carglist, nullable: bool) -> Parsing<Carglist> {
        if !nullable {
            self.expect_kw("NOT")?;
        }
        self.expect_kw("NULL")?;
        let on_conflict: Option<String> = self.on_conflict_clause()?;
        if list.column.nullable.is_some() {
            self.gap("nullability", list.start);
        }
        list.column.nullable = Some(nullable);
        let index: usize = list.record(match nullable {
            true => ConstraintType::Null,
            false => ConstraintType::NotNull,
        });
        list.conflict(index, on_conflict);
        Ok(list)
    }

    /// `ccons ::= defer_subclause`, on the `REFERENCES` just before it; anywhere else it is a gap.
    fn deferral(&mut self, mut list: Carglist) -> Parsing<Carglist> {
        let deferral: ConstraintModifiers = self.defer_subclause()?;
        match (list.reference.take(), list.name.is_some()) {
            (Some(index), false) => {
                let modifiers: &mut ConstraintModifiers = list.modifiers(index);
                modifiers.deferrable = deferral.deferrable;
                modifiers.initially_deferred = deferral.initially_deferred;
            }
            _ => self.gap("deferrable", list.start),
        }
        Ok(list)
    }

    /// `ccons ::= PRIMARY KEY sortorder onconf autoinc`.
    fn primary_key_constraint(&mut self, mut list: Carglist) -> Parsing<Carglist> {
        self.expect_kw("PRIMARY")?;
        self.expect_kw("KEY")?;
        let order: Option<SortOrder> = match self.kind_at(0) {
            Some(TokenKind::Keyword("ASC")) => Some(SortOrder::Asc),
            Some(TokenKind::Keyword("DESC")) => Some(SortOrder::Desc),
            _ => None,
        };
        self.at += usize::from(order.is_some());
        let on_conflict: Option<String> = self.on_conflict_clause()?;
        let autoincrement: bool = self.eat_kw("AUTOINCR");
        let desc: bool = order == Some(SortOrder::Desc);
        list.building = self.column_primary_key(list.building, desc, autoincrement);
        list.column.primary_key = true;
        list.column.primary_key_order = order;
        list.column.auto_increment = autoincrement;
        let index: usize = list.record(ConstraintType::PrimaryKey);
        list.conflict(index, on_conflict);
        Ok(list)
    }

    /// `ccons ::= UNIQUE onconf`; a second `UNIQUE` is a gap.
    fn unique_constraint(&mut self, mut list: Carglist) -> Parsing<Carglist> {
        self.expect_kw("UNIQUE")?;
        let on_conflict: Option<String> = self.on_conflict_clause()?;
        if list.column.unique {
            self.gap("unique", list.start);
        }
        list.column.unique = true;
        let index: usize = list.record(ConstraintType::Unique);
        list.conflict(index, on_conflict);
        Ok(list)
    }

    /// `ccons ::= CHECK ( expr )`; one taking an earlier constraint's name is a gap.
    fn column_check(&mut self, mut list: Carglist) -> Parsing<Carglist> {
        let condition: Expression = self.check_condition()?;
        if list.name.is_none() && list.building.live_name {
            self.gap("constraint_name", list.start);
        }
        list.building.checks.push(condition.clone());
        list.column
            .constraints
            .push(ColumnConstraint::Check(condition));
        list.record(ConstraintType::Check);
        Ok(list)
    }

    /// `ccons ::= REFERENCES nm eidlist_opt refargs`, with `sqlite3CreateForeignKey`'s check.
    fn reference_constraint(&mut self, mut list: Carglist) -> Parsing<Carglist> {
        self.expect_kw("REFERENCES")?;
        let target: Token = self.expect_token(is_nm)?;
        let reference: ForeignKeyRef = self.references(&target, list.start)?;
        let columns: usize = reference.columns.len();
        if list.building.checked && columns > 1 {
            let name: &str = list
                .building
                .columns
                .last()
                .map_or("", |declared| declared.name.as_str());
            let message: String = format!(
                "foreign key on {name} should reference only one column of table {}",
                written(self.sql, &target)
            );
            self.refuse(Refusal::Syntax(message));
        }
        list.column
            .constraints
            .push(ColumnConstraint::References(Box::new(reference)));
        let index: usize = list.record(ConstraintType::References);
        list.reference = Some(index);
        Ok(list)
    }

    /// `ccons ::= COLLATE ids`; a collation no connection has stops SQLite with an error it does not class as syntax.
    fn collate_constraint(&mut self, mut list: Carglist) -> Parsing<Carglist> {
        self.expect_kw("COLLATE")?;
        let token: Token = self.expect_token(is_ids)?;
        let known: bool = BUILT_IN_COLLATIONS
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&token.value));
        if list.building.checked && !known {
            self.halt();
        }
        list.column.constraints.push(match token.kind {
            TokenKind::String => ColumnConstraint::CollateString(token.value.clone()),
            _ => ColumnConstraint::Collate(identifier(&token)),
        });
        list.record(ConstraintType::Collate);
        Ok(list)
    }

    /// `DEFAULT`'s value: `term`, `( expr )`, a signed `term`, or an `id` read as a string.
    fn default_value(&mut self) -> Parsing<Expression> {
        let first: usize = self.at;
        let sign: Option<fn(Box<UnaryOp>) -> Expression> = match self.kind_at(0) {
            Some(TokenKind::Op("LP")) => {
                self.at += 1;
                let value: Expression = self.expression()?;
                self.expect_op("RP")?;
                return Ok(paren(value));
            }
            Some(TokenKind::Op("PLUS")) => Some(Expression::Pos),
            Some(TokenKind::Op("MINUS")) => Some(Expression::Neg),
            _ => None,
        };
        if let Some(kind) = sign {
            self.at += 1;
            let term: Expression = self.default_term()?;
            return Ok(self.respanned(first, kind(Box::new(UnaryOp::new(term)))));
        }
        let term: bool = matches!(
            self.kind_at(0),
            Some(
                TokenKind::Number(_)
                    | TokenKind::String
                    | TokenKind::Blob
                    | TokenKind::Keyword("NULL" | "CTIME_KW")
            )
        );
        if term || !self.is(is_id_or_indexed) {
            return self.default_term();
        }
        let token: Token = self.advance()?;
        let truth: Option<bool> = match token.kind {
            TokenKind::Ident => match token.value.to_ascii_lowercase().as_str() {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            },
            _ => None,
        };
        Ok(match truth {
            Some(value) => Expression::Boolean(BooleanLiteral { value }),
            None => literal(Literal::String(token.value)),
        })
    }

    /// `term`: `NULL`, a number, a string, a blob or a `CURRENT_*` keyword.
    fn default_term(&mut self) -> Parsing<Expression> {
        match self.kind_at(0) {
            Some(TokenKind::String) => {
                let token: Token = self.advance()?;
                Ok(self.spanned(self.at - 1, literal(Literal::String(token.value))))
            }
            Some(
                TokenKind::Number(_) | TokenKind::Blob | TokenKind::Keyword("NULL" | "CTIME_KW"),
            ) => self.primary(),
            _ => Err(self.error()),
        }
    }

    /// `CHECK ( expr )`.
    fn check_condition(&mut self) -> Parsing<Expression> {
        self.expect_kw("CHECK")?;
        self.expect_op("LP")?;
        let condition: Expression = self.expression()?;
        self.expect_op("RP")?;
        Ok(condition)
    }

    /// `generated`: `( expr ) [ID]` after `AS`, with `sqlite3AddGenerated`'s checks.
    fn generated(&mut self, mut list: Carglist, generated_always: bool) -> Parsing<Carglist> {
        self.expect_op("LP")?;
        let expression: Expression = self.expression()?;
        self.expect_op("RP")?;
        let kind: Option<Token> = match self.is(is_id) {
            true => Some(self.advance()?),
            false => None,
        };
        let persistence: Option<&str> = kind.as_ref().and_then(|token| {
            [VIRTUAL_KIND, STORED_KIND]
                .into_iter()
                .find(|known| written(self.sql, token).eq_ignore_ascii_case(known))
        });
        if kind.is_some() && persistence.is_none() {
            self.gap("generated_kind", list.start);
        }
        if list.building.checked {
            let refused: bool = list.column.default.is_some()
                || (kind.is_some() && persistence.is_none())
                || list
                    .building
                    .columns
                    .last()
                    .is_some_and(|declared| declared.generated.is_some());
            let primary: bool = list
                .building
                .columns
                .last()
                .is_some_and(|declared| declared.primary);
            match refused {
                true => self.halt(),
                false if primary => self.refuse(Refusal::Syntax(GENERATED_PRIMARY_KEY.to_owned())),
                false => {}
            }
            if let (false, Some(declared)) = (refused, list.building.columns.last_mut()) {
                declared.generated = Some(expression.clone());
            }
        }
        list.column
            .constraints
            .push(ColumnConstraint::ComputedColumn(ComputedColumn {
                expression: Box::new(expression),
                persisted: persistence == Some(STORED_KIND),
                not_null: false,
                persistence_kind: persistence.map(str::to_owned),
                data_type: None,
                generated_always,
            }));
        list.record(ConstraintType::ComputedColumn);
        Ok(list)
    }

    /// `sqlite3AddPrimaryKey` for a column's own `PRIMARY KEY`.
    fn column_primary_key(
        &mut self,
        mut building: Building,
        desc: bool,
        autoincrement: bool,
    ) -> Building {
        if !building.checked {
            return building;
        }
        if building.primary_key {
            let message: String =
                format!("table \"{}\" has more than one primary key", building.name);
            self.refuse(Refusal::Syntax(message));
            return building;
        }
        building.primary_key = true;
        let Some(declared) = building.columns.last_mut() else {
            return building;
        };
        declared.primary = true;
        let generated: bool = declared.generated.is_some();
        let integer: bool = declared.standard == Some(INTEGER_TYPE) && !desc;
        if generated {
            self.refuse(Refusal::Syntax(GENERATED_PRIMARY_KEY.to_owned()));
        }
        if integer {
            building.autoincrement |= autoincrement;
        } else if autoincrement {
            self.refuse(Refusal::Syntax(AUTOINCREMENT_TYPE.to_owned()));
        }
        building
    }

    /// `sqlite3AddPrimaryKey` for a table's `PRIMARY KEY ( sortlist )`.
    fn table_primary_key(
        &mut self,
        mut building: Building,
        keys: &[Ordered],
        autoincrement: bool,
    ) -> Building {
        if !building.checked {
            return building;
        }
        if building.primary_key {
            let message: String =
                format!("table \"{}\" has more than one primary key", building.name);
            self.refuse(Refusal::Syntax(message));
            return building;
        }
        building.primary_key = true;
        let mut matched: Option<usize> = None;
        for key in keys {
            let Some(index) = key_name(&key.this).and_then(|name| building.column(name)) else {
                continue;
            };
            building.columns[index].primary = true;
            if building.columns[index].generated.is_some() {
                self.refuse(Refusal::Syntax(GENERATED_PRIMARY_KEY.to_owned()));
            }
            matched = Some(index);
        }
        let integer: bool = keys.len() == 1
            && matched.is_some_and(|index| building.columns[index].standard == Some(INTEGER_TYPE));
        if integer {
            building.autoincrement |= autoincrement;
            if keys.iter().any(|key| key.nulls_first.is_some()) {
                self.halt();
            }
        } else if autoincrement {
            self.refuse(Refusal::Syntax(AUTOINCREMENT_TYPE.to_owned()));
        } else {
            self.index_key_checks(&building, keys);
        }
        building
    }

    /// `sqlite3CreateIndex`'s checks of a new table's `PRIMARY KEY` or `UNIQUE` keys.
    fn index_key_checks(&mut self, building: &Building, keys: &[Ordered]) {
        if !building.checked {
            return;
        }
        if keys.iter().any(|key| key.nulls_first.is_some()) {
            self.halt();
            return;
        }
        for key in keys {
            let string: Option<&str> = string_key(&key.this);
            let refusal: Option<Refusal> = match string {
                Some(name) => building
                    .column(name)
                    .is_none()
                    .then(|| Refusal::Syntax(format!("{NO_SUCH_COLUMN}: {name}"))),
                None => self.resolve(&key.this, building, Context::Index),
            };
            if let Some(refusal) = refusal {
                self.refuse(refusal);
                return;
            }
            if string.is_none() && !is_column_key(&key.this, building) {
                self.refuse(Refusal::Syntax(EXPRESSION_KEY.to_owned()));
                return;
            }
        }
    }

    /// The first name in `expression` the new table cannot resolve, as `sqlite3ResolveSelfReference` walks it.
    fn resolve(
        &self,
        expression: &Expression,
        building: &Building,
        context: Context,
    ) -> Option<Refusal> {
        let place: &str = match context {
            Context::Check => "CHECK constraints",
            Context::Generated => "generated columns",
            Context::Index => "",
        };
        let prohibited = |what: &str| match context {
            Context::Index => Refusal::Halt,
            _ => Refusal::Syntax(format!("{what} prohibited in {place}")),
        };
        match expression {
            Expression::Subquery(_)
            | Expression::Select(_)
            | Expression::Union(_)
            | Expression::Intersect(_)
            | Expression::Except(_)
            | Expression::Exists(_) => return Some(prohibited("subqueries")),
            Expression::In(node) if node.query.is_some() => return Some(prohibited("subqueries")),
            Expression::Placeholder(_) | Expression::Parameter(_) => {
                return Some(prohibited("parameters"));
            }
            Expression::Column(column) => {
                let parts: Vec<&Identifier> = column.table.iter().chain([&column.name]).collect();
                return self.resolve_name(&parts, building, context);
            }
            Expression::Dot(node) => {
                if let Expression::Column(column) = &node.this
                    && let Some(schema) = &column.table
                {
                    return self.resolve_name(
                        &[schema, &column.name, &node.field],
                        building,
                        context,
                    );
                }
            }
            _ => {}
        }
        expression
            .children()
            .into_iter()
            .find_map(|child| self.resolve(child, building, context))
    }

    /// `lookupName` for a name of the new table: a column, its rowid in a `CHECK`, or a double-quoted string.
    fn resolve_name(
        &self,
        parts: &[&Identifier],
        building: &Building,
        context: Context,
    ) -> Option<Refusal> {
        let (column, qualifiers) = parts.split_last()?;
        let table_matches: bool = qualifiers
            .last()
            .is_none_or(|table| table.name.eq_ignore_ascii_case(&building.name));
        let rowid: bool = context == Context::Check
            && !building.without_rowid
            && ROWID_NAMES
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&column.name));
        let found: bool = building.column(&column.name).is_some() || rowid;
        let string: bool = qualifiers.is_empty() && self.double_quoted(column);
        match (table_matches && found) || string {
            true => None,
            false => {
                let name: Vec<&str> = parts.iter().map(|part| part.name.as_str()).collect();
                Some(Refusal::Syntax(format!(
                    "{NO_SUCH_COLUMN}: {}",
                    name.join(".")
                )))
            }
        }
    }

    /// Whether `name` was written in double quotes, which SQLite reads as a string when no column has it.
    fn double_quoted(&self, name: &Identifier) -> bool {
        name.span.is_some_and(|span| {
            self.tokens
                .iter()
                .any(|token| token.span == span && token.kind == TokenKind::Quoted(Quote::Double))
        })
    }

    /// `refargs`: `MATCH nm`, and `ON INSERT|DELETE|UPDATE refact`, after `REFERENCES nm [( eidlist )]`.
    fn references(&mut self, target: &Token, start: usize) -> Parsing<ForeignKeyRef> {
        let mut node: ForeignKeyRef = ForeignKeyRef {
            table: table(vec![identifier(target)]),
            columns: self.name_list()?,
            on_delete: None,
            on_update: None,
            on_update_first: false,
            match_type: None,
            match_after_actions: false,
            constraint_name: None,
            deferrable: None,
            has_foreign_key_keywords: false,
            written_order: Vec::new(),
        };
        let mut acted: bool = false;
        loop {
            if self.eat_kw("MATCH") {
                let name: Identifier = self.name(is_nm)?;
                let kind: Option<MatchType> = match_type(&name);
                if kind.is_none() || node.match_type.is_some() {
                    self.gap("foreign_key_match", start);
                }
                node.match_type = kind;
                node.match_after_actions = acted;
                continue;
            }
            if !self.eat_kw("ON") {
                return Ok(node);
            }
            let event: Option<TokenKind> = self.kind_at(0);
            if !matches!(
                event,
                Some(TokenKind::Keyword("INSERT" | "DELETE" | "UPDATE"))
            ) {
                return Err(self.error());
            }
            self.at += 1;
            let action: ReferentialAction = self.referential_action()?;
            let repeated: bool = match event {
                Some(TokenKind::Keyword("DELETE")) => node.on_delete.replace(action).is_some(),
                Some(TokenKind::Keyword("UPDATE")) => {
                    node.on_update_first |= node.on_delete.is_none();
                    node.on_update.replace(action).is_some()
                }
                _ => true,
            };
            if repeated {
                self.gap("foreign_key_action", start);
            }
            acted = true;
        }
    }

    /// `refact`: `SET NULL`, `SET DEFAULT`, `CASCADE`, `RESTRICT` or `NO ACTION`.
    fn referential_action(&mut self) -> Parsing<ReferentialAction> {
        if self.eat_kw("SET") {
            return match self.kind_at(0) {
                Some(TokenKind::Keyword("NULL")) => {
                    self.at += 1;
                    Ok(ReferentialAction::SetNull)
                }
                Some(TokenKind::Keyword("DEFAULT")) => {
                    self.at += 1;
                    Ok(ReferentialAction::SetDefault)
                }
                _ => Err(self.error()),
            };
        }
        if self.eat_kw("CASCADE") {
            return Ok(ReferentialAction::Cascade);
        }
        if self.eat_kw("RESTRICT") {
            return Ok(ReferentialAction::Restrict);
        }
        self.expect_kw("NO")?;
        self.expect_kw("ACTION")?;
        Ok(ReferentialAction::NoAction)
    }

    /// `defer_subclause`: `[NOT] DEFERRABLE [INITIALLY DEFERRED|IMMEDIATE]`.
    fn defer_subclause(&mut self) -> Parsing<ConstraintModifiers> {
        let not: bool = self.eat_kw("NOT");
        self.expect_kw("DEFERRABLE")?;
        let initially_deferred: Option<bool> = match self.eat_kw("INITIALLY") {
            true => match self.kind_at(0) {
                Some(TokenKind::Keyword("DEFERRED")) => Some(true),
                Some(TokenKind::Keyword("IMMEDIATE")) => Some(false),
                _ => return Err(self.error()),
            },
            false => None,
        };
        self.at += usize::from(initially_deferred.is_some());
        Ok(ConstraintModifiers {
            deferrable: Some(!not),
            initially_deferred,
            ..ConstraintModifiers::default()
        })
    }

    /// `conslist`: table constraints, with an optional comma between them (`tconscomma`).
    fn table_constraints(
        &mut self,
        mut building: Building,
        start: usize,
    ) -> Parsing<(Vec<TableConstraint>, Building)> {
        let mut constraints: Vec<TableConstraint> = Vec::new();
        let mut name: Option<Identifier> = None;
        loop {
            if self.eat_kw("CONSTRAINT") {
                if name.is_some() {
                    self.gap("constraint_name", start);
                }
                name = Some(self.name(is_nm)?);
                building.live_name = true;
            } else if self.kw_in(&TABLE_CONSTRAINT_STARTS) {
                let (constraint, built) = self.table_constraint(name.take(), building, start)?;
                constraints.push(constraint);
                building = built;
            } else {
                break;
            }
            if self.eat_op("COMMA") {
                if name.take().is_some() {
                    self.gap("constraint_name", start);
                }
                building.live_name = false;
                if !self.kw_in(&TABLE_CONSTRAINT_STARTS) {
                    return Err(self.error());
                }
            }
        }
        if name.is_some() {
            self.gap("constraint_name", start);
        }
        Ok((constraints, building))
    }

    /// One `tcons` other than `CONSTRAINT nm`, under the name written before it.
    fn table_constraint(
        &mut self,
        name: Option<Identifier>,
        mut building: Building,
        start: usize,
    ) -> Parsing<(TableConstraint, Building)> {
        if self.kw("CHECK") {
            let expression: Expression = self.check_condition()?;
            let modifiers: ConstraintModifiers = conflict_modifiers(self.on_conflict_clause()?);
            if name.is_none() && building.live_name {
                self.gap("constraint_name", start);
            }
            building.checks.push(expression.clone());
            let constraint: TableConstraint = TableConstraint::Check {
                name,
                expression,
                modifiers,
            };
            return Ok((constraint, building));
        }
        if self.kw("FOREIGN") {
            let constraint: TableConstraint = self.foreign_key(name, &building, start)?;
            return Ok((constraint, building));
        }
        self.key_constraint(name, building, start)
    }

    /// `tcons ::= FOREIGN KEY ( eidlist ) REFERENCES nm eidlist_opt refargs defer_subclause_opt`.
    fn foreign_key(
        &mut self,
        name: Option<Identifier>,
        building: &Building,
        start: usize,
    ) -> Parsing<TableConstraint> {
        self.expect_kw("FOREIGN")?;
        self.expect_kw("KEY")?;
        self.expect_op("LP")?;
        let columns: Vec<Identifier> = self.comma_list(|parser| parser.column_name())?;
        self.expect_op("RP")?;
        self.expect_kw("REFERENCES")?;
        let target: Token = self.expect_token(is_nm)?;
        let reference: ForeignKeyRef = self.references(&target, start)?;
        let deferred: bool =
            self.kw("DEFERRABLE") || (self.kw("NOT") && self.kw_at(1, "DEFERRABLE"));
        let modifiers: ConstraintModifiers = match deferred {
            true => self.defer_subclause()?,
            false => ConstraintModifiers::default(),
        };
        self.foreign_key_checks(building, &columns, &reference);
        Ok(TableConstraint::ForeignKey {
            name,
            columns,
            references: Some(Box::new(reference)),
            on_delete: None,
            on_update: None,
            modifiers,
        })
    }

    /// `tcons ::= PRIMARY KEY ( sortlist autoinc ) onconf` or `UNIQUE ( sortlist ) onconf`.
    fn key_constraint(
        &mut self,
        name: Option<Identifier>,
        mut building: Building,
        start: usize,
    ) -> Parsing<(TableConstraint, Building)> {
        let has_constraint_keyword: bool = name.is_some();
        let primary: bool = self.eat_kw("PRIMARY");
        match primary {
            true => self.expect_kw("KEY")?,
            false => self.expect_kw("UNIQUE")?,
        }
        self.expect_op("LP")?;
        let keys: Vec<Ordered> = self.sort_list()?;
        let autoincrement: bool = primary && self.eat_kw("AUTOINCR");
        self.expect_op("RP")?;
        let modifiers: ConstraintModifiers = conflict_modifiers(self.on_conflict_clause()?);
        building = match primary {
            true => self.table_primary_key(building, &keys, autoincrement),
            false => {
                self.index_key_checks(&building, &keys);
                building
            }
        };
        if autoincrement {
            self.gap("autoincrement", start);
        }
        let (columns, key_parts) = constraint_keys(keys);
        let constraint: TableConstraint = match primary {
            true => TableConstraint::PrimaryKey {
                name,
                columns,
                key_parts,
                timeseries_columns: Vec::new(),
                include_columns: Vec::new(),
                modifiers,
                has_constraint_keyword,
                autoincrement: false,
            },
            false => TableConstraint::Unique {
                name,
                columns,
                key_parts,
                columns_parenthesized: true,
                modifiers,
                has_constraint_keyword,
                nulls_not_distinct: false,
            },
        };
        Ok((constraint, building))
    }

    /// `sqlite3CreateForeignKey`'s checks of a table's `FOREIGN KEY`.
    fn foreign_key_checks(
        &mut self,
        building: &Building,
        columns: &[Identifier],
        reference: &ForeignKeyRef,
    ) {
        if !building.checked {
            return;
        }
        if !reference.columns.is_empty() && reference.columns.len() != columns.len() {
            self.refuse(Refusal::Syntax(FOREIGN_KEY_COUNT.to_owned()));
            return;
        }
        if let Some(unknown) = columns
            .iter()
            .find(|column| building.column(&column.name).is_none())
        {
            let message: String = format!(
                "unknown column \"{}\" in foreign key definition",
                unknown.name
            );
            self.refuse(Refusal::Syntax(message));
        }
    }

    /// `table_option_set`: `WITHOUT ROWID` and `STRICT`, separated by commas, as table properties.
    fn table_options(
        &mut self,
        mut node: CreateTable,
        mut building: Building,
        start: usize,
    ) -> Parsing<(CreateTable, Building)> {
        if !self.kw("WITHOUT") && !self.is(is_nm) {
            return Ok((node, building));
        }
        loop {
            let without: bool = self.eat_kw("WITHOUT");
            let token: Token = self.expect_token(is_nm)?;
            let option: &str = written(self.sql, &token);
            let (known, property): (&str, &str) = match without {
                true => (WITHOUT_ROWID_OPTION, WITHOUT_ROWID),
                false => (STRICT_OPTION, STRICT),
            };
            match option.eq_ignore_ascii_case(known) {
                true => {
                    building.without_rowid |= without;
                    building.strict |= !without;
                    node.properties.push(clause(property, Vec::new()));
                }
                false => {
                    let message: String = format!("{UNKNOWN_TABLE_OPTION}: {option}");
                    self.refuse(Refusal::Syntax(message));
                    self.gap("table_option", start);
                }
            }
            if !self.eat_op("COMMA") {
                return Ok((node, building));
            }
        }
    }

    /// `sqlite3EndTable`'s checks: `STRICT` types, `WITHOUT ROWID` keys, then `CHECK` and generated columns.
    fn end_table(&mut self, building: &Building) {
        if !building.checked {
            return;
        }
        if building.strict
            && let Some(column) = building
                .columns
                .iter()
                .find(|column| column.standard.is_none())
        {
            match column.typed {
                true => self.halt(),
                false => {
                    let message: String =
                        format!("{MISSING_DATATYPE} {}.{}", building.name, column.name);
                    self.refuse(Refusal::Syntax(message));
                }
            }
            return;
        }
        if building.without_rowid {
            let message: Option<String> = match (building.autoincrement, building.primary_key) {
                (true, _) => Some(AUTOINCREMENT_WITHOUT_ROWID.to_owned()),
                (false, false) => Some(format!("{PRIMARY_KEY_MISSING} {}", building.name)),
                (false, true) => None,
            };
            if let Some(message) = message {
                self.refuse(Refusal::Syntax(message));
                return;
            }
        }
        if let Some(refusal) = building
            .checks
            .iter()
            .find_map(|check| self.resolve(check, building, Context::Check))
        {
            self.refuse(refusal);
        }
        let mut stored: usize = 0;
        for column in &building.columns {
            match &column.generated {
                Some(expression) => {
                    if let Some(refusal) = self.resolve(expression, building, Context::Generated) {
                        self.refuse(refusal);
                    }
                }
                None => stored += 1,
            }
        }
        if stored == 0 {
            self.refuse(Refusal::Syntax(NO_NON_GENERATED.to_owned()));
        }
    }
}
