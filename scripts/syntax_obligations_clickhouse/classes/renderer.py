"""`ClickHouseRenderer`: the shared renderer; a keyword in place of a name is accepted."""

from __future__ import annotations

import dataclasses
import re

from scripts.grammar_obligations.classes.renderer import Renderer
from scripts.grammar_obligations.constants import ACTION_RESERVED_WORD, EXPECT_ACCEPT
from scripts.grammar_obligations.models import Rendered, Spec


class ClickHouseRenderer(Renderer):
    """Renders one ClickHouse form's cases; ClickHouse reserves no keyword (see the README)."""

    def wrap(self, text: str) -> str:
        """Render layout decimals and the ODBC query string as single tokens."""
        if text.startswith("LAYOUT ("):
            text = re.sub(r"(?<=\d) \. (?=\d)", ".", text)
        # The grammar labels the option name <invalidate_query>. Nest its quoted
        # value instead: a bare SELECT cannot stand in place of an option name.
        if text.startswith("SOURCE ( ODBC ( SELECT "):
            query, _, suffix = text.removeprefix("SOURCE ( ODBC ( ").split("'", 2)
            text = f"SOURCE ( ODBC ( invalidate_query '{query.rstrip()}'{suffix}"
        return super().wrap(text)

    def submissions(self, *, spec: Spec, depths: tuple[int, ...] = ()) -> list[Rendered]:
        """The shared submissions; a keyword in place of a name is accepted unquoted and quoted."""
        found: list[Rendered] = super().submissions(spec=spec, depths=depths)
        if spec.action != ACTION_RESERVED_WORD:
            return found
        return [dataclasses.replace(item, expect=EXPECT_ACCEPT) for item in found]
