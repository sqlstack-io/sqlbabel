"""Reading requirements and saved answers."""

from __future__ import annotations

import json
import tomllib
from collections.abc import Iterable
from dataclasses import replace
from pathlib import Path
from typing import Any

from scripts.form_progress.constants import (
    AS_DECIMAL,
    AS_FLOAT,
    BY_VALUE,
    COLUMN_NAMES,
    DEFAULTS,
    DIVIDE,
    FLOAT,
    FLOAT_CHECKS,
    HIDES,
    REQUIREMENTS_DIRECTORY,
    RULE,
    SAME_VALUE,
    SETTINGS,
    TEXT,
    TRUTH,
    TRUTH_AS_NUMBER,
    UPPER_CASE_NAMES,
    WAREHOUSES,
)
from scripts.form_progress.exceptions import ConflictingAnswersError
from scripts.form_progress.models import (
    AnswerFile,
    LeftOutExample,
    NotCovered,
    Requirement,
    SavedAnswers,
    Step,
)
from scripts.form_progress.types import Operand
from scripts.form_requirements._helpers.floats import list_type
from scripts.form_requirements._helpers.wholes import whole_type
from scripts.form_requirements.models import DecimalType, FloatType, TextType, TruthType, WholeType
from scripts.form_requirements.types import AnswerType, NumberType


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


def read_left_out(*, root: Path, name: str) -> tuple[LeftOutExample, ...]:
    """The examples of what a form's requirements leave out, each beside one that is read."""
    text: str = (root / REQUIREMENTS_DIRECTORY / f"{name}.toml").read_text(encoding="utf-8")
    found: list[LeftOutExample] = []
    for entry in tomllib.loads(text).get("left_out", []):
        found += [_example(entry=entry, one=one, is_refused=True) for one in entry["refused"]]
        found.append(_example(entry=entry, one=entry["read"], is_refused=False))
    return tuple(found)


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
                    columns=_columns(
                        names=entry.get("columns", COLUMN_NAMES), types=types, upper=upper
                    ),
                    constant_type=number_type(entry.get("constant_type")),
                    answer_type=answer_type(types.get("answer_type", types.get("result"))),
                )
            )
    return tuple(found)


def _example(*, entry: dict[str, Any], one: dict[str, Any], is_refused: bool) -> LeftOutExample:
    return LeftOutExample(
        claim=entry["claim"],
        warehouse=entry["warehouse"],
        sql=one["sql"],
        columns=_columns(
            names=COLUMN_NAMES, types=one, upper=entry["warehouse"] in UPPER_CASE_NAMES
        ),
        is_refused=is_refused,
    )


def _columns(*, names: Iterable[str], types: dict[str, Any], upper: bool) -> dict[str, NumberType]:
    return {
        _stored(name=name, upper=upper): kind
        for name in names
        if (kind := number_type(types.get(name)))
    }


def number_type(value: Any) -> NumberType | None:
    """Digits and decimals, or a name such as `int64`. `None` when the values decide."""
    if value in (None, BY_VALUE):
        return None
    if isinstance(value, str) and (kind := list_type(value)):
        return kind
    if isinstance(value, str) and value.startswith(FLOAT):
        return FloatType(int(value.removeprefix(FLOAT)))
    return whole_type(value) if isinstance(value, str) else DecimalType(*value)


def answer_type(value: Any) -> AnswerType | None:
    """A number's type, or the names of text and of true and false."""
    if value == TEXT:
        return TextType()
    return TruthType() if value == TRUTH else number_type(value)


def _asks(*, entry: dict[str, Any], types: dict[str, Any], upper: bool) -> Operand:
    """What the whole expression must be read as."""
    operation: str = entry.get("operation", DIVIDE)
    operands: tuple[Operand, ...] = tuple(
        _converted(
            operand=_operand(value=value, outer=operation, entry=entry, types=types, upper=upper),
            decimal=types.get("as_decimal", {}).get(value if isinstance(value, str) else "inner"),
            rule=types.get("as_float", {}).get(value if isinstance(value, str) else "inner"),
            result=types.get("result"),
        )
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
        hides=entry.get(HIDES),
    )


