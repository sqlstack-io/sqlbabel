"""Build a git history with Release Please commits for the freshness check's tests."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

from scripts.release_pr_current._helpers.history import release_commits, unlisted_commits

REPOSITORY_ROOT: Path = Path(__file__).resolve().parents[4]

CONFIG: str = json.dumps(
    {
        "changelog-sections": [
            {"type": "feat", "section": "Features"},
            {"type": "perf", "section": "Performance Improvements"},
            {"type": "docs", "section": "Documentation", "hidden": True},
        ],
        "packages": {".": {"exclude-paths": ["website"]}},
    }
)


@dataclass(frozen=True)
class HistoryCommit:
    """One commit: a label later files refer to as `<label>`, its message, and its files."""

    label: str
    message: str
    files: tuple[tuple[str, str], ...]


def release_commit(*listed: str) -> HistoryCommit:
    """The 0.44.0 release commit, whose changelog links the commits labelled `listed`."""
    links: str = "".join(f"* ([<{label}>])\n" for label in listed)
    return HistoryCommit(
        label="release_0_44",
        message="chore(main): release 0.44.0 (#367)",
        files=(
            (".release-please-manifest.json", '{".": "0.44.0"}'),
            ("CHANGELOG.md", f"{links}0.43.0\n"),
        ),
    )


def build_history(*, repo: Path, commits: tuple[HistoryCommit, ...]) -> dict[str, str]:
    """Commit each entry in order and return each label's full SHA."""
    _git(repo, ("init", "-q", "-b", "main"))
    _ = (repo / "release-please-config.json").write_text(CONFIG, encoding="utf-8")
    shas: dict[str, str] = {}
    for commit in commits:
        for path, text in commit.files:
            target: Path = repo / path
            target.parent.mkdir(parents=True, exist_ok=True)
            _ = target.write_text(_with_shas(text, shas), encoding="utf-8")
        _git(repo, ("add", "-A"))
        _git(repo, ("commit", "-q", "--allow-empty", "-m", commit.message))
        shas[commit.label] = _git(repo, ("rev-parse", "HEAD")).strip()
    return shas


def unlisted_shas(*, repo: Path, base: str, head: str) -> list[str]:
    """Every unlisted commit's SHA across the release commits in `base..head`, sorted."""
    shas: list[str] = []
    for release in release_commits(repo=repo, base=base, head=head):
        shas.extend(commit.sha for commit in unlisted_commits(repo=repo, release=release))
    return sorted(shas)


def _with_shas(text: str, shas: dict[str, str]) -> str:
    for label, sha in shas.items():
        text = text.replace(f"<{label}>", sha)
    return text


def _git(repo: Path, arguments: tuple[str, ...]) -> str:
    return subprocess.run(
        [
            "git",
            "-C",
            str(repo),
            "-c",
            "user.name=Release Bot",
            "-c",
            "user.email=bot@example.com",
            *arguments,
        ],
        check=True,
        capture_output=True,
        text=True,
    ).stdout


# Stands in for gh in release_freeze.sh's tests: answers each call from the JSON state file
# FAKE_GH_STATE, logs it to FAKE_GH_LOG, and applies --jq with jq as gh does. The release pull
# request is `release`, queued when `release_queued`; each pull request in `queued` is in the merge
# queue, and each in `held` carries release-freeze.
_FAKE_GH: str = r"""
import json, os, re, subprocess, sys

arguments = sys.argv[1:]
command = " ".join(arguments)
with open(os.environ["FAKE_GH_LOG"], "a", encoding="utf-8") as log:
    log.write(command + "\n")
with open(os.environ["FAKE_GH_STATE"], encoding="utf-8") as handle:
    state = json.load(handle)
reply = None
if arguments[:2] == ["pr", "list"]:
    reply = [{"number": state["release"], "isDraft": state["release_draft"]}]
elif arguments[:2] == ["api", "graphql"] and "dequeuePullRequest" in command:
    reply = {"data": {"dequeuePullRequest": {"clientMutationId": None}}}
elif arguments[:2] == ["api", "graphql"] and "autorelease: pending" in command:
    nodes = [{"isInMergeQueue": state["release_queued"]}]
    reply = {"data": {"repository": {"pullRequests": {"nodes": nodes}}}}
elif arguments[:2] == ["api", "graphql"]:
    number = int(re.search(r"number=(\d+)", command).group(1))
    pull_request = {"id": f"PR_{number}", "isInMergeQueue": number in state["queued"]}
    reply = {"data": {"repository": {"pullRequest": pull_request}}}
elif arguments[0] == "api" and "--method" not in arguments:
    route = re.search(r"repos/\S+", command).group(0)
    if "/issues" in route:
        reply = [{"number": number, "pull_request": {}} for number in state["held"]]
    else:
        number = route.rsplit("/", 1)[1]
        reply = {"head": {"sha": f"head-{number}"}, "draft": False}
if reply is not None and "--jq" in arguments:
    filter_ = arguments[arguments.index("--jq") + 1]
    sys.stdout.write(
        subprocess.run(
            ["jq", "-r", filter_], input=json.dumps(reply), capture_output=True, text=True,
            check=True,
        ).stdout
    )
elif reply is not None:
    sys.stdout.write(json.dumps(reply))
"""


def run_freeze(
    *, repo: Path, bin_dir: Path, state: dict[str, object], arguments: tuple[str, ...]
) -> tuple[subprocess.CompletedProcess[str], str]:
    """Run release_freeze.sh in `repo` against GitHub in `state`; return it and gh's call log."""
    bin_dir.mkdir(exist_ok=True)
    gh: Path = bin_dir / "gh"
    _ = gh.write_text(f"#!{sys.executable}\n{_FAKE_GH}", encoding="utf-8")
    gh.chmod(0o755)
    python: Path = bin_dir / "python3"
    _ = python.write_text(f'#!/bin/sh\nexec "{sys.executable}" "$@"\n', encoding="utf-8")
    python.chmod(0o755)
    state_file: Path = bin_dir / "state.json"
    log: Path = bin_dir / "gh.log"
    _ = state_file.write_text(json.dumps(state), encoding="utf-8")
    _ = log.write_text("", encoding="utf-8")
    result: subprocess.CompletedProcess[str] = subprocess.run(
        ["bash", str(REPOSITORY_ROOT / "scripts" / "release_freeze.sh"), *arguments],
        cwd=repo,
        env=os.environ
        | {
            "PATH": f"{bin_dir}{os.pathsep}{os.environ['PATH']}",
            "PYTHONPATH": str(REPOSITORY_ROOT),
            "GH_TOKEN": "token",
            "GITHUB_REPOSITORY": "example/sqlbabel",
            "GITHUB_STEP_SUMMARY": str(bin_dir / "summary.md"),
            "FAKE_GH_STATE": str(state_file),
            "FAKE_GH_LOG": str(log),
        },
        capture_output=True,
        text=True,
        check=False,
        timeout=60,
    )
    return result, log.read_text(encoding="utf-8")


def logged(log: str, pattern: str) -> list[str]:
    """What each gh call matching `pattern` captured, sorted."""
    return sorted(re.findall(pattern, log, flags=re.MULTILINE))
