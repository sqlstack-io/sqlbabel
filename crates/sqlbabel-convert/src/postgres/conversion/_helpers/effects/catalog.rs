//! What an effect case's statements have defined so far, and the PostgreSQL names, types and values they use.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::range_types::multirange_name;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::support::scope::{Columns, Routine, Scope, Site};
use crate::postgres::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, quoted, refused, understood,
};
use crate::postgres::conversion::_helpers::support::typing::{CastTarget, cast_target};
use crate::postgres::conversion::constants::{
    DEFAULT_KEYWORD, MAX_DECIMAL_PRECISION, PUBLIC_SCHEMA, SCHEMA_KIND, SERIAL_TYPES, STORED_TYPES,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType, Subtype};

/// A table or view the case defined: its name as `schema.name` or `name`, its columns, its serial columns, each owning the sequence it draws from, and whether it holds a comment.
#[derive(Clone, Debug, Default)]
pub(crate) struct Relation {
    pub(crate) name: String,
    pub(crate) columns: Columns,
    pub(crate) view: bool,
    /// Its serial columns, each with the sequence it was created with, which PostgreSQL keeps through a rename of the column or table.
    pub(crate) serials: Vec<(String, String)>,
    /// For a view, whether reading it may advance a sequence: its query calls nextval or a routine, or reads such a view.
    pub(crate) advancing: bool,
    /// Whether a comment is set on it or a column of it, which DuckDB's CREATE OR REPLACE VIEW drops and PostgreSQL keeps.
    pub(crate) commented: bool,
    /// Its UNIQUE and PRIMARY KEY constraints: whether each is the primary key, and its columns in order.
    pub(crate) keys: Vec<(bool, Vec<String>)>,
    /// The columns known NOT NULL: declared so where the table was created, or made so by its primary key; never by a SET NOT NULL, which PostgreSQL rejects where a row holds NULL the script does not show.
    pub(crate) not_null: Vec<String>,
    /// For a materialized view, held as a table, the DuckDB query it was created with, which `REFRESH` runs again.
    pub(crate) materialized: Option<String>,
    /// For a view, the DuckDB query it was created with, which a column rename or a move creates it again from.
    pub(crate) query: Option<String>,
    /// For a table, whether a column was given a default or `NOT NULL`, which a copy of its rows would drop.
    pub(crate) defined: bool,
    /// For a typed table, the composite type it is of.
    pub(crate) typed: Option<String>,
}

impl Relation {
    /// Whether its definition reads relations, types and functions by name: a view, or a materialized view, whose `REFRESH` reads them again.
    pub(crate) fn reads(&self) -> bool {
        self.view || self.materialized.is_some()
    }

    /// Refused, for the statement `node`, where the relation is a materialized view, which PostgreSQL changes only by `REFRESH` and DuckDB holds as a table any statement changes.
    pub(crate) fn unmaterialized(&self, node: &str) -> Result<(), Refusal> {
        match self.materialized {
            Some(_) => Err(refused(
                node,
                format!(
                    "`{}` is a materialized view, which PostgreSQL refuses to change and DuckDB holds as a table",
                    self.name
                ),
            )),
            None => Ok(()),
        }
    }
}

/// A domain the case created without constraints: its name as `schema.name` or `name`, its base type, and whether a column was created with it, after which PostgreSQL refuses to drop it.
#[derive(Clone, Debug)]
pub(crate) struct Domain {
    pub(crate) name: String,
    pub(crate) base: PostgresType,
    pub(crate) used: bool,
}

/// A collation the case created from "C" or "POSIX": its name as `schema.name` or `name`, the byte collation it sorts as, and whether a kept definition reads it.
#[derive(Clone, Debug)]
pub(crate) struct Collation {
    pub(crate) name: String,
    pub(crate) base: String,
    pub(crate) used: bool,
}

/// A cursor the case declared in the open transaction: its name, the DuckDB temporary table holding its rows in order, and the rows earlier `FETCH`es read and left in it, `None` once a `FETCH` or `MOVE` read them all.
#[derive(Clone, Debug)]
pub(crate) struct Cursor {
    pub(crate) name: String,
    pub(crate) snapshot: String,
    pub(crate) position: Option<u64>,
}

