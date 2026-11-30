"""The handlers project Python functions run."""

from __future__ import annotations

from collections.abc import Callable
from typing import Any

type Handler = Callable[..., Any]
