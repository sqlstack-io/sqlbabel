//! Column lineage of a query: each output column, the source columns it reads, and how.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

use rustc_hash::FxHashMap;

use sqlbabel_syntax::Expression;
use sqlbabel_syntax::expressions::names::models::Column;
use sqlbabel_syntax::expressions::queries::models::Join;
use sqlbabel_syntax::tokens::models::Span;

use crate::dialects::types::DialectProfile;
use crate::lineage::constants::{DATE_PART_FUNCTIONS, SNOWFLAKE_VALUES_COLUMN};
use crate::lineage::types::{DialectRules, LineageSchema, SharedColumns};

/// How an output column is derived from its source columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TransformKind {
    /// It reads no source column.
    Constant,
    /// It is a source column unchanged, or one of several that branches pass through unchanged.
    Direct,
    /// It is a cast of what it reads.
    Cast,
    /// It computes a value from what it reads.
    Expression,
    /// It aggregates what it reads, as a group or window aggregate.
    Aggregation,
}

/// A stored relation's column: its name, and whether that name is quoted (matched exactly).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SchemaColumn {
    /// The name, without quotes.
    pub name: String,
    /// Whether the name is a quoted identifier.
    pub quoted: bool,
    /// The column's type as the catalog spells it, when known.
    pub data_type: Option<String>,
    /// Whether the column may hold NULL.
    pub nullability: Nullability,
}

/// How a function's nullability follows from its arguments'.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NullabilityRule {
    /// As its first argument.
    FirstArgument,
    /// As its two results, IFF-style: the second and third arguments.
    ConditionalResult,
    /// NULL when its first argument may be; it may also be NULL otherwise.
    SafeCast,
}

/// Whether a value may be NULL.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Nullability {
    /// Not known.
    #[default]
    Unknown,
    /// It may be NULL.
    Nullable,
    /// It is never NULL.
    NonNull,
}

/// One column of a source relation an output reads.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceColumn {
    /// The relation as named in the query, its parts joined by dots.
    pub relation: String,
    /// The column, spelled as the schema spells it, else as the query writes it.
    pub column: String,
    /// Whether that spelling is a quoted identifier.
    pub quoted: bool,
}

/// The lineage of one output column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputLineage {
    /// The output column's name, as written.
    pub name: String,
    /// The name as it resolves: what a reader of the stored column matches.
    pub key: String,
    /// How it is derived.
    pub kind: TransformKind,
    /// The columns its value is computed from, sorted; columns deciding rows are `row_sources`.
    pub sources: Vec<SourceColumn>,
    /// Whether every column name it reads resolved to one relation.
    pub resolved: bool,
    /// Its type, spelled as the catalog or the cast that decides it spells it, when known.
    pub data_type: Option<String>,
    /// Whether it may be NULL.
    pub nullability: Nullability,
    /// The UTF-8 byte range in the analysed SQL of the projection item or star defining it.
    pub expression_range: Option<Range<usize>>,
}

/// The lineage of every output column of one query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryLineage {
    /// The output columns, in order.
    pub outputs: Vec<OutputLineage>,
    /// Whether a star over a relation of unknown columns left outputs out.
    pub open_star: bool,
    /// Whether the outermost query level (a set operation's first branch) projects a star.
    pub projects_star: bool,
    /// Columns deciding rows (filters, join keys, groups, CONNECT BY, PIVOT FOR), sorted.
    pub row_sources: Vec<SourceColumn>,
    /// Whether every column a row-deciding expression reads was traced into `row_sources`.
    pub rows_resolved: bool,
}

/// What lineage needs besides the statement: name rules and the known relations.
#[derive(Clone, Copy, Debug)]
pub struct LineageContext<'a> {
    /// How names resolve and compare.
    pub profile: &'a dyn DialectProfile,
    /// The columns of the relations the query reads.
    pub schema: &'a dyn LineageSchema,
    /// The SQL the statement was parsed from with node ranges, to name unaliased outputs.
    pub sql: Option<&'a str>,
}

