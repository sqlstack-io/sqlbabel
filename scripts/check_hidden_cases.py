"""Direct wrapper for the cases kept outside the repository."""

from __future__ import annotations

from scripts.hidden_cases.main.run import run_hidden_cases


def main(argv: list[str] | None = None) -> int:
    """Seal cases before they run, list what to run, and judge the answers."""
    return run_hidden_cases(argv)


if __name__ == "__main__":
    raise SystemExit(main())
