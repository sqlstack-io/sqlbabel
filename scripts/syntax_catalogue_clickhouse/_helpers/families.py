"""Which family a reference page's forms belong to, and the slug its form ids start from."""

from __future__ import annotations

from scripts.grammar_catalogue._helpers.grammar import slug
from scripts.syntax_catalogue_clickhouse.constants import (
    EXPRESSIONS,
    FAMILY_BY_PREFIX,
    INDEX_PAGE,
    PATH_SEPARATOR,
    SLUG_PREFIXES,
    SLUG_SUFFIX,
    SOURCE_PREFIX,
)


def family_of(path: str) -> str:
    """The family of a page: by its longest listed path prefix, else expressions."""
    owners: list[str] = [
        prefix
        for prefix in FAMILY_BY_PREFIX
        if path == prefix
        or path.startswith(prefix if prefix.endswith(PATH_SEPARATOR) else prefix + PATH_SEPARATOR)
        or (
            not prefix.endswith(PATH_SEPARATOR)
            and path.startswith(prefix)
            and PATH_SEPARATOR not in path[len(prefix) :]
        )
    ]
    if not owners:
        return EXPRESSIONS
    return FAMILY_BY_PREFIX[max(owners, key=len)]


def page_slug(path: str) -> str:
    """The id slug of a page: its path under its category prefix, parts joined by dots."""
    rest: str = path
    lead: str = ""
    for prefix, replacement in SLUG_PREFIXES.items():
        if path.startswith(prefix):
            rest, lead = path.removeprefix(prefix), replacement
            break
    parts: list[str] = [slug(part.removesuffix(SLUG_SUFFIX)) for part in (lead + rest).split("/")]
    kept: list[str] = [part for part in parts if part and part != INDEX_PAGE] or [INDEX_PAGE]
    return ".".join(kept)


def source_id(path: str) -> str:
    """`doc.<path with / as .>`, each part a lower-case slug (`icebergCluster` is `iceberg-cluster`)."""
    return SOURCE_PREFIX + ".".join(slug(_split_camel(part)) for part in path.split("/"))


def _split_camel(part: str) -> str:
    """A camel-case part with a hyphen before each upper-case letter that follows a lower-case one."""
    return "".join(
        f"-{character}" if character.isupper() and index and part[index - 1].islower() else character
        for index, character in enumerate(part)
    )
