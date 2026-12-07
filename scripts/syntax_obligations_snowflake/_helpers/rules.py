"""Snowflake operand classes: the shared rules plus the pages' number, object and word names."""

from __future__ import annotations

import dataclasses
import re

from scripts.grammar_obligations._helpers.dialect import shared_config
from scripts.grammar_obligations.models import DialectConfig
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
        family_styles={
            family: {
                key: dataclasses.replace(style, distinct_list_items=True)
                for key, style in styles.items()
            }
            for family, styles in shared.family_styles.items()
        },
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
