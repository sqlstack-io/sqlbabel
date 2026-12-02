from dataclasses import dataclass

from scripts.dialect_rule_codes.models import DialectRule


@dataclass(frozen=True)
class RuleProblemsTestCase:
    """Rules the file defines, the codes the dialect folders and shared checks issue, the faults."""

    description: str
    rules: tuple[DialectRule, ...]
    issued: dict[str, set[str]]
    expected_problems: list[str]
    shared: frozenset[str] = frozenset({"E201"})


@dataclass(frozen=True)
class LockTextTestCase:
    """An issued lock and the lock the rules leave it as."""

    description: str
    lock: str
    rules: tuple[DialectRule, ...]
    expected_lock: str


@dataclass(frozen=True)
class MessageProblemsTestCase:
    """Rules limited by message, the shared rules and checks' text, and what is wrong."""

    description: str
    rules: tuple[DialectRule, ...]
    expected_problems: list[str]
