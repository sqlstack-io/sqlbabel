"""Direct wrapper for the form list check."""

from __future__ import annotations

from scripts.form_list.main.check import run_form_list_check


def main(argv: list[str] | None = None) -> int:
    """Fail when a catalogued feature has no place or the form list disagrees with itself."""
    return run_form_list_check(argv)


if __name__ == "__main__":
    raise SystemExit(main())
