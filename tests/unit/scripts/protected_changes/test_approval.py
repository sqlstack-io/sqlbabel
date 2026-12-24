"""Whether a pull request's comments approve its exact head."""

from __future__ import annotations

import pytest

from scripts.protected_changes._helpers.approval import approved
from tests.unit.scripts.protected_changes._test_types import ApprovalTestCase

HEAD: str = "8ab6f40c03c6606fb7663a6cc1026428977a22cc"


@pytest.mark.parametrize(
    "test_case",
    (
        ApprovalTestCase(
            "an approval of the full head SHA with review notes below it",
            ("Review notes.", f"Approved at {HEAD}.\n\nThis head merges main."),
            True,
        ),
        ApprovalTestCase(
            "an approval of an earlier head",
            ("Approved at cd68f8597a1b2c3d4e5f60718293a4b5c6d7e8f9.",),
            False,
        ),
        ApprovalTestCase(
            "an approval of a short SHA",
            (f"Approved at {HEAD[:9]}.",),
            False,
        ),
        ApprovalTestCase(
            "the head SHA followed by more hex digits",
            (f"Approved at {HEAD}0",),
            False,
        ),
        ApprovalTestCase(
            "a comment that only quotes an approval",
            (f"Waiting for: Approved at {HEAD}",),
            False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_comments_when_checking_the_head_then_only_an_exact_head_approval_counts(
    test_case: ApprovalTestCase,
) -> None:
    result: bool = approved(comments=test_case.comments, head=HEAD)
    assert result is test_case.expected_approved, test_case.description
