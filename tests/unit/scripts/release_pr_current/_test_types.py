from dataclasses import dataclass

from tests.unit.scripts.release_pr_current.helpers import HistoryCommit


@dataclass(frozen=True)
class ReleasePrCurrentTestCase:
    """Main's history, where the merge group starts, and the commits its release must list."""

    description: str
    commits: tuple[HistoryCommit, ...]
    base: str
    expected_unlisted: tuple[str, ...]
    expected_exit_code: int


@dataclass(frozen=True)
class HoldAheadTestCase:
    """Main's history, where the release pull request's merge group starts, the pull requests in
    the queue, and which of them its hold labels and takes out of the queue."""

    description: str
    commits: tuple[HistoryCommit, ...]
    base: str
    release_draft: bool
    expected_held: tuple[str, ...]
    queued: tuple[int, ...] = (363, 364, 365, 367)


@dataclass(frozen=True)
class RequeueTestCase:
    """Held pull requests, whether the release pull request is queued, and which go back."""

    description: str
    release_queued: bool
    expected_requeued: tuple[str, ...]