/// Dialect-specific facts carried through aliases even when no type can be rendered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ValueEvidence {
    None,
    /// TO_VARIANT of a value that cannot hold a JSON null.
    JsonNullFree,
    /// A struct constructor, possibly reached through an earlier query level.
    Struct,
    /// A list constructor whose elements may themselves expand under recursive UNNEST.
    List,
    /// A set operation with no common, fully known list shape for recursive UNNEST.
    MixedList,
    /// A COLUMNS slot awaiting a positional alias.
    Unnamed,
    UnnamedStruct,
}

impl ValueEvidence {
    pub(crate) fn is_struct(self) -> bool {
        matches!(self, Self::Struct | Self::UnnamedStruct)
    }

    pub(crate) fn unnamed(self) -> bool {
        matches!(self, Self::Unnamed | Self::UnnamedStruct)
    }

    pub(crate) fn expansion(struct_value: bool, unnamed: bool) -> Self {
        match (struct_value, unnamed) {
            (true, true) => Self::UnnamedStruct,
            (true, false) => Self::Struct,
            (false, true) => Self::Unnamed,
            (false, false) => Self::None,
        }
    }
}

/// The lineage of one value while it is being resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Lineage {
    pub(crate) sources: SharedColumns,
    pub(crate) kind: TransformKind,
    pub(crate) resolved: bool,
    /// Columns deciding the rows of a query read inside the value, as a subquery's filters.
    pub(crate) rows: SharedColumns,
    /// Whether a column the value reads could not be traced.
    pub(crate) lost: bool,
    /// Whether a column deciding the rows of a query inside the value could not be traced.
    pub(crate) rows_lost: bool,
    /// The value's type, when known.
    pub(crate) data_type: Option<Rc<str>>,
    /// Whether the value may be NULL.
    pub(crate) nullability: Nullability,
    pub(crate) evidence: ValueEvidence,
}

/// One column a FROM item offers, with its lineage.
#[derive(Clone, Debug)]
pub(crate) struct ScopedColumn {
    pub(crate) name: String,
    pub(crate) key: String,
    pub(crate) lineage: Lineage,
    /// The source range of the projection item that defines it, when it has one.
    pub(crate) expression: Option<Span>,
}

/// A key a USING or NATURAL join merged, and the sources that join reads.
#[derive(Clone, Debug)]
pub(crate) struct MergedKey {
    pub(crate) column: ScopedColumn,
    /// The sources of the join, whose columns of the key's name it stands in for.
    pub(crate) sources: Range<usize>,
    /// The sources it stood for before later joins merged it again, oldest first.
    pub(crate) earlier: Vec<Range<usize>>,
}

/// A FROM item: its key, its known columns, and whether it offers others of unknown name.
#[derive(Clone, Debug)]
pub(crate) struct ScopeSource {
    pub(crate) key: Option<String>,
    /// Shared, so a scope narrowed to some FROM items, as a join condition's, copies no columns.
    pub(crate) query: Rc<ResolvedQuery>,
}

/// A named CTE's outputs.
#[derive(Clone, Debug)]
pub(crate) struct NamedQuery {
    pub(crate) key: String,
    pub(crate) query: ResolvedQuery,
}

/// What one query level sees: its FROM items, the CTEs in reach and the enclosing level.
#[derive(Debug)]
pub(crate) struct LineageScope<'a> {
    pub(crate) sources: Vec<ScopeSource>,
    pub(crate) ctes: &'a [NamedQuery],
    pub(crate) outer: Option<&'a LineageScope<'a>>,
    /// SELECT aliases in scope; each reader calls `reuse::alias_read` first, so `shared` skips it.
    pub(crate) aliases: Vec<ScopedColumn>,
    pub(crate) lambda_names: Vec<String>,
    /// The keys USING and NATURAL joins merged, read unqualified and once by a bare star.
    pub(crate) merged: Vec<MergedKey>,
    /// The named windows of the level, with what their partitions and orders read.
    pub(crate) windows: Vec<(String, Lineage)>,
    /// Columns the level's WHERE requires to be NOT NULL, never NULL where the level reads them.
    pub(crate) non_null: Vec<&'a Column>,
    /// Each expression's lineage in this level, by node address, and whether it read a SELECT alias.
    pub(crate) traced: RefCell<FxHashMap<usize, (Lineage, bool)>>,
    /// Lineages that read no SELECT alias, shared by every scope of this level analysed alike.
    pub(crate) shared: Option<Rc<RefCell<FxHashMap<usize, Lineage>>>>,
    /// How many of `sources` come before each FROM part, in `from_parts` order, then the total.
    pub(crate) starts: Vec<usize>,
    /// Each USING join's own alias, `a JOIN b USING (k) AS j`, offering only the USING columns; only a qualifier reads it.
    pub(crate) join_aliases: Vec<ScopeSource>,
}

