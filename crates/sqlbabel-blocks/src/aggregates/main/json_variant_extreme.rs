//! `json_variant_extreme`: MIN or MAX of JSON-held VARIANTs in ARRAY_SORT's order of kinds.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::aggregates::constants::{EXTREME_KEY_TIES, JSON_VARIANT_EXTREME};
use crate::arrays::main::json_order_key::json_order_key;
use crate::raises::main::raised::raised;

/// The extreme value, raising for ties written differently.
pub fn json_variant_extreme(value: &str, largest: bool, log: &ProvenanceLog) -> String {
    log.building_block(JSON_VARIANT_EXTREME);
    let extreme = match largest {
        true => "list_max",
        false => "list_min",
    };
    let several = |kind: &str| {
        format!(
            "len(list_distinct(list_transform(list_filter(vs, lambda c: json_type(c) = '{kind}'), \
             lambda c: CAST(c AS VARCHAR)))) > 1"
        )
    };
    let compare =
        "CASE json_type(x) WHEN 'OBJECT' THEN many['o'] WHEN 'ARRAY' THEN many['a'] ELSE false END";
    let tied = raised(&format!(
        "{EXTREME_KEY_TIES}: VARIANT values tied for MIN or MAX are written differently"
    ));
    format!(
        "list_transform([list(CAST({value} AS JSON)) FILTER (WHERE {value} IS NOT NULL)], \
         lambda vs: CASE WHEN coalesce(len(vs), 0) = 0 THEN NULL ELSE \
         list_transform([struct_pack(o := {}, a := {})], lambda many: \
         list_transform([list_transform(vs, lambda x: {{'k': {}, 'v': x}})], lambda kr: \
         list_transform([{extreme}(list_transform(kr, lambda z: z['k']))], lambda winner: \
         list_transform([list_filter(kr, lambda y: y['k'] = winner)], \
         lambda top: CASE WHEN len(list_distinct(list_transform(top, \
         lambda t: CAST(t['v'] AS VARCHAR)))) = 1 THEN top[1]['v'] \
         ELSE CAST({tied} AS JSON) END)[1])[1])[1])[1] END)[1]",
        several("OBJECT"),
        several("ARRAY"),
        json_order_key("x", compare, log),
    )
}
