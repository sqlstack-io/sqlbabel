"""What stops a form's requirements and saved answers from proving anything."""

from __future__ import annotations

from scripts.form_list.models import FormList
from scripts.form_progress.constants import WAREHOUSES
from scripts.form_progress.models import Requirement


def feature_problems(
    *,
    form_list: FormList,
    name: str,
    requirements: tuple[Requirement, ...],
    left_out: dict[str, str],
) -> list[str]:
    """Features listed under the form that no requirement covers or leaves out, and the reverse."""
    if not requirements:
        return [f"{name} has no requirements"]
    form: str = requirements[0].form
    if form not in {known.name for known in form_list.forms}:
        return [f"{name}: {form} is not on the form list"]
    problems: list[str] = []
    everywhere: set[str] = set()
    for warehouse in WAREHOUSES:
        listed: set[str] = {
            feature
            for feature, forms in form_list.placements[warehouse].listed.items()
            if form in forms
        }
        everywhere |= listed
        covered: set[str] = set()
        for requirement in requirements:
            if requirement.warehouse == warehouse:
                covered.update(requirement.features)
        problems += [
            f"{form}: no requirement covers {one}"
            for one in sorted(listed - covered - left_out.keys())
        ]
        problems += [
            f"{form}: {one} is not listed under this form" for one in sorted(covered - listed)
        ]
        problems += [
            f"{form}: {one} is covered and left out" for one in sorted(covered & left_out.keys())
        ]
    problems += [
        f"{form}: {one} is left out but not listed under this form"
        for one in sorted(left_out.keys() - everywhere)
    ]
    return problems
