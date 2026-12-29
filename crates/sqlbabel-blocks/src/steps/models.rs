//! A named step, its operands and guards, and a site where converted SQL computes one.

use std::ops::Range;

use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::_helpers::sites::marking::{closed, mark_operands, typed_key};
use crate::steps::constants::WINDOW_FAMILY;
use crate::steps::types::StepBlock;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

/// A step's base ID and the DuckDB block implementing it for a resolved signature.
#[derive(Debug)]
pub(crate) struct TypedStep {
    pub(crate) id: &'static str,
    pub(crate) block: &'static str,
}

impl TypedStep {
    pub(crate) fn open(
        self,
        families: Vec<String>,
        sql: &[&str],
        log: &ProvenanceLog,
    ) -> (usize, Vec<String>) {
        log.building_block(self.block);
        mark_operands(self.id, families, sql, log)
    }
}

/// One comparison with a free scalar in a two-binder map predicate.
#[derive(Debug)]
pub struct MapComparison<'a> {
    /// False binds the key; true binds the value.
    pub value: bool,
    /// The independent scalar is on the left.
    pub reversed: bool,
    /// Source comparison node kind.
    pub operator: &'a str,
    /// Bound scalar and its exact type.
    pub capture: (String, ScalarOperand),
}

/// Two integer arrays of the same known length, in source order.
#[derive(Debug)]
pub struct ZipLambda<'a> {
    /// Consumer of the predicate or mapped integer.
    pub name: &'a str,
    /// Binary operation on the two bound elements.
    pub operator: &'a str,
    /// The second binder occurs on the left of the operation.
    pub reversed: bool,
    /// Length proved by the constructors, before binding the lambda.
    pub length: usize,
    /// The second input is a captured scalar rather than a second list.
    pub scalar: bool,
    /// Independent expressions and their element types.
    pub inputs: [(&'a str, ScalarOperand); 2],
}

/// A unary array transformation with at most one independent scalar capture.
#[derive(Clone, Copy, Debug)]
pub enum ArrayLambda<'a> {
    /// Return each bound element unchanged.
    Identity,
    /// Add a scalar to each element.
    Add(&'a str, ScalarOperand),
    /// Multiply each element by a scalar.
    Multiply(&'a str, ScalarOperand),
}

/// Literal shifts on unsigned counters, with the normalized signed amount bound at resolution.
#[derive(Clone, Copy, Debug)]
pub struct ShiftStep {
    pub(crate) clock: ShiftClock,
    pub(crate) nullable: bool,
    pub(crate) amount: i64,
}

/// ClickHouse stores Date and UTC DateTime in different units and widths.
#[derive(Clone, Copy, Debug)]
pub enum ShiftClock {
    /// Days since 1970.
    Date,
    /// Seconds since 1970.
    DateTime,
}

/// Scalar domains accepted by the variadic constructor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElementKind {
    /// An integer with its original range.
    Integer {
        /// Whether negative values are possible.
        signed: bool,
        /// Source storage width in bits.
        bits: u8,
    },
    /// Single precision.
    Float32,
    /// Double precision.
    Float64,
    /// A boolean, distinct from UInt8.
    Bool,
    /// A variable-length string.
    String,
    /// A bare NULL.
    Nothing,
}

/// A scalar source type and its nullability, in argument order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScalarOperand {
    /// Canonical ClickHouse type without Nullable.
    pub kind: ElementKind,
    /// Whether NULL belongs to the domain.
    pub nullable: bool,
}

impl ScalarOperand {
    /// The concrete type used to identify this operand in proofs.
    pub fn family(self) -> String {
        let name = match self.kind {
            ElementKind::Integer { signed: true, bits } => format!("Int{bits}"),
            ElementKind::Integer {
                signed: false,
                bits,
            } => format!("UInt{bits}"),
            ElementKind::Float32 => "Float32".to_owned(),
            ElementKind::Float64 => "Float64".to_owned(),
            ElementKind::String => "String".to_owned(),
            ElementKind::Bool => "Bool".to_owned(),
            ElementKind::Nothing => "Nothing".to_owned(),
        };
        match self.nullable {
            true => format!("Nullable({name})"),
            false => name,
        }
    }
}

