"""The efficiency block compares two report sets and two revisions, and fails on any gate."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.route_metrics.main.metrics import run_metrics
from tests.unit.scripts.route_metrics._test_types import MetricsTestCase, UnreadableBaseTestCase
from tests.unit.scripts.route_metrics.helpers import commit, reports, repository


@pytest.mark.parametrize(
    "test_case",
    (
        MetricsTestCase(
            "a gain with a matcher file deleted",
            ("f1", "f2", "f3"),
            ("b.rs",),
            ("a.rs",),
            0,
            (
                "| databricks | 3 (+1) | 3 (+1) | 0/0 | 0/0 | 2 (66.7%) | 1 (33.3%) |",
                "- formula_matchers: 2 → 1, 0 added, 10 lines deleted",
            ),
        ),
        MetricsTestCase(
            "a lost form fails",
            ("f1", "f3"),
            ("a.rs", "b.rs"),
            (),
            1,
            ("| databricks | 2 (+0) | 2 (+0) | 1/1 | 0/0 | 2 (100.0%) | 1 (50.0%) |",),
        ),
        MetricsTestCase(
            "a new matcher file fails",
            ("f1", "f2"),
            ("a.rs", "b.rs", "c.rs"),
            (),
            1,
            ("- formula_matchers: 2 → 3, 1 added, 2 lines added",),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_two_revisions_when_measuring_then_report_credit_losses_and_frozen_code(
    test_case: MetricsTestCase,
    tmp_path: Path,
    capsys: pytest.CaptureFixture[str],
) -> None:
    repo: Path = repository(root=tmp_path)
    base: str = commit(repository=repo, matchers=("a.rs", "b.rs"), files={"a.rs": 10, "b.rs": 4})
    commit(
        repository=repo,
        matchers=test_case.head_matchers,
        files={"c.rs": 2},
        deleted=test_case.deleted,
    )
    exit_code: int = run_metrics(
        [
            str(reports(directory=tmp_path / "head", candidates=test_case.head_candidates)),
            "--base-reports",
            str(reports(directory=tmp_path / "base", candidates=("f1", "f2"))),
            "--base",
            base,
            "--repository",
            str(repo),
        ]
    )
    output: list[str] = capsys.readouterr().out.splitlines()
    assert exit_code == test_case.expected_exit, test_case.description
    assert set(test_case.expected_lines) <= set(output), (test_case.description, output)


@pytest.mark.parametrize(
    "test_case",
    (
        UnreadableBaseTestCase("an unknown revision", "no-such-ref", 2),
        UnreadableBaseTestCase("a revision before the first commit", "HEAD~1", 2),
    ),
    ids=lambda case: case.description,
)
def test_given_an_unreadable_base_when_measuring_then_fail_instead_of_reading_empty_lists(
    test_case: UnreadableBaseTestCase,
    tmp_path: Path,
) -> None:
    repo: Path = repository(root=tmp_path)
    commit(repository=repo, matchers=("a.rs",), files={"a.rs": 1})
    head: Path = reports(directory=tmp_path / "head", candidates=("f1",))
    with pytest.raises(SystemExit) as raised:
        run_metrics([str(head), "--base", test_case.base, "--repository", str(repo)])
    assert raised.value.code == test_case.expected_exit, test_case.description