/// What the script shows of the sequence the session's last nextval advanced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum LastSequence {
    /// No statement has advanced a sequence.
    #[default]
    Undefined,
    /// The one sequence the last statement advancing any advanced.
    Known(String),
    /// A statement may have advanced a sequence the script does not show, or more than one.
    Unknown,
}

/// An index on plain columns the case created, or PostgreSQL made for a constraint: its name, its table, its key columns, whether it is unique, whether a constraint owns it, and whether DuckDB holds it as an index.
#[derive(Clone, Debug)]
pub(crate) struct Index {
    pub(crate) name: String,
    pub(crate) table: String,
    pub(crate) keys: Vec<String>,
    pub(crate) unique: bool,
    pub(crate) constraint: bool,
    pub(crate) held: bool,
}

/// The relations, sequences, schemas and prepared statements an effect case's setup and statements defined, and whether a transaction is open.
#[derive(Clone, Debug, Default)]
pub(crate) struct Catalog {
    pub(crate) relations: Vec<Relation>,
    /// The enum types the case created in `public`: each name and its labels in order.
    pub(crate) types: Vec<(String, Vec<String>)>,
    /// The composite types the case created in `public`: each name and its attributes' names and types in order.
    pub(crate) composites: Vec<(String, Columns)>,
    /// The range types the case created in `public` over `float8` or `integer`: each name and subtype, which holds its place among them.
    pub(crate) ranges: Vec<(String, Subtype)>,
    /// The domains the case created.
    pub(crate) domains: Vec<Domain>,
    /// The collations the case created.
    pub(crate) collations: Vec<Collation>,
    /// Whether the script created a materialized view, which PostgreSQL's catalogue lists apart from tables and views.
    pub(crate) materialized_views: bool,
    /// The cursors open in the transaction, which its end closes.
    pub(crate) cursors: Vec<Cursor>,
    /// How many cursors the script has declared, which names each one's table apart.
    pub(crate) cursors_declared: usize,
    pub(crate) prepared: Vec<(String, Vec<PostgresType>)>,
    /// The sequences serial columns draw from, which DuckDB needs before the table that uses them.
    pub(crate) serial_sequences: Vec<String>,
    /// The SQL functions the case created, as DuckDB macros.
    pub(crate) routines: Vec<Routine>,
    /// The names a function had before a rename or move while a view existed, each with the function's name now: DuckDB keeps a macro under the old name, which its views call by name, where PostgreSQL's views call the function itself.
    pub(crate) aliases: Vec<(String, String)>,
    /// The sequences `CREATE SEQUENCE` created, by name.
    pub(crate) sequences: Vec<String>,
    /// The indexes the case created.
    pub(crate) indexes: Vec<Index>,
    /// The sequence the session's last nextval advanced, which a ROLLBACK leaves as it is.
    pub(crate) last_sequence: LastSequence,
    /// The schemas the case created, by name.
    pub(crate) schemas: Vec<String>,
    /// The schemas a view was moved into: DuckDB's view reads an unqualified name from its own schema first, where PostgreSQL's reads what it was created over, so nothing more may be named there.
    pub(crate) view_schemas: Vec<String>,
    /// The savepoints set in the open transaction, oldest first.
    pub(crate) savepoints: Vec<String>,
    /// Whether the script rolls back to a savepoint anywhere, read before any statement converts.
    pub(crate) partial_rollback: bool,
    /// Whether the script opens an explicit transaction anywhere, read before any statement converts.
    pub(crate) explicit_transaction: bool,
    /// What the case had defined when the open transaction began, `None` outside one.
    pub(crate) before_transaction: Option<Box<Catalog>>,
    /// The parameter types of the statement a PREPARE is converting, by position; `None` outside one.
    pub(crate) parameters: Option<Vec<PostgresType>>,
    /// The schemas a `SET search_path` named, the first the one unqualified tables are created in; `None` for the profile's own path.
    pub(crate) search_path: Option<Vec<String>>,
    /// Whether a `DISCARD SEQUENCES` or `DISCARD ALL` ran, after which PostgreSQL's `currval` raises until the session's next `nextval` of the sequence, where DuckDB's returns the last value.
    pub(crate) discarded_sequences: bool,
}

