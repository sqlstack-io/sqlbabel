"""Evidence pin models."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class EvidencePin:
    """What evidence.toml pins: one commit of the evidence repository and the hash of its files."""

    repository: str
    commit: str
    content_sha256: str


@dataclass(frozen=True)
class ChangedPath:
    """One path a change between two evidence commits touches, with Git's status letter."""

    status: str
    path: str


@dataclass(frozen=True)
class RecordedRewrite:
    """A rewrite of recorded evidence: `lines` maps each path to before/after line SHA-256s."""

    reason: str
    parent: str
    commit: str
    lines: dict[str, frozenset[tuple[str, str]]]
