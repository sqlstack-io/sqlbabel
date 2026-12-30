"""Hidden cases entry point."""

from __future__ import annotations

import argparse
import json
import secrets
import sys
from pathlib import Path

from scripts.form_progress._helpers.shown import show_requirements
from scripts.form_progress.models import Shown
from scripts.hidden_cases._helpers.build import built_program
from scripts.hidden_cases._helpers.record import append_entry, read_record
from scripts.hidden_cases._helpers.sealed import read_sealed, sealed_text
from scripts.hidden_cases._helpers.source import head, source_digest
from scripts.hidden_cases.constants import ASK, ATTEMPT, JUDGE, PASSED, SEAL
from scripts.hidden_cases.exceptions import HiddenCasesError
from scripts.hidden_cases.main.ask import ask
from scripts.hidden_cases.main.judge import judge
from scripts.hidden_cases.main.where_it_stands import where_it_stands
from scripts.hidden_cases.models import Code, Sealed


def run_hidden_cases(argv: list[str] | None = None) -> int:
    """`seal` before a run, `ask` for what to run, `judge` once every warehouse has answered."""
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step", choices=(SEAL, ASK, JUDGE))
    parser.add_argument("--private", type=Path, required=True, help="a directory outside the repo")
    parser.add_argument("--form", required=True, help="the requirement file's name")
    parser.add_argument("--root", type=Path, default=Path.cwd())
    arguments: argparse.Namespace = parser.parse_args(argv)
    private: Path = arguments.private.resolve()
    try:
        if private.is_relative_to(arguments.root.resolve()):
            raise HiddenCasesError("keep hidden cases outside the repository")
        done: str = _step(
            step=arguments.step,
            root=arguments.root.resolve(),
            form=arguments.form,
            private=private,
        )
    except HiddenCasesError as error:
        print(f"hidden cases: {error}", file=sys.stderr)
        return 1
    print(f"hidden cases: {done}", file=sys.stderr)
    return 0


def _step(*, step: str, root: Path, form: str, private: Path) -> str:
    current: str = head(root)
    if form != Path(form).name:
        raise HiddenCasesError("--form is a file name, not a path")
    path: Path = private / "sealed.json"
    if step == SEAL:
        if path.exists():
            raise HiddenCasesError(f"{path} exists: every attempt needs its own directory")
        cases: str = (private / "cases.toml").read_text(encoding="utf-8")
        text: str = sealed_text(form=form, head=current, cases=cases, seed=secrets.token_hex(32))
        path.write_text(text, encoding="utf-8")
        entry: dict[str, str] = {
            "kind": f'"{ATTEMPT}"',
            "sealed": f'"{read_sealed(path).digest}"',
            "head": f'"{current}"',
            "source": f'"{source_digest(root=root, form=form)}"',
        }
        append_entry(root=root, form=form, lines=entry)
        return "sealed"
    sealed: Sealed = read_sealed(path)
    if sealed.form != form:
        raise HiddenCasesError(f"these cases are for {sealed.form}")
    shown: tuple[Shown, ...] = show_requirements(
        program=built_program(root), requirements=sealed.requirements
    )
    if step == ASK:
        asked: str = json.dumps(ask(sealed=sealed, shown=shown), ensure_ascii=False)
        (private / "asked.json").write_text(asked, encoding="utf-8")
        return "wrote asked.json"
    result: dict[str, str] = judge(
        sealed=sealed,
        code=Code(head=current, source=source_digest(root=root, form=form)),
        shown=shown,
        answers=private / "answers",
        record=read_record(root=root, form=form),
    )
    append_entry(root=root, form=form, lines=result)
    stands: str = where_it_stands(root=root, form=form)
    if stands != PASSED:
        raise HiddenCasesError(f"{form} stands at: {stands}")
    return stands
