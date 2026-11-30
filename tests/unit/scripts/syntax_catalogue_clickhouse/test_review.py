"""The audit review: every finding needs a row with a categorised reason, and no row goes stale."""

from __future__ import annotations

import pytest

from scripts.syntax_catalogue_clickhouse._helpers.review import problems_of
from scripts.syntax_catalogue_clickhouse.types import Review
from tests.unit.scripts.syntax_catalogue_clickhouse._test_types import (
    HashTestCase,
    ReviewTestCase,
)
from tests.unit.scripts.syntax_catalogue_clickhouse.helpers import result_missing

REASON: str = "undocumented: no pinned page spells it"


@pytest.mark.parametrize(
    "test_case",
    (
        ReviewTestCase("reviewed", ("PASTE",), (("PASTE", REASON),), []),
        ReviewTestCase("a finding without a row", ("PASTE",), (), ["unreviewed keyword: PASTE"]),
        ReviewTestCase(
            "a row for a word now catalogued",
            (),
            (("PASTE", REASON),),
            ["keyword review names nothing current: PASTE"],
        ),
        ReviewTestCase(
            "a reason without a category",
            ("PASTE",),
            (("PASTE", "looks fine"),),
            [
                "keyword review of PASTE: reason must start with one of ['example', "
                "'not syntax', 'notation', 'privilege', 'prose', 'undocumented', 'unsupported']"
            ],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_audit_findings_when_reviewed_then_a_missing_stale_or_bare_row_is_a_problem(
    test_case: ReviewTestCase,
) -> None:
    review: Review = {"keyword": [{"word": w, "reason": r} for w, r in test_case.rows]}

    problems: list[str] = problems_of(
        result=result_missing(test_case.missing), review=review, hashes={}
    )

    assert problems == test_case.expected_problems


@pytest.mark.parametrize(
    "test_case",
    (
        HashTestCase(
            description="a pinned hash the source no longer has",
            pinned="old",
            current="new",
            expected_problems=["Lexer_h_sha256 is 'old', the pinned source is new"],
        ),
        HashTestCase(
            description="a pinned hash the source still has",
            pinned="same",
            current="same",
            expected_problems=[],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_changed_source_when_reviewed_then_its_stale_hash_is_a_problem(
    test_case: HashTestCase,
) -> None:
    problems: list[str] = problems_of(
        result=result_missing(()),
        review={"Lexer_h_sha256": test_case.pinned},
        hashes={"Lexer_h_sha256": test_case.current},
    )

    assert problems == test_case.expected_problems
