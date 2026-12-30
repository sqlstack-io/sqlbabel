"""Form list check entry point."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

from scripts.form_list._helpers.problems import list_problems
from scripts.form_list._helpers.read import read_form_list
from scripts.form_list.constants import SHOWN_PROBLEMS
from scripts.form_list.models import FormList


def run_form_list_check(argv: list[str] | None = None) -> int:
    """Fail when a catalogued feature has no place or the form list disagrees with itself."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path.cwd())
    arguments: argparse.Namespace = parser.parse_args(argv)
    form_list: FormList = read_form_list(root=arguments.root)
    problems: list[str] = list_problems(form_list=form_list)
    for problem in problems[:SHOWN_PROBLEMS]:
        print(f"form list: {problem}", file=sys.stderr)
    if len(problems) > SHOWN_PROBLEMS:
        print(f"form list: and {len(problems) - SHOWN_PROBLEMS} more", file=sys.stderr)
    listed: int = sum(len(placement.listed) for placement in form_list.placements.values())
    refused: int = sum(len(placement.refused) for placement in form_list.placements.values())
    print(
        f"form list: {'FAILED' if problems else 'passed'}, {len(form_list.forms)} forms, "
        f"{listed} features listed and {refused} refused",
        file=sys.stderr,
    )
    return 1 if problems else 0
