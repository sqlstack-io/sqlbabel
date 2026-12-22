//! The SQL Server profile: how SQL Server resolves names, and its lineage rules.

use std::rc::Rc;

use sqlbabel_syntax::{DataType, Dialect, Expression};

use crate::dialects::types::DialectProfile;
use crate::lineage::constants::{
    DATE_PART_FUNCTIONS, SNOWFLAKE_VALUES_COLUMN, WINDOW_ONLY_FUNCTIONS,
};
use crate::lineage::main::rendered_type::rendered_type;
use crate::lineage::models::{DuplicateOutputs, Engine, JoinConditionReach, ShadowingOutputs};
use crate::lineage::models::{Lineage, LineageContext};
use crate::lineage::types::DialectRules;
use crate::lineage::types::ValueType;
use crate::sqlserver::profile::_helpers::typing::{
    sqlserver_cast_spelling, sqlserver_literal_type, sqlserver_type,
};
use crate::sqlserver::profile::constants::SQLSERVER_TIMESTAMP_TYPE;

/// SQL Server under its default collation: names resolve and compare without regard to case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SqlServer;

impl DialectProfile for SqlServer {
    fn name(&self) -> &'static str {
        "SQL Server"
    }

    fn dialect(&self) -> Dialect {
        Dialect::SqlServer
    }

    fn resolved_identifier(&self, name: &str, _quoted: bool) -> String {
        name.to_lowercase()
    }

    fn same_identifier(&self, left: &str, right: &str) -> bool {
        left.to_lowercase() == right.to_lowercase()
    }

    fn timestamp_type(&self) -> &'static str {
        SQLSERVER_TIMESTAMP_TYPE
    }
}

/// SQL Server's lineage rules; window-only calls are the standard window functions.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SqlServerRules;

impl DialectRules for SqlServerRules {
    fn coercion_engine(&self) -> Engine {
        Engine::Snowflake
    }

    fn checks_names_only(&self) -> bool {
        false
    }

    fn outputs_read_anywhere(&self) -> bool {
        false
    }

    fn group_keys_read_outputs(&self) -> bool {
        false
    }

    fn window_keys_read_outputs(&self) -> bool {
        false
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
        false
    }

    fn checks_set_widths_only(&self) -> bool {
        true
    }

    fn refuses_cte_alias_count(&self, _aliases: usize, _outputs: usize) -> bool {
        false
    }

    fn groups_match_caselessly(&self) -> bool {
        true
    }

    fn refuses_distinct_order_by_unselected(&self) -> bool {
        false
    }

    fn shadowing_outputs(&self) -> ShadowingOutputs {
        // SQL Server's reading is not confirmed on the engine, so no clause reads a shadowing output.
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
        true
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

    fn value_keywords(&self) -> &'static [&'static str] {
        &[]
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
        &[]
    }

    fn literal_type(&self, expression: &Expression, generic: ValueType) -> ValueType {
        match expression {
            Expression::Literal(literal) => (
                sqlserver_literal_type(literal).map(Rc::from).or(generic.0),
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
            sqlserver_type(expression, parts).unwrap_or(data_type),
            nullability,
        )
    }

    fn cast_spelling(&self, data_type: &DataType) -> Option<String> {
        sqlserver_cast_spelling(data_type).unwrap_or_else(|| rendered_type(data_type))
    }
}
