"""Direct wrapper for running a step proof's warehouse queries."""

from __future__ import annotations

from scripts.step_proofs.main.run import run_step_proof


def main(argv: list[str] | None = None) -> int:
    """Run a step proof's queries on its writer's warehouse."""
    return run_step_proof(argv)


if __name__ == "__main__":
    raise SystemExit(main())
