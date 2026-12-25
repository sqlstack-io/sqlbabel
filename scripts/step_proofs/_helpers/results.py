"""Results written as `sqlbabel step-proofs prove` writes DuckDB's, so equal results hash alike."""

from __future__ import annotations

import hashlib
import json

from scripts.step_proofs.models import Ran


def normalized(text: str) -> str:
    """Each non-empty line of `text`, a JSON array or error line, rewritten compactly.

    Text stays unescaped. Only a newline ends a line, as an error may quote U+2028.
    """
    rows: list[list[object]] = [json.loads(line) for line in text.split("\n") if line.strip()]
    return "".join(
        json.dumps(row, ensure_ascii=False, separators=(",", ":")) + "\n" for row in rows
    )


def failed(message: str) -> str:
    """A statement the engine refused, as the one line its results hold: `{"error": message}`."""
    return json.dumps({"error": message}, ensure_ascii=False) + "\n"


def error_of(text: str) -> object:
    """The engine's error when `text` is the one error line of a failed statement, else None."""
    lines: list[str] = [line for line in text.split("\n") if line.strip()]
    if len(lines) != 1 or not lines[0].lstrip().startswith("{"):
        return None
    row: object = json.loads(lines[0])
    return row.get("error") if isinstance(row, dict) else None


def run_line(*, query: str, ran: Ran) -> str:
    """The line runs.jsonl keeps of one query: its file, its run ID's SHA-256, its cache state."""
    run: dict[str, object] = {
        "query": query,
        "id_sha256": hashlib.sha256(ran.id.encode()).hexdigest() if ran.id else "",
        "cached": ran.cached,
    }
    return json.dumps(run, separators=(",", ":")) + "\n"
