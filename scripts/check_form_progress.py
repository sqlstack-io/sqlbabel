"""Direct wrapper for the form progress check."""

from __future__ import annotations

from scripts.form_progress.main.progress.check import run_form_progress


def main(argv: list[str] | None = None) -> int:
    """Fail when a reader or writer disagrees with a requirement or a real answer."""
    return run_form_progress(argv)


if __name__ == "__main__":
    raise SystemExit(main())
