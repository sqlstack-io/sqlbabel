//! Native H3 steps on validated cells.
use crate::h3::main::child_read::child_read;
use crate::h3::main::h3_cell_list::h3_cell_list;
use crate::h3::main::h3_compact_action::h3_compact_action;
use crate::h3::main::h3_grid_disk::h3_grid_disk;
use crate::h3::main::h3_ordered_cells::h3_ordered_cells;
use crate::h3::main::h3_ordered_json::h3_ordered_json;
use crate::h3::main::h3_polygon_cells::h3_polygon_cells;
use crate::h3::main::h3_uncompact_action::h3_uncompact_action;
use crate::raises::main::raised::raised;
use crate::spatial::constants::H3_ORDERED;
use crate::spatial::constants::{CELL_GUARD, CHILD_LEVELS_GUARD, H3_CHILDREN, RESOLUTION_GUARD};
use crate::spatial::constants::{H3_CELL_LIST, H3_COMPACT_CELLS, H3_GRID_DISK};
use crate::spatial::constants::{H3_POLYGON, POLYGON_GUARD};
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

/// Return the original list only if there is no ordering decision to make.
pub(crate) const ORDERED: Step = Step {
    id: "snowflake.h3_ordered",
    meaning: "An H3 set displayed as a JSON array, raising when more than one cell could be observed in arbitrary order",
    block: H3_ORDERED,
    operands: &[Operand {
        name: "cells",
        ty: OperandType::Scalar("variant"),
    }],
    guards: &[ORDER],
    lowering: |args, _, log| {
        let [cells] = args else {
            return Err("expected a JSON cell list".to_owned());
        };
        log.building_block(H3_ORDERED);
        Ok(h3_ordered_json(cells, &raised(ORDER.raises)))
    },
    ..DISK
};
const SHAPE: Guard = Guard {
    name: "unsupported polygon",
    raises: POLYGON_GUARD,
    discharge: Discharge::Never,
};
const RESOLUTION: Guard = Guard {
    name: "invalid resolution",
    raises: "sqlbabel:100410#?: Invalid H3 resolution",
    discharge: Discharge::Never,
};
const LIMIT: Guard = Guard {
    name: "cell count exceeded",
    raises: "sqlbabel:100418#?: H3 cell limit exceeded",
    discharge: Discharge::Never,
};
/// H3_POLYGON_TO_CELLS for small WKT polygons.
pub(crate) const H3_POLYGON_TO_CELLS: Step = Step {
    id: "snowflake.h3_polygon_to_cells",
    meaning: "H3_POLYGON_TO_CELLS for a bounded triangle or rectangle, optionally accepting a crossing as NULL",
    block: H3_POLYGON,
    lowering: |args, _, log| polygon(args, (false, false, false), log),
    operands: &[
        INPUT,
        Operand {
            name: "level",
            ty: OperandType::Scalar("integer"),
        },
        Operand {
            name: "allow",
            ty: OperandType::Scalar("boolean"),
        },
    ],
    guards: &[SHAPE, RESOLUTION, LIMIT],
    properties: &[],
    ..DISK
};
/// H3_TRY_POLYGON_TO_CELLS for small WKT polygons.
pub(crate) const H3_TRY_POLYGON_TO_CELLS: Step = Step {
    id: "snowflake.h3_try_polygon_to_cells",
    meaning: "H3_TRY_POLYGON_TO_CELLS for a bounded triangle or rectangle, optionally accepting a crossing as NULL",
    block: H3_POLYGON,
    lowering: |args, _, log| polygon(args, (false, false, true), log),
    guards: &[SHAPE],
    ..H3_POLYGON_TO_CELLS
};
/// H3_COVERAGE for small WKT polygons.
pub(crate) const H3_COVERAGE: Step = Step {
    id: "snowflake.h3_coverage",
    meaning: "H3_COVERAGE for a bounded triangle or rectangle, optionally accepting a crossing as NULL",
    block: H3_POLYGON,
    lowering: |args, _, log| polygon(args, (false, true, false), log),
    ..H3_POLYGON_TO_CELLS
};
/// H3_TRY_COVERAGE for small WKT polygons.
pub(crate) const H3_TRY_COVERAGE: Step = Step {
    id: "snowflake.h3_try_coverage",
    meaning: "H3_TRY_COVERAGE for a bounded triangle or rectangle, optionally accepting a crossing as NULL",
    block: H3_POLYGON,
    lowering: |args, _, log| polygon(args, (false, true, true), log),
    ..H3_TRY_POLYGON_TO_CELLS
};
/// H3_POLYGON_TO_CELLS_STRINGS for small WKT polygons.
pub(crate) const H3_POLYGON_TO_CELLS_STRINGS: Step = Step {
    id: "snowflake.h3_polygon_to_cells_strings",
    meaning: "H3_POLYGON_TO_CELLS_STRINGS for a bounded triangle or rectangle, optionally accepting a crossing as NULL",
    block: H3_POLYGON,
    lowering: |args, _, log| polygon(args, (true, false, false), log),
    ..H3_POLYGON_TO_CELLS
};
/// H3_TRY_POLYGON_TO_CELLS_STRINGS for small WKT polygons.
pub(crate) const H3_TRY_POLYGON_TO_CELLS_STRINGS: Step = Step {
    id: "snowflake.h3_try_polygon_to_cells_strings",
    meaning: "H3_TRY_POLYGON_TO_CELLS_STRINGS for a bounded triangle or rectangle, optionally accepting a crossing as NULL",
    block: H3_POLYGON,
    lowering: |args, _, log| polygon(args, (true, false, true), log),
    ..H3_TRY_POLYGON_TO_CELLS
};
/// H3_COVERAGE_STRINGS for small WKT polygons.
pub(crate) const H3_COVERAGE_STRINGS: Step = Step {
    id: "snowflake.h3_coverage_strings",
    meaning: "H3_COVERAGE_STRINGS for a bounded triangle or rectangle, optionally accepting a crossing as NULL",
    block: H3_POLYGON,
    lowering: |args, _, log| polygon(args, (true, true, false), log),
    ..H3_POLYGON_TO_CELLS
};
/// H3_TRY_COVERAGE_STRINGS for small WKT polygons.
pub(crate) const H3_TRY_COVERAGE_STRINGS: Step = Step {
    id: "snowflake.h3_try_coverage_strings",
    meaning: "H3_TRY_COVERAGE_STRINGS for a bounded triangle or rectangle, optionally accepting a crossing as NULL",
    block: H3_POLYGON,
    lowering: |args, _, log| polygon(args, (true, true, true), log),
    ..H3_TRY_POLYGON_TO_CELLS
};
const CELL: Operand = Operand {
    name: "cell",
    ty: OperandType::Scalar("bigint"),
};
const LEVEL: Operand = Operand {
    name: "level",
    ty: OperandType::Scalar("integer"),
};
/// The number of descendants from the parent resolution through two finer levels.
pub(crate) const CHILD_COUNT: Step = Step {
    id: "snowflake.h3_child_count",
    meaning: "Count children of a valid H3 cell up to two levels finer, including pentagons",
    operands: &[CELL, LEVEL],
    block: H3_CHILDREN,
    guards: &[
        Guard {
            name: "invalid cell",
            raises: CELL_GUARD,
            discharge: Discharge::Never,
        },
        Guard {
            name: "invalid resolution",
            raises: RESOLUTION_GUARD,
            discharge: Discharge::Never,
        },
        Guard {
            name: "too many levels",
            raises: CHILD_LEVELS_GUARD,
            discharge: Discharge::Never,
        },
    ],
    lowering: |args, _, log| children(args, log),
    result: |_| {
        Ok(SnowflakeType::Number {
            precision: 9,
            scale: 0,
        })
    },
    properties: &[],
    ..DISK
};
/// Whether the literal needle is one of the parent's children at a resolution.
pub(crate) const CHILD_CONTAINS: Step = Step {
    id: "snowflake.h3_child_contains",
    meaning: "Membership in the children of a valid H3 cell up to two levels finer",
    operands: &[
        CELL,
        LEVEL,
        Operand {
            name: "member",
            ty: OperandType::Scalar("bigint"),
        },
    ],
    block: H3_CHILDREN,
    result: |_| Ok(SnowflakeType::Boolean),
    ..CHILD_COUNT
};
fn children(args: &[String], log: &ProvenanceLog) -> Result<String, String> {
    let [cell, level, ..] = args else {
        return Err("expected a parent cell and target resolution".to_owned());
    };
    log.building_block(H3_CHILDREN);
    Ok(child_read(
        cell,
        Some(level),
        args.get(2).map(String::as_str),
    ))
}
fn polygon(
    args: &[String],
    (strings, coverage, attempt): (bool, bool, bool),
    log: &ProvenanceLog,
) -> Result<String, String> {
    let [wkt, level, allow] = args else {
        return Err("expected a WKT polygon, resolution and crossing policy".to_owned());
    };
    let failure = |guard: Guard| {
        if attempt {
            "NULL".to_owned()
        } else {
            raised(guard.raises)
        }
    };
    log.building_block(H3_POLYGON);
    Ok(h3_polygon_cells(
        (wkt, level),
        (strings, coverage, allow),
        (&raised(SHAPE.raises), &failure(RESOLUTION), &failure(LIMIT)),
    ))
}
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
