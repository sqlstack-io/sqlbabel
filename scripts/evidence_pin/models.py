"""Evidence pin models."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class EvidencePin:
    """What evidence.toml pins for one dialect: a commit of the evidence repository and its hash."""

    commit: str
    content_sha256: str


@dataclass(frozen=True)
class EvidencePins:
    """evidence.toml: the evidence repository and each dialect's own pin."""

    repository: str
    pins: dict[str, EvidencePin]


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


@dataclass(frozen=True)
class RecordedRemoval:
    """A deliberate removal of recorded evidence: the commit that made it and the paths it lost."""

    reason: str
    parent: str
    commit: str
    paths: frozenset[str]