/// A query's outputs while resolving; `open` when it also offers columns not known by name.
#[derive(Clone, Debug, Default)]
pub(crate) struct ResolvedQuery {
    pub(crate) columns: Rc<Vec<ScopedColumn>>,
    pub(crate) open: bool,
    /// The one relation unknown columns come from, when there is exactly one.
    pub(crate) open_relation: Option<String>,
    /// The stored relation the query is, when the schema knows its columns.
    pub(crate) stored_relation: Option<String>,
    /// Whether the query is a VALUES list, whose generated column names validation does not judge.
    pub(crate) from_values: bool,
    /// The relation a FROM item names, as written in lower case, when it is a table reference.
    pub(crate) written_name: Option<String>,
    /// The relation a FROM item names, its parts resolved as the dialect resolves names, when it is a table reference.
    pub(crate) resolved_name: Option<String>,
    /// The table function an unaliased FROM item calls: the one qualifier that may name it.
    pub(crate) function_name: Option<String>,
    /// What every unknown column also reads, as a table function's arguments.
    pub(crate) open_reads: Option<Lineage>,
    /// Columns deciding which rows the query returns.
    pub(crate) rows: RowReads,
    /// Whether an outer join may fill its rows with NULLs, so every column it offers may be NULL.
    pub(crate) outer_nullable: bool,
    /// Whether the FROM item is a derived table, which no qualifier names unless it is aliased.
    pub(crate) derived: bool,
    /// Whether its definition or a CTE it reads has a finding, so names read from it are not.
    pub(crate) faulted: bool,
}

/// The FROM items of a query level: their sources, merged join keys and row dependencies.
#[derive(Clone, Debug, Default)]
pub(crate) struct FromItems {
    pub(crate) sources: Vec<ScopeSource>,
    pub(crate) merged: Vec<MergedKey>,
    pub(crate) rows: RowReads,
    /// How many sources come before each FROM part, in `from_parts` order, then the total.
    pub(crate) starts: Vec<usize>,
    /// Each USING join's own alias, offering only the USING columns.
    pub(crate) join_aliases: Vec<ScopeSource>,
}

/// The columns that decide a query's rows, and whether any such column could not be traced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RowReads {
    pub(crate) columns: BTreeSet<SourceColumn>,
    pub(crate) lost: bool,
}

/// A finding of the checks, worded as polyglot words it: a name, type or scope rule broken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NameFinding {
    /// The polyglot-compatible code: E201 unknown column, E221 ambiguous, E222 unknown qualifier.
    pub code: &'static str,
    /// The message, in polyglot's words.
    pub message: String,
    /// Where the reference is written, when the parse located it.
    pub span: Option<Span>,
    /// The name as written, which the message spells in lower case as polyglot does.
    pub written: String,
    /// When polyglot reports it: 0 scope rules, 1 names, 2 types.
    pub phase: u8,
    /// The node the finding is about, as an address: findings of a phase follow tree order.
    pub(crate) node: usize,
}

/// The shared rules alone, for a profile whose dialect adds none.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SharedRules;

impl DialectRules for SharedRules {
    fn coercion_engine(&self) -> Engine {
        Engine::Snowflake
    }

