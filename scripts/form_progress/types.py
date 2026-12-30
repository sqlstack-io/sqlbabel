"""What a warehouse is asked on, and what it answers."""

from __future__ import annotations

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from scripts.form_progress.models import Step

type Answer = str | dict[str, str] | None
type Row = tuple[str | None, ...]
type Operand = str | Step
type Values = dict[str, str | None]
