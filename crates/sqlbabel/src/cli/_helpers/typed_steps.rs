//! Proving a typed step class by class: its classes for a writer, the proof of one class, and the classes sites fall in.

use std::collections::{BTreeMap, BTreeSet};

use sqlbabel_blocks::steps::constants::STEP_WIDTHS;
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::main::block_lowering::block_lowering;
use sqlbabel_blocks::steps::main::number_inputs::number_inputs;
use sqlbabel_blocks::steps::main::site_types::site_types;
use sqlbabel_blocks::steps::main::step_classes::step_classes;
use sqlbabel_blocks::steps::models::{Step, StepTypes, TypeClass};
use sqlbabel_convert::duckdb::analysis::main::step_lowering::step_lowering;
use sqlbabel_convert::duckdb::analysis::main::step_mutations::step_mutations;
use sqlbabel_evidence::steps::constants::SITES_FILE;
use sqlbabel_evidence::steps::main::class_layout::class_layout;
use sqlbabel_evidence::steps::models::{ClassLayout, ClassSite, GuardRow, StepClass, StepLowering};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::cli::_helpers::verify_command::{ProofPlan, written};
use crate::cli::models::{StepProveClassArguments, StepSitesArguments};

/// `writer`'s type classes of step `id` as `step-proofs` checks them, or `None` for a step of fixed types.
pub(crate) fn current_classes(writer: &str, id: &str) -> Result<Option<Vec<StepClass>>, String> {
    let step = registered(id)?;
    if step.types != StepTypes::Numbers {
        return Ok(None);
    }
    let classes = writer_classes(step, writer)?;
    let guards: BTreeMap<String, String> = step
        .guards
        .iter()
        .map(|guard| (guard.name.to_owned(), guard.raises.to_owned()))
        .collect();
    classes
        .into_iter()
        .map(|(class, layout)| {
            let members = class
                .members
                .iter()
                .map(|member| {
                    let types = operand_types(member);
                    let (lowering, settings) = step_lowering(writer, id, &types)
                        .ok_or_else(|| format!("{writer} has no lowering of member {member:?}"))?;
                    let duckdb = block_lowering(id, &types)
                        .ok_or_else(|| format!("DuckDB has no lowering of member {member:?}"))?;
                    let current = StepLowering {
                        writer: lowering,
                        settings,
                        duckdb,
                        guards: guards.clone(),
                    };
                    Ok((member.clone(), current))
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(StepClass {
                key_sha256: layout.key_sha256,
                members,
                sites: class.tuples.iter().map(|tuple| site_name(tuple)).collect(),
            })
        })
        .collect::<Result<Vec<_>, String>>()
        .map(Some)
}

/// Writes the proof directory of each member of the class of `arguments.types`, and says which class and how many members.
pub(crate) fn proved_class(arguments: &StepProveClassArguments) -> Result<String, String> {
    let step = registered(&arguments.step)?;
    let tuple: Vec<(u8, u8)> = arguments
        .types
        .split('-')
        .map(|part| {
            let (precision, scale) = part.split_once('_')?;
            Some((precision.parse().ok()?, scale.parse().ok()?))
        })
        .collect::<Option<_>>()
        .ok_or_else(|| {
            format!(
                "--types {} is not precision_scale joined by -",
                arguments.types
            )
        })?;
    let (class, layout) = writer_classes(step, &arguments.writer)?
        .into_iter()
        .find(|(class, _)| {
            class
                .tuples
                .iter()
                .any(|member| member[..member.len() - 1] == tuple[..])
        })
        .ok_or_else(|| {
            format!(
                "{} has no class of {} holding {}",
                arguments.writer, step.id, arguments.types
            )
        })?;
    let dir = arguments.out.join(&layout.dir);
    for (member, (name, receipt_member)) in class.members.iter().zip(&layout.members) {
        let types = operand_types(member);
        let (_, result_scale) = member[member.len() - 1];
        let inputs = number_inputs(step, &types, result_scale);
        let mut text = String::new();
        for row in &inputs.rows {
            text += &serde_json::to_string(row).map_err(|error| error.to_string())?;
            text.push('\n');
        }
        let mut guards = String::new();
        for (guard, row) in &inputs.guard_rows {
            let line = GuardRow {
                guard: guard.map(str::to_owned),
                row: row.clone(),
            };
            guards += &serde_json::to_string(&line).map_err(|error| error.to_string())?;
            guards.push('\n');
        }
        written(
            &ProofPlan {
                step,
                writer: &arguments.writer,
                mutations: step_mutations(&arguments.writer, step.id, &types),
                types,
                inputs: text,
                guards,
                class: Some(receipt_member.clone()),
            },
            &dir.join(name),
        )?;
    }
    Ok(format!(
        "class {} of {} for {}: {} members, each to run on the warehouse and seal",
        layout.dir,
        step.id,
        arguments.writer,
        class.members.len()
    ))
}

/// Writes each typed step's sites file in `arguments.out`, listing the sites that fall in a class with a proof directory, and lists the classes the other sites need.
pub(crate) fn written_sites(arguments: &StepSitesArguments) -> Result<String, String> {
    let text = std::fs::read_to_string(&arguments.sites)
        .map_err(|error| format!("{}: {error}", arguments.sites.display()))?;
    let mut wanted: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (id, types) = line
            .strip_suffix(')')
            .and_then(|rest| rest.split_once('('))
            .ok_or_else(|| format!("`{line}` is not step(types)"))?;
        wanted.entry(id).or_default().insert(types.to_owned());
    }
    let mut needed: Vec<String> = Vec::new();
    let mut listed = 0;
    for (id, sites) in wanted {
        let step = registered(id)?;
        let classes = writer_classes(step, &arguments.writer)?;
        let dir = arguments.out.join(id);
        let mut lines = String::new();
        for types in &sites {
            let families: Vec<String> = split_families(types);
            let operands: Vec<(u8, u8)> = site_types(&families)
                .into_iter()
                .filter_map(|ty| match ty {
                    SnowflakeType::Number { precision, scale } => Some((precision, scale)),
                    _ => None,
                })
                .collect();
            let holder = classes.iter().find(|(class, _)| {
                class
                    .tuples
                    .iter()
                    .any(|member| member[..member.len() - 1] == operands[..])
            });
            match holder {
                Some((_, layout)) if dir.join(&layout.dir).is_dir() => {
                    let site = ClassSite {
                        types: types.clone(),
                        class: layout.dir.clone(),
                    };
                    lines += &serde_json::to_string(&site).map_err(|error| error.to_string())?;
                    lines.push('\n');
                    listed += 1;
                }
                Some((_, layout)) => {
                    needed.push(format!("{id}({types}) needs class {}", layout.dir))
                }
                None => needed.push(format!("{id}({types}) is outside every class")),
            }
        }
        if !lines.is_empty() {
            std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
            std::fs::write(dir.join(SITES_FILE), lines)
                .map_err(|error| format!("{SITES_FILE}: {error}"))?;
        }
    }
    Ok(format!(
        "{listed} sites in proven classes; {}",
        match needed.is_empty() {
            true => "none need another".to_owned(),
            false => needed.join("; "),
        }
    ))
}

/// The registered step `id`.
fn registered(id: &str) -> Result<&'static Step, String> {
    all_steps()
        .iter()
        .find(|step| step.id == id)
        .ok_or_else(|| format!("no step {id} is registered"))
}

