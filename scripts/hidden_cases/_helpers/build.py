"""The program that shows trees and SQL, always built from the code checked out."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from scripts.hidden_cases._helpers.command import output_of
from scripts.hidden_cases.constants import FORM_CHECK
from scripts.hidden_cases.exceptions import HiddenCasesError


def built_program(root: Path) -> Path:
    """Where cargo says it put the program it has just built."""
    command: tuple[str, ...] = (
        *("cargo", "build", "--locked", "--package", FORM_CHECK),
        *("--bin", "show-forms", "--message-format", "json"),
    )
    for line in output_of(root=root, command=command).splitlines():
        message: dict[str, Any] = json.loads(line)
        if message.get("executable"):
            return Path(message["executable"])
    raise HiddenCasesError("cargo built no show-forms")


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
