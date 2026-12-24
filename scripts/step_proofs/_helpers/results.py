"""Results written as `sqlbabel step-proofs prove` writes DuckDB's, so equal results hash alike."""

from __future__ import annotations

import json


def normalized(text: str) -> str:
    """Each non-empty line of `text`, a JSON array, rewritten compactly with text unescaped."""
    rows: list[list[object]] = [json.loads(line) for line in text.splitlines() if line.strip()]
    return "".join(
        json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n" for row in rows
    )


def failed(message: str) -> str:
    """A statement the engine refused, as the one line its results hold: `{"error": message}`."""
    return json.dumps({"error": message}, ensure_ascii=False) + "\n"