impl Catalog {
    /// The relation called `name`, compared exactly.
    pub(crate) fn relation(&self, name: &str) -> Result<&Relation, Refusal> {
        self.relations
            .iter()
            .find(|relation| relation.name == name)
            .ok_or_else(|| {
                refused(
                    "table",
                    format!("this script doesn't define table `{name}`"),
                )
            })
    }

    /// Whether a table or view called `name` exists.
    pub(crate) fn holds_relation(&self, name: &str) -> bool {
        self.relations.iter().any(|relation| relation.name == name)
    }

    /// The relation called `name`, to change.
    pub(crate) fn relation_mut(&mut self, name: &str) -> Result<&mut Relation, Refusal> {
        self.relations
            .iter_mut()
            .find(|relation| relation.name == name)
            .ok_or_else(|| {
                refused(
                    "table",
                    format!("this script doesn't define table `{name}`"),
                )
            })
    }

    /// Records `relation`, unless the name is taken, which PostgreSQL and DuckDB both refuse; refused where a type has the name, whose row type PostgreSQL then cannot create and DuckDB needs none of, and in a schema a view was moved into.
    pub(crate) fn add(&mut self, relation: Relation) -> Result<(), Refusal> {
        self.untyped(&relation.name)?;
        self.unshadowing(&relation.name)?;
        if self.relation(&relation.name).is_err() {
            self.relations.push(relation);
        }
        Ok(())
    }

    /// Refused where `name` is in a schema a view was moved into, where DuckDB's view would read it in place of what PostgreSQL's reads.
    pub(crate) fn unshadowing(&self, name: &str) -> Result<(), Refusal> {
        match name
            .rsplit_once('.')
            .is_some_and(|(schema, _)| self.view_schemas.iter().any(|known| known == schema))
        {
            true => Err(refused(
                "create_object",
                format!(
                    "a view was moved into the schema of `{name}`, where DuckDB's view would read the new name in place of the one PostgreSQL's reads"
                ),
            )),
            false => Ok(()),
        }
    }

    /// Whether the case created an enum or composite type called `name`.
    pub(crate) fn holds_type(&self, name: &str) -> bool {
        self.types.iter().any(|(existing, _)| existing == name)
            || self.composites.iter().any(|(existing, _)| existing == name)
            || self.domains.iter().any(|domain| domain.name == name)
            || self
                .ranges
                .iter()
                .any(|(range, _)| range == name || multirange_name(range) == name)
    }

    /// Refused where a type the case created is called `name`, which PostgreSQL gives no relation and DuckDB does.
    pub(crate) fn untyped(&self, name: &str) -> Result<(), Refusal> {
        match self.holds_type(name) {
            true => Err(refused(
                "table",
                format!(
                    "PostgreSQL refuses a relation named like the type `{name}`, which DuckDB creates"
                ),
            )),
            false => Ok(()),
        }
    }

    /// Opens a transaction; refused inside one, where PostgreSQL only warns and DuckDB raises.
    pub(crate) fn begin(&mut self) -> Result<(), Refusal> {
        if self.before_transaction.is_some() {
            return Err(refused(
                "utility_statement",
                "PostgreSQL warns and carries on where DuckDB raises an error".to_owned(),
            ));
        }
        self.before_transaction = Some(Box::new(self.clone()));
        Ok(())
    }

    /// Commits or rolls back the open transaction, a rollback restoring the relations it began with; refused outside one.
    pub(crate) fn end(&mut self, commit: bool) -> Result<(), Refusal> {
        let Some(before) = self.before_transaction.take() else {
            return Err(refused(
                "utility_statement",
                "PostgreSQL warns and carries on where DuckDB raises an error".to_owned(),
            ));
        };
        self.savepoints.clear();
        self.cursors.clear();
        if !commit {
            self.domains = before.domains;
            self.collations = before.collations;
            self.relations = before.relations;
            self.types = before.types;
            self.composites = before.composites;
            self.routines = before.routines;
            self.aliases = before.aliases;
            self.sequences = before.sequences;
            self.schemas = before.schemas;
            self.view_schemas = before.view_schemas;
            self.indexes = before.indexes;
        }
        Ok(())
    }