    fn checks_names_only(&self) -> bool {
        false
    }

    fn outputs_read_anywhere(&self) -> bool {
        true
    }

    fn group_keys_read_outputs(&self) -> bool {
        false
    }

    fn window_keys_read_outputs(&self) -> bool {
        true
    }

    fn select_list_reads_outputs(&self) -> bool {
        true
    }

    fn merged_keys_hide_other_items(&self) -> bool {
        true
    }

    fn join_conditions_read(&self) -> JoinConditionReach {
        JoinConditionReach::Every
    }

    fn checks_call_signatures(&self) -> bool {
        true
    }

    fn checks_set_widths_only(&self) -> bool {
        false
    }

    fn refuses_cte_alias_count(&self, _aliases: usize, _outputs: usize) -> bool {
        false
    }

    fn groups_match_caselessly(&self) -> bool {
        false
    }

    fn refuses_distinct_order_by_unselected(&self) -> bool {
        false
    }

    /// The shared rules read no shadowing output.
    fn shadowing_outputs(&self) -> ShadowingOutputs {
        ShadowingOutputs {
            order_names: false,
            order_expressions: false,
            having: false,
            duplicates: DuplicateOutputs::Ambiguous {
                bare_columns_clash: true,
            },
        }
    }

    fn date_part_functions(&self) -> &'static [(&'static str, usize)] {
        &DATE_PART_FUNCTIONS
    }

    fn weekday_date_parts(&self) -> &'static [&'static str] {
        &[]
    }

    fn variants_hold_json_null(&self) -> bool {
        false
    }

    fn full_alias_list_ends_values(&self) -> bool {
        false
    }

    fn self_reading_ctes_see_themselves(&self) -> bool {
        false
    }

    fn recursion_keeps_anchor_types(&self) -> bool {
        false
    }

    fn star_keys_in_place(&self) -> bool {
        false
    }

    fn has_lateral_views(&self) -> bool {
        false
    }

    fn derived_tables_read_left_items(&self) -> bool {
        false
    }

    fn as_of_keeps_unmatched_left(&self) -> bool {
        false
    }

    fn bare_unnest_column(&self) -> Option<&'static str> {
        None
    }

    fn unnests_struct_fields(&self) -> bool {
        false
    }

    fn names_file_scans_by_stem(&self) -> bool {
        false
    }

    fn maps_stored_timestamps(&self) -> bool {
        false
    }

    fn table_function_columns(&self) -> &'static [(&'static str, &'static [&'static str])] {
        &[]
    }

    fn values_column_name(&self, position: usize) -> String {
        format!("{SNOWFLAKE_VALUES_COLUMN}{}", position + 1)
    }

    fn pivots_name_bare(&self) -> bool {
        false
    }

    fn findings_keep_written_case(&self) -> bool {
        false
    }

    fn single_join_prefers_left(&self) -> bool {
        false
    }

    fn messages_name_unstored_items_by_alias(&self) -> bool {
        false
    }

    fn unknown_quoted_names_read_as_text(&self) -> bool {
        false
    }

    fn bare_item_names_read_as_rows(&self) -> bool {
        false
    }

    fn qualifiers_reach_every_name(&self) -> bool {
        false
    }

    fn qualifiers_name_items_by_name(&self) -> bool {
        false
    }

    fn window_only_functions(&self) -> &'static [&'static str] {
        &[]
    }

    fn pseudo_columns(&self) -> &'static [&'static str] {
        &[]
    }

    fn has_connect_by_level(&self) -> bool {
        false
    }

    fn checks_columns_patterns(&self) -> bool {
        false
    }

    fn system_columns(&self) -> &'static [&'static str] {
        &[]
    }
}

/// Which FROM items a join's ON condition may read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JoinConditionReach {
    /// Every FROM item of its query level.
    Every,
    /// Every item before the join, and the join's own item.
    Earlier,
    /// The items of its own comma group before the join, and the join's own item.
    OwnGroup,
}

