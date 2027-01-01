"""The tree wall check over the repository's own crates, and one way round each wall."""

from __future__ import annotations

import tomllib
from pathlib import Path

import pytest

from tests.unit.scripts.tree_walls._test_types import (
    FileTestCase,
    OpenSourceTestCase,
    SourceTestCase,
    WallTestCase,
)
from tests.unit.scripts.tree_walls.helpers import (
    READER,
    REPOSITORY,
    TREE,
    WRITER,
    check,
    copy_walls,
    edit,
    link,
    remove,
)

_DEPENDENCIES: str = "[dependencies]\n"
_TREE_ENTRY: str = "sqlbabel-tree.workspace = true"
_VERSION: str = tomllib.loads((REPOSITORY / "Cargo.toml").read_text(encoding="utf-8"))["workspace"][
    "package"
]["version"]
_FORM_CHECK_LOCK: str = f'name = "sqlbabel-form-check"\nversion = "{_VERSION}"\ndependencies = [\n'


@pytest.mark.parametrize(
    "test_case",
    (
        WallTestCase(
            "a writer uses the old translation",
            f"{WRITER}/Cargo.toml",
            _DEPENDENCIES,
            f"{_DEPENDENCIES}sqlbabel-convert.workspace = true\n",
            "may not depend on sqlbabel-convert",
        ),
        WallTestCase(
            "a writer reads SQL",
            f"{WRITER}/Cargo.toml",
            _DEPENDENCIES,
            f"{_DEPENDENCIES}sqlbabel-parse.workspace = true\n",
            "may not depend on sqlbabel-parse",
        ),
        WallTestCase(
            "a reader uses another reader",
            f"{READER}/Cargo.toml",
            _DEPENDENCIES,
            f"{_DEPENDENCIES}sqlbabel-read-duckdb.workspace = true\n",
            "may not depend on sqlbabel-read-duckdb",
        ),
        WallTestCase(
            "the tree uses a package from outside",
            f"{TREE}/Cargo.toml",
            _DEPENDENCIES,
            f"{_DEPENDENCIES}regex.workspace = true\n",
            "may not depend on regex",
        ),
        WallTestCase(
            "an allowed name stands for another package",
            f"{WRITER}/Cargo.toml",
            _TREE_ENTRY,
            'sqlbabel-tree = { package = "sqlbabel-convert", path = "../sqlbabel-convert" }',
            "may only be `workspace = true`",
        ),
        WallTestCase(
            "an optional dependency",
            f"{WRITER}/Cargo.toml",
            _TREE_ENTRY,
            "sqlbabel-tree = { workspace = true, optional = true }",
            "may only be `workspace = true`",
        ),
        WallTestCase(
            "a dependency for one platform",
            f"{WRITER}/Cargo.toml",
            _DEPENDENCIES,
            f"[target.'cfg(unix)'.dependencies]\nsqlbabel-convert.workspace = true\n{_DEPENDENCIES}",
            "[target] is not allowed",
        ),
        WallTestCase(
            "a dependency for tests",
            f"{WRITER}/Cargo.toml",
            _DEPENDENCIES,
            f"[dev-dependencies]\nsqlbabel-convert.workspace = true\n{_DEPENDENCIES}",
            "[dev-dependencies] is not allowed",
        ),
        WallTestCase(
            "a dependency for a build script",
            f"{WRITER}/Cargo.toml",
            _DEPENDENCIES,
            f"[build-dependencies]\nsqlbabel-convert.workspace = true\n{_DEPENDENCIES}",
            "[build-dependencies] is not allowed",
        ),
        WallTestCase(
            "a library built from another crate's source",
            f"{WRITER}/Cargo.toml",
            _DEPENDENCIES,
            f'[lib]\npath = "../sqlbabel-convert/src/lib.rs"\n{_DEPENDENCIES}',
            "[lib] is not allowed",
        ),
        WallTestCase(
            "a build script named in the manifest",
            f"{WRITER}/Cargo.toml",
            "publish = false",
            'publish = false\nbuild = "../../build.rs"',
            "package.build is not allowed",
        ),
        WallTestCase(
            "a renamed package",
            f"{WRITER}/Cargo.toml",
            'name = "sqlbabel-write-databricks"',
            'name = "sqlbabel-write-other"',
            "the package is named 'sqlbabel-write-other'",
        ),
        WallTestCase(
            "a crate that drops the workspace's lints",
            f"{WRITER}/Cargo.toml",
            "[lints]\nworkspace = true",
            "",
            "must use the workspace's lints",
        ),
        WallTestCase(
            "a build script found by its name",
            f"{WRITER}/build.rs",
            "",
            "fn main() {}",
            "build.rs is not Rust source under src/",
        ),
        WallTestCase(
            "a program beside the library",
            f"{WRITER}/src/bin/other.rs",
            "",
            "fn main() {}",
            "would build as its own program",
        ),
        WallTestCase(
            "saved answers beside the source",
            f"{WRITER}/src/recipes/answers.json",
            "",
            "{}",
            "answers.json is not Rust source",
        ),
        WallTestCase(
            "a writer for a warehouse nobody listed",
            "Cargo.lock",
            'name = "sqlbabel-tree"',
            'name = "sqlbabel-write-oracle"\nversion = "1.0.0"\n[[package]]\nname = "sqlbabel-tree"',
            "sqlbabel-write-oracle is named like a walled crate but is not one",
        ),
        WallTestCase(
            "a second package under a reader's name, outside the workspace",
            "Cargo.lock",
            'name = "sqlbabel-tree"',
            'name = "sqlbabel-read-duckdb"\nversion = "0.0.0"\ndependencies = ["sqlbabel-tree"]\n'
            '[[package]]\nname = "sqlbabel-tree"',
            "sqlbabel-read-duckdb must be one package, from this workspace",
        ),
        WallTestCase(
            "a published package under a writer's name",
            "Cargo.lock",
            'name = "sqlbabel-write-duckdb"\n',
            'name = "sqlbabel-write-duckdb"\nsource = "registry+https://example.com"\n',
            "sqlbabel-write-duckdb must be one package, from this workspace",
        ),
        WallTestCase(
            "a writer's name in another folder",
            "crates/sqlbabel-tree/Cargo.toml",
            'name = "sqlbabel-tree"',
            'name = "sqlbabel-write-test"',
            "sqlbabel-write-test must be in crates/sqlbabel-write-test",
        ),
        WallTestCase(
            "workspace members found by pattern",
            "Cargo.toml",
            '    "crates/sqlbabel-tree",\n',
            '    "crates/sqlbabel-tree",\n    "more/*",\n',
            "more/* is a pattern",
        ),
        WallTestCase(
            "a product crate brings its own recipes",
            "Cargo.lock",
            'name = "sqlbabel-tokenize"',
            'name = "other"\nversion = "1.0.0"\ndependencies = ["sqlbabel-tree"]\n'
            '[[package]]\nname = "sqlbabel-tokenize"',
            "other uses sqlbabel-tree; only sqlbabel-write may write SQL",
        ),
        WallTestCase(
            "a product crate uses the form check",
            "Cargo.lock",
            'name = "sqlbabel-tokenize"',
            'name = "other"\nversion = "1.0.0"\ndependencies = ["sqlbabel-form-check"]\n'
            '[[package]]\nname = "sqlbabel-tokenize"',
            "other uses sqlbabel-form-check, which is only for checks",
        ),
        WallTestCase(
            "the form check uses a writer",
            "Cargo.lock",
            _FORM_CHECK_LOCK,
            f'{_FORM_CHECK_LOCK} "sqlbabel-write-duckdb",\n',
            "sqlbabel-form-check uses sqlbabel-write-duckdb",
        ),
        WallTestCase(
            "a crate left out of the workspace",
            "Cargo.toml",
            '    "crates/sqlbabel-write-databricks",\n',
            "",
            "sqlbabel-write-databricks is not a workspace member",
        ),
        WallTestCase(
            "the workspace points the tree elsewhere",
            "Cargo.toml",
            'path = "crates/sqlbabel-tree"',
            'path = "crates/sqlbabel-convert"',
            "must point sqlbabel-tree at crates/sqlbabel-tree",
        ),
        WallTestCase(
            "the workspace renames the parser",
            "Cargo.toml",
            'path = "crates/sqlbabel-parse"',
            'path = "crates/sqlbabel-parse", package = "sqlbabel-convert"',
            "must point sqlbabel-parse at crates/sqlbabel-parse",
        ),
        WallTestCase(
            "a patched package",
            "Cargo.toml",
            "[workspace.package]",
            '[patch.crates-io]\nserde = { path = "crates/sqlbabel-convert" }\n[workspace.package]',
            "[patch] can swap one crate for another",
        ),
        WallTestCase(
            "cargo settings that replace a package",
            ".cargo/config.toml",
            "[env]",
            'paths = ["crates/sqlbabel-convert"]\n[env]',
            "paths can change what is built",
        ),
        WallTestCase(
            "the parser crate reaches the old translation",
            "Cargo.lock",
            'name = "sqlbabel-tree"\nversion = "',
            'name = "sqlbabel-tree"\ndependencies = ["sqlbabel-parse", "sqlbabel-convert"]\nversion = "',
            "sqlbabel-read-snowflake reaches sqlbabel-convert",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_way_round_the_manifests_when_checked_then_it_fails(
    test_case: WallTestCase, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    copy_walls(tmp_path)
    edit(root=tmp_path, path=test_case.path, old=test_case.old, new=test_case.new)
    assert check(tmp_path) == 1
    assert test_case.expected_fragment in capsys.readouterr().err


@pytest.mark.parametrize(
    "test_case",
    (
        SourceTestCase(
            "another crate's file as a module",
            WRITER,
            '#[path = "../../sqlbabel-convert/src/lib.rs"]\nmod old;',
            "`path =` can load",
        ),
        SourceTestCase(
            "the same behind a condition and a comment",
            WRITER,
            '#[cfg_attr(all(), path /* x */\n = "../old.rs")]\nmod old;',
            "`path =` can load",
        ),
        SourceTestCase(
            "a file one folder up", WRITER, '#[path = "../old.rs"]\nmod old;', "`path =` can load"
        ),
        SourceTestCase("included source", READER, 'include!("../../a.rs");', "`include` reads"),
        SourceTestCase(
            "included text", WRITER, 'const A: &str = include_str!("a");', "`include` reads"
        ),
        SourceTestCase(
            "included bytes", WRITER, 'const A: &[u8] = include_bytes ! ("a");', "`include` reads"
        ),
        SourceTestCase(
            "a value from the build", WRITER, 'const A: &str = env!("ANSWERS");', "`env` reads"
        ),
        SourceTestCase("a macro", WRITER, "macro_rules! m { () => {} }", "a macro can hide"),
        SourceTestCase("linked code", READER, "extern crate alloc as a;", "`extern` links"),
        SourceTestCase(
            "recipe text built at run time",
            WRITER,
            'fn f() -> &\'static str { String::from("x").leak() }',
            "`leak` turns",
        ),
        SourceTestCase("a file read", READER, "use std::fs;", "write `std::` and one of"),
        SourceTestCase("a file read in a list", READER, "use std::{fs};", "write `std::` and one"),
        SourceTestCase("std renamed", READER, "use std as s;", "write `std::` and one of"),
        SourceTestCase(
            "a writer names the tree's values",
            WRITER,
            "use sqlbabel_tree::tree::models::Node;",
            "write `sqlbabel_tree::` and one of operations, writing::models",
        ),
        SourceTestCase(
            "a writer names them through a list",
            WRITER,
            "use sqlbabel_tree::{tree};",
            "write `sqlbabel_tree::` and one of",
        ),
        SourceTestCase(
            "a writer emits SQL itself",
            WRITER,
            "use sqlbabel_tree::writing::main::write_sql::write_sql;",
            "write `sqlbabel_tree::` and one of",
        ),
        SourceTestCase(
            "a reader writes SQL",
            READER,
            "use sqlbabel_tree::writing::models::Piece;",
            "write `sqlbabel_tree::` and one of operations, tree",
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_source_that_reaches_out_when_checked_then_it_fails(
    test_case: SourceTestCase, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    copy_walls(tmp_path)
    edit(root=tmp_path, path=f"{test_case.crate}/src/more.rs", old="", new=test_case.source)
    assert check(tmp_path) == 1
    assert test_case.expected_fragment in capsys.readouterr().err


@pytest.mark.parametrize(
    "test_case",
    (
        OpenSourceTestCase("the repository as it is", WRITER, "", 0),
        OpenSourceTestCase(
            "a writer names operations and recipe parts",
            WRITER,
            "use sqlbabel_tree::operations::models::Operation;\n"
            "use sqlbabel_tree::writing::models::Piece;\nuse std::fmt;\n",
            0,
        ),
        OpenSourceTestCase(
            "a reader builds a tree",
            READER,
            "use sqlbabel_tree::tree::models::Node;\nfn same(path: u8) -> bool { path == 1 }\n",
            0,
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_source_inside_the_walls_when_checked_then_it_passes(
    test_case: OpenSourceTestCase, tmp_path: Path
) -> None:
    copy_walls(tmp_path)
    edit(root=tmp_path, path=f"{test_case.crate}/src/more.rs", old="", new=test_case.source)
    assert check(tmp_path) == test_case.expected_exit


@pytest.mark.parametrize(
    "test_case",
    (
        FileTestCase(
            "a missing crate", (WRITER,), (), "crates/sqlbabel-write-databricks/src/lib.rs"
        ),
        FileTestCase(
            "a crate that is a link elsewhere",
            (WRITER,),
            (WRITER,),
            "sqlbabel-write-databricks is missing",
        ),
        FileTestCase(
            "a file that is a link elsewhere", (), (f"{WRITER}/src/old.rs",), "src/old.rs is a link"
        ),
    ),
    ids=lambda case: case.description,
)
def test_given_a_missing_or_linked_file_when_checked_then_it_fails(
    test_case: FileTestCase, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    copy_walls(tmp_path)
    remove(root=tmp_path, paths=test_case.removed)
    link(root=tmp_path, paths=test_case.linked)
    assert check(tmp_path) == 1
    assert test_case.expected_fragment in capsys.readouterr().err
