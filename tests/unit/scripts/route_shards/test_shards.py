"""Route shards load only as recorded, and a branch removes one from main only by retiring it."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.compatibility._helpers.receipts import route_controls
from scripts.compatibility.constants import ROUTE_PROFILES
from scripts.compatibility.exceptions import InputMismatch
from scripts.route_shards.constants import CONTROL_SHARDS, OBSERVATION_SHARDS, RETIRED_SHARDS_FILE
from scripts.route_shards.main.check import run_shard_check
from tests.unit.scripts.route_shards._test_types import (
    AppendTestCase,
    CheckTestCase,
    ControlTestCase,
    JoinTestCase,
    LoadTestCase,
)
from tests.unit.scripts.route_shards.helpers import (
    add,
    base_commit,
    control_twice,
    controls,
    link,
    named_twice,
    only,
    overlap,
    replace,
    retire,
    tree,
    twice,
)


@pytest.mark.parametrize(
    "test_case",
    (
        JoinTestCase(
            "a second shard holding only its own observation",
            {"w2": "ordinary"},
            (("result", "ordinary"), ("result", "ordinary")),
        ),
        JoinTestCase(
            "a second shard agreeing on an observation the first holds",
            {"w2": "ordinary", "d": "result"},
            (("result", "ordinary"), ("result", "ordinary")),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_shards_when_loading_then_controls_read_every_shards_observations(
    test_case: JoinTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    tree(tmp_path)
    add(tmp_path, CONTROL_SHARDS, controls(test_case.extra_observations, "w2"), ".json")
    monkeypatch.chdir(tmp_path)
    assert len(route_controls("clickhouse")[ROUTE_PROFILES["clickhouse"], "r1", "w1"]) == 1
    loaded: dict[tuple[str, str, str], list[dict[str, object]]] = route_controls("databricks")
    read: list[dict[str, object]] = loaded["p", "r", "w"] + loaded["p", "r", "w2"]
    assert tuple((control["result"], control["ordinary"]) for control in read) == (
        test_case.expected_reads
    ), test_case.description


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
            lambda root: add(root, CONTROL_SHARDS, controls({"d": "other"}, "w2"), ".json"),
            "record d differently",
        ),
        LoadTestCase(
            "two observation shards recording one reader and writer with other rows",
            overlap,
            "two route records disagree",
        ),
        LoadTestCase(
            "one observation shard recording one reader and writer with other rows",
            twice,
            "two route records disagree",
        ),
        LoadTestCase(
            "two control shards holding one control differently",
            lambda root: add(root, CONTROL_SHARDS, controls({}, duckdb_sql="q2"), ".json"),
            "two route records disagree on p/r/w/d",
        ),
        LoadTestCase(
            "one control shard holding one control differently",
            control_twice,
            "two route records disagree on p/r/w/d",
        ),
        LoadTestCase("a control shard naming one observation twice", named_twice, "names d twice"),
        LoadTestCase("a shard that is a symbolic link", link, "a shard is a regular file"),
        LoadTestCase(
            "a retired-shards list that is not TOML",
            lambda root: (root / RETIRED_SHARDS_FILE).write_text("[[retired", encoding="utf-8"),
            "retired-shards.toml",
        ),
        LoadTestCase(
            "a retirement whose replacement is not a digest",
            lambda root: (root / RETIRED_SHARDS_FILE).write_text(
                f'[[retired]]\ndirectory = "{CONTROL_SHARDS}"\nsha256 = "{"0" * 64}"\n'
                'reason = "re-recorded"\nreplaced_by = "the new one"\n',
                encoding="utf-8",
            ),
            "malformed entry",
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


@pytest.mark.parametrize(
    "test_case",
    (AppendTestCase("a second source observing the same rows", ([[1]], [[1]]), 2),),
    ids=lambda case: case.description,
)
def test_given_shards_agreeing_on_a_pair_when_loading_then_both_records_load(
    test_case: AppendTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    overlap(tmp_path, test_case.rows)
    monkeypatch.chdir(tmp_path)
    loaded: dict[tuple[str, str, str], list[dict[str, object]]] = route_controls("databricks")
    assert len(loaded[ROUTE_PROFILES["databricks"], "r1", "w1"]) == test_case.expected_records


@pytest.mark.parametrize(
    "test_case",
    (
        ControlTestCase(
            "a second shard adding another control of a recorded pair",
            controls({"d2": "other"}, result="d2"),
            ["other", "result"],
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_new_control_for_a_recorded_pair_when_loading_then_both_controls_load(
    test_case: ControlTestCase, tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    tree(tmp_path)
    add(tmp_path, CONTROL_SHARDS, test_case.shard, ".json")
    monkeypatch.chdir(tmp_path)
    loaded: dict[tuple[str, str, str], list[dict[str, object]]] = route_controls("databricks")
    read: list[str] = sorted(str(control["result"]) for control in loaded["p", "r", "w"])
    assert read == test_case.expected_results, test_case.description
