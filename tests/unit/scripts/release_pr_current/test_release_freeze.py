import subprocess
from pathlib import Path

import pytest

from tests.unit.scripts.release_pr_current._test_types import HoldAheadTestCase, RequeueTestCase
from tests.unit.scripts.release_pr_current.helpers import (
    HistoryCommit,
    build_history,
    logged,
    release_commit,
    run_freeze,
)

_LABELLED: str = r"^api --method POST repos/\S+/issues/(\d+)/labels"
_LEFT_QUEUE: str = r"^api graphql -f id=PR_(\d+) -f query=mutation"
_REQUEUED: str = r"^pr merge (\d+) .*--auto --squash --match-head-commit \S+"
_PREVIOUS_RELEASE: HistoryCommit = HistoryCommit(
    label="release_0_43",
    message="chore(main): release 0.43.0 (#355)",
    files=((".release-please-manifest.json", '{".": "0.43.0"}'), ("CHANGELOG.md", "0.43.0\n")),
)
_VARIANT: HistoryCommit = HistoryCommit(
    label="variant",
    message="feat(databricks): translate nested variant paths (#361)",
    files=(("crates/convert/variant.rs", "variant\n"),),
)
_PARALLEL: HistoryCommit = HistoryCommit(
    label="parallel",
    message="perf(verify): replay recorded cases in parallel (#363)",
    files=(("crates/verify/replay.rs", "parallel\n"),),
)
_MAP_DOT: HistoryCommit = HistoryCommit(
    label="map_dot",
    message="feat(databricks): key a dot on a MAP as the map dot (#364)",
    files=(("crates/convert/map.rs", "map\n"),),
)
_CI: HistoryCommit = HistoryCommit(
    label="ci", message="ci: cache builds (#365)", files=((".github/cache.yml", "cache\n"),)
)


@pytest.mark.parametrize(
    "test_case",
    [
        HoldAheadTestCase(
            description="a perf and a feat queued ahead of the release leave the queue",
            commits=(
                _PREVIOUS_RELEASE,
                _VARIANT,
                _PARALLEL,
                _MAP_DOT,
                release_commit("variant"),
            ),
            base="variant",
            release_draft=False,
            expected_held=("363", "364"),
        ),
        HoldAheadTestCase(
            description="the group base is the queued predecessor, not the target branch tip",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _PARALLEL, release_commit("variant"), _MAP_DOT),
            base="parallel",
            release_draft=False,
            expected_held=("363",),
        ),
        HoldAheadTestCase(
            description="a ci commit queued ahead of the release stays queued",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _CI, release_commit("variant")),
            base="variant",
            release_draft=False,
            expected_held=(),
        ),
        HoldAheadTestCase(
            description="a pull request ahead that already left the queue is not held",
            commits=(
                _PREVIOUS_RELEASE,
                _VARIANT,
                _PARALLEL,
                _MAP_DOT,
                release_commit("variant"),
            ),
            base="variant",
            release_draft=False,
            expected_held=("364",),
            queued=(364, 365, 367),
        ),
        HoldAheadTestCase(
            description="a release that already left the queue holds nothing back",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _PARALLEL, release_commit("variant")),
            base="variant",
            release_draft=False,
            expected_held=(),
            queued=(363, 364, 365),
        ),
        HoldAheadTestCase(
            description="a draft release holds nothing back",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _PARALLEL, release_commit("variant")),
            base="variant",
            release_draft=True,
            expected_held=(),
        ),
        HoldAheadTestCase(
            description="a group without the release holds nothing back",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _PARALLEL, _MAP_DOT),
            base="variant",
            release_draft=False,
            expected_held=(),
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_the_release_merge_group_when_holding_then_releasable_pull_requests_ahead_leave_the_queue(
    tmp_path: Path, test_case: HoldAheadTestCase
) -> None:
    repo: Path = tmp_path / "repo"
    repo.mkdir()
    shas: dict[str, str] = build_history(repo=repo, commits=test_case.commits)
    # The workflow checks out the target branch. Only the release and variant have landed.
    _ = subprocess.run(["git", "switch", "--detach", shas["variant"]], cwd=repo, check=True)
    result, log = run_freeze(
        repo=repo,
        bin_dir=tmp_path / "bin",
        state={
            "release": 367,
            "release_draft": test_case.release_draft,
            "release_queued": True,
            "queued": list(test_case.queued),
            "held": [],
        },
        arguments=("hold", shas[test_case.base], shas[test_case.commits[-1].label]),
    )
    assert result.returncode == 0, result.stdout + result.stderr
    assert tuple(logged(log, _LABELLED)) == test_case.expected_held
    assert tuple(logged(log, _LEFT_QUEUE)) == test_case.expected_held


@pytest.mark.parametrize(
    "test_case",
    [
        RequeueTestCase(
            description="the release merged, so held pull requests go back",
            release_queued=False,
            expected_requeued=("363", "364"),
        ),
        RequeueTestCase(
            description="the release is still queued, so held pull requests wait",
            release_queued=True,
            expected_requeued=(),
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_held_pull_requests_when_requeueing_then_they_return_once_no_release_is_queued(
    tmp_path: Path, test_case: RequeueTestCase
) -> None:
    repo: Path = tmp_path / "repo"
    repo.mkdir()
    result, log = run_freeze(
        repo=repo,
        bin_dir=tmp_path / "bin",
        state={
            "release": 367,
            "release_draft": False,
            "release_queued": test_case.release_queued,
            "queued": [],
            "held": [363, 364],
        },
        arguments=("requeue",),
    )
    assert result.returncode == 0, result.stdout + result.stderr
    assert tuple(logged(log, _REQUEUED)) == test_case.expected_requeued


@pytest.mark.parametrize(
    "test_case",
    [
        RequeueTestCase(
            description="the release left the queue, so a merge group returns held pull requests",
            release_queued=False,
            expected_requeued=("363", "364"),
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_the_release_left_the_queue_when_a_group_holds_then_held_pull_requests_go_back(
    tmp_path: Path, test_case: RequeueTestCase
) -> None:
    repo: Path = tmp_path / "repo"
    repo.mkdir()
    commits: tuple[HistoryCommit, ...] = (_PREVIOUS_RELEASE, _VARIANT, _CI)
    shas: dict[str, str] = build_history(repo=repo, commits=commits)
    result, log = run_freeze(
        repo=repo,
        bin_dir=tmp_path / "bin",
        state={
            "release": 367,
            "release_draft": False,
            "release_queued": test_case.release_queued,
            "queued": [365],
            "held": [363, 364],
        },
        arguments=("hold", shas["variant"], shas["ci"]),
    )
    assert result.returncode == 0, result.stdout + result.stderr
    assert tuple(logged(log, _REQUEUED)) == test_case.expected_requeued
