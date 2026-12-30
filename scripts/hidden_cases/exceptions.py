"""Why hidden cases could not be sealed or judged."""

from __future__ import annotations


class HiddenCasesError(Exception):
    """The sealed file, the code or the answers are not the recorded ones."""
