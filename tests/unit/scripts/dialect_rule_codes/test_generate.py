import pytest

from scripts.dialect_rule_codes._helpers.registry import (
    lock_text,
    message_problems,
    rule_problems,
)
from scripts.dialect_rule_codes.models import DialectRule
from tests.unit.scripts.dialect_rule_codes._test_types import (
    LockTextTestCase,
    MessageProblemsTestCase,
    RuleProblemsTestCase,
)
from tests.unit.scripts.dialect_rule_codes.helpers import dialect_rule

_WINDOW: DialectRule = dialect_rule(rule="E276", code="SBL0325", name="postgres_window_defined")
_ARRAY: DialectRule = dialect_rule(rule="E278", code="SBL0327", name="postgres_empty_array")
_SHARED_TEXT: str = "format!(\"Duplicate CTE name '{}'\", name)"
_COLUMN: DialectRule = dialect_rule(rule="E201", code="SBL0337", name="postgres_unknown_column")


@pytest.mark.parametrize(
    "test_case",
    [
        RuleProblemsTestCase(
            description="every issued rule defined once",
            rules=(_WINDOW, _ARRAY),
            issued={"postgres": {"E276", "E278"}, "sqlite": set()},
            expected_problems=[],
        ),
        RuleProblemsTestCase(
            description="a rule the dialect issues with no code",
            rules=(_WINDOW,),
            issued={"postgres": {"E276", "E278"}, "sqlite": set()},
            expected_problems=["postgres issues E278, which dialect_rules.toml does not define"],
        ),
        RuleProblemsTestCase(
            description="a code for a rule another dialect issues",
            rules=(
                _WINDOW,
                dialect_rule(
                    rule="E278", code="SBL0327", name="postgres_empty_array", dialect="sqlite"
                ),
            ),
            issued={"postgres": {"E276"}, "sqlite": set()},
            expected_problems=[
                "dialect_rules.toml defines E278 for sqlite, which issues no such rule"
            ],
        ),
        RuleProblemsTestCase(
            description="a shared rule registered for one dialect and not the other",
            rules=(_WINDOW, _COLUMN),
            issued={"postgres": {"E276"}, "sqlite": set()},
            expected_problems=[],
        ),
        RuleProblemsTestCase(
            description="a code for a rule neither the dialect nor the shared checks issue",
            rules=(_WINDOW, dialect_rule(rule="E202", code="SBL0337", name="postgres_unknown")),
            issued={"postgres": {"E276"}, "sqlite": set()},
            expected_problems=[
                "dialect_rules.toml defines E202 for postgres, which issues no such rule"
            ],
        ),
        RuleProblemsTestCase(
            description="one shared rule under its own code in each dialect",
            rules=(
                _COLUMN,
                dialect_rule(
                    rule="E201", code="SBL0410", name="sqlite_unknown_column", dialect="sqlite"
                ),
            ),
            issued={"postgres": set(), "sqlite": set()},
            expected_problems=[],
        ),
        RuleProblemsTestCase(
            description="one dialect's shared rule under two codes",
            rules=(
                _COLUMN,
                dialect_rule(rule="E201", code="SBL0338", name="postgres_unknown_column_again"),
            ),
            issued={"postgres": set(), "sqlite": set()},
            expected_problems=["dialect_rules.toml repeats the rule E201 for postgres"],
        ),
        RuleProblemsTestCase(
            description="two rules under one code",
            rules=(_WINDOW, dialect_rule(rule="E278", code="SBL0325", name="postgres_empty_array")),
            issued={"postgres": {"E276", "E278"}, "sqlite": set()},
            expected_problems=["dialect_rules.toml repeats the code SBL0325"],
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_rule_definitions_when_checked_against_the_issued_rules_then_every_gap_is_named(
    test_case: RuleProblemsTestCase,
) -> None:
    assert rule_problems(
        rules=test_case.rules, issued=test_case.issued, shared=set(test_case.shared)
    ) == (test_case.expected_problems)


@pytest.mark.parametrize(
    "test_case",
    [
        LockTextTestCase(
            description="new codes are appended in the rules' order",
            lock="SBL0206 double_equals\n",
            rules=(_WINDOW, _ARRAY),
            expected_lock=(
                "SBL0206 double_equals\nSBL0325 postgres_window_defined\n"
                "SBL0327 postgres_empty_array\n"
            ),
        ),
        LockTextTestCase(
            description="a code already issued stays where it is",
            lock="SBL0327 postgres_empty_array\nSBL0206 double_equals\n",
            rules=(_WINDOW, _ARRAY),
            expected_lock=(
                "SBL0327 postgres_empty_array\nSBL0206 double_equals\n"
                "SBL0325 postgres_window_defined\n"
            ),
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_an_issued_lock_when_the_rules_are_written_then_only_missing_lines_are_appended(
    test_case: LockTextTestCase,
) -> None:
    assert lock_text(lock=test_case.lock, rules=test_case.rules) == test_case.expected_lock


@pytest.mark.parametrize(
    "test_case",
    [
        MessageProblemsTestCase(
            description="a shared rule limited to a message its check writes",
            rules=(
                dialect_rule(
                    rule="E201", code="SBL0337", name="n", messages=("Duplicate CTE name",)
                ),
            ),
            expected_problems=[],
        ),
        MessageProblemsTestCase(
            description="a message no shared check writes",
            rules=(dialect_rule(rule="E201", code="SBL0337", name="n", messages=("Duplicate",)),)
            + (dialect_rule(rule="E201", code="SBL0338", name="m", messages=("Unknown CTE",)),),
            expected_problems=[
                "dialect_rules.toml limits E201 to 'Unknown CTE', which no shared check writes"
            ],
        ),
        MessageProblemsTestCase(
            description="a dialect rule limited by message",
            rules=(dialect_rule(rule="E276", code="SBL0325", name="n", messages=("Duplicate",)),),
            expected_problems=[
                "dialect_rules.toml limits E276, which is no shared rule, by message"
            ],
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_rules_limited_by_message_when_checked_then_unwritten_messages_are_named(
    test_case: MessageProblemsTestCase,
) -> None:
    assert (
        message_problems(rules=test_case.rules, shared={"E201"}, text=_SHARED_TEXT)
        == test_case.expected_problems
    )
