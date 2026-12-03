"""What a change replays and checks, the cache scope's digest, and the declared paths."""

from __future__ import annotations

from pathlib import Path

import pytest

from scripts.replay_scope._helpers.crates import crate_dirs
from scripts.replay_scope._helpers.decisions import (
    needs_code_checks,
    needs_site,
    replay_scope,
    scope_digest,
    unmatched,
)
from scripts.replay_scope._helpers.git import changed, tracked
from scripts.replay_scope.constants import FULL_REPLAY_PATHS
from tests.unit.scripts.replay_scope._test_types import (
    ChecksTestCase,
    DigestTestCase,
    RenameTestCase,
    RepositoryTestCase,
    ScopeTestCase,
)
from tests.unit.scripts.replay_scope.helpers import commit_all, committed_tree

_BINARY_DIRS: frozenset[str] = frozenset(
    {"crates/sqlbabel/", "crates/sqlbabel-convert/", "crates/sqlbabel-diagnostics/"}
)
_SITE_DIRS: frozenset[str] = frozenset({"crates/sqlbabel-convert/"})
_REPOSITORY: Path = Path(__file__).resolve().parents[4]
_PINS: str = (
    'repository = "https://example.com/evidence.git"\n'
    '[pins.snowflake]\ncommit = "' + "a" * 40 + '"\ncontent_sha256 = "' + "1" * 64 + '"\n'
    '[pins.postgres]\ncommit = "' + "a" * 40 + '"\ncontent_sha256 = "' + "1" * 64 + '"\n'
)
_POSTGRES_MOVED: str = _PINS.replace(
    '[pins.postgres]\ncommit = "' + "a" * 40 + '"\ncontent_sha256 = "' + "1" * 64,
    '[pins.postgres]\ncommit = "' + "b" * 40 + '"\ncontent_sha256 = "' + "2" * 64,
)


