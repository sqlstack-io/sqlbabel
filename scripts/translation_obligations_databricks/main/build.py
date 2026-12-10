"""Write the Databricks translation obligations from the cases, or with --check compare them."""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

from scripts.obligation_ids._helpers.ids import committed_rows, retired_ids
from scripts.obligation_ids._helpers.receipts import source_outcomes
from scripts.translation_obligations_databricks._helpers.obligations import (
    declared_failures,
    family_entries,
    family_text,
    grammar_obligations,
    live_forms,
    unfitted_cases,
)
from scripts.translation_obligations_databricks.constants import (
    CASES_PREFIX,
    DEFAULT_CATALOGUE,
    DEFAULT_DECLARED,
    DEFAULT_GRAMMAR,
    DEFAULT_OUT,
    DEFAULT_POLICY,
    DEFAULT_RETIRED,
    DEFAULT_REVIEW,
    DEFAULT_UNFITTED,
)
from scripts.translation_obligations_databricks.exceptions import GrammarListError
from scripts.translation_obligations_databricks.types import Case, Entry


def _check(*, out: Path, texts: dict[Path, str]) -> int:
    """Fail on a committed file the build writes otherwise, or does not write."""
    stale: list[str] = [
        path.as_posix()
        for path, text in texts.items()
        if not path.exists() or path.read_text() != text
    ]
    extra: list[str] = [path.as_posix() for path in sorted(out.glob("*.toml")) if path not in texts]
    for path in stale + extra:
        print(f"translation obligations: {path} differs from the build", file=sys.stderr)
    return 1 if stale or extra else 0


def _texts(*, arguments: argparse.Namespace, grammar: dict[str, list[Case]]) -> dict[Path, str]:
    """Each family's obligations file as the build writes it, keeping its committed ids."""
    sources: dict[str, str] = source_outcomes(
        hashes=arguments.hashes, receipts=arguments.receipts, prefix=CASES_PREFIX
    )
    families: dict[str, list[Entry]] = family_entries(
        cases=arguments.cases,
        live=live_forms(catalogue=arguments.catalogue),
        unfitted=unfitted_cases(unfitted=arguments.unfitted),
        sources=sources,
    )
    declared: dict[str, str] = declared_failures(
        declared=arguments.declared, policy=arguments.policy, review=arguments.review
    )
    retired: set[str] = retired_ids(retired=arguments.retired)
    return {
        arguments.out / f"{family}.toml": family_text(
            family=family,
            entries=families.get(family, []),
            grammar=grammar.get(family),
            declared=declared,
            history=(committed_rows(path=arguments.out / f"{family}.toml"), retired),
            sources=sources,
        )
        for family in sorted(set(families) | set(grammar))
    }


def run_build(argv: list[str] | None = None) -> int:
    """Write every family's obligations, or with --check fail when a committed file differs."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cases", type=Path, required=True, help="the published cases' root")
    parser.add_argument("--catalogue", type=Path, default=DEFAULT_CATALOGUE)
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    parser.add_argument("--grammar", type=Path, default=DEFAULT_GRAMMAR)
    parser.add_argument("--review", type=Path, default=DEFAULT_REVIEW)
    parser.add_argument("--declared", type=Path, default=DEFAULT_DECLARED)
    parser.add_argument("--policy", type=Path, default=DEFAULT_POLICY)
    parser.add_argument("--retired", type=Path, default=DEFAULT_RETIRED)
    parser.add_argument(
        "--unfitted",
        type=Path,
        default=DEFAULT_UNFITTED,
        help="the cases `syntax-coverage results` finds fit no argument count of their form",
    )
    parser.add_argument(
        "--hashes",
        type=Path,
        help="the list `sqlbabel pending --hashes` writes, naming every case's hash",
    )
    parser.add_argument(
        "--receipts", type=Path, help="the source engine's results, whose outcomes label the cases"
    )
    parser.add_argument(
        "--check", action="store_true", help="write nothing; fail when a committed file differs"
    )
    arguments: argparse.Namespace = parser.parse_args(argv)
    try:
        grammar: dict[str, list[Case]] = grammar_obligations(
            grammar=arguments.grammar, review=arguments.review, cases=arguments.cases
        )
    except GrammarListError as error:
        print(f"translation obligations: {error}", file=sys.stderr)
        return 1
    texts: dict[Path, str] = _texts(arguments=arguments, grammar=grammar)
    if arguments.check:
        return _check(out=arguments.out, texts=texts)
    arguments.out.mkdir(parents=True, exist_ok=True)
    for path, text in texts.items():
        path.write_text(text)
        print(json.dumps({"file": path.as_posix(), "obligations": text.count("[[obligation]]")}))
    return 0
