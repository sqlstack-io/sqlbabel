"""`ClickHouseWalk`: the shared walk, classing operands as the page does."""

from __future__ import annotations

import dataclasses

from scripts.grammar_obligations._helpers.render import names_form, stem_length
from scripts.grammar_obligations.classes.walk import Walk
from scripts.grammar_obligations.constants import IDENTIFIER_CLASS
from scripts.grammar_obligations.models import DialectConfig
from scripts.syntax_obligations_clickhouse.constants import (
    AGGREGATE_NAME,
    FORM_CLASSES,
    NAME_WRONG,
    NAME_WRONG_FILL,
)


class ClickHouseWalk(Walk):
    """Collects one ClickHouse form's drafts, classing its operands as its page does."""

    def __init__(
        self,
        form: str,
        *,
        config: DialectConfig,
        unpacked: bool = False,
        definitions: dict[str, str] | None = None,
    ) -> None:
        wrong: DialectConfig = dataclasses.replace(
            config,
            lexical_wrong={
                **config.lexical_wrong,
                IDENTIFIER_CLASS: NAME_WRONG,
                AGGREGATE_NAME: NAME_WRONG,
            },
            lexically_distinct_wrong_fill={
                **config.lexically_distinct_wrong_fill,
                IDENTIFIER_CLASS: NAME_WRONG_FILL,
                AGGREGATE_NAME: NAME_WRONG_FILL,
            },
        )
        super().__init__(form, config=wrong, unpacked=unpacked, definitions=definitions)
        owners: list[str] = [key for key in FORM_CLASSES if names_form(key=key, form=form)]
        self.overrides: dict[str, str] = (
            FORM_CLASSES[max(owners, key=stem_length)] if owners else {}
        )

    def operand_class(self, name: str) -> str:
        """The class the form's page gives the operand, else the shared rules' class."""
        return self.overrides.get(name) or super().operand_class(name)
