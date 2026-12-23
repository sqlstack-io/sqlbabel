//! The Snowflake profile: how Snowflake resolves names, and its lineage rules.

use std::rc::Rc;

use sqlbabel_syntax::{DataType, Dialect, Expression};

use crate::dialects::types::DialectProfile;
use crate::lineage::constants::{
    DATE_PART_FUNCTIONS, SNOWFLAKE_VALUES_COLUMN, WINDOW_ONLY_FUNCTIONS,
};
use crate::lineage::models::{DuplicateOutputs, Engine, JoinConditionReach, ShadowingOutputs};
use crate::lineage::models::{Lineage, LineageContext};
use crate::lineage::types::DialectRules;
use crate::lineage::types::ValueType;
use crate::snowflake::profile::_helpers::sets::snowflake_set_type;
use crate::snowflake::profile::_helpers::type_names::same_snowflake_type;
use crate::snowflake::profile::_helpers::typing::{
    snowflake_cast_spelling, snowflake_literal_type, snowflake_type, snowflake_unified,
};
use crate::snowflake::profile::constants::SNOWFLAKE_TIMESTAMP_TYPE;

/// Snowflake: unquoted identifiers resolve to upper case, and resolved names compare exactly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snowflake;

impl DialectProfile for Snowflake {
    fn name(&self) -> &'static str {
        "Snowflake"
    }

    fn dialect(&self) -> Dialect {
        Dialect::Snowflake
    }

    fn value_keywords(&self) -> &'static [&'static str] {
        &[]
    }

    fn resolved_identifier(&self, name: &str, quoted: bool) -> String {
        match quoted {
            true => name.to_owned(),
            false => {
                let mut upper: String = name.to_owned();
                upper.make_ascii_uppercase();
                upper
            }
        }
    }

    fn same_identifier(&self, left: &str, right: &str) -> bool {
        left == right
    }

    fn same_type(&self, left: &str, right: &str) -> bool {
        same_snowflake_type(left, right)
    }

    fn timestamp_type(&self) -> &'static str {
        SNOWFLAKE_TIMESTAMP_TYPE
    }
}

/// Snowflake with QUOTED_IDENTIFIERS_IGNORE_CASE: quoted identifiers resolve to upper case too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnowflakeQuotedIgnoringCase;

impl DialectProfile for SnowflakeQuotedIgnoringCase {
    fn name(&self) -> &'static str {
        "Snowflake"
    }

    fn dialect(&self) -> Dialect {
        Dialect::Snowflake
    }

    fn value_keywords(&self) -> &'static [&'static str] {
        &[]
    }

    fn resolved_identifier(&self, name: &str, _quoted: bool) -> String {
        let mut upper: String = name.to_owned();
        upper.make_ascii_uppercase();
        upper
    }

    fn same_identifier(&self, left: &str, right: &str) -> bool {
        left == right
    }

    fn same_type(&self, left: &str, right: &str) -> bool {
        same_snowflake_type(left, right)
    }

    fn timestamp_type(&self) -> &'static str {
        SNOWFLAKE_TIMESTAMP_TYPE
    }
}

/// Snowflake's lineage rules; window-only calls are the standard window functions.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SnowflakeRules;

impl DialectRules for SnowflakeRules {
    fn coercion_engine(&self) -> Engine {
        Engine::Snowflake
    }

    fn checks_names_only(&self) -> bool {
        false
    }

    fn outputs_read_anywhere(&self) -> bool {
        true
    }

    fn binds_longest_relation_prefix(&self) -> bool {
        true
    }

    fn dotted_name_reads_fields(&self) -> bool {
        false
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

    fn refuses_cte_alias_count(&self, aliases: usize, outputs: usize) -> bool {
        aliases != outputs
    }

    fn groups_match_caselessly(&self) -> bool {
        false
    }

    fn refuses_distinct_order_by_unselected(&self) -> bool {
        true
    }

    fn shadowing_outputs(&self) -> ShadowingOutputs {
        ShadowingOutputs {
            order_names: true,
            order_expressions: true,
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
        true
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
        true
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

    fn qualifies_calls_by_schema(&self) -> bool {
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
        true
    }

    fn checks_columns_patterns(&self) -> bool {
        false
    }

    fn system_columns(&self) -> &'static [&'static str] {
        &[]
    }

    fn literal_type(&self, expression: &Expression, generic: ValueType) -> ValueType {
        match expression {
            Expression::Literal(literal) => match snowflake_literal_type(literal) {
                Some(recorded) => (recorded, generic.1),
                None => generic,
            },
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
            snowflake_type(expression, parts).unwrap_or(data_type),
            nullability,
        )
    }

    fn unified_type(&self, operands: &[&Lineage]) -> Option<Rc<str>> {
        snowflake_unified(operands)
    }

    fn set_type(
        &self,
        merged: Option<Rc<str>>,
        branches: &[Lineage],
        _parts: &[Lineage],
    ) -> Option<Rc<str>> {
        match merged {
            None => snowflake_set_type(&branches.iter().collect::<Vec<&Lineage>>()),
            merged => merged,
        }
    }

    fn cast_spelling(&self, data_type: &DataType) -> Option<String> {
        snowflake_cast_spelling(data_type)
    }
}
