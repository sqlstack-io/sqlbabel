"""The native module the ``sqlbabel`` package wraps; use the package's functions instead."""

from pathlib import Path

__version__: str

def _proof_directory(root: Path, step: str, writer: str) -> str:
    """Return the newest sealed proof's directory or reject the revision chain."""

def check_json(sql: str, path: str, max_call_depth: int | None = None) -> str:
    """``{"report": <check --json report>, "rendered": <text>}``; ``ValueError`` without SQL."""

def convert_json(sql: str, request: str, path: str) -> str:
    """``{"report": <convert --json report>, "rendered": <text>}``; ``ValueError`` on exit 2."""

def convert_function_json(name: str, body: str, request: str, path: str) -> str:
    """``{"report": <function report>, "rendered": <text>}``; ``ValueError`` on exit 2."""

def _convert_open_input(sql: str, request: str, path: str) -> str:
    """``convert_json`` with writers that read nothing of a query's closed inputs.

    The route report's open-input credit; no public option sets it.
    """