    /// Drops relation `name` from the catalog; refused where a view could depend on it, which PostgreSQL refuses and DuckDB allows, and for an unknown name in a list without `IF EXISTS`, which would leave the names before it dropped.
    pub(crate) fn drop_relation(
        &mut self,
        name: &str,
        (listed, if_exists): (usize, bool),
    ) -> Result<(), Refusal> {
        self.unviewed(
            name,
            "a view may depend on the relation, which PostgreSQL then refuses to drop and DuckDB drops",
        )?;
        if self
            .relations
            .iter()
            .any(|relation| relation.name == name && !relation.serials.is_empty())
        {
            return Err(refused(
                "drop_object",
                "PostgreSQL drops the sequences a table's serial columns own, which DuckDB keeps"
                    .to_owned(),
            ));
        }
        if listed > 1 && !if_exists {
            self.relation(name)?;
        }
        self.relations.retain(|relation| relation.name != name);
        self.indexes.retain(|index| index.table != name);
        Ok(())
    }

    /// Refuses where an index other than `except` depends on table `name`, which DuckDB then refuses to alter and PostgreSQL alters.
    pub(crate) fn unindexed(&self, name: &str, except: Option<&str>) -> Result<(), Refusal> {
        match self
            .indexes
            .iter()
            .any(|index| index.held && index.table == name && Some(index.name.as_str()) != except)
        {
            true => Err(refused(
                "alter_table",
                "an index depends on the table, which DuckDB then refuses to alter and PostgreSQL alters"
                    .to_owned(),
            )),
            false => Ok(()),
        }
    }

    /// Refuses, for the reason `why`, where a view other than relation `name` exists, which may read it.
    pub(crate) fn unviewed(&self, name: &str, why: &str) -> Result<(), Refusal> {
        match self
            .relations
            .iter()
            .any(|relation| relation.reads() && relation.name != name)
        {
            true => Err(refused("drop_object", why.to_owned())),
            false => Ok(()),
        }
    }

    /// Drops schema `name`'s relations from the catalog for `DROP SCHEMA ... CASCADE`; refused for any other kind, where a view outside the schema could depend on what it drops, and where a table in it has serial columns, whose sequences DuckDB keeps outside the schema.
    pub(crate) fn drop_schema(&mut self, kind: &str, name: &str) -> Result<(), Refusal> {
        let prefix = format!("{name}.");
        let outside_view = self
            .relations
            .iter()
            .any(|relation| relation.reads() && !relation.name.starts_with(&prefix));
        let serial = self
            .relations
            .iter()
            .any(|relation| relation.name.starts_with(&prefix) && !relation.serials.is_empty());
        if kind != SCHEMA_KIND || outside_view || serial || !self.aliases.is_empty() {
            return Err(refused(
                "drop_object",
                "PostgreSQL's CASCADE drops the views and sequences that depend on what it drops, which DuckDB keeps, and the functions a renamed one's macro stands in for"
                    .to_owned(),
            ));
        }
        self.relations
            .retain(|relation| !relation.name.starts_with(&prefix));
        self.routines
            .retain(|routine| !routine.name.starts_with(&prefix));
        self.sequences
            .retain(|sequence| !sequence.starts_with(&prefix));
        self.schemas.retain(|schema| *schema != name);
        Ok(())
    }

    /// Forgets schema `name` for a `DROP SCHEMA` without `CASCADE`; refused where a function of the script is in it, whose drop PostgreSQL and DuckDB refuse with different errors.
    pub(crate) fn drop_routine_schema(&mut self, name: &str) -> Result<(), Refusal> {
        let prefix = format!("{name}.");
        if self
            .routines
            .iter()
            .map(|routine| &routine.name)
            .chain(self.aliases.iter().map(|(alias, _)| alias))
            .any(|routine| routine.starts_with(&prefix))
        {
            return Err(refused(
                "drop_object",
                format!(
                    "schema `{name}` holds a function, which PostgreSQL and DuckDB refuse to drop with different errors"
                ),
            ));
        }
        self.schemas.retain(|schema| schema != name);
        Ok(())
    }

