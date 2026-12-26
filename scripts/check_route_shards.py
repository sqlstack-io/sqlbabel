"""Direct wrapper for the route shard check."""

from __future__ import annotations

from scripts.route_shards.main.check import run_shard_check


def main(argv: list[str] | None = None) -> int:
    """Fail when a route shard on main is deleted, renamed or edited without being retired."""
    return run_shard_check(argv)


if __name__ == "__main__":
    raise SystemExit(main())
