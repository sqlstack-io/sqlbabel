"""Why progress could not be worked out."""

from __future__ import annotations


class ConflictingAnswersError(Exception):
    """One file saves two answers for the same expression and input."""


class ShowFormsError(Exception):
    """The readers and writers could not be run."""
