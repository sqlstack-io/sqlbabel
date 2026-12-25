"""The candidate words the probe asks each engine about."""

from __future__ import annotations

from scripts.relation_name_probe.constants import CRATES, QUOTED_WORD, SQLITE_KEYWORD_ROW


def quoted_words(*, path: str, start: str = "") -> set[str]:
    """The upper-case words quoted in a crate source file, in the list after `start` if given."""
    source: str = (CRATES / path).read_text()
    if start:
        source = source.split(start, 1)[1].split("];", 1)[0]
    return set(QUOTED_WORD.findall(source))


def sqlite_keywords() -> set[str]:
    """The keyword table SQLBabel reads SQLite with: SQLite's own `mkkeywordhash.c` list."""
    source: str = (CRATES / "sqlbabel-syntax-sqlite/src/keywords/constants.rs").read_text()
    return set(SQLITE_KEYWORD_ROW.findall(source))


def duckdb_catalog() -> set[str]:
    """Every keyword `duckdb_keywords()` lists, upper case."""
    import duckdb

    rows: list[tuple[object, ...]] = (
        duckdb.connect().execute("SELECT keyword_name FROM duckdb_keywords()").fetchall()
    )
    return {str(row[0]).upper() for row in rows}


def common_words() -> set[str]:
    """Candidates for an engine without its own keyword catalog."""
    return duckdb_catalog() | sqlite_keywords()
