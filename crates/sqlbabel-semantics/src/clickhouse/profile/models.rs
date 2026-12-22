//! The ClickHouse profile: how ClickHouse resolves names, and its lineage rules.

use std::rc::Rc;

use sqlbabel_syntax::{DataType, Dialect, Expression};

use crate::clickhouse::profile::_helpers::type_names::clickhouse_type as canonical;
use crate::clickhouse::profile::_helpers::type_names::written_type;
use crate::clickhouse::profile::_helpers::typing::{
    clickhouse_common_type, clickhouse_literal_type, clickhouse_type,
};
use crate::clickhouse::profile::constants::CLICKHOUSE_TIMESTAMP_TYPE;
use crate::dialects::types::DialectProfile;
use crate::lineage::constants::{
    DATE_PART_FUNCTIONS, SNOWFLAKE_VALUES_COLUMN, WINDOW_ONLY_FUNCTIONS,
};
use crate::lineage::models::{DuplicateOutputs, Engine, JoinConditionReach, ShadowingOutputs};
use crate::lineage::models::{Lineage, LineageContext, Nullability};
use crate::lineage::types::DialectRules;
use crate::lineage::types::ValueType;

/// ClickHouse: names keep their case and compare exactly; types compare as ClickHouse names them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClickHouse;

impl DialectProfile for ClickHouse {
    fn name(&self) -> &'static str {
        "ClickHouse"
    }

    fn dialect(&self) -> Dialect {
        Dialect::ClickHouse
    }

    fn resolved_identifier(&self, name: &str, _quoted: bool) -> String {
        name.to_owned()
    }

    fn same_identifier(&self, left: &str, right: &str) -> bool {
        left == right
    }

    fn timestamp_type(&self) -> &'static str {
        CLICKHOUSE_TIMESTAMP_TYPE
    }

    fn same_type(&self, left: &str, right: &str) -> bool {
        match (canonical(left), canonical(right)) {
            (Some(left), Some(right)) => left == right,
            _ => left == right,
        }
    }
}

/// ClickHouse's lineage rules; window-only calls are the standard window functions.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ClickHouseRules;

impl DialectRules for ClickHouseRules {
    fn coercion_engine(&self) -> Engine {
        Engine::Snowflake
    }

    fn checks_names_only(&self) -> bool {
        true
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

    fn shadowing_outputs(&self) -> ShadowingOutputs {
        // ClickHouse checks names only, so the grouping check does not run.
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
        true
    }

    fn value_keywords(&self) -> &'static [&'static str] {
        &[]
    }

    fn single_join_prefers_left(&self) -> bool {
        true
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
        true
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
        (clickhouse_literal_type(expression).map(Rc::from), generic.1)
    }

    fn computed_type(
        &self,
        expression: &Expression,
        parts: &[(&Expression, Lineage)],
        context: LineageContext<'_>,
        generic: ValueType,
    ) -> ValueType {
        let nullability: Nullability = match expression {
            Expression::Heredoc(_) => Nullability::NonNull,
            _ => generic.1,
        };
        (clickhouse_type(expression, parts, context), nullability)
    }

    /// ClickHouse's common type of merged branches, each as ClickHouse names its type.
    fn merged_type(&self, typed: &[&Lineage]) -> Option<Rc<str>> {
        let types: Vec<String> = typed
            .iter()
            .map(|part| part.data_type.as_deref().map(str::to_owned))
            .collect::<Option<_>>()?;
        clickhouse_common_type(&types).map(Rc::from)
    }

    fn cast_spelling(&self, data_type: &DataType) -> Option<String> {
        written_type(data_type).and_then(|written| canonical(&written))
    }
}
