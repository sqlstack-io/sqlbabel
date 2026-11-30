"""Page blocks: a one-line fence opens no block, and a Cloud badge scopes its page or section."""

from __future__ import annotations

import pytest

from scripts.syntax_catalogue_clickhouse._helpers.pages import _blocks
from tests.unit.scripts.syntax_catalogue_clickhouse._test_types import (
    BadgeTestCase,
    FenceTestCase,
)


@pytest.mark.parametrize(
    "test_case",
    (
        FenceTestCase(
            description="a fence opened and closed on one line",
            markdown="```<a>/b</a>```\n\ntext\n\n## Syntax\n\n```sql\nSELECT [DISTINCT] x\n```\n",
            expected_blocks=[(("Syntax",), "SELECT [DISTINCT] x")],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_one_line_fence_when_read_then_the_next_block_is_still_found(
    test_case: FenceTestCase,
) -> None:
    blocks, _, _ = _blocks(test_case.markdown)

    assert [(block.section, block.text) for block in blocks] == test_case.expected_blocks


@pytest.mark.parametrize(
    "test_case",
    (
        BadgeTestCase(
            description="a badge under the title scopes the whole page",
            markdown="# T\n\n<CloudOnlyBadge/>\n\n## S\n\n```sql\nX\n```\n",
            expected_cloud=[False],
            expected_page_cloud=True,
        ),
        BadgeTestCase(
            description="a badge under a heading scopes that section only",
            markdown="# T\n\n## S\n\n<CloudOnlyBadge/>\n\n```sql\nX\n```\n\n## U\n\n```sql\nY\n```\n",
            expected_cloud=[True, False],
            expected_page_cloud=False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_cloud_only_badge_when_read_then_it_scopes_its_page_or_section(
    test_case: BadgeTestCase,
) -> None:
    blocks, _, badges = _blocks(test_case.markdown)

    assert [block.cloud_only for block in blocks] == test_case.expected_cloud
    assert badges["cloud_only"] is test_case.expected_page_cloud
