from dataclasses import dataclass

from scripts.dialect_rule_codes.models import DialectRule


@dataclass(frozen=True)
class RuleProblemsTestCase:
    """Rules the file defines, the rule codes the dialect folders issue, and what is wrong."""

    description: str
    rules: tuple[DialectRule, ...]
    issued: dict[str, set[str]]
    expected_problems: list[str]


@dataclass(frozen=True)
class LockTextTestCase:
    """An issued lock and the lock the rules leave it as."""

    description: str
    lock: str
    rules: tuple[DialectRule, ...]
    expected_lock: str
