"""Each dialect's obligation build is byte-identical whichever dialects were built before it in the
process, and no module writes the shared package's names."""

from __future__ import annotations

import pytest

from scripts.grammar_obligations._helpers.dialect import shared_writes, tree_writes
from scripts.grammar_obligations.constants import (
    FAMILY_STYLES,
    LEXICAL_WRONG,
    LEXICALLY_DISTINCT_WRONG_FILL,
    REPEAT_FILLS,
)
from tests.unit.scripts.grammar_obligations._test_types import (
    FrozenTableTestCase,
    OneProcessTestCase,
    SharedWriteTestCase,
    SharedWriteTreeTestCase,
)
from tests.unit.scripts.grammar_obligations.helpers import REPOSITORY


@pytest.mark.parametrize(
    "test_case",
    (
        OneProcessTestCase(
            description="BigQuery",
            dialect="bigquery",
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="ClickHouse",
            dialect="clickhouse",
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="Databricks",
            dialect="databricks",
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="DuckDB",
            dialect="duckdb",
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="PostgreSQL",
            dialect="postgres",
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="Snowflake",
            dialect="snowflake",
            expected_outcomes=["exit 0", "exit 0"],
        ),
        OneProcessTestCase(
            description="SQLite",
            dialect="sqlite",
            expected_outcomes=["exit 0", "exit 0"],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_every_dialect_built_forward_then_in_reverse_in_one_process_when_checked_then_none_is_stale(
    test_case: OneProcessTestCase,
    one_process_checks: dict[str, list[str]],
) -> None:
    assert one_process_checks[test_case.dialect] == test_case.expected_outcomes


@pytest.mark.parametrize(
    "test_case",
    (
        SharedWriteTestCase(
            description="a shared module's name set by assignment",
            source="from scripts.grammar_obligations._helpers import grammar\ngrammar.TOKEN = 'x'\n",
            expected_writes=["2: grammar.TOKEN = 'x'"],
        ),
        SharedWriteTestCase(
            description="a shared module's name set by setattr",
            source=(
                "import scripts.grammar_obligations.classes.walk as walk\n"
                "setattr(walk, 'FILL_CLASSES', {})\n"
            ),
            expected_writes=["2: setattr(walk, 'FILL_CLASSES', {})"],
        ),
        SharedWriteTestCase(
            description="an imported shared table changed in place",
            source=(
                "from scripts.grammar_obligations.constants import FAMILY_STYLES, REPEAT_FILLS\n"
                "FAMILY_STYLES['db'] = {}\nREPEAT_FILLS.update(a='b')\n"
            ),
            expected_writes=["2: FAMILY_STYLES['db'] = {}", "3: REPEAT_FILLS.update(a='b')"],
        ),
        SharedWriteTestCase(
            description="a shared class's method replaced",
            source=(
                "from scripts.grammar_obligations.classes.walk import Walk\n"
                "Walk.operand_class = len\n"
            ),
            expected_writes=["2: Walk.operand_class = len"],
        ),
        SharedWriteTestCase(
            description="an imported shared table changed by an augmented assignment",
            source=(
                "from scripts.grammar_obligations.constants import REPEAT_FILLS, CLASS_RULES\n"
                "REPEAT_FILLS |= {('a', 'b'): 'c'}\nCLASS_RULES += ()\n"
            ),
            expected_writes=["2: REPEAT_FILLS |= {('a', 'b'): 'c'}", "3: CLASS_RULES += ()"],
        ),
        SharedWriteTestCase(
            description="an imported shared table emptied or set through its dunder methods",
            source=(
                "from scripts.grammar_obligations.constants import LEXICAL_WRONG as wrong\n"
                "wrong.popitem()\nwrong.__setitem__('a', 'b')\n"
            ),
            expected_writes=["2: wrong.popitem()", "3: wrong.__setitem__('a', 'b')"],
        ),
        SharedWriteTestCase(
            description="a shared module's name set inside a tuple target",
            source=(
                "from scripts.grammar_obligations import constants\n"
                "constants.TOKEN, other = 'x', 1\n"
            ),
            expected_writes=["2: constants.TOKEN, other = ('x', 1)"],
        ),
        SharedWriteTestCase(
            description="a global statement",
            source="def f():\n    global TOKEN\n",
            expected_writes=["2: global TOKEN"],
        ),
        SharedWriteTestCase(
            description="a config replaced and a local copy of a shared table changed",
            source=(
                "import dataclasses\n"
                "from scripts.grammar_obligations._helpers.dialect import shared_config\n"
                "from scripts.grammar_obligations.constants import FAMILY_STYLES\n"
                "config = dataclasses.replace(shared_config(), token='x')\n"
                "styles = dict(FAMILY_STYLES)\nstyles['db'] = {}\nFAMILY_STYLES = {}\n"
            ),
            expected_writes=[],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_module_when_scanned_then_each_write_to_a_shared_name_is_found(
    test_case: SharedWriteTestCase,
) -> None:
    assert shared_writes(test_case.source) == test_case.expected_writes, test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        FrozenTableTestCase(description="the family styles", table=FAMILY_STYLES, key="sf"),
        FrozenTableTestCase(
            description="one family's styles reached through an alias",
            table=FAMILY_STYLES["query"],
            key="sf.query.",
        ),
        FrozenTableTestCase(description="the repeat fills", table=REPEAT_FILLS, key=("a", "b")),
        FrozenTableTestCase(description="the lexical wrong fills", table=LEXICAL_WRONG, key="a"),
        FrozenTableTestCase(
            description="the lexically distinct wrong fills",
            table=LEXICALLY_DISTINCT_WRONG_FILL,
            key="a",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_shared_table_when_written_through_any_name_then_the_write_is_refused(
    test_case: FrozenTableTestCase,
) -> None:
    with pytest.raises(TypeError) as raised:
        test_case.table[test_case.key] = test_case.table

    assert str(raised.value) == test_case.expected_error, test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        SharedWriteTreeTestCase(
            description="every dialect adapter and builder builds its own config",
            directory="scripts",
            expected_writes={},
        ),
        SharedWriteTreeTestCase(
            description="every test passes a config instead of installing one",
            directory="tests",
            expected_writes={},
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_repository_when_scanned_then_no_module_writes_a_shared_name(
    test_case: SharedWriteTreeTestCase,
) -> None:
    writes: dict[str, list[str]] = tree_writes(root=REPOSITORY, directory=test_case.directory)

    assert writes == test_case.expected_writes, test_case.description
