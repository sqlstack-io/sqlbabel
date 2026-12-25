"""Ask each named engine about every keyword and write its fixture for `reserves_name`'s tests."""

from __future__ import annotations

import argparse
from collections.abc import Callable

from scripts.relation_name_probe._helpers.recording import record, write_fixture
from scripts.relation_name_probe._helpers.registry import probes
from scripts.relation_name_probe.constants import USAGE
from scripts.relation_name_probe.models import Probe
from scripts.relation_name_probe.types import Fixture


def run_probe(argv: list[str] | None = None) -> int:
    """Probe the named engines, or every engine, and print how many words each refused."""
    engines: dict[str, Callable[[], Probe]] = probes()
    parser: argparse.ArgumentParser = argparse.ArgumentParser(
        description=__doc__, epilog=USAGE, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("engines", nargs="*", choices=sorted(engines), default=sorted(engines))
    arguments: argparse.Namespace = parser.parse_args(argv)
    for engine in arguments.engines:
        fixture: Fixture = record(engines[engine]())
        write_fixture(fixture)
        print(f"{engine} {fixture['version']}: {len(fixture['refused'])} refused")
    return 0
