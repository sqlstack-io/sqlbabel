"""Trying every word of a probe and writing what the engine answered."""

from __future__ import annotations

import json
from collections.abc import Callable, Iterable, Iterator
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from scripts.relation_name_probe.constants import CONTROL_WORD, FIXTURES, IN_PROCESS_WORKERS
from scripts.relation_name_probe.exceptions import ProbeError
from scripts.relation_name_probe.models import Probe
from scripts.relation_name_probe.types import Fixture


def record(probe: Probe) -> Fixture:
    """Try every word in `probe`'s statements, bare and as a part of a qualified name."""
    ordered: list[str] = sorted(probe.words)
    for sql in probe.bare + probe.qualified:
        if probe.fails_to_parse(sql.format(word=CONTROL_WORD)):
            raise ProbeError(f"{probe.engine} cannot parse its own statement: {sql}")

    opening, closing = probe.quotes

    def refuses(statements: tuple[str, ...]) -> Callable[[str], bool]:
        return lambda word: any(
            probe.fails_to_parse(sql.format(word=word))
            and not probe.fails_to_parse(sql.format(word=f"{opening}{word}{closing}"))
            for sql in statements
        )

    with ThreadPoolExecutor(max_workers=probe.workers) as pool:

        def each(*, test: Callable[[str], bool], words: Iterable[str]) -> Iterator[bool]:
            if probe.workers == IN_PROCESS_WORKERS:
                return map(test, words)
            return pool.map(test, words)

        bare: list[bool] = list(each(test=refuses(probe.bare), words=ordered))
        qualified: list[bool] = list(each(test=refuses(probe.qualified), words=ordered))
    return Fixture(
        engine=probe.engine,
        version=probe.version,
        bare_statements=list(probe.bare),
        qualified_statements=list(probe.qualified),
        refused=[word for word, refused in zip(ordered, bare, strict=True) if refused],
        refused_qualified=[
            word for word, refused in zip(ordered, qualified, strict=True) if refused
        ],
        accepted=[word for word, refused in zip(ordered, bare, strict=True) if not refused],
    )


def write_fixture(fixture: Fixture) -> None:
    """Write `fixture` where `reserves_name`'s tests read it."""
    FIXTURES.mkdir(parents=True, exist_ok=True)
    path: Path = FIXTURES / f"{fixture['engine']}.json"
    path.write_text(json.dumps(fixture, indent=1) + "\n")
