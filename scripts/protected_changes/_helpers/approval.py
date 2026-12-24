"""Whether a pull request's comments approve its exact head."""

from __future__ import annotations

import re

from scripts.protected_changes.constants import APPROVAL_PREFIX


def approved(*, comments: tuple[str, ...], head: str) -> bool:
    """Return whether a comment opens with the approval prefix and the full `head` SHA."""
    pattern: re.Pattern[str] = re.compile(
        rf"{re.escape(APPROVAL_PREFIX)}{re.escape(head.lower())}(?![0-9a-f])"
    )
    return any(pattern.match(comment.lstrip()) for comment in comments)