    /// Every relation as a query block reads it, by unqualified name.
    pub(crate) fn visible(&self) -> Vec<(String, Columns)> {
        self.relations
            .iter()
            .filter(|relation| !relation.name.contains('.'))
            .map(|relation| (relation.name.clone(), relation.columns.clone()))
            .collect()
    }
}

/// A schema-qualified name `schema.name`, or `name` in PostgreSQL's `public`, which is DuckDB's `main`.
pub(crate) fn object_name(node: &Value) -> Result<String, Refusal> {
    let object = understood(node, "table", &["name", "schema"])?;
    let name = identifier(field(object, "name"))?;
    match field(object, "schema") {
        Value::Null => Ok(name),
        schema => match identifier(schema)?.as_str() {
            PUBLIC_SCHEMA => Ok(name),
            schema => Ok(format!("{schema}.{name}")),
        },
    }
}

/// `name` as DuckDB SQL: each part quoted.
pub(crate) fn written_name(name: &str) -> String {
    name.split('.').map(quoted).collect::<Vec<_>>().join(".")
}

/// The DuckDB name of an object a table reference names.
pub(crate) fn written_object(node: &Value) -> Result<String, Refusal> {
    Ok(written_name(&object_name(node)?))
}

/// A column's type: a stored type DuckDB holds the same way, and whether it is a serial drawing from a sequence.
pub(crate) fn column_type(node: &Value) -> Result<(PostgresType, bool), Refusal> {
    let name = node.get("name").and_then(Value::as_str).unwrap_or_default();
    if let Some((_, data_type)) = SERIAL_TYPES.iter().find(|(serial, _)| *serial == name) {
        return Ok((*data_type, true));
    }
    if !node.get("length").is_none_or(Value::is_null) {
        return Err(refused(
            "data_type",
            "a column length PostgreSQL enforces and DuckDB does not".to_owned(),
        ));
    }
    match cast_target(node)? {
        CastTarget::Exact(data_type) if stored(data_type) => Ok((data_type, false)),
        target => Err(refused(
            "data_type",
            format!("no rule stores a {} column", target.name()),
        )),
    }
}

/// Whether DuckDB stores, orders and returns `data_type`'s values as PostgreSQL does.
fn stored(data_type: PostgresType) -> bool {
    match data_type {
        PostgresType::Numeric {
            precision,
            declared,
            ..
        } => declared && precision <= MAX_DECIMAL_PRECISION,
        other => STORED_TYPES.contains(&other),
    }
}

/// Why storing `value` in a `target` column could change it, if it could: only the same type, a wider integer, a NULL, a text literal into text and a number literal that fits exactly are stored as written.
pub(crate) fn assignable(value: &Emitted, target: PostgresType) -> Result<(), Refusal> {
    let fits = match (&value.literal, value.data_type, target) {
        (_, from, to) if from == to => true,
        (_, PostgresType::Null, _) => true,
        (Some(Literal::Text(_)), _, PostgresType::Text | PostgresType::Varchar) => true,
        (
            _,
            PostgresType::Text | PostgresType::Varchar,
            PostgresType::Text | PostgresType::Varchar,
        ) => true,
        (Some(Literal::Number(number)), _, to) => number_fits(number, to),
        (_, from, to) => integer_rank(from)
            .zip(integer_rank(to))
            .is_some_and(|(from, to)| from <= to),
    };
    match fits {
        true => Ok(()),
        false => Err(refused(
            "assignment",
            format!(
                "storing a {} value in a {} column converts it the way PostgreSQL's assignment cast does, which no rule reproduces",
                value.data_type.name(),
                target.name()
            ),
        )),
    }
}

