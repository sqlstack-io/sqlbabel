//! Provenance records.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use sqlbabel_syntax::tokens::models::SourceLocation;

use crate::provenance::constants::QUERY_CONSTRUCT;

/// Everything one conversion relied on, each set sorted for deterministic output.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provenance {
    /// Recorded spelling pairs a rule relied on.
    pub equivalences: BTreeSet<String>,
    /// Conversion rules applied.
    pub rules: BTreeSet<String>,
    /// DuckDB building blocks the rules emitted through.
    pub building_blocks: BTreeSet<String>,
    /// Snowflake typing functions the rules relied on.
    pub typing: BTreeSet<String>,
    /// For each rule, the building blocks and typing functions it called itself.
    #[serde(default)]
    pub rule_uses: BTreeMap<String, BTreeSet<String>>,
    /// Known policy divergences the conversion relies on, each with the constructs it applies to.
    #[serde(default)]
    pub divergences: BTreeMap<String, BTreeSet<String>>,
    /// For each divergence, the result columns (by position) whose own expression relied on it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub column_divergences: BTreeMap<String, BTreeSet<usize>>,
    /// For each rule, the shapes it accepted: the construct, its arguments and its facets.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shapes: BTreeMap<String, BTreeSet<Shape>>,
    /// The estimates the source returns where the conversion computes exact values, each with its documented bound.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub estimates: BTreeSet<Estimate>,
}

/// An estimate the source returns, with the literal arguments its documented bound depends on, as written.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Estimate {
    /// A distinct count within `relative_sd` of the exact count, relative to it.
    CountDistinct {
        /// The relative standard deviation, a decimal.
        relative_sd: String,
    },
    /// A value whose rank among the values lies within `n / accuracy` of each fraction's, `n` the values counted.
    Percentile {
        /// The fractions, decimals from 0 to 1, in the order the call gives them.
        fractions: Vec<String>,
        /// The accuracy, a positive integer.
        accuracy: String,
    },
    /// The `k` most frequent items, each count within `2 * rows / max_items` of the item's exact count.
    TopK {
        /// How many items, a positive integer.
        k: String,
        /// How many items the sketch tracks, a positive integer.
        max_items: String,
    },
}

/// One accepted application of a rule: the construct converted, its arguments and its facets.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Shape {
    /// The construct key, such as `fn:GET` or `node:like`; `query` for a query-level rule.
    pub construct: String,
    /// The arguments converted for it, in source order.
    pub arguments: Vec<ShapeArgument>,
    /// Further dimensions the rule declares, such as a window's frame kind.
    pub facets: BTreeMap<String, String>,
}

/// One argument of a shape.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ShapeArgument {
    /// The argument's type family, such as `text`, `integer` or `variant`.
    pub family: String,
    /// Whether the argument is a literal rather than a computed value.
    pub literal: bool,
    /// What feeds it: `column:<NAME>` or `literal:<source text>`; none for computed values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// One reliance on a known divergence: its id, the construct relying on it, and where, once placed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DivergenceUse {
    /// The divergence id, with any `:<name>` an assumption adds.
    pub id: String,
    /// The construct key relying on it, such as `fn:HASH`.
    pub construct: String,
    /// Where in the source, from the innermost converted expression around the use.
    pub location: Option<SourceLocation>,
}

/// A construct being converted: the rules it opened, its converted arguments and its facets.
#[derive(Debug, Default)]
struct Frame {
    shape: Shape,
    rules: Vec<String>,
    query: bool,
    converted: Vec<usize>,
    offsets: Vec<Option<usize>>,
}

/// The same operand SQL can refer to different column types in separate query scopes.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct MarkedSite {
    step: String,
    families: Vec<String>,
    operands: Vec<String>,
}

/// Collects provenance while a conversion runs; steps borrow it immutably.
#[derive(Debug, Default)]
pub struct ProvenanceLog {
    recorded: RefCell<Provenance>,
    active_rules: RefCell<Vec<String>>,
    frames: RefCell<Vec<Frame>>,
    muted: Cell<usize>,
    uses: RefCell<Vec<DivergenceUse>>,
    calls: RefCell<BTreeSet<(String, Vec<String>)>>,
    step_sites: RefCell<Vec<(String, Vec<String>)>>,
    marked_sites: RefCell<BTreeMap<MarkedSite, usize>>,
    step_calls: Cell<bool>,
    step_nonce: OnceCell<String>,
}

/// Keeps rules, building blocks, typing functions and equivalences unrecorded until dropped.
#[derive(Debug)]
#[must_use = "recording is muted only while its scope is held"]
pub struct MuteScope<'a> {
    log: &'a ProvenanceLog,
}

impl Drop for MuteScope<'_> {
    fn drop(&mut self) {
        self.log.muted.set(self.log.muted.get().saturating_sub(1));
    }
}

