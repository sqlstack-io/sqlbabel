"""Progress as the file the repository keeps."""

from __future__ import annotations

from scripts.form_progress.constants import NOT_READ, NOT_TESTED, OUTCOMES, READ, WRONG
from scripts.form_progress.models import Progress


def progress_text(
    *, forms: int, progress: dict[str, Progress], not_covered: dict[str, dict[str, str]]
) -> str:
    """Every count. Hidden cases are not recorded yet, so no form can be finished."""
    lines: list[str] = [
        "# Written by `make form-progress-update`; `make form-progress` fails when it is stale.",
        "# Each number counts required expressions, once for each set of types.",
        f"forms = {forms}",
        f"forms_with_requirements = {len(progress)}",
        "forms_finished = 0",
    ]
    for name, one in progress.items():
        if not_covered[name]:
            lines += ["", f"[{name}]", "not_covered = ["]
            lines += [f'  "{what}",' for what in sorted(not_covered[name])]
            lines += ["]"]
        lines += ["", f"[{name}.readers]"]
        lines += [
            f"{warehouse} = {_counts(counts=counts, order=(READ, NOT_READ, NOT_TESTED, WRONG))}"
            for warehouse, counts in one.readers.items()
        ]
        lines += ["", f"[{name}.directions]"]
        lines += [
            f'"{direction}" = {_counts(counts=counts, order=OUTCOMES)}'
            for direction, counts in one.directions.items()
        ]
    return "\n".join(lines) + "\n"


def _counts(*, counts: dict[str, int], order: tuple[str, ...]) -> str:
    shown: str = ", ".join(f"{word} = {counts[word]}" for word in order if counts.get(word))
    return f"{{ {shown} }}" if shown else "{}"
