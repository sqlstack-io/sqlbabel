"""The sealed file, which never enters the repository."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
from random import Random
from typing import Any

from scripts.form_progress._helpers.read import parse_requirements
from scripts.form_progress.models import Requirement
from scripts.form_progress.types import Row
from scripts.hidden_cases._helpers.rows import hidden_rows
from scripts.hidden_cases.exceptions import HiddenCasesError
from scripts.hidden_cases.models import Sealed


def sealed_text(*, form: str, head: str, cases: str, seed: str) -> str:
    """Everything the run will use. The secret seed also salts the file's hash."""
    random: Random = Random(seed)
    requirements: tuple[Requirement, ...] = parse_requirements(cases)
    if not requirements:
        raise HiddenCasesError("cases.toml holds no cases")
    document: dict[str, Any] = {
        "form": form,
        "head": head,
        "seed": seed,
        "cases": cases,
        "rows": [hidden_rows(requirement=one, random=random) for one in requirements],
    }
    return json.dumps(document, ensure_ascii=False, indent=1) + "\n"


def read_sealed(path: Path) -> Sealed:
    """The cases of a sealed file, with the rows it holds rather than new ones."""
    content: bytes = path.read_bytes()
    document: dict[str, Any] = json.loads(content)
    return Sealed(
        digest=hashlib.sha256(content).hexdigest(),
        form=document["form"],
        requirements=parse_requirements(document["cases"]),
        rows=tuple(_rows(rows) for rows in document["rows"]),
    )


def _rows(rows: list[list[str | None]]) -> tuple[Row, ...]:
    return tuple(tuple(row) for row in rows)
