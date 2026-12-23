//! The PostgreSQL profile: how PostgreSQL resolves names, and its lineage rules.

use std::rc::Rc;

use sqlbabel_syntax::{DataType, Dialect, Expression};

use crate::dialects::types::DialectProfile;
use crate::lineage::constants::{
    DATE_PART_FUNCTIONS, SNOWFLAKE_VALUES_COLUMN, WINDOW_ONLY_FUNCTIONS,
};
use crate::lineage::models::{DuplicateOutputs, Engine, JoinConditionReach, ShadowingOutputs};
use crate::lineage::models::{Lineage, LineageContext, NameFinding};
use crate::lineage::types::DialectRules;
use crate::lineage::types::ValueType;
use crate::postgres::profile::_helpers::names::postgres_output_name;
use crate::postgres::profile::_helpers::rules::{
    out_of_range_group_keys, statement_rules, without_missing_from_qualifiers,
};
use crate::postgres::profile::_helpers::typing::{
    called, postgres_cast_spelling, postgres_literal_type, postgres_merge_converts,
    postgres_set_type, postgres_type, window_function,
};
use crate::postgres::profile::constants::POSTGRES_SYSTEM_COLUMNS;

/// PostgreSQL: unquoted identifiers resolve to lower case, and resolved names compare exactly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Postgres;

impl DialectProfile for Postgres {
    fn name(&self) -> &'static str {
        "PostgreSQL"
    }

    fn dialect(&self) -> Dialect {
        Dialect::PostgreSQL
    }

    fn value_keywords(&self) -> &'static [&'static str] {
        &[]
    }

    fn resolved_identifier(&self, name: &str, quoted: bool) -> String {
        match quoted {
            true => name.to_owned(),
            false => name.to_ascii_lowercase(),
        }
    }

    fn same_identifier(&self, left: &str, right: &str) -> bool {
        left == right
    }
}

/// PostgreSQL's lineage rules.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct PostgresRules;

impl DialectRules for PostgresRules {
    fn coercion_engine(&self) -> Engine {
        Engine::Postgres
    }

    fn checks_names_only(&self) -> bool {
        false
    }

    fn outputs_read_anywhere(&self) -> bool {
        false
    }

    fn group_keys_read_outputs(&self) -> bool {
        true
    }

    fn window_keys_read_outputs(&self) -> bool {
        false
    }

    fn select_list_reads_outputs(&self) -> bool {
        true
    }

    fn merged_keys_hide_other_items(&self) -> bool {
        false
    }

    fn join_conditions_read(&self) -> JoinConditionReach {
        JoinConditionReach::OwnGroup
    }

    fn checks_call_signatures(&self) -> bool {
        true
    }

    fn checks_set_widths_only(&self) -> bool {
        false
    }

    fn refuses_cte_alias_count(&self, aliases: usize, outputs: usize) -> bool {
        aliases > outputs
    }

    fn groups_match_caselessly(&self) -> bool {
        false
    }

    fn refuses_distinct_order_by_unselected(&self) -> bool {
        false
    }

    fn shadowing_outputs(&self) -> ShadowingOutputs {
        ShadowingOutputs {
            order_names: true,
            order_expressions: false,
            having: false,
            duplicates: DuplicateOutputs::AmbiguousUnlessEqual,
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
        true
    }

    fn qualifiers_reach_every_name(&self) -> bool {
        false
    }

    fn qualifiers_name_items_by_name(&self) -> bool {
        true
    }

    fn window_only_functions(&self) -> &'static [&'static str] {
        &WINDOW_ONLY_FUNCTIONS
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
        &POSTGRES_SYSTEM_COLUMNS
    }

    fn literal_type(&self, expression: &Expression, generic: ValueType) -> ValueType {
        match expression {
            Expression::Literal(literal) => (
                postgres_literal_type(literal).map(Rc::from).or(generic.0),
                generic.1,
            ),
            _ => generic,
        }
    }

    fn computed_type(
        &self,
        expression: &Expression,
        parts: &[(&Expression, Lineage)],
        _context: LineageContext<'_>,
        generic: ValueType,
    ) -> ValueType {
        let (data_type, nullability): ValueType = generic;
        (
            postgres_type(expression, parts).unwrap_or(data_type),
            nullability,
        )
    }

    fn merge_converts(&self, from: &str, to: &str, _profile: &dyn DialectProfile) -> bool {
        postgres_merge_converts(from, to)
    }

    fn set_type(
        &self,
        merged: Option<Rc<str>>,
        _branches: &[Lineage],
        parts: &[Lineage],
    ) -> Option<Rc<str>> {
        postgres_set_type(parts).unwrap_or(merged)
    }

    fn cast_spelling(&self, data_type: &DataType) -> Option<String> {
        postgres_cast_spelling(data_type)
    }

    fn unaliased_name(&self, projection: &Expression) -> Option<String> {
        Some(postgres_output_name(projection))
    }

    /// Whether `expression` calls a function PostgreSQL's catalogue runs only with OVER.
    fn window_only(&self, expression: &Expression) -> bool {
        called(expression).is_some_and(|(name, _)| window_function(&name))
    }

    fn reported_findings(
        &self,
        statement: &Expression,
        found: Vec<NameFinding>,
    ) -> Vec<NameFinding> {
        without_missing_from_qualifiers(statement, found)
    }

    fn statement_refusals(
        &self,
        statement: &Expression,
        context: LineageContext<'_>,
    ) -> Vec<NameFinding> {
        statement_rules(statement, context)
    }

    /// A SELECT whose GROUP BY names a position outside its select list, which E281 refuses.
    fn reports_group_position(&self, node: &Expression) -> bool {
        matches!(node, Expression::Select(select) if !out_of_range_group_keys(select, node).is_empty())
    }
}
