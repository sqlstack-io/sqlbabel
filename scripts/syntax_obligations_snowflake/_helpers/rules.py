"""Snowflake operand classes: the shared rules plus the pages' number, object and word names."""

from __future__ import annotations

import dataclasses
import re
from collections.abc import Mapping

from scripts.grammar_obligations._helpers.dialect import shared_config
from scripts.grammar_obligations.models import DialectConfig, FormStyle
from scripts.syntax_obligations_snowflake.constants import (
    CASED_KEYWORD,
    CLAUSE_CALLEES,
    IDENTIFIER_CLASS,
    IDENTIFIER_NAMES,
    INTEGER_CLASS,
    INTEGER_NAMES,
    NUMBER_TOKEN,
    WORD_CLASS,
    WORD_NAMES,
)


def snowflake_config() -> DialectConfig:
    """Classify operands, widen the integer rule, read templates and numbers, number list items."""
    shared: DialectConfig = shared_config()
    return dataclasses.replace(
        shared,
        token=NUMBER_TOKEN,
        template_operands=True,
        cased_keyword=CASED_KEYWORD,
        repeated_items=True,
        fill_classes=True,
        bare_value_class=WORD_CLASS,
        clause_callees=shared.clause_callees | CLAUSE_CALLEES,
        quote_mixed_case=True,
        one_of_options=True,
        family_styles=_numbering_list_items(shared.family_styles),
        class_rules=(
            (re.compile(IDENTIFIER_NAMES), IDENTIFIER_CLASS),
            (re.compile(WORD_NAMES), WORD_CLASS),
            *(
                (re.compile(f"{pattern.pattern}|{INTEGER_NAMES}"), label)
                if label == INTEGER_CLASS
                else (pattern, label)
                for pattern, label in shared.class_rules
            ),
        ),
    )


def _numbering_list_items(
    family_styles: Mapping[str, Mapping[str, FormStyle]],
) -> dict[str, dict[str, FormStyle]]:
    """Every family's form styles, each numbering a list's later items."""
    numbered: dict[str, dict[str, FormStyle]] = {}
    for family, styles in family_styles.items():
        numbered[family] = {
            key: dataclasses.replace(style, distinct_list_items=True)
            for key, style in styles.items()
        }
    return numbered
