"""The shared dialect config: the defaults each dialect's config replaces fields of."""

from __future__ import annotations

from scripts.grammar_obligations._helpers import derive, ids, obligations, render
from scripts.grammar_obligations.classes.renderer import Renderer
from scripts.grammar_obligations.classes.walk import Walk
from scripts.grammar_obligations.constants import (
    BARE_VALUE_CLASS,
    CASED_KEYWORD,
    CLASS_RULES,
    CLAUSE_CALLEES,
    FAMILY_STYLES,
    FILL_CLASSES,
    LEXICAL_WRONG,
    LEXICALLY_DISTINCT_WRONG_FILL,
    ONE_OF_OPTIONS,
    QUOTE_MIXED_CASE,
    REPEAT_FILLS,
    REPEATED_ITEMS,
    RESERVED_WORD,
    TEMPLATE_OPERANDS,
    TOKEN,
)
from scripts.grammar_obligations.models import DialectConfig, FormStyle


def shared_config() -> DialectConfig:
    """The shared tokens, classes, fills, styles and root readers, before any dialect's own."""
    return DialectConfig(
        token=TOKEN,
        class_rules=CLASS_RULES,
        cased_keyword=CASED_KEYWORD,
        template_operands=TEMPLATE_OPERANDS,
        repeated_items=REPEATED_ITEMS,
        fill_classes=FILL_CLASSES,
        bare_value_class=BARE_VALUE_CLASS,
        clause_callees=CLAUSE_CALLEES,
        quote_mixed_case=QUOTE_MIXED_CASE,
        one_of_options=ONE_OF_OPTIONS,
        repeat_fills=dict(REPEAT_FILLS),
        reserved_word=RESERVED_WORD,
        lexical_wrong=dict(LEXICAL_WRONG),
        lexically_distinct_wrong_fill=dict(LEXICALLY_DISTINCT_WRONG_FILL),
        family_styles={family: dict(styles) for family, styles in FAMILY_STYLES.items()},
        walk=Walk,
        renderer=Renderer,
        class_note=derive.class_note,
        derive_trees=derive.derive_trees,
        grammar_read=obligations._grammar_read,  # noqa: SLF001
        definitions=obligations._definitions,  # noqa: SLF001
        suppressions=obligations.suppressions,
        suppressed=obligations._suppressed,  # noqa: SLF001
        limit_drafts=obligations.limit_drafts,
        existing_ids=ids.existing_ids,
        style_of=render.style_of,
    )


def with_styles(
    *, config: DialectConfig, styles: dict[str, dict[str, FormStyle]]
) -> dict[str, dict[str, FormStyle]]:
    """The config's family styles with a dialect's own prefix styles added to each family."""
    merged: dict[str, dict[str, FormStyle]] = {
        family: dict(found) for family, found in config.family_styles.items()
    }
    for family, own in styles.items():
        merged.setdefault(family, {}).update(own)
    return merged
