//! Export both conversion modes, including refusals, without executing emitted SQL.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlbabel::analysis::models::PipelineConverter;
use sqlbabel_blocks::steps::main::rewritten::rewritten;
use sqlbabel_convert::duckdb::analysis::main::step_lowering::step_lowering;
use sqlbabel_convert::snowflake::analysis::models::ConversionChoices;
use sqlbabel_convert::snowflake::session::main::configured_options::configured_options;
use sqlbabel_diagnostics::failures::constants::{RAISE_ID_DIGITS, RAISE_ID_MARKER};
use sqlbabel_evidence::cases::main::load_cases::load_cases;
use sqlbabel_evidence::cases::models::{CaseRole, LoadedCase};
use sqlbabel_evidence::results::main::load_result::load_result;
use sqlbabel_evidence::verify::models::{Conversion, EffectConversion};
use sqlbabel_evidence::verify::types::CaseConverter;
use sqlbabel_policy::policy::main::load_policy::load_policy;

/// The writers a step can lower for, as step proofs name them.
const STEP_WRITERS: [&str; 3] = ["bigquery", "clickhouse", "databricks"];

fn conversion(reader: &PipelineConverter, case: &LoadedCase) -> Value {
    if case.effect.is_some() {
        return match reader.convert_effect(case) {
            EffectConversion::Converted {
                setup,
                statements,
                probes,
                provenance,
            } => {
                json!({"setup": setup, "statements": statements, "probes": probes, "provenance": provenance})
            }
            EffectConversion::Refused {
                reasons,
                constructs,
            } => json!({"refusal": reasons, "constructs": constructs}),
        };
    }
    match reader.convert(case) {
        Conversion::Converted {
            sql,
            setup,
            raises,
            provenance,
            python,
        } => {
            let mut converted = json!({
                "setup": setup, "sql": sql, "raises": raises, "provenance": provenance,
                "python": python.map(|replay| replay.functions),
            });
            if let Some((steps, step_sql)) = step_programs(reader, case, &sql) {
                converted["steps"] = json!(steps);
                converted["step_sql"] = json!(step_sql);
            }
            converted
        }
        Conversion::Refused {
            reasons,
            constructs,
        } => json!({"refusal": reasons, "constructs": constructs}),
    }
}

/// The steps a Snowflake case's conversion `sql` holds, and for each writer lowering one, `sql` with those sites written as step calls; nothing when its sites belong to other SQL.
fn step_programs(
    reader: &PipelineConverter,
    case: &LoadedCase,
    sql: &str,
) -> Option<(BTreeSet<String>, BTreeMap<&'static str, String>)> {
    let (converted, sites) = reader.step_sites(case)?;
    if !raise_ids_only(&converted, sql) {
        return None;
    }
    let steps: BTreeSet<String> = sites.iter().map(|site| site.step.clone()).collect();
    let mut programs: BTreeMap<&'static str, String> = BTreeMap::new();
    for writer in STEP_WRITERS {
        let lowered = rewritten(sql, &sites, |id| step_lowering(writer, id).is_some());
        if lowered != sql {
            programs.insert(writer, lowered);
        }
    }
    Some((steps, programs))
}

