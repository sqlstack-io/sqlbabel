"""Failures of the sqlbabel API."""

from __future__ import annotations


class SqlBabelError(ValueError):
    """The SQL could not be checked or converted at all, where the command line exits 2."""
