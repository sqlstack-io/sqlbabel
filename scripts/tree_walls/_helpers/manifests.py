"""What each walled crate's manifest, the workspace and the lock file let it depend on."""

from __future__ import annotations

import tomllib
from pathlib import Path
from typing import Any

from scripts.tree_walls.constants import (
    CARGO_ENVIRONMENT_KEYS,
    CARGO_SETTINGS,
    CARGO_SETTINGS_KEYS,
    CHECK_CRATE,
    CHECK_DIRECTORY,
    CRATES_DIRECTORY,
    DEPENDENCY_KEYS,
    FRONT_CRATE,
    FRONT_DEPENDENCIES,
    LOCK_FILE,
    MANIFEST,
    MANIFEST_TABLES,
    PACKAGE_KEYS,
    PARSER_CRATES,
    PARSER_PREFIX,
    PATTERN_CHARACTERS,
    PRODUCT_PREFIX,
    REPLACING_TABLES,
    SOURCE_KEY,
    TREE_CRATE,
    WALLED_NAMES,
    WORKSPACE_DEPENDENCY_KEYS,
)
from scripts.tree_walls.models import WalledCrate


def manifest_problems(*, root: Path, crate: WalledCrate) -> list[str]:
    """Every entry of the crate's manifest beyond its details and its allowed dependencies."""
    path: Path = root / CRATES_DIRECTORY / crate.name / MANIFEST
    if not path.is_file():
        return [f"{crate.name} has no {MANIFEST}"]
    manifest: dict[str, Any] = _toml(path)
    package: dict[str, Any] = manifest.get("package", {})
    dependencies: dict[str, Any] = manifest.get("dependencies", {})
    problems: list[str] = [
        f"[{table}] is not allowed" for table in sorted(manifest.keys() - MANIFEST_TABLES)
    ]
    problems += [f"package.{key} is not allowed" for key in sorted(package.keys() - PACKAGE_KEYS)]
    if package.get("name") != crate.name:
        problems.append(f"the package is named {package.get('name')!r}")
    if manifest.get("lints") != {"workspace": True}:
        problems.append("it must use the workspace's lints")
    problems += [
        f"it may not depend on {name}" for name in sorted(dependencies.keys() - crate.dependencies)
    ]
    problems += [
        f"the dependency on {name} may only be `workspace = true`, with features"
        for name, entry in sorted(dependencies.items())
        if not _plain_dependency(entry)
    ]
    return [f"{crate.name}: {problem}" for problem in problems]


def workspace_problems(*, root: Path, crates: tuple[WalledCrate, ...]) -> list[str]:
    """Walled crates the workspace leaves out, and any way it swaps one crate for another."""
    manifest: dict[str, Any] = _toml(root / MANIFEST)
    workspace: dict[str, Any] = manifest["workspace"]
    shared: dict[str, Any] = workspace["dependencies"]
    problems: list[str] = [
        f"{crate.name} is not a workspace member"
        for crate in crates
        if f"{CRATES_DIRECTORY}/{crate.name}" not in workspace["members"]
        or f"{CRATES_DIRECTORY}/{crate.name}" in workspace.get("exclude", [])
    ]
    problems += [
        f"[{table}] can swap one crate for another"
        for table in REPLACING_TABLES
        if table in manifest
    ]
    used: frozenset[str] = frozenset().union(*(crate.dependencies for crate in crates))
    problems += [
        f"the workspace must point {name} at {CRATES_DIRECTORY}/{name}, with only a version"
        for name in sorted(used)
        if not _own_folder(name=name, entry=shared.get(name))
    ]
    return [f"{MANIFEST}: {problem}" for problem in problems] + _settings_problems(root=root)


