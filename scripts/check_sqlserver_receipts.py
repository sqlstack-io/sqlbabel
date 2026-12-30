"""Check the SQL Server syntax snapshot against the recorded PARSEONLY statements."""

from scripts.sqlserver_receipts.main.check import check_receipts


def main(argv: list[str] | None = None) -> int:
    """Run the offline SQL Server syntax check."""
    return check_receipts(argv)


if __name__ == "__main__":
    raise SystemExit(main())
