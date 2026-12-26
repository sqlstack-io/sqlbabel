"""Why the efficiency metrics cannot be computed."""

from __future__ import annotations


class MetricsInputError(Exception):
    """A revision or report the metrics read is missing or unreadable."""
