"""The shared grammar-obligations modules and classes, with all they hold, saved and put back."""

from __future__ import annotations

from copy import copy
from dataclasses import fields, is_dataclass
from types import ModuleType
from typing import Any

from scripts.grammar_obligations import constants, models
from scripts.grammar_obligations._helpers import (
    cases,
    definitions,
    derive,
    elisions,
    grammar,
    ids,
    obligations,
    qualify,
    render,
)
from scripts.grammar_obligations.classes import renderer, walk
from scripts.grammar_obligations.types import Container, ModuleState


class SharedModules:
    """What a dialect's install() sets on the shared modules and classes, saved and restored."""

    @staticmethod
    def snapshot() -> ModuleState:
        """Each shared module's and class's names, and every dict, list and set they reach."""
        names: dict[Any, dict[str, Any]] = {}
        for module in SharedModules._modules():
            names[module] = SharedModules._names(module)
            names.update(
                {kind: SharedModules._names(kind) for kind in SharedModules._classes(module)}
            )
        contents: dict[int, tuple[Container, Container]] = {}
        pending: list[Any] = []
        for saved in names.values():
            pending += saved.values()
        while pending:
            value: Any = pending.pop()
            if isinstance(value, (dict, list, set)) and id(value) not in contents:
                contents[id(value)] = (value, copy(value))
                pending += [*value.keys(), *value.values()] if isinstance(value, dict) else value
            if isinstance(value, (tuple, frozenset)):
                pending += value
            if is_dataclass(value) and not isinstance(value, type):
                pending += [getattr(value, field.name) for field in fields(value)]
        return names, contents

    @staticmethod
    def restore(state: ModuleState) -> None:
        """Put each module's and class's names back, then each container's contents, in place."""
        names, contents = state
        for owner, saved in names.items():
            for name in set(SharedModules._names(owner)) - set(saved):
                delattr(owner, name)
            for name, value in saved.items():
                setattr(owner, name, value)
        for value, items in contents.values():
            value.clear()
            if isinstance(value, list):
                value.extend(items)
            else:
                value.update(items)

    @staticmethod
    def _modules() -> tuple[ModuleType, ...]:
        """Every module of the shared package a dialect's install() may set."""
        return (
            constants,
            models,
            cases,
            definitions,
            derive,
            elisions,
            grammar,
            ids,
            obligations,
            qualify,
            render,
            renderer,
            walk,
        )

    @staticmethod
    def _classes(module: ModuleType) -> list[type]:
        """The classes a module defines itself."""
        return [
            value
            for value in vars(module).values()
            if isinstance(value, type) and value.__module__ == module.__name__
        ]

    @staticmethod
    def _names(owner: Any) -> dict[str, Any]:
        """A module's or class's own names and their values, without its dunder entries."""
        return {name: value for name, value in vars(owner).items() if not name.startswith("__")}
