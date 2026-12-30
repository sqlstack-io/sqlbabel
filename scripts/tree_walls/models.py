"""One walled crate, and what its side of the wall may use."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class WalledCrate:
    """A crate that must exist, the crates it may depend on and the parts of them it may name."""

    name: str
    dependencies: frozenset[str]
    parts: dict[str, frozenset[str]]
