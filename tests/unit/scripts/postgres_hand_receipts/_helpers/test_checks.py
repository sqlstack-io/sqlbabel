from pathlib import Path

import pytest

from scripts.postgres_hand_receipts._helpers.checks import receipt_problems, scan
from scripts.postgres_hand_receipts._helpers.entries import hand_case, read_entries, signed
from scripts.postgres_hand_receipts.constants import IMAGE_SHA256
from scripts.postgres_receipts.types import Row
from tests.unit.scripts.postgres_hand_receipts._helpers._test_types import (
    EntryTestCase,
    ReceiptProblemTestCase,
    ScanTestCase,
)

ENTRY: Row = {"id": "join-using-alias", "reason": "why", "sql": "SELECT 1"}
CASE: Row = hand_case(ENTRY)
CASE_ID: str = str(CASE["case_id"])


def recorded(**changes: object) -> Row:
    """A receipt of CASE as the 18.6 recorder writes it, with `changes` applied."""
    receipt: Row = {
        "case_id": CASE_ID,
        "sql_sha256": CASE["sql_sha256"],
        "setup_sha256": CASE["setup_sha256"],
        "session_sha256": CASE["session_sha256"],
        "capture_method": CASE["capture"],
        "engine": "postgres",
        "engine_version": "18.6",
        "engine_image_sha256": IMAGE_SHA256,
        "phase": "accepted",
        "outcome": "accepted",
    }
    receipt.update(changes)
    return {key: value for key, value in receipt.items() if value is not None}


def test_given_a_receipt_of_the_listed_case_on_18_6_when_checking_then_it_has_no_problem() -> None:
    assert receipt_problems([CASE], {CASE_ID: recorded()}) == []


@pytest.mark.parametrize(
    "test_case",
    [
        ReceiptProblemTestCase(
            description="no receipt at all",
            receipts={},
            expected_problem="no receipt",
        ),
        ReceiptProblemTestCase(
            description="a receipt of other SQL",
            receipts={CASE_ID: recorded(sql_sha256="0" * 64)},
            expected_problem="other SQL",
        ),
        ReceiptProblemTestCase(
            description="a receipt recorded on another version",
            receipts={CASE_ID: recorded(engine_version="17.2")},
            expected_problem="not recorded on PostgreSQL 18.6",
        ),
        ReceiptProblemTestCase(
            description="a receipt recorded on another image",
            receipts={CASE_ID: recorded(engine_image_sha256="1" * 64)},
            expected_problem="pinned image",
        ),
        ReceiptProblemTestCase(
            description="a receipt with no decided phase",
            receipts={CASE_ID: recorded(phase="undecided")},
            expected_problem="records no result",
        ),
        ReceiptProblemTestCase(
            description="a receipt with no outcome",
            receipts={CASE_ID: recorded(outcome=None)},
            expected_problem="records no result",
        ),
        ReceiptProblemTestCase(
            description="a receipt no listed statement asks for",
            receipts={CASE_ID: recorded(), "pg.hand.other": recorded(case_id="pg.hand.other")},
            expected_problem="pg.hand.other: a receipt no listed statement asks for",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_receipt_without_an_18_6_result_of_its_case_when_checking_then_it_is_a_problem(
    test_case: ReceiptProblemTestCase,
) -> None:
    problems: list[str] = receipt_problems([CASE], test_case.receipts)

    assert any(test_case.expected_problem in problem for problem in problems), problems


@pytest.mark.parametrize(
    "test_case",
    [
        ScanTestCase(
            description="an accepted statement check accepts",
            phase="accepted",
            exit_code=0,
            expected_problem="",
            expected_figures={"accepted": (1, 0)},
        ),
        ScanTestCase(
            description="an accepted statement check refuses",
            phase="accepted",
            exit_code=1,
            expected_problem="accepted it, but check refuses it",
            expected_figures={"accepted": (1, 1)},
        ),
        ScanTestCase(
            description="a rejected statement check refuses",
            phase="semantic_error",
            exit_code=1,
            expected_problem="",
            expected_figures={"semantic_error": (1, 1)},
        ),
        ScanTestCase(
            description="a rejected statement check misses",
            phase="semantic_error",
            exit_code=0,
            expected_problem="",
            expected_figures={"semantic_error": (1, 0)},
        ),
        ScanTestCase(
            description="check exits with neither verdict",
            phase="semantic_error",
            exit_code=2,
            expected_problem="check exited 2",
            expected_figures={"semantic_error": (1, 0)},
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_check_s_exit_code_when_scanning_then_only_a_refused_accepted_statement_or_odd_exit_fails(
    test_case: ScanTestCase,
) -> None:
    problems, figures = scan(
        [CASE], {CASE_ID: recorded(phase=test_case.phase)}, lambda _sql: test_case.exit_code
    )

    assert figures == test_case.expected_figures
    assert [problem for problem in problems if test_case.expected_problem in problem] == (
        problems if test_case.expected_problem else []
    )
    assert bool(problems) == bool(test_case.expected_problem)


@pytest.mark.parametrize(
    "test_case",
    [
        EntryTestCase(
            description="a reason over two lines",
            text='[[statement]]\nid = "a"\nreason = """one\ntwo"""\nsql = "SELECT 1"\n',
            expected_problem="needs a one-line reason",
        ),
        EntryTestCase(
            description="no reason",
            text='[[statement]]\nid = "a"\nsql = "SELECT 1"\n',
            expected_problem="needs a one-line reason",
        ),
        EntryTestCase(
            description="an id listed twice",
            text='[[statement]]\nid = "a"\nreason = "r"\nsql = "SELECT 1"\n' * 2,
            expected_problem="needs a distinct lower-case slug id",
        ),
        EntryTestCase(
            description="no SQL",
            text='[[statement]]\nid = "a"\nreason = "r"\n',
            expected_problem="needs SQL",
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_malformed_list_entry_when_reading_then_it_is_a_problem(
    test_case: EntryTestCase,
) -> None:
    _, problems = read_entries(test_case.text)

    assert any(test_case.expected_problem in problem for problem in problems), problems


def test_given_a_sign_off_of_an_earlier_list_when_reading_then_the_list_is_not_signed(
    tmp_path: Path,
) -> None:
    review: Path = tmp_path / "review.toml"
    review.write_text(
        '[[signoff]]\nsha256 = "' + "0" * 64 + '"\nreviewed_utc = "2026-12-02T10:00:00Z"\n',
        encoding="utf-8",
    )

    assert not signed('[[statement]]\nid = "a"\n', review)
    assert not signed('[[statement]]\nid = "a"\n', tmp_path / "missing.toml")