@pytest.mark.parametrize(
    "test_case",
    (
        ScopeTestCase(
            description="documentation and the website replay nothing",
            changed=("README.md", "website/src/content/docs/index.mdx"),
            expected_scope="none",
        ),
        ScopeTestCase(
            description="a crate the binary is not built from replays nothing",
            changed=("crates/sqlbabel-fingerprint/src/lib.rs",),
            expected_scope="none",
        ),
        ScopeTestCase(
            description="a rule in the converter replays the changed cases",
            changed=("README.md", "crates/sqlbabel-convert/src/snowflake/rules/cast.rs"),
            expected_scope="changed",
        ),
        ScopeTestCase(
            description="a directory's name alone is not inside it",
            changed=("crates/sqlbabel-convert-extra/src/lib.rs",),
            expected_scope="none",
        ),
        ScopeTestCase(
            description="the size ratchet's baseline reruns the replay's checks",
            changed=("coverage/sql-size/baseline.json",),
            expected_scope="changed",
        ),
        ScopeTestCase(
            description="another dialect's results baseline reruns the replay's checks",
            changed=("coverage/translation-postgres/results-baseline.json",),
            expected_scope="changed",
        ),
        ScopeTestCase(
            description="the replay engine replays every case",
            changed=("crates/sqlbabel-evidence/src/replay/main/replay_on_engine.rs",),
            expected_scope="full",
        ),
        ScopeTestCase(
            description="a refusal message replays the changed cases",
            changed=("crates/sqlbabel-diagnostics/src/refusals/constants.rs",),
            expected_scope="changed",
        ),
        ScopeTestCase(
            description="an error kind, which error checks read, replays every case",
            changed=("crates/sqlbabel-diagnostics/src/failures/constants.rs",),
            expected_scope="full",
        ),
        ScopeTestCase(
            description="a forced file wins over a rule change",
            changed=("crates/sqlbabel-convert/src/lib.rs", "Cargo.lock"),
            expected_scope="full",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_changed_paths_when_scoping_then_the_replay_matches_what_they_feed(
    test_case: ScopeTestCase,
) -> None:
    scope: str = replay_scope(paths=list(test_case.changed), binary_dirs=_BINARY_DIRS)
    assert scope == test_case.expected_scope


@pytest.mark.parametrize(
    "test_case",
    (
        ChecksTestCase(
            description="a docs page needs only the site",
            changed=("website/src/content/docs/index.mdx",),
            expected_code=False,
            expected_site=True,
        ),
        ChecksTestCase(
            description="the website figures need the code checks that compare them",
            changed=("website/src/data/figures.json",),
            expected_code=True,
            expected_site=True,
        ),
        ChecksTestCase(
            description="the README needs neither the code checks nor the site",
            changed=("README.md",),
            expected_code=False,
            expected_site=False,
        ),
        ChecksTestCase(
            description="a Markdown file inside a crate is code",
            changed=("crates/sqlbabel/README.md",),
            expected_code=True,
            expected_site=False,
        ),
        ChecksTestCase(
            description="a crate the engine is built from needs both",
            changed=("crates/sqlbabel-convert/src/lib.rs",),
            expected_code=True,
            expected_site=True,
        ),
        ChecksTestCase(
            description="a workflow is code",
            changed=(".github/workflows/ci.yml",),
            expected_code=True,
            expected_site=False,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_changed_paths_when_planning_checks_then_only_what_they_need_runs(
    test_case: ChecksTestCase,
) -> None:
    paths: list[str] = list(test_case.changed)
    planned: tuple[bool, bool] = (
        needs_code_checks(paths=paths),
        needs_site(paths=paths, site_dirs=_SITE_DIRS),
    )
    assert planned == (test_case.expected_code, test_case.expected_site)


@pytest.mark.parametrize(
    "test_case",
    (
        DigestTestCase(
            description="a forced file's content",
            edited="Cargo.lock",
            text="edited",
            dialect="snowflake",
            expected_changed=True,
        ),
        DigestTestCase(
            description="a file in a forced directory",
            edited="crates/sqlbabel-evidence/src/lib.rs",
            text="edited",
            dialect="snowflake",
            expected_changed=True,
        ),
        DigestTestCase(
            description="a converter file",
            edited="crates/sqlbabel-convert/src/lib.rs",
            text="edited",
            dialect="snowflake",
            expected_changed=False,
        ),
        DigestTestCase(
            description="another dialect's evidence pin",
            edited="evidence.toml",
            text=_POSTGRES_MOVED,
            dialect="snowflake",
            expected_changed=False,
        ),
        DigestTestCase(
            description="the dialect's own evidence pin",
            edited="evidence.toml",
            text=_POSTGRES_MOVED,
            dialect="postgres",
            expected_changed=True,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_an_edit_when_digesting_the_scope_then_only_forced_paths_change_it(
    tmp_path: Path, test_case: DigestTestCase
) -> None:
    root: Path = committed_tree(
        root=tmp_path,
        files={
            "Cargo.lock": "a",
            "crates/sqlbabel-evidence/src/lib.rs": "b",
            "crates/sqlbabel-convert/src/lib.rs": "c",
            "evidence.toml": _PINS,
        },
    )
    before: str = scope_digest(root=root, dialect=test_case.dialect)
    (root / test_case.edited).write_text(test_case.text)
    assert (
        scope_digest(root=root, dialect=test_case.dialect) != before
    ) == test_case.expected_changed


@pytest.mark.parametrize(
    "test_case",
    (
        RepositoryTestCase(
            description="every declared path is tracked, a file under each forces a full replay, "
            "and the binary is built from the converter and the replay but not the fingerprints",
            expected_unmatched=(),
            expected_forced_scopes=frozenset({"full"}),
            expected_binary_crates=(True, True, False),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_the_repository_when_checking_the_declared_paths_then_each_is_honoured(
    test_case: RepositoryTestCase,
) -> None:
    binary_dirs: frozenset[str] = crate_dirs(root=_REPOSITORY, packages=("sqlbabel",))
    forced_files: list[str] = [
        tracked(root=_REPOSITORY, prefixes=(prefix,))[0] for prefix in FULL_REPLAY_PATHS
    ]
    forced_scopes: frozenset[str] = frozenset(
        replay_scope(paths=[path], binary_dirs=binary_dirs) for path in forced_files
    )
    binary_crates: tuple[bool, bool, bool] = (
        "crates/sqlbabel-convert/" in binary_dirs,
        "crates/sqlbabel-evidence/" in binary_dirs,
        "crates/sqlbabel-fingerprint/" in binary_dirs,
    )
    assert (tuple(unmatched(root=_REPOSITORY)), forced_scopes, binary_crates) == (
        test_case.expected_unmatched,
        test_case.expected_forced_scopes,
        test_case.expected_binary_crates,
    )


@pytest.mark.parametrize(
    "test_case",
    (
        RenameTestCase(
            description="a file moved out of a crate into the docs lists both of its paths",
            source="crates/sqlbabel-evidence/notes.md",
            destination="docs/notes.md",
            expected_changed=("crates/sqlbabel-evidence/notes.md", "docs/notes.md"),
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_rename_when_listing_changes_then_both_paths_are_listed(
    tmp_path: Path, test_case: RenameTestCase
) -> None:
    root: Path = committed_tree(root=tmp_path, files={test_case.source: "notes"})
    (root / test_case.destination).parent.mkdir(parents=True, exist_ok=True)
    (root / test_case.source).rename(root / test_case.destination)
    commit_all(root=root)
    assert tuple(changed(root=root, base="HEAD~1")) == test_case.expected_changed
