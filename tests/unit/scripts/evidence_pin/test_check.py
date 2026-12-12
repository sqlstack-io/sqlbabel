"""The evidence pin check against throwaway evidence and SQLBabel repositories."""

from __future__ import annotations

import re
from pathlib import Path

import pytest

from scripts.evidence_pin.main.check import run_pin_check
from tests.unit.scripts.evidence_pin._test_types import (
    DialectPinTestCase,
    EvidenceRepositories,
    MakeRootsTestCase,
    PinCheckTestCase,
    PinMoveTestCase,
    RecordedRemovalTestCase,
    RecordedRewriteTestCase,
)
from tests.unit.scripts.evidence_pin.helpers import (
    KEPT_RECEIPT,
    MASKED_RECEIPT,
    OTHER_RESULT,
    REMOVED_RESULT,
    STORED_RECEIPT,
    append_receipt,
    commit_evidence,
    delete_receipt,
    edit_case,
    evidence_repositories,
    git,
    leave_unpinned,
    make_dry_run,
    malform_commit,
    move_one_past_new_evidence,
    move_other_to_main,
    other_behind_a_rewrite,
    pin,
    pin_both,
    pin_check_after,
    pin_check_between,
    pin_main,
    pin_side_branch,
    pin_unfetched_offline,
    point_at,
    recorded_removal_check,
    recorded_rewrite_check,
    remove_other,
    replace_history,
    rewrite_commit,
    rewrite_commit_elsewhere,
    rewrite_inputs,
    rewrite_receipt,
    rewrite_then_pin_other,
    single_pin_base,
    snapshot,
    tamper_with_snapshot,
)

_RAW: str = f"{STORED_RECEIPT}{KEPT_RECEIPT}"
_MASKED: str = f"{MASKED_RECEIPT}{KEPT_RECEIPT}"
_REWRITTEN: str = (
    "syntax/receipts/stored.jsonl: recorded evidence is append-only, but it was rewritten"
)


