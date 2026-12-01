"""A function's `<argument type>` placeholder is filled by its type only when the type rejects an integer."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.syntax_obligations_postgres._helpers.adapt import style, typed_fills
from tests.unit.scripts.syntax_obligations_postgres._test_types import (
    StyleFillTestCase,
    TypedFillTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (
        TypedFillTestCase(
            description="a text argument takes a string, an integer one keeps the generic fill",
            grammar="LEFT ( <string text> , <n integer> )",
            expected_fills={"string text": "'day'"},
        ),
        TypedFillTestCase(
            description="a type of several words is found after the argument's name",
            grammar="AGE ( <stamp timestamp with time zone> )",
            expected_fills={"stamp timestamp with time zone": "TIMESTAMPTZ '2026-01-01'"},
        ),
        TypedFillTestCase(
            description="a type with no fill of its own leaves the placeholder alone",
            grammar="F ( <x unknowntype> )",
            expected_fills={},
        ),
        TypedFillTestCase(
            description="a VARIADIC parameter is filled both as written and as its plain argument",
            grammar="JSON_EXTRACT_PATH ( <from_json json>, VARIADIC <path_elems text[]> )",
            expected_fills={
                "from_json json": "JSON '{}'",
                "path_elems text[]": "ARRAY [ 'day' ]",
                "path_elems text": "'day'",
            },
        ),
        TypedFillTestCase(
            description="a placeholder is keyed lower-cased, as the renderer looks it up",
            grammar="F ( <relName text> )",
            expected_fills={"relname text": "'day'"},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_function_placeholder_when_reading_fills_then_only_types_rejecting_an_integer_get_one(
    tmp_path: Path, test_case: TypedFillTestCase
) -> None:
    (tmp_path / "catalogue").mkdir()
    (tmp_path / "catalogue" / "functions.toml").write_text(
        f'[[form]]\nid = "pg.functions.f"\ngrammar = [{test_case.grammar!r}]\n'
    )

    fills: dict[str, str] = typed_fills(root=tmp_path)

    assert fills == test_case.expected_fills


@pytest.mark.parametrize(
    "test_case",
    (
        StyleFillTestCase(
            description="a placeholder the generic fills name keeps that fill over its type's",
            typed={"see text": "'day'"},
            placeholder="see text",
            expected_fill="1",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_typed_fill_the_generic_fills_also_name_when_styling_then_the_generic_fill_wins(
    test_case: StyleFillTestCase,
) -> None:
    fills: dict[str, str] = style(
        form="pg.functions.f", family="functions", typed=test_case.typed
    ).fills

    assert fills[test_case.placeholder] == test_case.expected_fill