/// Whether `sites_sql` is `sql` but for the raise IDs: the site analysis gives its raises other IDs, which have a fixed width, so its spans still fit `sql`.
fn raise_ids_only(sites_sql: &str, sql: &str) -> bool {
    let (ours, theirs) = (sites_sql.as_bytes(), sql.as_bytes());
    if ours.len() != theirs.len() {
        return false;
    }
    let mut at = 0;
    while at < ours.len() {
        if ours[at] == theirs[at] {
            at += 1;
            continue;
        }
        let start = ours[..at]
            .iter()
            .rposition(|&byte| byte == RAISE_ID_MARKER as u8)
            .filter(|&marker| at - marker <= RAISE_ID_DIGITS);
        let Some(marker) = start else {
            return false;
        };
        let id = marker + 1..marker + 1 + RAISE_ID_DIGITS;
        let hex = |text: &[u8]| {
            text.get(id.clone())
                .is_some_and(|d| d.iter().all(u8::is_ascii_hexdigit))
        };
        if theirs[marker] != RAISE_ID_MARKER as u8 || !hex(ours) || !hex(theirs) {
            return false;
        }
        at = id.end;
    }
    true
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [links, revision, interpreter, rest @ ..] = args.as_slice() else {
        return Err(
            "expected route links, reader revision, Python interpreter and optional source".into(),
        );
    };
    let (source, policy) = match rest {
        [] => ("snowflake", "policy.toml"),
        [name] if name == "bigquery" => ("bigquery", "policy-bigquery.toml"),
        _ => return Err("expected no extra argument for Snowflake or bigquery".into()),
    };
    let evidence: toml::Value = toml::from_str(&fs::read_to_string("evidence.toml")?)?;
    let pin = &evidence["pins"][source];
    let snapshot =
        Path::new(".evidence/pinned").join(pin["commit"].as_str().ok_or("missing reader pin")?);
    if fs::read_to_string(snapshot.with_extension("verified"))?.trim()
        != pin["content_sha256"]
            .as_str()
            .ok_or("missing content hash")?
    {
        return Err("unverified reader pin".into());
    }
    let root = snapshot.join("convert").join(source);
    let policy = Path::new("crates/sqlbabel-policy").join(policy);
    let digest = format!("{:x}", Sha256::digest(fs::read(&policy)?));
    let bytes = fs::read(links)?;
    let scope = format!("{:x}", Sha256::digest(&bytes));
    let index: Value = serde_json::from_slice(&bytes)?;
    if index["policy_sha256"] != digest {
        return Err("route policy mismatch".into());
    }
    let mut cases = load_cases(&root.join("cases"), &load_policy(&policy)?)?;
    cases.retain(|case| !matches!(case.role, CaseRole::EquivalenceCanonical { .. }));
    let mut statements = BTreeMap::new();
    for item in index["statements"].as_array().ok_or("missing statements")? {
        if statements
            .insert(item["reference"].as_str().ok_or("missing reference")?, item)
            .is_some()
        {
            return Err("duplicate statement".into());
        }
    }
    let forms = index["forms"].as_object().ok_or("missing forms")?;
    if statements.len() != cases.len() || forms.len() != cases.len() {
        return Err("route links do not cover the pinned case set".into());
    }
    for case in &cases {
        let key = case.reference.as_str();
        if statements
            .get(key)
            .is_none_or(|item| item["hash"] != case.hash)
            || !forms.get(key).is_some_and(Value::is_array)
        {
            return Err(format!("missing or stale case: {key}").into());
        }
    }
    let mut required = BTreeMap::new();
    for obligation in index["obligations"]
        .as_array()
        .ok_or("missing obligations")?
    {
        if obligation["required"] == true {
            for citation in obligation["cases"].as_array().ok_or("missing citations")? {
                let key = citation
                    .as_str()
                    .and_then(|s| s.strip_prefix("cases/"))
                    .ok_or("invalid citation")?;
                if !statements.contains_key(key) {
                    return Err(format!("unknown citation: {key}").into());
                }
                required
                    .entry(key)
                    .or_insert_with(Vec::new)
                    .push(&obligation["id"]);
            }
        }
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    for mode in ["default", "allowed"] {
        let mut choices = ConversionChoices::default();
        if mode == "allowed" {
            choices.allow.insert("all".into(), true);
        }
        let reader = PipelineConverter {
            options: configured_options(&choices),
            python: Some(interpreter.into()),
            ..Default::default()
        };
        for case in &cases {
            let key = case.reference.as_str();
            let observation = load_result(&root.join("results"), &case.hash)?
                .ok_or_else(|| format!("missing result: {key}"))?
                .metadata;
            let inputs: Vec<_> = case.inputs.iter().map(|i| json!({"name": i.column.name, "type": i.column.data_type, "cells": i.cells})).collect();
            let overrides: Vec<_> = case
                .overrides
                .iter()
                .map(|item| json!({"name": item.name, "definition": item.definition}))
                .collect();
            let source_setup: Vec<_> = case.setup_sql.iter().chain(&case.setup).collect();
            let row = json!({
                "version": 1, "source": source, "pin": pin, "revision": revision, "policy_sha256": digest,
                "links_sha256": scope, "mode": mode, "ref": key, "hash": case.hash, "forms": forms[key],
                "required": required.get(key).map_or(&[][..], Vec::as_slice), "baseline_statement": statements[key],
                "family": case.family, "values": case.values, "expected_divergence": case.expected_divergence,
                "fixture_schema": case.fixture_schema, "overrides": overrides, "role": format!("{:?}", case.role),
                "inputs": inputs, "bindings": case.bindings, "order": format!("{:?}", case.order), "clock": case.clock,
                "profile": case.session_profile, "parameters": case.session_parameters, "pinned": case.pinned_parameters,
                "effect": case.effect, "source_sql": case.source_sql, "source_setup": source_setup,
                "expected": observation, "conversion": conversion(&reader, case),
            });
            writeln!(out, "{row}")?;
        }
    }
    out.flush()?;
    Ok(())
}
