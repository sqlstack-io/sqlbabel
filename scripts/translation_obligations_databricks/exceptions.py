"""Errors raised while building the Databricks translation obligations."""

from __future__ import annotations


class GrammarListError(Exception):
    """A grammar list that is unsigned, repeats a key, or is tagged by another form's case."""
