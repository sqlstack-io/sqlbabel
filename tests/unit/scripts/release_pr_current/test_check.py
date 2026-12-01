from pathlib import Path

import pytest

from scripts.release_pr_current.main.check import run_release_pr_current_check
from tests.unit.scripts.release_pr_current._test_types import ReleasePrCurrentTestCase
from tests.unit.scripts.release_pr_current.helpers import (
    HistoryCommit,
    build_history,
    release_commit,
    unlisted_shas,
)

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
_FORMAT: HistoryCommit = HistoryCommit(
    label="format",
    message=(
        "feat!: read only results files of the current format (#362)\n\n"
        "BREAKING CHANGE: results files of earlier formats must be re-recorded."
    ),
    files=(("crates/verify/results.rs", "format\n"),),
)
_PARALLEL: HistoryCommit = HistoryCommit(
    label="parallel",
    message="perf(verify): replay recorded cases in parallel (#363)",
    files=(("crates/verify/replay.rs", "parallel\n"),),
)
_DOCS: HistoryCommit = HistoryCommit(
    label="docs",
    message="docs: fix a link (#364)",
    files=(("docs/links.md", "link\n"),),
)
_WEBSITE: HistoryCommit = HistoryCommit(
    label="website",
    message="feat(website): a new landing page (#365)",
    files=(("website/index.md", "landing\n"),),
)

_HIDDEN_BREAKING: HistoryCommit = HistoryCommit(
    label="hidden_breaking",
    message="refactor(verify)!: rename the results reader's options (#372)",
    files=(("crates/verify/options.rs", "options\n"),),
)
_MANIFEST_SYNC: HistoryCommit = HistoryCommit(
    label="manifest_sync",
    message="chore: sync the release manifest after a revert (#366)",
    files=((".release-please-manifest.json", '{".": "0.43.1"}'),),
)
_EMPTY: HistoryCommit = HistoryCommit(
    label="empty", message="perf: an empty squash (#368)", files=()
)
_RELEASE_AS: HistoryCommit = HistoryCommit(
    label="release_as",
    message="docs: pin the next version (#369)\n\nRelease-As: 0.44.0",
    files=(("docs/version.md", "0.44.0\n"),),
)
_RELEASE_AS_NEXT: HistoryCommit = HistoryCommit(
    label="release_as_next",
    message="docs: no version to pin yet (#371)\n\nRelease-As: next",
    files=(("docs/next.md", "next\n"),),
)
_MENTIONS_BREAKING: HistoryCommit = HistoryCommit(
    label="mentions_breaking",
    message="docs: explain when a BREAKING CHANGE: footer applies (#370)",
    files=(("docs/footers.md", "footers\n"),),
)


@pytest.mark.parametrize(
    "test_case",
    [
        ReleasePrCurrentTestCase(
            description="a release generated before a feat! and a perf landed on main",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _FORMAT, _PARALLEL, release_commit("variant")),
            base="parallel",
            expected_unlisted=("format", "parallel"),
            expected_exit_code=1,
        ),
        ReleasePrCurrentTestCase(
            description="a group holding only a release that lists every releasable commit",
            commits=(
                _PREVIOUS_RELEASE,
                _VARIANT,
                _FORMAT,
                _PARALLEL,
                release_commit("variant", "format", "parallel"),
            ),
            base="parallel",
            expected_unlisted=(),
            expected_exit_code=0,
        ),
        ReleasePrCurrentTestCase(
            description="a pull request queued ahead of the release in the same group",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _PARALLEL, release_commit("variant")),
            base="variant",
            expected_unlisted=("parallel",),
            expected_exit_code=1,
        ),
        ReleasePrCurrentTestCase(
            description="hidden types and excluded paths need no changelog entry",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _DOCS, _WEBSITE, release_commit("variant")),
            base="website",
            expected_unlisted=(),
            expected_exit_code=0,
        ),
        ReleasePrCurrentTestCase(
            description="a breaking change of a hidden type needs an entry",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _HIDDEN_BREAKING, release_commit("variant")),
            base="hidden_breaking",
            expected_unlisted=("hidden_breaking",),
            expected_exit_code=1,
        ),
        ReleasePrCurrentTestCase(
            description="a manifest edit without a changelog is not a release",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _MANIFEST_SYNC, release_commit("variant")),
            base="variant",
            expected_unlisted=(),
            expected_exit_code=0,
        ),
        ReleasePrCurrentTestCase(
            description="an empty releasable squash needs an entry, a breaking mention does not",
            commits=(
                _PREVIOUS_RELEASE,
                _VARIANT,
                _EMPTY,
                _MENTIONS_BREAKING,
                _RELEASE_AS_NEXT,
                release_commit("variant"),
            ),
            base="variant",
            expected_unlisted=("empty",),
            expected_exit_code=1,
        ),
        ReleasePrCurrentTestCase(
            description="a hidden type with a Release-As footer needs an entry",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _RELEASE_AS, release_commit("variant")),
            base="release_as",
            expected_unlisted=("release_as",),
            expected_exit_code=1,
        ),
        ReleasePrCurrentTestCase(
            description="a group without a release commit",
            commits=(_PREVIOUS_RELEASE, _VARIANT, _FORMAT),
            base="variant",
            expected_unlisted=(),
            expected_exit_code=0,
        ),
    ],
    ids=lambda case: case.description,
)
def test_given_a_merge_group_when_checking_the_release_then_unlisted_releasable_commits_fail(
    tmp_path: Path, test_case: ReleasePrCurrentTestCase
) -> None:
    shas: dict[str, str] = build_history(repo=tmp_path, commits=test_case.commits)
    head: str = shas[test_case.commits[-1].label]

    unlisted: list[str] = unlisted_shas(repo=tmp_path, base=shas[test_case.base], head=head)
    exit_code: int = run_release_pr_current_check(
        ["--repo", str(tmp_path), "--base", shas[test_case.base], "--head", head]
    )

    assert unlisted == sorted(shas[label] for label in test_case.expected_unlisted)
    assert exit_code == test_case.expected_exit_code
