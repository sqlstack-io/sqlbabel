import hashlib
from pathlib import Path

import pytest

from scripts.postgres_hand_receipts._helpers.checks import receipt_problems, scan
from scripts.postgres_hand_receipts._helpers.entries import hand_case, read_entries, signed
from scripts.postgres_hand_receipts.constants import SQLITE_HAND
from scripts.postgres_receipts.types import Row
from tests.unit.scripts.postgres_hand_receipts._helpers._test_types import (
    EntryTestCase,
    ReceiptProblemTestCase,
    ScanTestCase,
    SignedTestCase,
)
from tests.unit.scripts.postgres_hand_receipts._helpers.helpers import (
    CASE,
    CASE_ID,
    recorded,
    recorded_without_outcome,
)

LIST_TEXT: str = '[[statement]]\nid = "a"\n'


@pytest.mark.parametrize(
    "test_case",
    [
        ReceiptProblemTestCase(
            description="a receipt of the listed case on 18.6",
            receipts={CASE_ID: recorded()},
            expected_problems=[],
        ),
        ReceiptProblemTestCase(
            description="no receipt at all",
            receipts={},
            expected_problems=[f"{CASE_ID}: no receipt; record it on PostgreSQL 18.6"],
        ),
        ReceiptProblemTestCase(
            description="a receipt of other SQL",
            receipts={CASE_ID: recorded(sql_sha256="0" * 64)},
            expected_problems=[
                f"{CASE_ID}: the receipt records other SQL, setup, session or capture"
            ],
        ),
        ReceiptProblemTestCase(
            description="a receipt recorded on another version",
            receipts={CASE_ID: recorded(engine_version="17.2")},
            expected_problems=[f"{CASE_ID}: not recorded on PostgreSQL 18.6"],
        ),
        ReceiptProblemTestCase(
            description="a receipt recorded on another image",
            receipts={CASE_ID: recorded(engine_image_sha256="1" * 64)},
            expected_problems=[f"{CASE_ID}: not recorded on the pinned image"],
        ),
        ReceiptProblemTestCase(
            description="a receipt with no decided phase",
            receipts={CASE_ID: recorded(phase="undecided")},
            expected_problems=[f"{CASE_ID}: the receipt records no result"],
        ),
        ReceiptProblemTestCase(
            description="a receipt with no outcome",
            receipts={CASE_ID: recorded_without_outcome()},
            expected_problems=[f"{CASE_ID}: the receipt records no result"],
        ),
        ReceiptProblemTestCase(
            description="a receipt no listed statement asks for",
            receipts={CASE_ID: recorded(), "pg.hand.other": recorded(case_id="pg.hand.other")},
            expected_problems=["pg.hand.other: a receipt no listed statement asks for"],
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_receipt_when_checking_then_only_one_without_an_18_6_result_of_its_case_is_a_problem(
    test_case: ReceiptProblemTestCase,
) -> None:
    problems: list[str] = receipt_problems(cases=[CASE], receipts=test_case.receipts)

    assert problems == test_case.expected_problems


@pytest.mark.parametrize(
    "test_case",
    [
        ScanTestCase(
            description="an accepted statement check accepts",
            phase="accepted",
            exit_code=0,
            expected_problems=[],
            expected_figures={"accepted": (1, 0)},
        ),
        ScanTestCase(
            description="an accepted statement check refuses",
            phase="accepted",
            exit_code=1,
            expected_problems=[f"{CASE_ID}: PostgreSQL 18.6 accepted it, but check refuses it"],
            expected_figures={"accepted": (1, 1)},
        ),
        ScanTestCase(
            description="a rejected statement check refuses",
            phase="semantic_error",
            exit_code=1,
            expected_problems=[],
            expected_figures={"semantic_error": (1, 1)},
        ),
        ScanTestCase(
            description="a rejected statement check misses",
            phase="semantic_error",
            exit_code=0,
            expected_problems=[],
            expected_figures={"semantic_error": (1, 0)},
        ),
        ScanTestCase(
            description="check exits with neither verdict",
            phase="semantic_error",
            exit_code=2,
            expected_problems=[f"{CASE_ID}: check exited 2"],
            expected_figures={"semantic_error": (1, 0)},
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_check_s_exit_code_when_scanning_then_only_a_refused_accepted_statement_or_odd_exit_fails(
    test_case: ScanTestCase,
) -> None:
    problems, figures = scan(
        cases=[CASE],
        receipts={CASE_ID: recorded(phase=test_case.phase)},
        check=lambda _sql: test_case.exit_code,
    )

    assert figures == test_case.expected_figures
    assert problems == test_case.expected_problems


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


@pytest.mark.parametrize(
    "test_case",
    [
        SignedTestCase(
            description="a sign-off of the list as it reads",
            review_text=(
                '[[signoff]]\nsha256 = "' + hashlib.sha256(LIST_TEXT.encode()).hexdigest() + '"\n'
            ),
            read_name="review.toml",
            expected_signed=True,
        ),
        SignedTestCase(
            description="a sign-off of an earlier list",
            review_text='[[signoff]]\nsha256 = "' + "0" * 64 + '"\n',
            read_name="review.toml",
            expected_signed=False,
        ),
        SignedTestCase(
            description="no sign-off file",
            review_text='[[signoff]]\nsha256 = "' + "0" * 64 + '"\n',
            read_name="missing.toml",
            expected_signed=False,
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_sign_off_when_reading_then_only_one_of_the_list_as_it_reads_signs_it(
    test_case: SignedTestCase, tmp_path: Path
) -> None:
    (tmp_path / "review.toml").write_text(test_case.review_text, encoding="utf-8")

    assert (
        signed(list_text=LIST_TEXT, review=tmp_path / test_case.read_name)
        == test_case.expected_signed
    )


SQLITE_CASE: Row = hand_case(
    entry={"id": "quoted-name-reads-as-text", "sql": "SELECT 1"}, dialect=SQLITE_HAND
)
SQLITE_CASE_ID: str = str(SQLITE_CASE["case_id"])


@pytest.mark.parametrize(
    "test_case",
    [
        ReceiptProblemTestCase(
            description="a SQLite receipt on 3.54.1, which pins no image",
            receipts={SQLITE_CASE_ID: {}},
            expected_problems=[],
        ),
        ReceiptProblemTestCase(
            description="a SQLite receipt recorded on another version",
            receipts={SQLITE_CASE_ID: {"engine_version": "3.46.1"}},
            expected_problems=[f"{SQLITE_CASE_ID}: not recorded on SQLite 3.54.1"],
        ),
        ReceiptProblemTestCase(
            description="a PostgreSQL receipt of the SQLite case",
            receipts={SQLITE_CASE_ID: {"engine": "postgres", "engine_version": "18.6"}},
            expected_problems=[f"{SQLITE_CASE_ID}: not recorded on SQLite 3.54.1"],
        ),
        ReceiptProblemTestCase(
            description="no SQLite receipt at all",
            receipts={},
            expected_problems=[f"{SQLITE_CASE_ID}: no receipt; record it on SQLite 3.54.1"],
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_sqlite_hand_receipt_when_checking_then_only_one_off_sqlite_3_54_1_is_a_problem(
    test_case: ReceiptProblemTestCase,
) -> None:
    sqlite_receipt: Row = {
        "sql_sha256": SQLITE_CASE["sql_sha256"],
        "session_sha256": SQLITE_CASE["session_sha256"],
        "engine": "sqlite",
        "engine_version": "3.54.1",
        "engine_image_sha256": None,
    }
    receipts: dict[str, Row] = {
        case_id: recorded(case_id=case_id, **{**sqlite_receipt, **changes})
        for case_id, changes in test_case.receipts.items()
    }

    problems: list[str] = receipt_problems(
        cases=[SQLITE_CASE], receipts=receipts, dialect=SQLITE_HAND
    )

    assert SQLITE_CASE_ID.startswith("sl.hand.")
    assert problems == test_case.expected_problems