/// Keeps a rule active until dropped; building blocks and typing functions called meanwhile are its.
#[derive(Debug)]
#[must_use = "a rule is active only while its scope is held"]
pub struct RuleScope<'a> {
    log: &'a ProvenanceLog,
}

impl Drop for RuleScope<'_> {
    fn drop(&mut self) {
        self.log.active_rules.borrow_mut().pop();
    }
}

impl ProvenanceLog {
    /// Records a spelling pair a rule relies on.
    pub fn equivalence(&self, id: &str) {
        if self.is_muted() {
            return;
        }
        self.recorded
            .borrow_mut()
            .equivalences
            .insert(id.to_owned());
    }

    /// Records a rule and makes it the active rule until the returned scope is dropped.
    pub fn rule(&self, id: &str) -> RuleScope<'_> {
        if !self.is_muted() {
            self.recorded.borrow_mut().rules.insert(id.to_owned());
        }
        match self.frames.borrow_mut().last_mut() {
            Some(frame) if !frame.rules.iter().any(|rule| rule == id) => {
                frame.rules.push(id.to_owned())
            }
            Some(_) => {}
            None => self.record_shapes(
                &[id.to_owned()],
                Shape {
                    construct: QUERY_CONSTRUCT.to_owned(),
                    ..Shape::default()
                },
            ),
        }
        self.active_rules.borrow_mut().push(id.to_owned());
        RuleScope { log: self }
    }

    /// Records that the conversion relies on a known divergence at a construct.
    pub fn divergence(&self, id: &str, construct: &str) {
        self.recorded
            .borrow_mut()
            .divergences
            .entry(id.to_owned())
            .or_default()
            .insert(construct.to_owned());
        self.uses.borrow_mut().push(DivergenceUse {
            id: id.to_owned(),
            construct: construct.to_owned(),
            location: None,
        });
    }

    /// Records an estimate the source returns, with its bound.
    pub fn estimate(&self, estimate: Estimate) {
        self.recorded.borrow_mut().estimates.insert(estimate);
    }

    /// Attributes the divergence uses recorded in `uses`, a range of marks, to the result column at `column`.
    pub fn column_divergences(&self, uses: std::ops::Range<usize>, column: usize) {
        let recorded_uses = self.uses.borrow();
        let mut recorded = self.recorded.borrow_mut();
        let end = uses.end.min(recorded_uses.len());
        for used in recorded_uses.get(uses.start..end).unwrap_or_default() {
            recorded
                .column_divergences
                .entry(used.id.clone())
                .or_default()
                .insert(column);
        }
    }

    /// Runs `convert`, a query nested in an expression, keeping its divergences off result columns.
    pub fn without_column_divergences<T>(&self, convert: impl FnOnce() -> T) -> T {
        let kept = self.recorded.borrow().column_divergences.clone();
        let converted = convert();
        self.recorded.borrow_mut().column_divergences = kept;
        converted
    }

    /// How many divergence uses are recorded so far, to pass to `place_divergences` later.
    pub fn divergence_mark(&self) -> usize {
        self.uses.borrow().len()
    }

    /// Places the uses recorded since `mark` that no expression inside placed, at `location`.
    pub fn place_divergences(&self, mark: usize, location: Option<SourceLocation>) {
        for unplaced in self
            .uses
            .borrow_mut()
            .iter_mut()
            .skip(mark)
            .filter(|recorded| recorded.location.is_none())
        {
            unplaced.location = location;
        }
    }

    /// Every divergence use recorded, each once, in the order recorded.
    pub fn divergence_uses(&self) -> Vec<DivergenceUse> {
        let mut distinct: Vec<DivergenceUse> = Vec::new();
        for recorded in self.uses.borrow().iter() {
            if !distinct.contains(recorded) {
                distinct.push(recorded.clone());
            }
        }
        distinct
    }

    /// Registers a step site with its operands' type families and returns its index, which its markers carry; recorded even when muted, since every marker is stripped.
    pub fn step_site(&self, step: &str, operands: Vec<String>) -> usize {
        let mut sites = self.step_sites.borrow_mut();
        sites.push((step.to_owned(), operands));
        sites.len() - 1
    }

    /// Reuse a marker only when the step, operand SQL and type families all agree.
    pub fn marked_site(&self, step: &str, families: Vec<String>, operands: &[&str]) -> usize {
        let key = MarkedSite {
            step: step.to_owned(),
            families: families.clone(),
            operands: operands.iter().map(|sql| (*sql).to_owned()).collect(),
        };
        if let Some(site) = self.marked_sites.borrow().get(&key) {
            return *site;
        }
        let site = self.step_site(step, families);
        self.marked_sites.borrow_mut().insert(key, site);
        site
    }

    /// The step sites registered so far, by index: each step id and its operands' type families.
    pub fn step_sites(&self) -> Vec<(String, Vec<String>)> {
        self.step_sites.borrow().clone()
    }

    /// The text every step marker of this conversion carries after its opening delimiter: random per log, so text in a query cannot spell a marker.
    pub fn step_nonce(&self) -> String {
        self.step_nonce
            .get_or_init(|| {
                use std::hash::{BuildHasher, Hasher};
                let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
                hasher.write_u8(0);
                format!("{:016x}", hasher.finish())
            })
            .clone()
    }

    /// Lets the writer lower the step calls a reader's site table placed in its input; a writer never lowers one otherwise.
    pub fn allow_step_calls(&self) {
        self.step_calls.set(true);
    }

    /// Whether the writer may lower step calls.
    pub fn step_calls(&self) -> bool {
        self.step_calls.get()
    }

    /// Records a DuckDB building block, used by the active rule.
    pub fn building_block(&self, id: &str) {
        if self.is_muted() {
            return;
        }
        self.recorded
            .borrow_mut()
            .building_blocks
            .insert(id.to_owned());
        self.used(id);
    }

    /// Records a Snowflake typing function, used by the active rule.
    pub fn typing(&self, id: &str) {
        if self.is_muted() {
            return;
        }
        self.recorded.borrow_mut().typing.insert(id.to_owned());
        self.used(id);
    }

    fn used(&self, id: &str) {
        if let Some(rule) = self.active_rules.borrow().last() {
            self.recorded
                .borrow_mut()
                .rule_uses
                .entry(rule.clone())
                .or_default()
                .insert(id.to_owned());
        }
    }

    /// Starts converting `construct`, a query when `query`; rules opened until `leave` accept it.
    pub fn enter(&self, construct: &str, query: bool) {
        self.frames.borrow_mut().push(Frame {
            shape: Shape {
                construct: construct.to_owned(),
                ..Shape::default()
            },
            rules: Vec::new(),
            query,
            converted: Vec::new(),
            offsets: Vec::new(),
        });
    }

    /// Records a facet of the construct being converted, such as a window's frame kind.
    pub fn facet(&self, dimension: &str, value: &str) {
        if let Some(frame) = self.frames.borrow_mut().last_mut() {
            frame
                .shape
                .facets
                .insert(dimension.to_owned(), value.to_owned());
        }
    }

    /// Ends `enter`'s construct, giving a converted one's `argument` to its parent once per `node`.
    pub fn leave(&self, argument: Option<ShapeArgument>, (node, offset): (usize, Option<usize>)) {
        let Some(frame) = self.frames.borrow_mut().pop() else {
            return;
        };
        let Some(argument) = argument else {
            return;
        };
        let mut shape = frame.shape;
        let mut ordered: Vec<(Option<usize>, ShapeArgument)> =
            frame.offsets.into_iter().zip(shape.arguments).collect();
        if ordered.iter().all(|(offset, _)| offset.is_some()) {
            ordered.sort_by_key(|(offset, _)| *offset);
        }
        shape.arguments = match frame.query {
            true => Vec::new(),
            false => ordered.into_iter().map(|(_, argument)| argument).collect(),
        };
        self.record_shapes(&frame.rules, shape);
        if let Some(parent) = self.frames.borrow_mut().last_mut()
            && !parent.query
            && !parent.converted.contains(&node)
        {
            parent.converted.push(node);
            parent.offsets.push(offset);
            parent.shape.arguments.push(argument);
        }
    }

    fn record_shapes(&self, rules: &[String], shape: Shape) {
        if self.is_muted() {
            return;
        }
        let mut recorded = self.recorded.borrow_mut();
        for rule in rules {
            recorded
                .shapes
                .entry(rule.clone())
                .or_default()
                .insert(shape.clone());
        }
    }

    /// Mutes recording of everything but divergences, such as for a case's input fixture.
    pub fn muted(&self) -> MuteScope<'_> {
        self.muted.set(self.muted.get() + 1);
        MuteScope { log: self }
    }

    /// Whether the current SQL belongs to unrecorded scaffolding such as an input fixture.
    pub fn is_muted(&self) -> bool {
        self.muted.get() > 0
    }

    /// Everything recorded so far.
    pub fn snapshot(&self) -> Provenance {
        self.recorded.borrow().clone()
    }

    /// Everything recorded.
    pub fn finish(self) -> Provenance {
        self.recorded.into_inner()
    }

    /// Records a function call whose arguments are typed, by its upper-case name and its arguments' type families, whether or not the call then converts.
    pub fn call(&self, name: &str, families: Vec<String>) {
        if self.is_muted() {
            return;
        }
        self.calls
            .borrow_mut()
            .insert((name.to_ascii_uppercase(), families));
    }

    /// The typed calls `call` recorded, each once, sorted.
    pub fn typed_calls(&self) -> Vec<(String, Vec<String>)> {
        self.calls.borrow().iter().cloned().collect()
    }
}
