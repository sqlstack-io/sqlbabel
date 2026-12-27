//! Native H3 steps on validated cells.
use crate::h3::main::h3_cell_list::h3_cell_list;
use crate::h3::main::h3_compact_action::h3_compact_action;
use crate::h3::main::h3_grid_disk::h3_grid_disk;
use crate::h3::main::h3_ordered_cells::h3_ordered_cells;
use crate::h3::main::h3_uncompact_action::h3_uncompact_action;
use crate::raises::main::raised::raised;
use crate::spatial::constants::{H3_CELL_LIST, H3_COMPACT_CELLS, H3_GRID_DISK};
use crate::steps::constants::DECIMAL38_FAMILY;
use crate::steps::models::{Discharge, Guard, Operand, OperandType, Property, Step, StepTypes};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

const NEGATIVE: &str = "sqlbabel:100412#?: Negative H3 radius";
pub(crate) const TRAVERSAL: &str = "Unproven H3 grid traversal";

/// Integer cells in the native H3 disk.
pub(crate) const DISK: Step = Step {
    id: "snowflake.h3_grid_disk",
    meaning: "H3_GRID_DISK on a validated cell and radius 0 through 2, returning integer cells",
    operands: &[
        Operand {
            name: "cell",
            ty: OperandType::Scalar("bigint"),
        },
        Operand {
            name: "radius",
            ty: OperandType::Scalar(DECIMAL38_FAMILY),
        },
    ],
    block: H3_GRID_DISK,
    types: StepTypes::Fixed,
    lowering: |args, _, log| disk(args, false, log),
    result: |_| Ok(SnowflakeType::SemiStructured),
    guards: &[
        Guard {
            name: "negative radius",
            raises: NEGATIVE,
            discharge: Discharge::Never,
        },
        Guard {
            name: "radius above two",
            raises: TRAVERSAL,
            discharge: Discharge::Never,
        },
    ],
    properties: &[Property::NullPropagating],
};
/// Hexadecimal cells in the native H3 disk.
pub(crate) const DISK_STRINGS: Step = Step {
    id: "snowflake.h3_grid_disk_strings",
    meaning: "H3_GRID_DISK on a validated cell and radius 0 through 2, returning lowercase hexadecimal cells",
    block: H3_GRID_DISK,
    lowering: |args, _, log| disk(args, true, log),
    ..DISK
};
const INPUT: Operand = Operand {
    name: "text",
    ty: OperandType::Scalar("text"),
};
const INVALID: Guard = Guard {
    name: "invalid cell list",
    raises: "Expected a bounded list of valid H3 cells",
    discharge: Discharge::Never,
};
const ORDER: Guard = Guard {
    name: "ambiguous cell order",
    raises: "H3 cell order requires a size or membership reader",
    discharge: Discharge::Never,
};
const MIXED: Guard = Guard {
    name: "invalid target resolution",
    raises: "sqlbabel:100422#?: Invalid H3 uncompact resolution",
    discharge: Discharge::Never,
};
/// Compact for size or membership.
pub(crate) const COMPACT: Step = Step {
    id: "snowflake.h3_compact",
    meaning: "H3 cells: compact for size or membership, integer JSON list",
    block: H3_CELL_LIST,
    lowering: |args, _, log| list(args, false, false, log),
    operands: &[INPUT],
    guards: &[INVALID],
    ..DISK
};
/// Compact for display, raising on ambiguous order.
pub(crate) const COMPACT_ORDERED: Step = Step {
    id: "snowflake.h3_compact_ordered",
    meaning: "H3 cells: compact for display, raising on ambiguous order, integer JSON list",
    block: H3_CELL_LIST,
    lowering: |args, _, log| list(args, false, true, log),
    guards: &[INVALID, ORDER],
    ..COMPACT
};
/// Uncompact up to two levels.
pub(crate) const UNCOMPACT: Step = Step {
    id: "snowflake.h3_uncompact",
    meaning: "H3 cells: uncompact up to two levels, integer JSON list",
    block: H3_CELL_LIST,
    lowering: |args, _, log| list(args, false, false, log),
    operands: &[
        INPUT,
        Operand {
            name: "level",
            ty: OperandType::Scalar("integer"),
        },
    ],
    guards: &[INVALID, MIXED],
    ..COMPACT
};
/// Compact for size or membership.
pub(crate) const COMPACT_STRINGS: Step = Step {
    id: "snowflake.h3_compact_strings",
    meaning: "H3 cells: compact for size or membership, hexadecimal JSON list",
    block: H3_CELL_LIST,
    lowering: |args, _, log| list(args, true, false, log),
    ..COMPACT
};
/// Compact for display, raising on ambiguous order.
pub(crate) const COMPACT_ORDERED_STRINGS: Step = Step {
    id: "snowflake.h3_compact_ordered_strings",
    meaning: "H3 cells: compact for display, raising on ambiguous order, hexadecimal JSON list",
    block: H3_CELL_LIST,
    lowering: |args, _, log| list(args, true, true, log),
    ..COMPACT_ORDERED
};
/// Uncompact up to two levels.
pub(crate) const UNCOMPACT_STRINGS: Step = Step {
    id: "snowflake.h3_uncompact_strings",
    meaning: "H3 cells: uncompact up to two levels, hexadecimal JSON list",
    block: H3_CELL_LIST,
    lowering: |args, _, log| list(args, true, false, log),
    ..UNCOMPACT
};

fn list(
    args: &[String],
    strings: bool,
    ordered: bool,
    log: &ProvenanceLog,
) -> Result<String, String> {
    let guard = raised(INVALID.raises);
    let (text, action) = match args {
        [text, level] => (
            text,
            h3_uncompact_action(level, &raised(MIXED.raises), &guard),
        ),
        [text] if ordered => (
            text,
            h3_compact_action(
                &h3_ordered_cells(H3_COMPACT_CELLS, &raised(ORDER.raises)),
                &guard,
            ),
        ),
        [text] => (text, h3_compact_action(H3_COMPACT_CELLS, &guard)),
        _ => return Err("expected a list of cells and an optional resolution".to_owned()),
    };
    log.building_block(H3_CELL_LIST);
    Ok(h3_cell_list(text, strings, &action, &guard))
}

fn disk(args: &[String], strings: bool, log: &ProvenanceLog) -> Result<String, String> {
    let [cell, radius] = args else {
        return Err("a grid disk needs a cell and a radius".to_owned());
    };
    log.building_block(H3_GRID_DISK);
    Ok(h3_grid_disk(
        (cell, radius),
        strings,
        (&raised(NEGATIVE), &raised(TRAVERSAL)),
    ))
}
