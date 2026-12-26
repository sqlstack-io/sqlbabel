"""Direct wrapper for the translation efficiency metrics."""

from __future__ import annotations

from scripts.route_metrics.main.metrics import run_metrics


def main(argv: list[str] | None = None) -> int:
    """Print each writer's credit, losses and step share, and the frozen per-dialect code."""
    return run_metrics(argv)


if __name__ == "__main__":
    raise SystemExit(main())