def package_problems(*, root: Path, crates: tuple[WalledCrate, ...]) -> list[str]:
    """Packages named like a walled crate that are not one, and crates that go round the front."""
    names: frozenset[str] = frozenset(crate.name for crate in crates)
    packages: list[dict[str, Any]] = _toml(root / LOCK_FILE)["package"]
    problems: list[str] = []
    for walled in sorted(names):
        sources: list[object] = [
            package.get(SOURCE_KEY) for package in packages if package["name"] == walled
        ]
        if sources != [None]:
            problems.append(f"{LOCK_FILE}: {walled} must be one package, from this workspace")
    for package in packages:
        name: str = package["name"]
        if name in names:
            continue
        if name.startswith(WALLED_NAMES):
            problems.append(f"{LOCK_FILE}: {name} is named like a walled crate but is not one")
        used: set[str] = {entry.split()[0] for entry in package.get("dependencies", [])}
        if CHECK_CRATE in used:
            problems.append(f"{LOCK_FILE}: {name} uses {CHECK_CRATE}, which is only for checks")
        if name == CHECK_CRATE and package.get(SOURCE_KEY) is None:
            used.discard(TREE_CRATE)
        problems += [
            f"{LOCK_FILE}: {name} uses {crate}; only {FRONT_CRATE} may write SQL from the tree"
            for crate in sorted(used & FRONT_DEPENDENCIES)
        ]
    for member in _toml(root / MANIFEST)["workspace"]["members"]:
        if PATTERN_CHARACTERS & set(member):
            problems.append(f"{MANIFEST}: name each workspace member; {member} is a pattern")
            continue
        path: Path = root / member / MANIFEST
        packaged: str = _toml(path)["package"]["name"] if path.is_file() else ""
        if packaged.startswith(WALLED_NAMES) and member != f"{CRATES_DIRECTORY}/{packaged}":
            problems.append(f"{member}: {packaged} must be in {CRATES_DIRECTORY}/{packaged}")
        if packaged == CHECK_CRATE and member != CHECK_DIRECTORY:
            problems.append(f"{member}: {packaged} must be in {CHECK_DIRECTORY}")
    return problems


def reach_problems(*, root: Path, crates: tuple[WalledCrate, ...]) -> list[str]:
    """Product crates the lock file lets a walled crate reach, through any number of others."""
    dependencies: dict[str, set[str]] = {}
    outside: set[str] = set()
    for package in _toml(root / LOCK_FILE)["package"]:
        name: str = package["name"]
        dependencies.setdefault(name, set()).update(
            entry.split()[0] for entry in package.get("dependencies", [])
        )
        if package.get(SOURCE_KEY) is not None:
            outside.add(name)
    problems: list[str] = []
    for crate in crates:
        if crate.name not in dependencies:
            problems.append(f"{crate.name} is not in it")
            continue
        reached: set[str] = _reached(start=crate.name, dependencies=dependencies)
        problems += [
            f"{crate.name} reaches {name}"
            for name in sorted(reached - {crate.name})
            if name.startswith(PRODUCT_PREFIX)
            and (name in outside or not _open_to(crate=crate, name=name))
        ]
    return [f"{LOCK_FILE}: {problem}" for problem in problems]


def _settings_problems(*, root: Path) -> list[str]:
    """Cargo settings beyond the ones the Python module needs, since they can redirect a build."""
    problems: list[str] = []
    for name in CARGO_SETTINGS:
        path: Path = root / name
        if not path.is_file():
            continue
        settings: dict[str, Any] = _toml(path)
        unknown: set[str] = set(settings.keys() - CARGO_SETTINGS_KEYS)
        unknown |= settings.get("env", {}).keys() - CARGO_ENVIRONMENT_KEYS
        problems += [f"{name}: {key} can change what is built" for key in sorted(unknown)]
    return problems


def _plain_dependency(entry: object) -> bool:
    return (
        isinstance(entry, dict)
        and entry.get("workspace") is True
        and entry.keys() <= DEPENDENCY_KEYS
    )


def _own_folder(*, name: str, entry: object) -> bool:
    return (
        isinstance(entry, dict)
        and entry.get("path") == f"{CRATES_DIRECTORY}/{name}"
        and entry.keys() <= WORKSPACE_DEPENDENCY_KEYS
    )


def _open_to(*, crate: WalledCrate, name: str) -> bool:
    """Whether the crate may use `name`, or a parser crate it may use can."""
    parses: bool = bool(crate.dependencies & PARSER_CRATES)
    return name in crate.dependencies or (
        parses and (name in PARSER_CRATES or name.startswith(PARSER_PREFIX))
    )


def _reached(*, start: str, dependencies: dict[str, set[str]]) -> set[str]:
    reached: set[str] = set()
    waiting: list[str] = [start]
    while waiting:
        name: str = waiting.pop()
        if name not in reached:
            reached.add(name)
            waiting.extend(dependencies.get(name, ()))
    return reached


def _toml(path: Path) -> dict[str, Any]:
    return tomllib.loads(path.read_text(encoding="utf-8"))
