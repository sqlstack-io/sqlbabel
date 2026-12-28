//! The `DROP`, `UNDROP` and `TRUNCATE` statements (googlesql.tm); a drop `ON` a parent is a gap.

use sqlbabel_syntax::DataType;
use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::TableRef;
use sqlbabel_syntax::expressions::schema_objects::models::{DropFunction, DropView};
use sqlbabel_syntax::expressions::statements::models::{Truncate, TruncateTarget};
use sqlbabel_syntax::expressions::tables::models::{
    DropObject, DropTable, OptionsProperty, Undrop,
};

use crate::parse::_helpers::commands::alters::{clause, path_operand};
use crate::parse::_helpers::commands::creates::option_entries;
use crate::parse::_helpers::commands::routines::parameter_type;
use crate::parse::_helpers::tree::cursor::{Parser, Parsing};
use crate::parse::_helpers::tree::nodes::table;
use crate::parse::constants::{
    AGGREGATE_FUNCTION_KIND, FUNCTION_KIND, INDEX_KINDS, MATERIALIZED_VIEW_KIND, SCHEMA_KIND,
};

/// A `DropObject` of `kind` named `name`.
fn dropped(kind: &str, name: TableRef, if_exists: bool) -> Expression {
    dropped_on(kind, name, if_exists, None)
}

/// A `DropObject` of `kind` named `name`, on the table `on` names when written.
fn dropped_on(kind: &str, name: TableRef, if_exists: bool, on: Option<TableRef>) -> Expression {
    Expression::DropObject(Box::new(DropObject {
        concurrently: false,
        properties: Vec::new(),
        objects: on
            .map(|table| vec![clause("ON", vec![path_operand(&table)])])
            .unwrap_or_default(),
        kind: kind.to_owned(),
        name,
        if_exists,
        cascade: false,
        restrict: false,
        force: false,
    }))
}

