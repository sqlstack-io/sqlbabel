"""Record which keywords each engine refuses as a relation name, for `reserves_name`'s tests."""

from __future__ import annotations

from scripts.relation_name_probe.main.probe import run_probe


def main(argv: list[str] | None = None) -> int:
    """Probe the named engines and write their fixtures; `--help` explains the variables."""
    return run_probe(argv)


if __name__ == "__main__":
    raise SystemExit(main())
