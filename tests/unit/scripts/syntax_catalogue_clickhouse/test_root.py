"""The committed root holds together: hand.toml loads and every cloud-only form is catalogued."""

from __future__ import annotations

import tomllib

import pytest

from scripts.syntax_catalogue_clickhouse._helpers.hand import load_hand
from scripts.syntax_catalogue_clickhouse.constants import CLOUD_FILE, HAND_FILE
from scripts.syntax_catalogue_clickhouse.models import Hand
from tests.unit.scripts.syntax_catalogue_clickhouse._test_types import (
    HandFileTestCase,
    RootFileTestCase,
)
from tests.unit.scripts.syntax_catalogue_clickhouse.helpers import ROOT, catalogued_forms


@pytest.mark.parametrize(
    "test_case",
    (
        RootFileTestCase("the generated cloud list", CLOUD_FILE, "cloud"),
        RootFileTestCase("the hand-reviewed cloud rows", HAND_FILE, "cloud"),
    ),
    ids=lambda case: case.description,
)
def test_given_the_committed_root_when_read_then_each_cloud_row_names_a_catalogued_form(
    test_case: RootFileTestCase,
) -> None:
    rows: list[dict[str, object]] = tomllib.loads((ROOT / test_case.file).read_text())[
        test_case.expected_table
    ]

    assert rows
    assert {str(row["form"]) for row in rows} <= catalogued_forms()
    assert all(row.get("basis") for row in rows)


@pytest.mark.parametrize(
    "test_case",
    (HandFileTestCase("the committed hand file", HAND_FILE, expected_every_table=True),),
    ids=lambda case: case.description,
)
def test_given_the_committed_hand_file_when_loaded_then_every_row_is_known(
    test_case: HandFileTestCase,
) -> None:
    hand: Hand = load_hand(ROOT / test_case.file)

    filled: tuple[bool, ...] = (
        bool(hand.forms),
        bool(hand.pages),
        bool(hand.readings),
        bool(hand.blocks),
        bool(hand.clouds),
    )
    assert all(filled) is test_case.expected_every_table
