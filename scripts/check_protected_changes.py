"""Direct wrapper for protected change detection."""

from __future__ import annotations

from scripts.protected_changes.main.check import run_protected_check


def main(argv: list[str] | None = None) -> int:
    """List the protected files a branch changes, which need the Auditor's exact-head approval."""
    return run_protected_check(argv)


if __name__ == "__main__":
    raise SystemExit(main())
