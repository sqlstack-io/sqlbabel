"""The lists an operation on a list must be tested on."""

from __future__ import annotations

from scripts.form_requirements.constants import LONG_LISTS, NULL_ELEMENT


def list_extremes(
    *, lists: tuple[tuple[str, ...], ...], holds_null: bool
) -> tuple[str | None, ...]:
    """These and long ones as text. NULL, and NULL inside one, only where it can be."""
    tested: list[tuple[str, ...]] = list(lists)
    for first, other, count in LONG_LISTS:
        long: tuple[str, ...] = (first, *(other,) * count)
        tested += [long, long[::-1]]
    if holds_null:
        return (None, *map(_text, tested))
    return tuple(_text(numbers) for numbers in tested if NULL_ELEMENT not in numbers)


def _text(numbers: tuple[str, ...]) -> str:
    return f"[{', '.join(numbers)}]"
