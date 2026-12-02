"""Direct wrapper for the PostgreSQL hand receipts: write their cases, or check and scan them."""

from __future__ import annotations

from scripts.postgres_hand_receipts.main.run import run_hand_receipts


def main(argv: list[str] | None = None) -> int:
    """Write the hand cases, or check the hand receipts and run the rule scan over them."""
    return run_hand_receipts(argv)


if __name__ == "__main__":
    raise SystemExit(main())
