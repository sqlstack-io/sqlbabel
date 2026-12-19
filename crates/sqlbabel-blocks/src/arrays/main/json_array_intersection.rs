//! `json_array_intersection`: ARRAY_INTERSECTION, elements of the first array the second also holds.

use sqlbabel_diagnostics::failures::constants::NOT_AN_ARRAY_ARGUMENT;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::arrays::_helpers::elements::{bound, element_key, elements, json_array, json_error};
use crate::arrays::constants::{JSON_ARRAY_INTERSECTION, NOT_AN_ARRAY_MESSAGE};
use crate::raises::main::raised::raised;
use crate::semi_structured::constants::JSON_FIDELITY;

fn intersection(left: &str, right: &str, values: &str) -> String {
    format!(
        "list_transform([struct_pack(a := {left}, b := {right}, e := {values})], lambda w: \
         list_filter(w['e'], lambda e, i: len(list_filter(w['a'][1:i], lambda x: x = w['a'][i])) \
         <= len(list_filter(w['b'], lambda x: x = w['a'][i]))))[1]"
    )
}

/// Direct scalar constructors can contain undefined slots, but JSON cannot return one.
fn scalar_intersection(left: &str, right: &str) -> String {
    let kept = intersection("pair[1]", "pair[2]", "pair[1]");
    let invalid = raised(&format!("{JSON_FIDELITY}: undefined intersection element"));
    bound(
        &format!("({left}, {right})"),
        "pair",
        &json_array(&format!(
            "list_transform({kept}, lambda v: CASE WHEN v = 'undefined' THEN {invalid} ELSE CAST(v AS JSON) END)"
        )),
    )
}

/// The first array's elements, each kept as often as both arrays hold it, in the first's order.
pub fn json_array_intersection(
    (left, right): (&str, &str),
    scalar_slots: bool,
    log: &ProvenanceLog,
) -> String {
    log.building_block(JSON_ARRAY_INTERSECTION);
    if scalar_slots {
        return scalar_intersection(left, right);
    }
    let keys = |side: &str| {
        format!(
            "list_transform({}, lambda e: {})",
            elements(&format!("q['{side}']")),
            element_key("e", log)
        )
    };
    let kept = json_array(&intersection(&keys("a"), &keys("b"), &elements("q['a']")));
    bound(
        &format!("struct_pack(a := CAST({left} AS JSON), b := CAST({right} AS JSON))"),
        "q",
        &format!(
            "(CASE WHEN q['a'] IS NULL OR q['b'] IS NULL THEN NULL \
             WHEN json_type(q['a']) <> 'ARRAY' OR json_type(q['b']) <> 'ARRAY' THEN {} \
             ELSE {kept} END)",
            json_error(NOT_AN_ARRAY_ARGUMENT, NOT_AN_ARRAY_MESSAGE)
        ),
    )
}