/// The classes of typed `step` for `writer`, each with where its proof lives.
fn writer_classes(step: &Step, writer: &str) -> Result<Vec<(TypeClass, ClassLayout)>, String> {
    let widths = STEP_WIDTHS
        .iter()
        .find(|(name, _)| *name == writer)
        .map(|(_, widths)| *widths)
        .ok_or_else(|| format!("{writer} has no storage widths"))?;
    let lowering =
        |types: &[SnowflakeType]| step_lowering(writer, step.id, types).map(|(sql, _)| sql);
    Ok(step_classes(step, &lowering, &widths)?
        .into_iter()
        .map(|class| {
            let layout = class_layout(&class.key, &class.members);
            (class, layout)
        })
        .collect())
}

/// A member's operand types, without its result.
fn operand_types(member: &[(u8, u8)]) -> Vec<SnowflakeType> {
    member[..member.len() - 1]
        .iter()
        .map(|&(precision, scale)| SnowflakeType::Number { precision, scale })
        .collect()
}

/// A tuple's operand types as a site names them: `number(8,2),number(10,0)`.
fn site_name(tuple: &[(u8, u8)]) -> String {
    tuple[..tuple.len() - 1]
        .iter()
        .map(|(precision, scale)| format!("number({precision},{scale})"))
        .collect::<Vec<_>>()
        .join(",")
}

/// The families of `types`, `number(8,2),number(10,0)`, each `number(p,s)`.
fn split_families(types: &str) -> Vec<String> {
    types
        .split("),")
        .map(|part| match part.ends_with(')') {
            true => part.to_owned(),
            false => format!("{part})"),
        })
        .collect()
}
