"""Report recorded translation results without replaying queries."""

from scripts.compatibility.main.report import run_report


def main(argv: list[str] | None = None) -> int:
    """Summarise the checked-out compatibility baselines."""
    return run_report(argv)


if __name__ == "__main__":
    raise SystemExit(main())
