"""What is wrong with a form list: features without a place, forms without one, wrong totals."""

from __future__ import annotations

from collections import Counter

from scripts.form_list.constants import ORIGINS, TESTED_ON
from scripts.form_list.models import FormList, Placement


def list_problems(*, form_list: FormList) -> list[str]:
    """Every way the list disagrees with its catalogues, its totals or itself."""
    problems: list[str] = _form_problems(form_list)
    for warehouse, placement in form_list.placements.items():
        problems += _placement_problems(
            warehouse=warehouse, placement=placement, form_list=form_list
        )
    return problems


def _form_problems(form_list: FormList) -> list[str]:
    names: Counter[str] = Counter(form.name for form in form_list.forms)
    grouped: Counter[str] = Counter(form.group for form in form_list.forms)
    backed: set[str] = set(form_list.spelled)
    for placement in form_list.placements.values():
        for forms in placement.listed.values():
            backed.update(forms)
    problems: list[str] = [f"form {name!r} is listed twice" for name in names if names[name] > 1]
    if len(form_list.forms) != form_list.total_forms:
        problems.append(f"{len(form_list.forms)} forms, expected {form_list.total_forms}")
    problems += [
        f"group {group!r} has {grouped[group]} forms, expected {form_list.groups.get(group, 0)}"
        for group in sorted(form_list.groups.keys() | grouped.keys())
        if grouped[group] != form_list.groups.get(group, 0)
    ]
    problems += [
        f"form {form.name!r} has an unknown origin or tested_on"
        for form in form_list.forms
        if form.origin not in ORIGINS or form.tested_on not in TESTED_ON
    ]
    problems += [
        f"form {name!r} has no feature and no spelling" for name in names if name not in backed
    ]
    problems += [
        f"spelling of unknown form {name!r}" for name in form_list.spelled if name not in names
    ]
    return problems


def _placement_problems(*, warehouse: str, placement: Placement, form_list: FormList) -> list[str]:
    known: set[str] = {form.name for form in form_list.forms} | {form_list.types_entry}
    documented: frozenset[str] = placement.catalogued | placement.pages
    placed: set[str] = placement.listed.keys() | placement.refused.keys()
    wrong: dict[str, set[str]] = {
        "has no place": set((placement.current | placement.pages) - placed),
        "is not in the catalogue": placed - documented,
        "is both listed and refused": placement.listed.keys() & placement.refused.keys(),
        "is catalogued, so its page entry must go": set(placement.catalogued & placement.pages),
        "is listed under no form or an unknown one": {
            feature
            for feature, forms in placement.listed.items()
            if not forms or not known.issuperset(forms)
        },
        "is refused for an unknown reason": {
            feature
            for feature, reason in placement.refused.items()
            if reason not in form_list.refusals
        },
        "has a note but no place": set(placement.notes - placed),
        "has a wrong or missing tested_on": _wrongly_tested(placement),
    }
    problems: list[str] = []
    for problem, features in wrong.items():
        problems.extend(f"{warehouse}: {feature} {problem}" for feature in sorted(features))
    counts: tuple[int, int] = (len(placement.listed), len(placement.refused))
    if counts != form_list.totals[warehouse]:
        problems.append(
            f"{warehouse}: {counts[0]} listed and {counts[1]} refused, expected "
            f"{form_list.totals[warehouse][0]} and {form_list.totals[warehouse][1]}"
        )
    return problems


def _wrongly_tested(placement: Placement) -> set[str]:
    """Features whose tested_on is unknown or, where the file has the table, missing or extra."""
    if not placement.tested_on:
        return set()
    return {
        feature for feature, tested in placement.tested_on.items() if tested not in TESTED_ON
    } | (placement.tested_on.keys() ^ placement.listed.keys())
