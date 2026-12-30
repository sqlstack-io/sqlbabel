"""The trees and SQL of the code checked out, and which code that is."""

from __future__ import annotations

import json
import tempfile
from pathlib import Path
from typing import Any

from scripts.form_progress._helpers.shown import show_requirements
from scripts.form_progress.models import Requirement, Shown
from scripts.hidden_cases._helpers.command import output_of
from scripts.hidden_cases.constants import FORM_CHECK, SHOW_FORMS
from scripts.hidden_cases.exceptions import HiddenCasesError


def shown_by_checkout(*, root: Path, requirements: tuple[Requirement, ...]) -> tuple[Shown, ...]:
    """Built in an empty folder, because cargo would keep a program someone had replaced."""
    with tempfile.TemporaryDirectory() as folder:
        command: tuple[str, ...] = (
            *("cargo", "build", "--locked", "--package", FORM_CHECK),
            *("--bin", SHOW_FORMS, "--target-dir", folder, "--message-format", "json"),
        )
        for line in output_of(root=root, command=command).splitlines():
            message: dict[str, Any] = json.loads(line)
            if message.get("executable"):
                program: Path = Path(message["executable"])
                return show_requirements(program=program, requirements=requirements)
    raise HiddenCasesError(f"cargo built no {SHOW_FORMS}")


def built_from(root: Path) -> list[str]:
    """The folder of every crate in this repository that the program is built from."""
    command: tuple[str, ...] = ("cargo", "metadata", "--locked", "--format-version", "1")
    found: dict[str, Any] = json.loads(output_of(root=root, command=command))
    folders: dict[str, str] = {
        package["id"]: str(Path(package["manifest_path"]).parent.relative_to(root.resolve()))
        for package in found["packages"]
        if package["source"] is None
    }
    uses: dict[str, list[dict[str, Any]]] = {
        node["id"]: node["deps"] for node in found["resolve"]["nodes"]
    }
    waiting: list[str] = [
        package["id"] for package in found["packages"] if package["name"] == FORM_CHECK
    ]
    reached: set[str] = set()
    while waiting:
        crate: str = waiting.pop()
        if crate in folders and crate not in reached:
            reached.add(crate)
            waiting += [use["pkg"] for use in uses[crate]]
    return sorted(folders[crate] for crate in reached)