/// The ordered signature fixes arity and concrete types for every lowering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Signature {
    pub(crate) id: &'static str,
    /// The DuckDB building block for this constructor.
    pub(crate) block: &'static str,
    /// The source types that determined this result.
    pub(crate) operands: Vec<ScalarOperand>,
}

/// A positional tuple retains its field types independently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TupleStep(pub(crate) Signature);

/// A map fixes its key expressions as well as both common types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapStep {
    pub(crate) signature: Signature,
    pub(crate) key_sql: Vec<String>,
    pub(crate) keys: ArrayStep,
    pub(crate) values: ArrayStep,
}

/// A resolved array step has a single common element type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArrayStep {
    pub(crate) signature: Signature,
    /// The resolved element type before lowering.
    pub(crate) element: &'static str,
    /// Whether the array can hold NULL elements.
    pub(crate) nullable: bool,
    /// The DuckDB type to cast every operand to.
    pub(crate) target: &'static str,
}

impl ArrayStep {
    /// The exact proof key of this ordered signature.
    pub fn key(&self) -> String {
        self.signature.key()
    }

    /// The source element and its DuckDB representation.
    pub fn result(&self) -> (&'static str, bool, &'static str) {
        (self.element, self.nullable, self.target)
    }

    /// Lower only the ordered signature resolved for this site.
    pub fn lower(&self, operands: &[(&str, ScalarOperand)]) -> Result<String, String> {
        self.signature.check(operands)?;
        let elements: Vec<String> = operands
            .iter()
            .map(|(sql, _)| format!("CAST({sql} AS {})", self.target))
            .collect();
        Ok(format!("[{}]", elements.join(", ")))
    }

    /// Mark each argument separately, retaining order, width and nullability.
    pub fn marked(
        &self,
        operands: &[(&str, ScalarOperand)],
        log: &ProvenanceLog,
    ) -> Result<String, String> {
        self.signature
            .marked(operands, log, |typed| self.lower(typed))
    }
}

impl Signature {
    pub(crate) fn key(&self) -> String {
        typed_key(self.id, &self.families())
    }

    fn families(&self) -> Vec<String> {
        self.operands
            .iter()
            .map(|operand| operand.family())
            .collect()
    }

    pub(crate) fn marked(
        &self,
        operands: &[(&str, ScalarOperand)],
        log: &ProvenanceLog,
        lower: impl FnOnce(&[(&str, ScalarOperand)]) -> Result<String, String>,
    ) -> Result<String, String> {
        self.check(operands)?;
        let sql: Vec<&str> = operands.iter().map(|(sql, _)| *sql).collect();
        let (site, marked) = mark_operands(self.id, self.families(), &sql, log);
        let typed: Vec<_> = marked
            .iter()
            .map(String::as_str)
            .zip(self.operands.iter().copied())
            .collect();
        log.building_block(self.block);
        Ok(closed(site, &lower(&typed)?, log))
    }

    pub(crate) fn check(&self, operands: &[(&str, ScalarOperand)]) -> Result<(), String> {
        if operands.iter().map(|(_, ty)| ty).ne(&self.operands) {
            return Err(format!(
                "{}: operand count or ordered types changed",
                self.id
            ));
        }
        Ok(())
    }
}