@pytest.mark.parametrize(
    "test_case",
    (
        PinCheckTestCase(
            description="a pin file pinning no dialect fails",
            prepare=leave_unpinned,
            expected_return_code=1,
            expected_fragment="evidence pin: evidence.toml holds exactly the keys pins, repository",
        ),
        PinCheckTestCase(
            description="a verified pin on main passes",
            prepare=pin_main,
            expected_return_code=0,
            expected_fragment="evidence pin: passed, 1 dialects pinned at ",
        ),
        PinCheckTestCase(
            description="a commit that is not a full SHA fails",
            prepare=malform_commit,
            expected_return_code=1,
            expected_fragment="evidence pin: evidence.toml's snowflake commit is not a 40-digit lower-case hex SHA",
        ),
        PinCheckTestCase(
            description="a tampered snapshot fails on its content hash",
            prepare=tamper_with_snapshot,
            expected_return_code=1,
            expected_fragment="content hash mismatch",
        ),
        PinCheckTestCase(
            description="a pinned commit that cannot be fetched fails with the script's message",
            prepare=pin_unfetched_offline,
            expected_return_code=1,
            expected_fragment="(pinned for snowflake in evidence.toml) is not in",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_pin_when_checking_then_reports_on_one_line(
    test_case: PinCheckTestCase,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    repositories: EvidenceRepositories = evidence_repositories(tmp_path)
    test_case.prepare(repositories)
    point_at(repositories, monkeypatch)

    return_code: int = run_pin_check(["--repository", str(repositories.root)])

    error: str = capsys.readouterr().err
    assert return_code == test_case.expected_return_code
    assert test_case.expected_fragment in error
    assert len(error.splitlines()) == 1


@pytest.mark.parametrize(
    "test_case",
    (
        PinMoveTestCase(
            description="appending to receipts and adding results passes",
            change=append_receipt,
            expected_return_code=0,
            expected_fragment="evidence pin: passed",
        ),
        PinMoveTestCase(
            description="rewriting a case passes",
            change=edit_case,
            expected_return_code=0,
            expected_fragment="evidence pin: passed",
        ),
        PinMoveTestCase(
            description="rewriting a receipts file fails",
            change=rewrite_receipt,
            expected_return_code=1,
            expected_fragment="snowflake: syntax/receipts/stored.jsonl: recorded evidence is append-only, but it was rewritten",
        ),
        PinMoveTestCase(
            description="deleting a receipts file fails",
            change=delete_receipt,
            expected_return_code=1,
            expected_fragment="snowflake: syntax/receipts/stored.jsonl: recorded evidence is append-only, but it was deleted",
        ),
        PinMoveTestCase(
            description="rewriting an inputs.jsonl fails",
            change=rewrite_inputs,
            expected_return_code=1,
            expected_fragment="snowflake: translation/inputs.jsonl: recorded evidence is append-only, but it was rewritten",
        ),
        PinMoveTestCase(
            description="a new pin that does not descend from the old one fails",
            change=replace_history,
            expected_return_code=1,
            expected_fragment="the previous pin: pins only move forward",
        ),
        PinMoveTestCase(
            description="a new pin off the evidence repository's main fails",
            change=pin_side_branch,
            expected_return_code=1,
            expected_fragment="is not reachable from the evidence repository's main",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_pin_move_when_checking_then_only_forward_appends_pass(
    test_case: PinMoveTestCase,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    repositories: EvidenceRepositories = evidence_repositories(tmp_path)

    return_code: int = pin_check_after(
        repositories=repositories, change=test_case.change, monkeypatch=monkeypatch
    )

    error: str = capsys.readouterr().err
    assert return_code == test_case.expected_return_code
    assert test_case.expected_fragment in error
    assert len(error.splitlines()) == 1


@pytest.mark.parametrize(
    "test_case",
    (
        DialectPinTestCase(
            description="moving one dialect's pin past evidence only it reads leaves the other's alone",
            base=pin_both,
            move=move_one_past_new_evidence,
            expected_return_code=0,
            expected_fragment="evidence pin: passed, 2 dialects pinned at ",
        ),
        DialectPinTestCase(
            description="a pin moves append-only from its own previous pin, not another dialect's",
            base=other_behind_a_rewrite,
            move=move_other_to_main,
            expected_return_code=1,
            expected_fragment="postgres: syntax/receipts/stored.jsonl: recorded evidence is append-only, but it was rewritten",
        ),
        DialectPinTestCase(
            description="removing a dialect's pin fails",
            base=pin_both,
            move=remove_other,
            expected_return_code=1,
            expected_fragment="evidence pin: postgres: its pin ",
        ),
        DialectPinTestCase(
            description="the earlier single pin is every dialect's previous pin",
            base=single_pin_base,
            move=rewrite_then_pin_other,
            expected_return_code=1,
            expected_fragment="postgres: syntax/receipts/stored.jsonl: recorded evidence is append-only, but it was rewritten",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_dialect_pins_when_one_moves_then_each_is_checked_against_its_own(
    test_case: DialectPinTestCase,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    repositories: EvidenceRepositories = evidence_repositories(tmp_path)

    return_code: int = pin_check_between(
        repositories=repositories, moves=(test_case.base, test_case.move), monkeypatch=monkeypatch
    )

    error: str = capsys.readouterr().err
    assert return_code == test_case.expected_return_code
    assert test_case.expected_fragment in error
    assert len(error.splitlines()) == 1


@pytest.mark.parametrize(
    "test_case",
    (
        MakeRootsTestCase(
            description="databricks moved past results only it reads; the others stay put",
            moved="databricks",
            target="translation-files",
            expected_unmoved=(
                "snowflake",
                "postgres",
                "sqlite",
                "bigquery",
                "duckdb",
                "clickhouse",
            ),
        ),
        MakeRootsTestCase(
            description="postgres moved; the others stay put",
            moved="postgres",
            target="translation-files",
            expected_unmoved=(
                "snowflake",
                "databricks",
                "sqlite",
                "bigquery",
                "duckdb",
                "clickhouse",
            ),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_one_dialect_pin_moved_when_make_reads_evidence_then_each_reads_its_own(
    tmp_path: Path, test_case: MakeRootsTestCase
) -> None:
    repositories: EvidenceRepositories = evidence_repositories(tmp_path)
    for dialect in (test_case.moved, *test_case.expected_unmoved):
        pin(repositories, dialect=dialect)
    first: str = str(snapshot(repositories, git(repositories.author, "rev-parse", "HEAD")))
    moved: str = commit_evidence(
        repositories, files={f"convert/{test_case.moved}/results/unknown.json": "{}\n"}
    )
    pin(repositories, dialect=test_case.moved)

    commands: str = make_dry_run(repositories, test_case.target)

    roots: dict[str, set[str]] = {
        dialect: set(re.findall(rf"(\S+)/(?:convert|syntax)/{dialect}/", commands))
        for dialect in (test_case.moved, *test_case.expected_unmoved)
    }
    expected: dict[str, set[str]] = {
        **dict.fromkeys(test_case.expected_unmoved, {first}),
        test_case.moved: {str(snapshot(repositories, moved))},
    }
    assert roots == expected, test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        RecordedRewriteTestCase(
            description="the recorded rewrite, with a line appended after it, passes",
            history=(_RAW, _MASKED, f'{_MASKED}{{"case_id": "query.later"}}\n'),
            pinned=0,
            key=rewrite_commit,
            expected_return_code=0,
            expected_fragment="evidence pin: passed",
            other=leave_unpinned,
        ),
        RecordedRewriteTestCase(
            description="the recorded rewrite and another changed line fails",
            history=(_RAW, _MASKED, f'{MASKED_RECEIPT}{{"case_id": "query.edited"}}\n'),
            pinned=0,
            key=rewrite_commit,
            expected_return_code=1,
            expected_fragment=_REWRITTEN,
            other=leave_unpinned,
        ),
        RecordedRewriteTestCase(
            description="a recorded line rewritten to other text fails",
            history=(_RAW, _MASKED, f'{{"case_id": "query.other"}}\n{KEPT_RECEIPT}'),
            pinned=0,
            key=rewrite_commit,
            expected_return_code=1,
            expected_fragment=_REWRITTEN,
            other=leave_unpinned,
        ),
        RecordedRewriteTestCase(
            description="the rewritten line moved to another position fails",
            history=(_RAW, _MASKED, f"{KEPT_RECEIPT}{MASKED_RECEIPT}"),
            pinned=0,
            key=rewrite_commit,
            expected_return_code=1,
            expected_fragment=_REWRITTEN,
            other=leave_unpinned,
        ),
        RecordedRewriteTestCase(
            description="both dialects moving over the recorded rewrite from their own pins pass",
            history=(_RAW, _MASKED, _MASKED),
            pinned=0,
            key=rewrite_commit,
            expected_return_code=0,
            expected_fragment="evidence pin: passed",
            other=move_other_to_main,
        ),
        RecordedRewriteTestCase(
            description="the same rewrite made by a commit other than the recorded one fails",
            history=(_RAW, _MASKED, _MASKED),
            pinned=0,
            key=rewrite_commit_elsewhere,
            expected_return_code=1,
            expected_fragment=_REWRITTEN,
            other=leave_unpinned,
        ),
        RecordedRewriteTestCase(
            description="a recorded pair rewriting a second, identical line fails",
            history=(
                f"{STORED_RECEIPT}{_RAW}",
                f"{MASKED_RECEIPT}{_RAW}",
                f"{MASKED_RECEIPT}{_MASKED}",
            ),
            pinned=0,
            key=rewrite_commit,
            expected_return_code=1,
            expected_fragment=_REWRITTEN,
            other=leave_unpinned,
        ),
        RecordedRewriteTestCase(
            description="a move from a pin after the recorded commit that restored the line fails",
            history=(_RAW, _MASKED, _RAW, _MASKED),
            pinned=2,
            key=rewrite_commit,
            expected_return_code=1,
            expected_fragment=_REWRITTEN,
            other=leave_unpinned,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_recorded_rewrite_when_checking_then_only_its_lines_may_differ(
    test_case: RecordedRewriteTestCase,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    repositories: EvidenceRepositories = evidence_repositories(tmp_path)

    return_code: int = recorded_rewrite_check(
        repositories=repositories,
        monkeypatch=monkeypatch,
        history=test_case.history,
        pinned=test_case.pinned,
        key=test_case.key,
        other=test_case.other,
    )

    error: str = capsys.readouterr().err
    assert return_code == test_case.expected_return_code
    assert test_case.expected_fragment in error
    assert len(error.splitlines()) == 1


@pytest.mark.parametrize(
    "test_case",
    (
        RecordedRemovalTestCase(
            description="a pin moving past the recorded removal of its paths passes",
            deleted=(REMOVED_RESULT,),
            key=rewrite_commit,
            expected_return_code=0,
            expected_fragment="evidence pin: passed",
        ),
        RecordedRemovalTestCase(
            description="another path deleted in the recorded removal's span still fails",
            deleted=(REMOVED_RESULT, OTHER_RESULT),
            key=rewrite_commit,
            expected_return_code=1,
            expected_fragment=f"{OTHER_RESULT}: recorded evidence is append-only, but it was deleted",
        ),
        RecordedRemovalTestCase(
            description="the same deletion made by a commit other than the recorded one fails",
            deleted=(REMOVED_RESULT,),
            key=rewrite_commit_elsewhere,
            expected_return_code=1,
            expected_fragment=f"{REMOVED_RESULT}: recorded evidence is append-only, but it was deleted",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_recorded_removal_when_checking_then_only_its_paths_may_go(
    test_case: RecordedRemovalTestCase,
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
    capsys: pytest.CaptureFixture[str],
) -> None:
    repositories: EvidenceRepositories = evidence_repositories(tmp_path)

    return_code: int = recorded_removal_check(
        repositories=repositories,
        monkeypatch=monkeypatch,
        deleted=test_case.deleted,
        key=test_case.key,
    )

    error: str = capsys.readouterr().err
    assert return_code == test_case.expected_return_code
    assert test_case.expected_fragment in error
    assert len(error.splitlines()) == 1
