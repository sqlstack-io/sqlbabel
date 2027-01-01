"""The lists a length must be tested on."""

from __future__ import annotations

from scripts.form_requirements.constants import LISTS, LONG_LISTS, NULL_ELEMENT


def list_extremes(*, holds_null: bool) -> tuple[str | None, ...]:
    """Lists as text, long ones in both orders. NULL, and NULL inside one, only where it can be."""
    lists: list[tuple[str, ...]] = list(LISTS)
    for first, other, count in LONG_LISTS:
        long: tuple[str, ...] = (first, *(other,) * count)
        lists += [long, long[::-1]]
    if holds_null:
        return (None, *map(_text, lists))
    return tuple(_text(numbers) for numbers in lists if NULL_ELEMENT not in numbers)


def _text(numbers: tuple[str, ...]) -> str:
    return f"[{', '.join(numbers)}]"
