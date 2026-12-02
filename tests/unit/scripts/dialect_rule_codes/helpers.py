"""Dialect rules for the registry writer's tests."""

from __future__ import annotations

from scripts.dialect_rule_codes.models import DialectRule


def dialect_rule(
    *, rule: str, code: str, name: str, dialect: str = "postgres", messages: tuple[str, ...] = ()
) -> DialectRule:
    """A rule with placeholder text, which the checks under test do not read."""
    return DialectRule(
        rule=rule,
        dialect=dialect,
        code=code,
        name=name,
        title="t",
        help="h",
        explanation="e",
        example="SELECT 1",
        messages=messages,
    )
