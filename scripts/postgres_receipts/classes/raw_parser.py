"""PostgreSQL's raw parser through libpg_query, the recorder-only oracle for parse-time refusals."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import IO, cast

from scripts.postgres_receipts.constants import ORACLE_KEY, REFUSED_KEY
from scripts.postgres_receipts.exceptions import RefereeError
from scripts.postgres_receipts.types import Row


class RawParser:
    """One oracle process: its first line names it, then it answers one statement per line."""

    def __init__(self, binary: Path) -> None:
        self.process: subprocess.Popen[str] = subprocess.Popen(
            [str(binary)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
        )
        self.stdin: IO[str] = cast("IO[str]", self.process.stdin)
        self.stdout: IO[str] = cast("IO[str]", self.process.stdout)
        self.name: str = str(self._answer()[ORACLE_KEY])

    def _answer(self) -> Row:
        """The oracle's next line; a run stops when the oracle has none."""
        line: str = self.stdout.readline()
        if not line:
            raise RefereeError("the raw parser stopped without answering")
        return cast("Row", json.loads(line))

    def refuses(self, sql: str) -> Row:
        """The oracle's answer on `sql`: whether it refused the text, and its message."""
        self.stdin.write(json.dumps(sql) + "\n")
        self.stdin.flush()
        answer: Row = self._answer()
        return {REFUSED_KEY: answer[REFUSED_KEY] is True, "message": answer.get("message")}

    def close(self) -> None:
        """Stop the oracle."""
        self.stdin.close()
        self.process.wait()