def _operand(
    *, value: Any, outer: str, entry: dict[str, Any], types: dict[str, Any], upper: bool
) -> Operand:
    """A name or a constant, or a list, which is the outer operation, or a table naming its own."""
    if isinstance(value, str):
        return _stored(name=value, upper=upper)
    table: dict[str, Any] = {"operands": value} if isinstance(value, list) else value
    step: Step = _step(
        operation=table.get("operation", outer),
        operands=tuple(
            _converted(
                operand=_stored(name=name, upper=upper),
                decimal=types.get("inner_as_decimal", {}).get(name),
                rule=types.get("inner_as_float", {}).get(name),
                result=types.get("inner"),
            )
            if isinstance(name, str)
            else _innermost(table=name, types=types, upper=upper)
            for name in table["operands"]
        ),
        result=types.get("inner"),
        settings=entry | table,
        hides=table.get(HIDES),
    )
    return replace(step, answer_type=answer_type(types.get("inner_type")))


def _innermost(*, table: dict[str, Any], types: dict[str, Any], upper: bool) -> Step:
    """The operation inside one that is itself inside another. It names all its own settings."""
    return _step(
        operation=table["operation"],
        operands=tuple(
            _converted(
                operand=_stored(name=one, upper=upper),
                decimal=types.get("innermost_as_decimal", {}).get(one),
                rule=types.get("innermost_as_float", {}).get(one),
                result=types.get("innermost"),
            )
            if isinstance(one, str)
            else _innermost(table=one, types=types, upper=upper)
            for one in table["operands"]
        ),
        result=types.get("innermost"),
        settings=table,
    )


def _converted(
    *, operand: Operand, decimal: list[int] | None, rule: str | None, result: Any
) -> Operand:
    """The operand turned into this decimal, or into floating point, where the types say so."""
    if rule is not None:
        if not isinstance(answer_type(result), FloatType):
            result = f"{FLOAT}64"
        return _step(operation=AS_FLOAT, operands=(operand,), result=result, settings={RULE: rule})
    if decimal is None:
        return operand
    return _step(operation=AS_DECIMAL, operands=(operand,), result=decimal, settings={})


def _step(
    *,
    operation: str,
    operands: tuple[Operand, ...],
    result: Any,
    settings: dict[str, Any],
    hides: str | None = None,
) -> Step:
    kind: AnswerType | None = answer_type(result)
    if operation in FLOAT_CHECKS and isinstance(kind, WholeType):
        check: Step = _step(
            operation=operation, operands=operands, result=TRUTH, settings=settings, hides=hides
        )
        return Step(operation=TRUTH_AS_NUMBER, operands=(check,), result=kind, settings={})
    names: tuple[str, ...] = SETTINGS[operation]
    return Step(
        operation=operation,
        operands=operands,
        result=kind,
        settings={name: settings.get(name, DEFAULTS.get(name)) for name in names},
        hides=hides,
    )


def _stored(*, name: str, upper: bool) -> str:
    """A column's name as the warehouse stores it when it is written without quotes."""
    return name.upper() if upper else name


def _answers(*, path: Path) -> AnswerFile:
    if not path.is_file():
        return AnswerFile(saved={})
    document: dict[str, Any] = json.loads(path.read_text(encoding="utf-8"))
    saved: dict[tuple[str, tuple[tuple[str, NumberType], ...]], SavedAnswers] = {}
    for entry in document["expressions"]:
        columns: tuple[tuple[str, NumberType], ...] = tuple(
            (name, kind) for name, value in entry["columns"] if (kind := number_type(value))
        )
        key: tuple[str, tuple[tuple[str, NumberType], ...]] = (entry["sql"], columns)
        rows: list[tuple[str | None, ...]] = [
            tuple(row) for row in document["inputs"][entry["inputs"]]
        ]
        if key in saved or len(set(rows)) != len(rows):
            raise ConflictingAnswersError(f"{path}: two answers for {entry['sql']} on {columns}")
        saved[key] = SavedAnswers(
            answers=dict(zip(rows, entry["answers"], strict=True)),
            answer_type=answer_type(entry.get("answer_type")),
            under_null=entry.get("under_null"),
        )
    return AnswerFile(saved=saved)