/// A window over direct integer columns. Navigation requires a proven unique ordering key.
#[derive(Debug)]
pub struct IntegerWindow<'a> {
    /// Source operation, before translating frame-sensitive names.
    pub name: &'a str,
    /// Value column, absent for ranking.
    pub value: Option<(&'a str, ScalarOperand)>,
    /// A literal offset, one-based position or bucket count.
    pub position: Option<u32>,
    /// A typed literal used only outside the navigation frame.
    pub fallback: Option<(&'a str, ScalarOperand)>,
    /// Optional grouping column.
    pub partition: Option<(&'a str, ScalarOperand)>,
    /// Ordering column and whether it is unique including NULL.
    pub key: (&'a str, ScalarOperand, bool),
    /// Direction and NULL placement.
    pub order: SortOrder,
    /// An explicit frame containing the current row.
    pub frame: Option<WindowFrame>,
}

/// Each absent distance is unbounded, and zero means the current row.
#[derive(Clone, Copy, Debug)]
pub struct WindowFrame {
    pub range: bool,
    pub preceding: Option<u32>,
    pub following: Option<u32>,
}

/// The two independent choices on an ORDER BY key, after resolving source defaults.
#[derive(Clone, Copy, Debug)]
pub struct SortOrder {
    /// Largest non-NULL value first.
    pub descending: bool,
    /// NULLs precede every non-NULL value.
    pub first: bool,
}

impl SortOrder {
    /// The registered grammar step for this order.
    pub fn step(self) -> Step {
        use crate::steps::_helpers::catalogue::ordering::{
            ASC_FIRST, ASC_LAST, DESC_FIRST, DESC_LAST,
        };
        match (self.descending, self.first) {
            (false, false) => ASC_LAST,
            (false, true) => ASC_FIRST,
            (true, false) => DESC_LAST,
            (true, true) => DESC_FIRST,
        }
    }

    /// The order a named step applies, if it is a sort term.
    pub fn named(id: &str) -> Option<Self> {
        for descending in [false, true] {
            for first in [false, true] {
                let order = Self { descending, first };
                if order.step().id == id {
                    return Some(order);
                }
            }
        }
        None
    }

    /// The SQL term where the engine accepts both explicit modifiers.
    pub fn term(self, key: &str) -> String {
        let direction = if self.descending { "DESC" } else { "ASC" };
        let nulls = if self.first { "FIRST" } else { "LAST" };
        format!("{key} {direction} NULLS {nulls}")
    }
}

/// How an engine spells what a step proof's exact FLOAT text calls: its NaN test, its base-2 logarithm of `{a}`, and its 64-bit integer and text types.
#[derive(Clone, Copy, Debug)]
pub struct FloatSpelling {
    /// The NaN test's function name.
    pub nan: &'static str,
    /// The base-2 logarithm of `{a}`.
    pub log2: &'static str,
    /// The 64-bit integer type.
    pub integer: &'static str,
    /// The text type.
    pub text: &'static str,
}

/// The type of a step's operand: one value of a type family, or a list of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperandType {
    /// One value of the family, such as `number` or `text`.
    Scalar(&'static str),
    /// A list of values of the family, such as a map's keys.
    List(&'static str),
    /// The window an aggregate step computes over: the ` OVER (...)` text after each of its aggregates, empty for a group. A step with one is an aggregate step, whose call takes the window after it rather than as an argument.
    Window,
}

impl OperandType {
    /// The family a site records for the operand: the family, `list<family>`, or `window`.
    pub fn family(self) -> String {
        match self {
            Self::Scalar(family) => family.to_owned(),
            Self::List(family) => format!("list<{family}>"),
            Self::Window => WINDOW_FAMILY.to_owned(),
        }
    }
}

/// One operand of a step: its name in the step's meaning and its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Operand {
    /// The name the meaning uses, such as `dividend`.
    pub name: &'static str,
    /// Its type.
    pub ty: OperandType,
}

/// When a guard cannot fire, decided from the program alone.
#[derive(Clone, Copy, Debug)]
pub enum Discharge {
    /// Nothing in the program rules it out; only a control that makes it fire discharges it.
    Never,
    /// Unreachable when operand `operand` is a literal for which `holds` is true; `rule` names the rule.
    Literal {
        /// The operand's position.
        operand: usize,
        /// The rule, such as `literal distinct keys`.
        rule: &'static str,
        /// Whether the literal's source text satisfies the rule.
        holds: fn(&str) -> bool,
    },
}

/// A check a step's lowering makes, which raises where the source dialect raises.
#[derive(Clone, Copy, Debug)]
pub struct Guard {
    /// The guard, such as `zero divisor`.
    pub name: &'static str,
    /// The tagged error site it raises with, the same in every writer.
    pub raises: &'static str,
    /// When the program alone shows it cannot fire.
    pub discharge: Discharge,
}

/// What every lowering of a step guarantees about its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    /// A NULL operand gives a NULL result.
    NullPropagating,
    /// The result depends on the operands alone: no session setting, clock or randomness.
    Deterministic,
}

/// The operand types a step takes, which decide its type classes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepTypes {
    /// The operands' families fix their types, so the step has one class and its proof sits at `steps/<writer>/<step>/`.
    Fixed,
    /// Every operand is a NUMBER(p,s) with 1 ≤ p ≤ 38 and 0 ≤ s ≤ p; the domain is each tuple the lowering accepts, and its lowering text depends on the types.
    Numbers,
}

/// A step: a source dialect's meaning with typed operands, which the DuckDB reader lowers through its block and each writer through its own lowering.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// The step id, the source dialect and the meaning, such as `snowflake.divide`.
    pub id: &'static str,
    /// What it computes in the source dialect, for `sqlbabel explain` and for review.
    pub meaning: &'static str,
    /// Its operands, in order.
    pub operands: &'static [Operand],
    /// The DuckDB building block that lowers it, whose output stays as it is.
    pub block: &'static str,
    /// Which operand types the step takes: fixed by its operands, or every NUMBER(p,s) its lowering accepts.
    pub types: StepTypes,
    /// That block over the operands' SQL and, for a NUMBER step, their types, in order: the step's DuckDB lowering, or why those types are outside the step.
    pub lowering: StepBlock,
    /// Its result type from its operands' types, or why those operands are outside the step.
    pub result: fn(&[SnowflakeType]) -> Result<SnowflakeType, String>,
    /// The checks its lowering makes.
    pub guards: &'static [Guard],
    /// What every lowering guarantees.
    pub properties: &'static [Property],
}

