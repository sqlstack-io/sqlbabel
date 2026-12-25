"""The relation-name probe's errors."""

from __future__ import annotations


class ProbeError(Exception):
    """An engine that gave no verdict on a statement, such as one that timed out."""
