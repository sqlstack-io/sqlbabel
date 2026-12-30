"""Reading requirements and saved answers."""

from __future__ import annotations

import json
import tomllib
from pathlib import Path
from typing import Any

from scripts.form_progress.constants import (
    BY_VALUE,
    DIVIDE,
    EXACT_STEPS,
    REQUIREMENTS_DIRECTORY,
    ROUNDING,
    SAME_VALUE,
    SETTINGS,
    UPPER_CASE_NAMES,
    WAREHOUSES,
)
from scripts.form_progress.exceptions import ConflictingAnswersError
from scripts.form_progress.models import AnswerFile, NotCovered, Requirement, SavedAnswers, Step
from scripts.form_progress.types import Operand
from scripts.form_requirements.models import DecimalType


def read_requirements(*, root: Path) -> dict[str, tuple[Requirement, ...]]:
    """The requirements of every form that has a file, by the file's name."""
    return {
        path.stem: parse_requirements(path.read_text(encoding="utf-8"))
        for path in sorted((root / REQUIREMENTS_DIRECTORY).glob("*.toml"))
    }


def read_not_covered(*, root: Path, name: str) -> NotCovered:
    """What a form's requirements say they leave out, and why."""
    text: str = (root / REQUIREMENTS_DIRECTORY / f"{name}.toml").read_text(encoding="utf-8")
    left_out: dict[str, dict[str, str]] = tomllib.loads(text).get("not_covered", {})
    return NotCovered(features=left_out.get("features", {}), columns=left_out.get("columns", {}))


def read_answers(*, directory: Path) -> dict[str, AnswerFile]:
    """Every warehouse's answers in one form's directory. A missing file holds none."""
    return {warehouse: _answers(path=directory / f"{warehouse}.json") for warehouse in WAREHOUSES}


def parse_requirements(text: str) -> tuple[Requirement, ...]:
    """The requirements one file holds, once for each set of types."""
    document: dict[str, Any] = tomllib.loads(text)
    found: list[Requirement] = []
    for entry in document["requirement"]:
        for types in entry["types"]:
            upper: bool = entry["warehouse"] in UPPER_CASE_NAMES
            found.append(
                Requirement(
                    form=document["form"],
                    warehouse=entry["warehouse"],
                    features=tuple(entry["features"]),
                    sql=entry["sql"],
                    asks=_asks(entry=entry, types=types, upper=upper),
                    columns={
                        _stored(name=name, upper=upper): DecimalType(*types[name])
                        for name in ("a", "b")
                        if name in types
                    },
                    constant_type=_decimal(entry.get("constant_type")),
                    answer_type=_decimal(types.get("answer_type", types.get("result"))),
                )
            )
    return tuple(found)


def _asks(*, entry: dict[str, Any], types: dict[str, Any], upper: bool) -> Operand:
    """What the whole expression must be read as."""
    operation: str = entry.get("operation", DIVIDE)
    operands: tuple[Operand, ...] = tuple(
        _operand(value=value, outer=operation, entry=entry, types=types, upper=upper)
        for value in entry["operands"]
    )
    if operation == SAME_VALUE:
        (value,) = operands
        return value
    return _step(
        operation=operation,
        operands=operands,
        result=types.get("result"),
        settings=entry | types,
    )


def _operand(
    *, value: Any, outer: str, entry: dict[str, Any], types: dict[str, Any], upper: bool
) -> Operand:
    """A name or a constant, or a list, which is the outer operation, or a table naming its own."""
    if isinstance(value, str):
        return _stored(name=value, upper=upper)
    table: dict[str, Any] = {"operands": value} if isinstance(value, list) else value
    return _step(
        operation=table.get("operation", outer),
        operands=tuple(_stored(name=name, upper=upper) for name in table["operands"]),
        result=types.get("inner"),
        settings=entry | table,
    )


def _step(
    *, operation: str, operands: tuple[Operand, ...], result: Any, settings: dict[str, Any]
) -> Step:
    names: tuple[str, ...] = SETTINGS[operation]
    return Step(
        operation=operation,
        operands=operands,
        result=_decimal(result),
        settings={
            name: settings.get(name, EXACT_STEPS)
            for name in (*names, ROUNDING)
            if name in names or name in settings
        },
    )


def _stored(*, name: str, upper: bool) -> str:
    """A column's name as the warehouse stores it when it is written without quotes."""
    return name.upper() if upper else name


def _decimal(value: Any) -> DecimalType | None:
    return None if value in (None, BY_VALUE) else DecimalType(*value)


def _answers(*, path: Path) -> AnswerFile:
    if not path.is_file():
        return AnswerFile(saved={})
    document: dict[str, Any] = json.loads(path.read_text(encoding="utf-8"))
    saved: dict[tuple[str, tuple[tuple[str, DecimalType], ...]], SavedAnswers] = {}
    for entry in document["expressions"]:
        columns: tuple[tuple[str, DecimalType], ...] = tuple(
            (name, DecimalType(*kind)) for name, kind in entry["columns"]
        )
        key: tuple[str, tuple[tuple[str, DecimalType], ...]] = (entry["sql"], columns)
        rows: list[tuple[str | None, ...]] = [
            tuple(row) for row in document["inputs"][entry["inputs"]]
        ]
        if key in saved or len(set(rows)) != len(rows):
            raise ConflictingAnswersError(f"{path}: two answers for {entry['sql']} on {columns}")
        saved[key] = SavedAnswers(
            answers=dict(zip(rows, entry["answers"], strict=True)),
            answer_type=_decimal(entry.get("answer_type")),
        )
    return AnswerFile(saved=saved)