/// One operand of a site: its type family and where the site's SQL holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiteOperand {
    /// The family, as [`OperandType::family`] writes it.
    pub family: String,
    /// Each byte range of the SQL holding the operand, in order; empty when the lowering does not use it.
    pub spans: Vec<Range<usize>>,
}

/// A place where converted SQL computes a step, found by the spans its markers left.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StepSite {
    /// The step id.
    pub step: String,
    /// Each byte range of the SQL holding the step's lowering, in order.
    pub spans: Vec<Range<usize>>,
    /// Its operands, in the step's order.
    pub operands: Vec<SiteOperand>,
}

impl StepSite {
    /// Whether this base ID requires an ordered concrete family for every operand.
    pub fn is_typed_id(id: &str) -> bool {
        crate::steps::constants::TYPED_IDS.contains(&id)
    }
}

/// The precisions and scales at which a writer, or DuckDB, changes how it stores a NUMBER: a value up to a precision in `precision` is held one way and a value past it another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidthThresholds {
    /// The precisions where storage changes.
    pub precision: &'static [u8],
    /// The scales where storage changes.
    pub scale: &'static [u8],
}

/// A type class of a NUMBER step for one writer: the tuples whose DuckDB and writer lowerings share one structure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeClass {
    /// What decides the class: the step id, both lowerings' structure and the storage widths; its SHA-256 names the class.
    pub key: String,
    /// Every tuple of the class, each operand's `(precision, scale)` and then the result's.
    pub tuples: std::collections::BTreeSet<crate::steps::types::TypeTuple>,
    /// The tuples a proof of the class runs, from [`class_members`](crate::steps::_helpers::proofs::classes::class_members).
    pub members: Vec<crate::steps::types::TypeTuple>,
}

/// What a proof of one member of a NUMBER step's type class runs, from [`number_inputs`](crate::steps::main::number_inputs::number_inputs).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NumberInputs {
    /// Each input row, one value's text per operand or `None` for NULL; none raises.
    pub rows: Vec<Vec<Option<String>>>,
    /// Each guard row, run alone: the guard it fires, or `None` for a near miss that gives a value, and its values.
    pub guard_rows: Vec<(Option<&'static str>, Vec<Option<String>>)>,
}
