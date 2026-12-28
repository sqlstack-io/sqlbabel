"""`ClickHouseRenderer`: the shared renderer; a keyword in place of a name is accepted."""

from __future__ import annotations

import dataclasses
import re

from scripts.grammar_obligations.classes.renderer import Renderer
from scripts.grammar_obligations.constants import ACTION_HAND, ACTION_RESERVED_WORD, EXPECT_ACCEPT
from scripts.grammar_obligations.models import Rendered, Spec


def _statement_example(sql: str, *, object_choice: bool) -> str:
    """Place options and repeat whole operands in positive statement examples."""
    if sql.startswith("ATTACH DATABASE "):
        return re.sub(r"( ENGINE = \S+)( ON CLUSTER .+)$", r"\2\1", sql)
    if sql.startswith(("DROP USER ", "DROP ROLE ", "DROP QUOTA ", "DROP SETTINGS PROFILE ")):
        return re.sub(r"( ON CLUSTER \S+)( FROM \S+)$", r"\2\1", sql)
    if sql.startswith("RENAME ") and " , " in sql:
        # Only tables and dictionaries take multiple pairs. For the generic
        # production choose TABLE rather than the first alternative, DATABASE.
        first, _, tail = sql.partition(" , ")
        if first.startswith("RENAME DATABASE "):
            if not object_choice:
                return sql
            first = first.replace("RENAME DATABASE ", "RENAME TABLE ", 1)
        _, on, cluster = tail.partition(" ON CLUSTER ")
        return f"{first} , source_two TO target_two{on}{cluster}"
    if sql.startswith("SYSTEM RESTORE DATABASE REPLICA "):
        return re.sub(r"( \S+)( ON CLUSTER .+)$", r"\2\1", sql)
    if re.fullmatch(r'SYSTEM (START|STOP) LISTEN(?: ON CLUSTER (?:"[^"]+"|\w+))?', sql):
        return sql + " TCP"
    if sql.startswith("SYSTEM FLUSH LOGS ON CLUSTER ") and " , " in sql:
        # The generic repeater includes the cluster in the second log name.
        first, _, tail = sql.partition(" , ")
        return first + " , " + tail.partition(" ")[2]
    if sql.startswith("SYSTEM CLEAR FORMAT SCHEMA CACHE FOR "):
        return sql.partition(" / ")[0]
    if sql.startswith("SYSTEM INSTRUMENT ADD FUNCTION HANDLER"):
        handler = "log ENTRY 1" if sql.endswith(" PARAMETERS") else "profile"
        return f"SYSTEM INSTRUMENT ADD 'example' {handler}"
    return sql


class ClickHouseRenderer(Renderer):
    """Renders one ClickHouse form's cases; ClickHouse reserves no keyword (see the README)."""

    def wrap(self, text: str) -> str:
        """Render layout decimals and the ODBC query string as single tokens."""
        # TABLE OVERRIDE takes a table function, not a SELECT. Its optional
        # clauses and their negative controls need the same valid prefix.
        if text.startswith("EXPLAIN TABLE OVERRIDE SELECT "):
            text = "EXPLAIN TABLE OVERRIDE numbers ( 1 )"
        elif text.startswith("EXPLAIN TABLE SELECT "):
            text = "EXPLAIN TABLE numbers ( 1 )"
        elif text.startswith(("EXPLAIN numbers ", "EXPLAIN ( ")):
            text = text.replace("EXPLAIN ", "EXPLAIN TABLE OVERRIDE ", 1)
            if text.endswith((" ORDER", " PRIMARY", " PARTITION", " SAMPLE")):
                text += " c1"
        elif text.startswith("EXPLAIN AST ") and " COLUMNS ( " in text:
            text = (
                "EXPLAIN TABLE OVERRIDE numbers ( ) COLUMNS ( " + text.partition(" COLUMNS ( ")[2]
            )
            text = text.replace("PRIMARY KEY SAMPLE", "PRIMARY KEY c1 SAMPLE")
        if text.startswith("LAYOUT ("):
            text = re.sub(r"(?<=\d) \. (?=\d)", ".", text)
        # The placeholder precedes a sample string. Exercise a missing or
        # wrong-kind path value without renaming the FILE option itself.
        if text.startswith("SOURCE ( FILE ( "):
            text = re.sub(
                r"^(SOURCE \( FILE \( )(?:(?!path )(?P<value>\w+) )?'[^']*' format ",
                lambda m: m[1] + "path " + (m["value"] + " " if m["value"] else "") + "format ",
                text,
            )
        # The grammar labels the option name <invalidate_query>. Nest its quoted
        # value instead: a bare SELECT cannot stand in place of an option name.
        if text.startswith("SOURCE ( ODBC ( SELECT "):
            query, _, suffix = text.removeprefix("SOURCE ( ODBC ( ").split("'", 2)
            text = f"SOURCE ( ODBC ( invalidate_query '{query.rstrip()}'{suffix}"
        return super().wrap(text)

    def submissions(self, *, spec: Spec, depths: tuple[int, ...] = ()) -> list[Rendered]:
        """The shared submissions; a keyword in place of a name is accepted unquoted and quoted."""
        found: list[Rendered] = super().submissions(spec=spec, depths=depths)
        if spec.action == ACTION_HAND:
            return found
        if spec.action == ACTION_RESERVED_WORD:
            found = [dataclasses.replace(item, expect=EXPECT_ACCEPT) for item in found]
        tree = self.trees[spec.production] if self.trees else ()
        object_choice = len(tree) > 1 and bool(tree[1].branches)
        return [
            dataclasses.replace(item, sql=_statement_example(item.sql, object_choice=object_choice))
            if item.expect == EXPECT_ACCEPT
            else item
            for item in found
        ]
