"""Syntax needs formatQuery's refusal, the same code from execution and no AST in query_log."""

from __future__ import annotations

import pytest

from scripts.clickhouse_receipts._helpers.judge import decide, published, statement_end
from scripts.clickhouse_receipts.classes.client import escaped, streamed_exception
from scripts.clickhouse_receipts.models import Logged, Observation, Reply, Undecided
from tests.unit.scripts.clickhouse_receipts._test_types import (
    EscapedTestCase,
    PhaseTestCase,
    PublishTestCase,
    StatementEndTestCase,
    StreamedExceptionTestCase,
    UndecidedTestCase,
)
from tests.unit.scripts.clickhouse_receipts.helpers import failed

NAMES: dict[int, str] = {
    1: "UNSUPPORTED_METHOD",
    43: "ILLEGAL_TYPE_OF_ARGUMENT",
    48: "NOT_IMPLEMENTED",
    60: "UNKNOWN_TABLE",
    62: "SYNTAX_ERROR",
    344: "SUPPORT_IS_DISABLED",
    306: "TOO_DEEP_RECURSION",
    1000: "POCO_EXCEPTION",
    395: "FUNCTION_THROW_IF_VALUE_IS_NON_ZERO",
}
PARSED: Reply = Reply(ok=True, code=None, message="SELECT 1\n")
SYNTAX: str = "Code: 62. DB::Exception: Syntax error: failed at position 1 (SELEC): SELEC 1."
REFUSED: Reply = Reply(ok=False, code=62, message=SYNTAX)
RAN: Reply = Reply(ok=True, code=None, message="1\n", query_id="q1")
STREAMED_TAIL: str = (
    "0\r\n0\r\n__exception__\r\ngtmn\r\nCode: 395. DB::Exception: m. (FUNCTION_THROW_IF)\n"
    "292 gtmn\r\n__exception__\r\n"
)


