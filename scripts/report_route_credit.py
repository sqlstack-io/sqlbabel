"""Tabulate each writer's open-input route credit beside its credit on the fixture's rows."""

from scripts.compatibility.main.route_credit import route_credit


def main(argv: list[str] | None = None) -> int:
    """Print the route credit table."""
    return route_credit(argv)


if __name__ == "__main__":
    raise SystemExit(main())
