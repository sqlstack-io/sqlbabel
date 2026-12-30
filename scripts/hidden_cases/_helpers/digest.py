"""Hashes that show whether two runs were the same."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

from scripts.form_progress.constants import WAREHOUSES
from scripts.form_progress.models import Shown


def made_digest(shown: tuple[Shown, ...]) -> str:
    """Every tree, all the SQL, and each difference and refusal in it."""
    made: list[object] = [[one.tree, one.unread, one.written] for one in shown]
    return hashlib.sha256(json.dumps(made, sort_keys=True).encode()).hexdigest()


def answers_digest(directory: Path) -> str:
    """Every warehouse's answer file, byte for byte."""
    found: list[str] = []
    for name in WAREHOUSES:
        path: Path = directory / f"{name}.json"
        content: bytes = path.read_bytes() if path.is_file() else b""
        found.append(hashlib.sha256(content).hexdigest())
    return hashlib.sha256("".join(found).encode()).hexdigest()