/// Where a SELECT output wins over an input column of its name, as `SUM(v) AS v`, in the grouping check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShadowingOutputs {
    /// A bare ORDER BY name, parenthesized or not, reads the output.
    pub(crate) order_names: bool,
    /// A name inside an ORDER BY expression, as `v + 0`, reads the output.
    pub(crate) order_expressions: bool,
    /// HAVING reads the output where the input column is not grouped.
    pub(crate) having: bool,
    /// Which of several outputs sharing a name such a name reads.
    pub(crate) duplicates: DuplicateOutputs,
}

/// How the grouping check reads a clause's names that SELECT outputs shadow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutputReading {
    /// Only outputs that shadow no input column.
    Aliases,
    /// The clause's own name, bare or parenthesized, reads the output first.
    TopName,
    /// Every name in the clause reads the output first.
    Every,
    /// Every name reads the output where its input column is not grouped.
    Ungrouped,
}

/// Which of several SELECT outputs sharing a name a later clause reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DuplicateOutputs {
    /// None: the name is ambiguous, however alike the outputs are; a bare column beside a single alias clashes only when `bare_columns_clash`.
    Ambiguous { bare_columns_clash: bool },
    /// The one expression they all give; differing ones make the name ambiguous.
    AmbiguousUnlessEqual,
    /// The last aliased output, bare columns aside.
    LastAlias,
    /// The first output.
    First,
}

/// The engine whose binder the checks follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Engine {
    DuckDB,
    /// Snowflake; implicit conversion on USING keys isn't checked, as polyglot leaves it.
    Snowflake,
    /// PostgreSQL: no implicit predicate, comparison or string set-operation coercions.
    Postgres,
    /// SQLite, whose dynamic typing is not recorded: no type findings, only scope and name rules.
    Sqlite,
    /// BigQuery (GoogleSQL): as PostgreSQL, and a string literal converts only to a date or time.
    BigQuery,
    /// Databricks SQL, coercions not recorded: no type findings, only scope and name rules.
    Databricks,
}

/// A type's family, the class the type checks compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Family {
    Unknown,
    Boolean,
    Integer,
    Numeric,
    String,
    Binary,
    Date,
    Time,
    Timestamp,
    Interval,
    Json,
    Uuid,
    Array,
    Map,
    Struct,
}

impl Family {
    pub(crate) fn is_numeric(self) -> bool {
        matches!(self, Self::Integer | Self::Numeric)
    }

    /// BigQuery's JSON, ARRAY and STRUCT, which no other type converts to or from implicitly.
    pub(crate) fn converts_to_nothing(self) -> bool {
        matches!(self, Self::Json | Self::Array | Self::Struct)
    }

    pub(crate) fn is_temporal(self) -> bool {
        matches!(
            self,
            Self::Date | Self::Time | Self::Timestamp | Self::Interval
        )
    }

    /// Whether the checks model the family's conversions fully.
    pub(crate) fn fully_modelled(self) -> bool {
        !matches!(
            self,
            Self::Unknown | Self::Json | Self::Uuid | Self::Array | Self::Map | Self::Struct
        )
    }

    /// The family's name in a finding's words.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Boolean => "boolean",
            Self::Integer => "integer",
            Self::Numeric => "numeric",
            Self::String => "string",
            Self::Binary => "binary",
            Self::Date => "date",
            Self::Time => "time",
            Self::Timestamp => "timestamp",
            Self::Interval => "interval",
            Self::Json => "json",
            Self::Uuid => "uuid",
            Self::Array => "array",
            Self::Map => "map",
            Self::Struct => "struct",
        }
    }
}

/// A FROM part, the join that adds it, and the parts on each side of that join, by `from_parts` index.
#[derive(Debug)]
pub(crate) struct FromPart<'a> {
    pub(crate) item: &'a Expression,
    pub(crate) join: Option<&'a Join>,
    /// The parts before it in its own parentheses, or every earlier part outside any.
    pub(crate) left: Range<usize>,
    /// The part itself, or the whole parenthesised join it starts when the join adds that.
    pub(crate) right: Range<usize>,
}