impl Parser<'_> {
    /// `DROP ...`.
    pub(crate) fn drop_statement(&mut self) -> Parsing<Expression> {
        self.expect_kw("DROP")?;
        if self.eat_kws(&["ROW", "ACCESS", "POLICY"]) {
            let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
            let policy: TableRef = table(vec![self.ident()?]);
            self.expect_kw("ON")?;
            let on: TableRef = self.table_path()?;
            return Ok(dropped_on("ROW ACCESS POLICY", policy, if_exists, Some(on)));
        }
        if self.kw("ALL") && self.kw_at(1, "ROW") {
            self.at += 2;
            let kind: &str = match self.eat_kw("ACCESS") {
                true => "ALL ROW ACCESS POLICIES",
                false => "ALL ROW POLICIES",
            };
            self.expect_kws(&["POLICIES", "ON"])?;
            return Ok(dropped(kind, self.table_path()?, false));
        }
        if self.eat_kws(&["TABLE", "FUNCTION"]) {
            let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
            let name: TableRef = self.table_path()?;
            if self.is_char('(') {
                return Err(self.error_with(
                    "Parameters are not supported for DROP TABLE FUNCTION because table \
                     functions don't support overloading",
                    self.offset(),
                    true,
                ));
            }
            return Ok(dropped("TABLE FUNCTION", name, if_exists));
        }
        if self.eat_kw("TABLE") {
            let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
            let mut node: DropTable = DropTable::new(String::new());
            node.names = vec![self.table_reference()?];
            node.if_exists = if_exists;
            return Ok(Expression::DropTable(Box::new(node)));
        }
        if self.eat_kws(&["SNAPSHOT", "TABLE"]) {
            let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
            return Ok(dropped("SNAPSHOT TABLE", self.table_path()?, if_exists));
        }
        if self.eat_kw("DATA_POLICY") {
            let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
            return Ok(dropped("DATA_POLICY", self.table_path()?, if_exists));
        }
        if let Some(entity) = self.generic_entity_type() {
            let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
            return Ok(dropped(&entity, self.table_path()?, if_exists));
        }
        self.drop_schema_object()
    }

    /// `DROP` of a schema object kind, from the kind on.
    fn drop_schema_object(&mut self) -> Parsing<Expression> {
        let kind_at: usize = self.offset();
        let Some(kind) = self.schema_object_kind() else {
            return Err(self.error());
        };
        if kind == AGGREGATE_FUNCTION_KIND {
            return Err(self.error_with(
                "DROP AGGREGATE FUNCTION is not supported, use DROP FUNCTION",
                kind_at,
                true,
            ));
        }
        let if_exists: bool = self.eat_kws(&["IF", "EXISTS"]);
        if matches!(kind, "VIEW" | "MATERIALIZED VIEW") {
            let mut node: DropView = DropView::new(String::new());
            node.name = self.table_reference()?;
            node.if_exists = if_exists;
            node.materialized = kind == MATERIALIZED_VIEW_KIND;
            return Ok(Expression::DropView(Box::new(node)));
        }
        let name: TableRef = self.table_path()?;
        let mut parameters: Option<Vec<DataType>> = None;
        if self.is_char('(') {
            if kind != FUNCTION_KIND {
                return Err(self.error_with(
                    "Parameters are only supported for DROP FUNCTION",
                    self.offset(),
                    true,
                ));
            }
            let declared: Vec<Expression> = self.function_parameters()?;
            parameters = Some(declared.iter().filter_map(parameter_type).collect());
        }
        let mut on: Option<TableRef> = None;
        if self.kw("ON") {
            if !INDEX_KINDS.contains(&kind) {
                return Err(self.error_with(
                    &format!("DROP {kind} does not support the ON clause"),
                    self.offset(),
                    true,
                ));
            }
            self.at += 1;
            on = Some(self.table_path()?);
        }
        let mode_at: usize = self.offset();
        let cascade: bool = self.eat_kw("CASCADE");
        let restrict: bool = !cascade && self.eat_kw("RESTRICT");
        if (cascade || restrict) && kind != SCHEMA_KIND {
            let mode: &str = if cascade { "CASCADE" } else { "RESTRICT" };
            return Err(self.error_with(
                &format!("'{mode}' is not supported for DROP {kind}"),
                mode_at,
                true,
            ));
        }
        if on.is_some() {
            return Ok(dropped_on(kind, name, if_exists, on));
        }
        if kind == FUNCTION_KIND {
            return Ok(Expression::DropFunction(Box::new(DropFunction {
                name,
                parameters,
                if_exists,
                cascade: false,
            })));
        }
        Ok(Expression::DropObject(Box::new(DropObject {
            concurrently: false,
            properties: Vec::new(),
            objects: Vec::new(),
            kind: kind.to_owned(),
            name,
            if_exists,
            cascade,
            restrict,
            force: false,
        })))
    }

    /// `UNDROP SCHEMA [IF NOT EXISTS] path [OPTIONS (...)]`; a `FOR SYSTEM_TIME AS OF` has no place in `Undrop` and is a gap.
    pub(crate) fn undrop_statement(&mut self) -> Parsing<Expression> {
        let start: usize = self.offset();
        self.expect_kw("UNDROP")?;
        let kind_at: usize = self.offset();
        let Some(kind) = self.schema_object_kind() else {
            return Err(self.error());
        };
        if kind != SCHEMA_KIND {
            return Err(self.error_with(&format!("UNDROP {kind} is not supported"), kind_at, true));
        }
        let if_not_exists: bool = self.eat_kws(&["IF", "NOT", "EXISTS"]);
        let name: TableRef = self.table_path()?;
        if self.eat_kw("FOR") {
            if !self.eat_kws(&["SYSTEM", "TIME"]) {
                self.expect_kw("SYSTEM_TIME")?;
            }
            self.expect_kws(&["AS", "OF"])?;
            self.expression()?;
            self.gap("undrop_clauses", start);
        }
        let mut properties: Vec<Expression> = Vec::new();
        if self.eat_kw("OPTIONS") {
            properties.push(Expression::OptionsProperty(Box::new(OptionsProperty {
                written_keys: Vec::new(),
                entries: option_entries(self.options_list()?),
                string_keys: Vec::new(),
                without_equals: Vec::new(),
            })));
        }
        Ok(Expression::Undrop(Box::new(Undrop {
            kind: kind.to_owned(),
            name,
            if_exists: false,
            rename_to: None,
            if_not_exists,
            properties,
        })))
    }

    /// `TRUNCATE TABLE path [WHERE expr]`; a `WHERE` has no place in `Truncate` and is a gap.
    pub(crate) fn truncate_statement(&mut self) -> Parsing<Expression> {
        self.expect_kws(&["TRUNCATE", "TABLE"])?;
        let table: TableRef = self.table_path()?;
        if self.kw("WHERE") {
            let start: usize = self.offset();
            self.at += 1;
            self.expression()?;
            self.gap("truncate_where", start);
        }
        Ok(Expression::Truncate(Box::new(Truncate {
            target: TruncateTarget::Table,
            if_exists: false,
            table,
            on_cluster: None,
            cascade: false,
            extra_tables: Vec::new(),
            identity: None,
            restrict: false,
            partition: None,
            error_table: false,
            table_keyword: false,
            sync: false,
        })))
    }
}
