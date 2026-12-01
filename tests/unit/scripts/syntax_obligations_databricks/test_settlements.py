"""An observed case takes its receipts' expect only where the kinds of derived obligations allow.

No committed form gives an observed case that a derived positive-kind obligation cites and the
receipts settle (those observed today are documented Runtime-only positives, which never settle), so
the build is tested with a derived negative, beside a hand-written one, and the guard with every kind.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from scripts.grammar_obligations.types import Row
from scripts.syntax_obligations_databricks._helpers.cases import (
    kind_settlement,
    runtime_settlements,
)
from tests.unit.scripts.syntax_obligations_databricks._test_types import (
    KindSettlementTestCase,
    PreviewSettlementTestCase,
    RuntimeBuildTestCase,
    RuntimeSettlementTestCase,
    SettlementBuildTestCase,
)
from tests.unit.scripts.syntax_obligations_databricks.helpers import (
    build_error,
    family_cases,
    observed_negatives,
    observed_runtime_case,
    receipt_line,
    small_root,
)

STUB_CASE: Row = {"sql_sha256": "s", "setup_sha256": "u", "session_sha256": "e"}


@pytest.mark.parametrize(
    "test_case",
    (
        SettlementBuildTestCase(
            description="a semantic error receipt settles only the hand-written negative",
            family="ddl",
            phase="semantic_error",
            expected_derived_expect="observe",
            expected_written=("accept", "semantic"),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_parsed_receipts_when_built_then_only_the_derived_negative_stays_observed(
    test_case: SettlementBuildTestCase, tmp_path: Path
) -> None:
    root: Path = small_root(directory=tmp_path, limits="", retired="", family=test_case.family)
    assert build_error(root) == ""
    before: dict[str, Row] = family_cases(root, test_case.family)
    derived, written = observed_negatives(root, before, test_case.family)
    (root / "receipts").mkdir()
    (root / "receipts" / f"{test_case.family}.jsonl").write_text(
        "".join(
            json.dumps(
                {
                    "case_id": case,
                    "sql_sha256": before[case]["sql_sha256"],
                    "setup_sha256": before[case]["setup_sha256"],
                    "session_sha256": before[case]["session_sha256"],
                    "phase": test_case.phase,
                }
            )
            + "\n"
            for case in (derived, written)
        )
    )

    assert build_error(root) == ""

    after: dict[str, Row] = family_cases(root, test_case.family)
    assert after[derived]["expect"] == test_case.expected_derived_expect
    assert (after[written]["expect"], after[written].get("stage")) == test_case.expected_written


@pytest.mark.parametrize(
    "test_case",
    (
        KindSettlementTestCase(
            description="a positive refutes a reject",
            kinds={"positive"},
            expect="observe",
            settlement=("reject", ""),
            expected_settlement=None,
        ),
        KindSettlementTestCase(
            description="an identifier class refutes a reject",
            kinds={"identifier_class"},
            expect="observe",
            settlement=("reject", ""),
            expected_settlement=None,
        ),
        KindSettlementTestCase(
            description="an alternative with an option refutes a reject",
            kinds={"alternative", "option_present"},
            expect="observe",
            settlement=("reject", ""),
            expected_settlement=None,
        ),
        KindSettlementTestCase(
            description="a nesting depth refutes a reject",
            kinds={"nesting_depth"},
            expect="observe",
            settlement=("reject", ""),
            expected_settlement=None,
        ),
        KindSettlementTestCase(
            description="a negative neighbour refutes an accept",
            kinds={"negative_neighbour"},
            expect="observe",
            settlement=("accept", "semantic"),
            expected_settlement=None,
        ),
        KindSettlementTestCase(
            description="a negative beside a positive refutes a reject",
            kinds={"negative_neighbour", "positive"},
            expect="observe",
            settlement=("reject", ""),
            expected_settlement=None,
        ),
        KindSettlementTestCase(
            description="a negative neighbour agrees with a reject",
            kinds={"negative_neighbour"},
            expect="observe",
            settlement=("reject", ""),
            expected_settlement=("reject", ""),
        ),
        KindSettlementTestCase(
            description="an identifier class agrees with an accept",
            kinds={"identifier_class"},
            expect="observe",
            settlement=("accept", "semantic"),
            expected_settlement=("accept", "semantic"),
        ),
        KindSettlementTestCase(
            description="no citing kind keeps the settlement",
            kinds=set(),
            expect="observe",
            settlement=("reject", ""),
            expected_settlement=("reject", ""),
        ),
        KindSettlementTestCase(
            description="a case not observed keeps the settlement",
            kinds={"positive"},
            expect="accept",
            settlement=("reject", ""),
            expected_settlement=("reject", ""),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_settlement_when_derived_kinds_cite_the_case_then_only_an_agreeing_one_stands(
    test_case: KindSettlementTestCase,
) -> None:
    case: Row = {"case_id": "db.f.k1", "expect": test_case.expect}

    found: tuple[str, str] | None = kind_settlement(
        case=case, settlement=test_case.settlement, kinds=test_case.kinds
    )

    assert found == test_case.expected_settlement


@pytest.mark.parametrize(
    "test_case",
    (
        PreviewSettlementTestCase(
            description="a form behind a workspace preview stays observed",
            case_id="db.expressions.decfloat-type.k1",
            expected_settlement=None,
        ),
        PreviewSettlementTestCase(
            description="a form without a preview takes its receipts' settlement",
            case_id="db.expressions.decimal-type.k1",
            expected_settlement=("reject", ""),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_receipts_that_settle_when_the_form_is_behind_a_preview_then_none_stands(
    test_case: PreviewSettlementTestCase,
) -> None:
    case: Row = {"case_id": test_case.case_id, "expect": "observe"}

    found: tuple[str, str] | None = kind_settlement(
        case=case, settlement=("reject", ""), kinds=set()
    )

    assert found == test_case.expected_settlement


@pytest.mark.parametrize(
    "test_case",
    (
        RuntimeSettlementTestCase(
            description="a missing table settles an accept at the semantic stage",
            receipts=(
                ("semantic_error", "[TABLE_OR_VIEW_NOT_FOUND] The table t1 cannot be found."),
            ),
            expected_settlement=("accept", "semantic"),
        ),
        RuntimeSettlementTestCase(
            description="an accepted statement settles an accept",
            receipts=(("accepted", ""),),
            expected_settlement=("accept", ""),
        ),
        RuntimeSettlementTestCase(
            description="a missing schema on two releases settles an accept",
            receipts=(
                ("semantic_error", "[SCHEMA_NOT_FOUND] The schema s1 cannot be found."),
                ("semantic_error", "[SCHEMA_NOT_FOUND.WITH_SUGGESTION] The schema s1 ..."),
            ),
            expected_settlement=("accept", "semantic"),
        ),
        RuntimeSettlementTestCase(
            description="a parse error never settles",
            receipts=(("syntax_error", "[PARSE_SYNTAX_ERROR] Syntax error at or near 'v1'."),),
            expected_settlement=None,
        ),
        RuntimeSettlementTestCase(
            description="an unsupported feature never settles",
            receipts=(("unsupported_feature", "[UNSUPPORTED_FEATURE.TABLE_OPERATION] ..."),),
            expected_settlement=None,
        ),
        RuntimeSettlementTestCase(
            description="a statement a SQL warehouse does not support never settles",
            receipts=(("unsupported_feature", "[NOT_SUPPORTED_WITH_DB_SQL] ..."),),
            expected_settlement=None,
        ),
        RuntimeSettlementTestCase(
            description="a type refusal past the parser never settles",
            receipts=(("semantic_error", "[DATATYPE_MISMATCH.UNEXPECTED_INPUT_TYPE] ..."),),
            expected_settlement=None,
        ),
        RuntimeSettlementTestCase(
            description="an argument refusal named by its request never settles",
            receipts=(
                (
                    "semantic_error",
                    "[RequestId=1 ErrorClass=INVALID_PARAMETER_VALUE.INVALID_PARAMETER_VALUE] ...",
                ),
            ),
            expected_settlement=None,
        ),
        RuntimeSettlementTestCase(
            description="an error without a class never settles",
            receipts=(("runtime_error", "org.example.In"),),
            expected_settlement=None,
        ),
        RuntimeSettlementTestCase(
            description="a missing table beside an unsupported feature does not settle",
            receipts=(
                ("semantic_error", "[TABLE_OR_VIEW_NOT_FOUND] ..."),
                ("unsupported_feature", "[UNSUPPORTED_FEATURE.TABLE_OPERATION] ..."),
            ),
            expected_settlement=None,
        ),
        RuntimeSettlementTestCase(
            description="an accepted release beside a missing table does not settle one stage",
            receipts=(("accepted", ""), ("semantic_error", "[TABLE_OR_VIEW_NOT_FOUND] ...")),
            expected_settlement=None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_warehouse_receipts_when_a_runtime_positive_settles_then_only_allowed_classes_count(
    test_case: RuntimeSettlementTestCase, tmp_path: Path
) -> None:
    (tmp_path / "ddl.jsonl").write_text(
        "".join(
            receipt_line(case_id="db.ddl.f.k1", case=STUB_CASE, phase=phase, message=message)
            for phase, message in test_case.receipts
        )
    )

    found: tuple[str, str] | None = runtime_settlements(tmp_path).get(
        ("db.ddl.f.k1", "s", "u", "e")
    )

    assert found == test_case.expected_settlement


@pytest.mark.parametrize(
    "test_case",
    (
        RuntimeBuildTestCase(
            description="a missing table settles the documented positive as accepted",
            phase="semantic_error",
            message="[TABLE_OR_VIEW_NOT_FOUND] The table t1 cannot be found.",
            expected_expect="accept",
            expected_stage="semantic",
        ),
        RuntimeBuildTestCase(
            description="a parse error leaves the documented positive observed and unscored",
            phase="syntax_error",
            message="[PARSE_SYNTAX_ERROR] Syntax error at or near 'v1'.",
            expected_expect="observe",
            expected_stage=None,
        ),
        RuntimeBuildTestCase(
            description="an unsupported feature leaves the documented positive observed and unscored",
            phase="unsupported_feature",
            message="[UNSUPPORTED_FEATURE.TABLE_OPERATION] Table t1 does not support it.",
            expected_expect="observe",
            expected_stage=None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_runtime_only_positive_when_built_on_its_receipts_then_only_allowed_classes_settle(
    test_case: RuntimeBuildTestCase, tmp_path: Path
) -> None:
    root: Path = small_root(directory=tmp_path, limits="", retired="", family="ddl")
    assert build_error(root) == ""
    before: dict[str, Row] = family_cases(root, "ddl")
    observed: str = observed_runtime_case(before)
    (root / "receipts").mkdir()
    (root / "receipts" / "ddl.jsonl").write_text(
        receipt_line(
            case_id=observed,
            case=before[observed],
            phase=test_case.phase,
            message=test_case.message,
        )
    )

    assert build_error(root) == ""

    after: Row = family_cases(root, "ddl")[observed]
    assert (after["expect"], after.get("stage")) == (
        test_case.expected_expect,
        test_case.expected_stage,
    )
