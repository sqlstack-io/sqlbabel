"""The warehouse queries a step proof's prover wrote, in the order a run sends them."""

from __future__ import annotations

import re
from pathlib import Path

from scripts.step_proofs.constants import QUERY_PATTERN, QUERY_SUFFIX


def proof_queries(directory: Path) -> list[Path]:
    """The writer's query, then each mutation's in number order, each before its guard rows'."""
    ordered: list[tuple[tuple[int, int], Path]] = []
    for path in directory.glob(f"*{QUERY_SUFFIX}"):
        found: re.Match[str] | None = re.fullmatch(QUERY_PATTERN, path.name)
        if found is not None:
            key: tuple[int, int] = (int(found["mutation"] or -1), int(found["guard"] or -1))
            ordered.append((key, path))
    return [path for _, path in sorted(ordered)]
