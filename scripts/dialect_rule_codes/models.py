"""One dialect rule's registered code, as dialect_rules.toml defines it."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class DialectRule:
    """A rule the dialect's profile issues as `rule`, and the registry entry it is reported as."""

    rule: str
    dialect: str
    code: str
    name: str
    title: str
    help: str
    explanation: str
    example: str
    messages: tuple[str, ...] = ()
    """Text one of which a shared rule's finding message holds to be reported; empty for all."""
