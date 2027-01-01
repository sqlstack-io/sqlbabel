"""Progress as the file the repository keeps."""

from __future__ import annotations

from scripts.form_progress.constants import NOT_READ, NOT_TESTED, OUTCOMES, READ, WRONG
from scripts.form_progress.models import NotCovered, Progress


def progress_text(
    *, forms: int, progress: dict[str, Progress], not_covered: dict[str, NotCovered]
) -> str:
    """Every count. Hidden cases are not recorded yet, so no form can be finished."""
    lines: list[str] = [
        "# Written by `make form-progress-update`; `make form-progress` fails when it is stale.",
        "# Each number counts required expressions, once for each set of types.",
        f"forms = {forms}",
        f"forms_with_requirements = {len(progress)}",
        "forms_finished = 0",
        "",
        "# The most characters one required expression takes on another warehouse.",
        "[longest_sql]",
        *(f"{name} = {one.longest_sql}" for name, one in progress.items()),
    ]
    for name, one in progress.items():
        left_out: dict[str, str] = not_covered[name].features | not_covered[name].columns
        if left_out:
            lines += ["", f"[{name}.not_covered]"]
            lines += [f'"{what}" = "{why}"' for what, why in left_out.items()]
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