/// How wide an integer type is: smallint, integer, bigint.
fn integer_rank(data_type: PostgresType) -> Option<u8> {
    match data_type {
        PostgresType::SmallInt => Some(0),
        PostgresType::Integer => Some(1),
        PostgresType::BigInt => Some(2),
        _ => None,
    }
}

/// Whether a number literal is stored exactly: a whole number in an integer column, or one with no more digits than a declared numeric holds.
fn number_fits(number: &str, target: PostgresType) -> bool {
    let digits = number.trim_start_matches(['-', '+']);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let plain = !whole.is_empty()
        && (whole.bytes().chain(fraction.bytes())).all(|byte| byte.is_ascii_digit());
    match target {
        PostgresType::SmallInt | PostgresType::Integer | PostgresType::BigInt => {
            plain && fraction.is_empty()
        }
        PostgresType::Numeric {
            precision, scale, ..
        } => {
            let whole_digits = whole.trim_start_matches('0').len();
            plain
                && fraction.len() <= usize::from(scale)
                && whole_digits <= usize::from(precision - scale)
        }
        _ => false,
    }
}

/// A value stored in a `target` column: `DEFAULT`, a positional parameter of the statement a PREPARE converts, or an expression over `scope` stored as written.
pub(crate) fn stored_value(
    node: &Value,
    (target, scope): (PostgresType, &Scope),
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    match node_kind(node) {
        Some(("var", var)) if var.get("this").and_then(Value::as_str) == Some(DEFAULT_KEYWORD) => {
            Ok(DEFAULT_KEYWORD.to_owned())
        }
        Some(("parameter", parameter)) => {
            let parameter = understood(parameter, "parameter", &["index", "style"])?;
            let index = field(parameter, "index").as_u64().unwrap_or_default();
            let Some(parameters) = catalog.parameters.as_mut() else {
                return Err(refused(
                    "parameter",
                    "a positional parameter outside PREPARE".to_owned(),
                ));
            };
            match usize::try_from(index) {
                Ok(position) if position == parameters.len() + 1 => {}
                _ => {
                    return Err(refused(
                        "parameter",
                        "no rule converts parameters out of order".to_owned(),
                    ));
                }
            }
            parameters.push(target);
            Ok(format!("${index}"))
        }
        _ => {
            let scope = Scope {
                routines: catalog.routines.clone(),
                ..scope.clone()
            };
            let value = expression(node, row_site(&scope, log))?;
            assignable(&value, target)?;
            Ok(value.sql)
        }
    }
}

/// Where a row's expression is converted: no aggregates, no windows.
pub(crate) fn row_site<'a>(scope: &'a Scope, log: &'a ProvenanceLog) -> Site<'a> {
    Site {
        log,
        scope,
        outputs: false,
        aggregates: false,
        windows: false,
        filter: false,
    }
}

/// The relation `name` as a scope its rows' expressions read.
pub(crate) fn relation_scope(relation: &Relation) -> Scope {
    Scope {
        relation: Some(
            relation
                .name
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_owned(),
        ),
        columns: relation.columns.clone(),
        ..Scope::default()
    }
}

/// The words of a `tuple` operand, such as `ADD COLUMN` and its column, as its keyword and the rest.
pub(crate) fn keyword_tuple(node: &Value) -> Result<(String, &[Value]), Refusal> {
    let Some(("tuple", tuple)) = node_kind(node) else {
        return Err(refused("operand", "no rule reads this operand".to_owned()));
    };
    let tuple = understood(tuple, "tuple", &["expressions"])?;
    let parts = list(tuple, "expressions");
    let Some(("var", var)) = parts.first().and_then(node_kind) else {
        return Err(refused(
            "operand",
            "the operand opens with no keyword".to_owned(),
        ));
    };
    let keyword = var
        .get("this")
        .and_then(Value::as_str)
        .ok_or_else(|| refused("operand", "the operand opens with no keyword".to_owned()))?;
    Ok((keyword.to_owned(), &parts[1..]))
}

/// The text of a literal number or string.
pub(crate) fn literal_text(node: &Value) -> Option<&str> {
    match node_kind(node) {
        Some(("literal", literal)) => literal.get("value").and_then(Value::as_str),
        _ => None,
    }
}