@pytest.mark.parametrize(
    "test_case",
    (
        PhaseTestCase(
            description="parsed and ran",
            probe=PARSED,
            execution=RAN,
            logged=None,
            expected_phase="accepted",
            expected_code=None,
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="the parser refuses a token, and no statement kind is logged",
            probe=REFUSED,
            execution=failed(62, SYNTAX),
            logged=Logged(log_type="ExceptionBeforeStart", exception_code=62, query_kind="None"),
            expected_phase="syntax_error",
            expected_code="00062",
            expected_parse_only="00062",
        ),
        PhaseTestCase(
            description="the parser's depth limit, with its own code",
            probe=Reply(ok=False, code=306, message="Code: 306. Maximum parse depth"),
            execution=failed(306),
            logged=Logged(log_type="ExceptionBeforeStart", exception_code=306, query_kind="None"),
            expected_phase="syntax_error",
            expected_code="00306",
            expected_parse_only="00306",
        ),
        PhaseTestCase(
            description="an unknown table is found before the query starts",
            probe=PARSED,
            execution=failed(60),
            logged=Logged(log_type="ExceptionBeforeStart", exception_code=60, query_kind="Select"),
            expected_phase="semantic_error",
            expected_code="00060",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="a code 62 from an INSERT's data, after the statement parsed",
            probe=PARSED,
            execution=failed(62),
            logged=Logged(log_type="ExceptionBeforeStart", exception_code=62, query_kind="Insert"),
            expected_phase="semantic_error",
            expected_code="00062",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="throwIf raises while the query runs",
            probe=PARSED,
            execution=failed(395),
            logged=Logged(
                log_type="ExceptionWhileProcessing", exception_code=395, query_kind="Select"
            ),
            expected_phase="runtime_error",
            expected_code="00395",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="a storage that does not implement the ALTER",
            probe=PARSED,
            execution=failed(48),
            logged=None,
            expected_phase="unsupported_feature",
            expected_code="00048",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="a disabled feature whose statement logs no query kind",
            probe=PARSED,
            execution=failed(344),
            logged=Logged(log_type="ExceptionBeforeStart", exception_code=344, query_kind="None"),
            expected_phase="unsupported_feature",
            expected_code="00344",
            expected_parse_only=None,
        ),
        PhaseTestCase(
            description="a parser-side refusal with its own code, such as CREATE USER HOST IP",
            probe=Reply(
                ok=False, code=1000, message="Poco::Exception. Code: 1000, Invalid address"
            ),
            execution=failed(1000),
            logged=Logged(log_type="ExceptionBeforeStart", exception_code=1000, query_kind="None"),
            expected_phase="syntax_error",
            expected_code="01000",
            expected_parse_only="01000",
        ),
        PhaseTestCase(
            description="a query killed at the deadline, after the probe parsed it",
            probe=PARSED,
            execution=Reply(ok=False, code=None, message="", timed_out=True, query_id="q1"),
            logged=None,
            expected_phase="runtime_error",
            expected_code="TMOUT",
            expected_parse_only=None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_probe_and_an_execution_when_decided_then_the_phase_follows_the_evidence(
    test_case: PhaseTestCase,
) -> None:
    found: Observation | Undecided = decide(
        probe=test_case.probe, execution=test_case.execution, logged=test_case.logged, names=NAMES
    )

    assert isinstance(found, Observation)
    assert (found.phase, found.engine_code, found.parse_only_code) == (
        test_case.expected_phase,
        test_case.expected_code,
        test_case.expected_parse_only,
    )
    assert found.basis


@pytest.mark.parametrize(
    "test_case",
    (
        UndecidedTestCase(
            description="the probe refuses a text that runs",
            probe=REFUSED,
            execution=RAN,
            logged=None,
            expected_reason="ran to completion",
        ),
        UndecidedTestCase(
            description="the probe refuses, and execution logs a statement kind",
            probe=REFUSED,
            execution=failed(60),
            logged=Logged(log_type="ExceptionBeforeStart", exception_code=60, query_kind="Select"),
            expected_reason="query_kind Select",
        ),
        UndecidedTestCase(
            description="the probe refuses with a code execution does not raise",
            probe=REFUSED,
            execution=failed(306),
            logged=Logged(log_type="ExceptionBeforeStart", exception_code=306, query_kind="None"),
            expected_reason="raised TOO_DEEP_RECURSION",
        ),
        UndecidedTestCase(
            description="the probe parses a text execution's parser refuses",
            probe=PARSED,
            execution=failed(62, SYNTAX),
            logged=Logged(log_type="ExceptionBeforeStart", exception_code=62, query_kind="None"),
            expected_reason="execution's parser raised SYNTAX_ERROR",
        ),
        UndecidedTestCase(
            description="a parsed text fails, and query_log has no row",
            probe=PARSED,
            execution=failed(43),
            logged=None,
            expected_reason="no row",
        ),
        UndecidedTestCase(
            description="query_log records another code",
            probe=PARSED,
            execution=failed(43),
            logged=Logged(log_type="ExceptionBeforeStart", exception_code=60, query_kind="Select"),
            expected_reason="records code 60",
        ),
        UndecidedTestCase(
            description="the probe itself timed out",
            probe=Reply(ok=False, code=None, message="no result", timed_out=True),
            execution=RAN,
            logged=None,
            expected_reason="formatQuery gave no answer",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_disagreeing_evidence_when_decided_then_the_case_is_undecided(
    test_case: UndecidedTestCase,
) -> None:
    found: Observation | Undecided = decide(
        probe=test_case.probe, execution=test_case.execution, logged=test_case.logged, names=NAMES
    )

    assert isinstance(found, Undecided)
    assert test_case.expected_reason in found.reason


MULTI: str = (
    "Code: 62. DB::Exception: Syntax error (Multi-statements are not allowed): failed at "
    "position {position} (end of query): ; SELECT 2."
)


@pytest.mark.parametrize(
    "test_case",
    (
        StatementEndTestCase(
            description="two statements",
            text="SELECT 1 ; SELECT 2",
            message=MULTI.format(position=10),
            expected_end=9,
        ),
        StatementEndTestCase(
            description="positions count bytes, not characters",
            text="SELECT 'é' ; SELECT 2",
            message=MULTI.format(position=13),
            expected_end=12,
        ),
        StatementEndTestCase(
            description="a position that is not a semicolon",
            text="SELECT 1 , SELECT 2",
            message=MULTI.format(position=10),
            expected_end=None,
        ),
        StatementEndTestCase(
            description="an ordinary syntax error",
            text="SELEC 1",
            message=SYNTAX,
            expected_end=None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_probe_message_when_read_then_only_a_reported_end_splits_the_text(
    test_case: StatementEndTestCase,
) -> None:
    probe: Reply = Reply(ok=False, code=62, message=test_case.message)

    assert statement_end(probe=probe, text=test_case.text) == test_case.expected_end


@pytest.mark.parametrize(
    "test_case",
    (
        PublishTestCase(
            description="the case database and the build stay readable",
            message="Code: 60. Table chref_20261129t2207_3.t9 does not exist. (version 26.1.12.23)",
            expected_published="Code: 60. Table <case_db>.t9 does not exist. (version 26.1.12.23)",
        ),
        PublishTestCase(
            description="a URL, an address and a host",
            message="GET http://localhost/f.csv from 172.18.0.2 on f26031ca619f, user u@h",
            expected_published="GET <url> from <address> on <host>, user u at h",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_message_when_published_then_nothing_identifying_remains(
    test_case: PublishTestCase,
) -> None:
    assert (
        published(message=test_case.message, hostname="f26031ca619f")
        == test_case.expected_published
    )


@pytest.mark.parametrize(
    "test_case",
    (
        StreamedExceptionTestCase(
            description="the reply's exception tag marks the message",
            tag="gtmn",
            tail=STREAMED_TAIL,
            expected_message="Code: 395. DB::Exception: m. (FUNCTION_THROW_IF)",
        ),
        StreamedExceptionTestCase(
            description="a reply without a tag has no streamed exception",
            tag=None,
            tail=STREAMED_TAIL,
            expected_message=None,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_exception_after_the_result_began_when_read_then_its_message_is_found(
    test_case: StreamedExceptionTestCase,
) -> None:
    assert streamed_exception(tag=test_case.tag, tail=test_case.tail) == test_case.expected_message


@pytest.mark.parametrize(
    "test_case",
    (
        EscapedTestCase(
            description="a backslash, a tab, a newline and a carriage return",
            text="a\\b\tc\nd\re",
            expected_escaped="a\\\\b\\tc\\nd\\re",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_text_with_control_characters_when_escaped_then_backslashes_come_first(
    test_case: EscapedTestCase,
) -> None:
    assert escaped(test_case.text) == test_case.expected_escaped
