"""What the ClickHouse catalogue reads from a reference page and from the parser sources."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class CodeBlock:
    """One fenced code block of a page: the heading it is under, its label and its text."""

    heading: str
    section: tuple[str, ...]
    label: str
    lang: str
    title: str
    text: str
    cloud_only: bool


@dataclass(frozen=True)
class ChPage:
    """One pinned page of the SQL reference, rendered as the docs build renders it."""

    path: str
    url: str
    title: str
    page_sha256: str
    syntax_sha256: str
    blocks: tuple[CodeBlock, ...]
    others: tuple[CodeBlock, ...]
    headings: tuple[str, ...]
    cloud_only: bool
    cloud_preview: bool
    not_in_cloud: bool
    experimental: bool
    generated: bool


@dataclass(frozen=True)
class RawProduction:
    """One production of a block: a statement (no name) or a definition; unread needs a reading."""

    name: str
    text: str
    unread: bool = False


@dataclass(frozen=True)
class HandForm:
    """A form catalogued by hand from a page whose syntax is in prose, bound to its hash."""

    page: str
    anchor: str
    kind: str
    label: str
    grammars: tuple[str, ...]
    basis: str
    page_sha256: str


@dataclass(frozen=True)
class HandPage:
    """The reviewed status of a page that catalogues no form, bound to its hash."""

    page: str
    status: str
    reason: str
    page_sha256: str


@dataclass(frozen=True)
class HandReading:
    """A converted production read as other lines: a notation the converter cannot read."""

    page: str
    written: str
    read: tuple[str, ...]
    reason: str


@dataclass(frozen=True)
class HandBlock:
    """A code block read as syntax or as no syntax against the build's own rule."""

    block: str
    read: str
    reason: str


@dataclass(frozen=True)
class HandCloud:
    """A form the pages scope to ClickHouse Cloud in prose rather than by a badge."""

    form: str
    basis: str
    reason: str


@dataclass(frozen=True)
class Hand:
    """Every reviewed input of hand.toml."""

    forms: list[HandForm]
    pages: list[HandPage]
    readings: list[HandReading]
    blocks: list[HandBlock]
    clouds: list[HandCloud]


@dataclass(frozen=True)
class ChCatalogue:
    """Sources, forms and definitions by family, cloud-only forms, and the build's problems."""

    sources: list[dict[str, object]]
    forms: dict[str, list[dict[str, object]]]
    definitions: dict[str, list[dict[str, object]]]
    clouds: list[dict[str, object]]
    problems: list[str]


@dataclass(frozen=True)
class SourceFacts:
    """What the pinned ClickHouse sources spell: keywords, SYSTEM types, operators, names."""

    keywords: dict[str, str]
    system_sequences: tuple[str, ...]
    operators: dict[str, str]
    privileges: tuple[str, ...]
    type_names: tuple[str, ...]


@dataclass(frozen=True)
class LinePaths:
    """A grammar line's words by position and the moves its other tokens allow."""

    words: dict[int, str]
    moves: dict[int, list[int]]
    size: int


@dataclass(frozen=True)
class AuditResult:
    """What the omission audit found missing and how much it checked."""

    missing_keywords: list[str]
    missing_sequences: list[str]
    missing_operators: list[str]
    missing_privileges: list[str]
    missing_types: list[str]
    notation_blocks: list[str]
    keywords_checked: int
    sequences_checked: int
    operators_checked: int
    privileges_checked: int
    types_checked: int
    lines_checked: int
    blocks_checked: int


@dataclass(frozen=True)
class Token:
    """One token of a syntax line and whether a blank stands before it."""

    text: str
    spaced: bool
