"""Route shards load only as recorded, and a branch removes one from main only by retiring it."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.compatibility._helpers.receipts import route_controls
from scripts.compatibility.constants import ROUTE_PROFILES
from scripts.compatibility.exceptions import InputMismatch
from scripts.route_shards.constants import CONTROL_SHARDS, OBSERVATION_SHARDS, RETIRED_SHARDS_FILE
from scripts.route_shards.main.check import run_shard_check
from tests.unit.scripts.route_shards._test_types import CheckTestCase, JoinTestCase, LoadTestCase
from tests.unit.scripts.route_shards.helpers import (
    add,
    base_commit,
    controls,
    only,
    replace,
    retire,
    tree,
)


@pytest.mark.parametrize(
    "test_case",
    (
        JoinTestCase("a second shard with no observations of its own", {}, 2),
        JoinTestCase("a second shard agreeing on its one observation", {"w": "ordinary"}, 2),
    ),
    ids=lambda case: case.description,
)
def test_given_shards_when_loading_then_controls_read_every_shards_observations(
    test_case: JoinTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    tree(tmp_path)
    add(tmp_path, CONTROL_SHARDS, controls(test_case.extra_observations), ".json")
    monkeypatch.chdir(tmp_path)
    assert len(route_controls("clickhouse")[ROUTE_PROFILES["clickhouse"], "r1", "w1"]) == 1
    loaded: list[dict[str, object]] = route_controls("databricks")["p", "r", "w"]
    assert [(c["result"], c["ordinary"]) for c in loaded] == [
        ("result", "ordinary")
    ] * test_case.expected_controls, test_case.description


@pytest.mark.parametrize(
    "test_case",
    (
        LoadTestCase(
            "an observation shard edited after it was recorded",
            lambda root: only(root, OBSERVATION_SHARDS).write_bytes(b"{}\n"),
            "changed after it was recorded",
        ),
        LoadTestCase(
            "a shard not named by its digest",
            lambda root: only(root, OBSERVATION_SHARDS).rename(
                root / OBSERVATION_SHARDS / "observations.jsonl"
            ),
            "a shard is named <sha256>.jsonl",
        ),
        LoadTestCase(
            "a retired shard still present",
            lambda root: retire(root, only(root, OBSERVATION_SHARDS).stem),
            "retired in",
        ),
        LoadTestCase(
            "two control shards recording one observation differently",
            lambda root: add(root, CONTROL_SHARDS, controls({"d": "other"}), ".json"),
            "record d differently",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_tampered_shard_when_loading_then_it_is_refused(
    test_case: LoadTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    tree(tmp_path)
    test_case.tamper(tmp_path)
    monkeypatch.chdir(tmp_path)
    with pytest.raises(InputMismatch, match=test_case.expected_error):
        route_controls("databricks")


@pytest.mark.parametrize(
    "test_case",
    (
        CheckTestCase(
            "a new shard beside main's",
            lambda root: add(root, OBSERVATION_SHARDS, b"{}\n", ".jsonl"),
            0,
        ),
        CheckTestCase(
            "main's shard deleted", lambda root: only(root, OBSERVATION_SHARDS).unlink(), 1
        ),
        CheckTestCase(
            "main's control shard edited and renamed to its new digest",
            lambda root: (
                only(root, CONTROL_SHARDS).unlink(),
                add(root, CONTROL_SHARDS, controls({}), ".json"),
            ),
            1,
        ),
        CheckTestCase("main's shard re-recorded and retired", replace, 0),
        CheckTestCase("a shard main never held retired", lambda root: retire(root, "0" * 64), 1),
        CheckTestCase(
            "a retirement on main removed",
            lambda root: (root / RETIRED_SHARDS_FILE).write_text("", encoding="utf-8"),
            1,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_branch_when_checking_shards_then_main_shards_leave_only_by_retirement(
    test_case: CheckTestCase, tmp_path: Path
) -> None:
    base_commit(tmp_path)
    test_case.change(tmp_path)
    exit_code: int = run_shard_check(["--base", "HEAD", "--repository", str(tmp_path)])
    assert exit_code == test_case.expected_exit, test_case.description
