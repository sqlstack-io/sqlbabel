"""Running git and cargo."""

from __future__ import annotations

import subprocess
from pathlib import Path

from scripts.hidden_cases.exceptions import HiddenCasesError


def output_of(*, root: Path, command: tuple[str, ...]) -> str:
    """What the command printed."""
    try:
        done: subprocess.CompletedProcess[str] = subprocess.run(
            command, cwd=root, capture_output=True, text=True, check=False
        )
    except FileNotFoundError as error:
        raise HiddenCasesError(f"{command[0]} is not installed") from error
    if done.returncode:
        raise HiddenCasesError(done.stderr.strip())
    return done.stdout
