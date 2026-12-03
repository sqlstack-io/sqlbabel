"""Reading evidence.toml."""

from __future__ import annotations

import re
import tomllib

from scripts.evidence_pin.constants import (
    COMMIT_PATTERN,
    CONTENT_SHA256_PATTERN,
    DIALECT_PATTERN,
    PIN_FILE,
    PIN_FILE_KEYS,
    PIN_KEYS,
    PLACEHOLDER_COMMIT,
    SINGLE_PIN_KEYS,
)
from scripts.evidence_pin.exceptions import PinFileError
from scripts.evidence_pin.models import EvidencePin, EvidencePins


def _document(text: str) -> dict[str, object]:
    try:
        return tomllib.loads(text)
    except tomllib.TOMLDecodeError as error:
        raise PinFileError(f"{PIN_FILE} is not TOML: {error}") from error


def _pin(*, dialect: str, table: object) -> EvidencePin:
    """One dialect's [pins.<dialect>] table, or PinFileError saying why it is malformed."""
    if not re.fullmatch(DIALECT_PATTERN, dialect):
        raise PinFileError(f"{PIN_FILE} pins '{dialect}', which is not a dialect name")
    if not isinstance(table, dict) or set(table) != PIN_KEYS:
        raise PinFileError(
            f"{PIN_FILE}'s {dialect} pin holds exactly {', '.join(sorted(PIN_KEYS))}"
        )
    commit: object = table["commit"]
    content_sha256: object = table["content_sha256"]
    if not isinstance(commit, str) or not re.fullmatch(COMMIT_PATTERN, commit):
        raise PinFileError(f"{PIN_FILE}'s {dialect} commit is not a 40-digit lower-case hex SHA")
    if not isinstance(content_sha256, str) or not re.fullmatch(
        CONTENT_SHA256_PATTERN, content_sha256
    ):
        raise PinFileError(
            f"{PIN_FILE}'s {dialect} content_sha256 is not a 64-digit lower-case hex SHA-256"
        )
    return EvidencePin(commit=commit, content_sha256=content_sha256)


def parsed_pins(text: str) -> EvidencePins:
    """The pins `text` holds, or PinFileError saying why it is not a well-formed pin file."""
    document: dict[str, object] = _document(text)
    if set(document) != PIN_FILE_KEYS:
        raise PinFileError(f"{PIN_FILE} holds exactly the keys {', '.join(sorted(PIN_FILE_KEYS))}")
    repository: object = document["repository"]
    tables: object = document["pins"]
    if not isinstance(repository, str) or not repository:
        raise PinFileError(f"{PIN_FILE}'s repository is not a URL")
    if not isinstance(tables, dict) or not tables:
        raise PinFileError(f"{PIN_FILE} pins no dialect's evidence")
    pins: dict[str, EvidencePin] = {
        str(dialect): _pin(dialect=str(dialect), table=table) for dialect, table in tables.items()
    }
    return EvidencePins(repository=repository, pins=pins)


def previous_commits(*, text: str, dialects: tuple[str, ...]) -> dict[str, str]:
    """Each dialect's pinned commit in an earlier pin file, in which one commit pinned every one."""
    document: dict[str, object] = _document(text)
    if set(document) == SINGLE_PIN_KEYS:
        commit: object = document["commit"]
        if not isinstance(commit, str) or not re.fullmatch(COMMIT_PATTERN, commit):
            raise PinFileError(f"{PIN_FILE}'s commit is not a 40-digit lower-case hex SHA")
        return {} if commit == PLACEHOLDER_COMMIT else dict.fromkeys(dialects, commit)
    return {dialect: pin.commit for dialect, pin in parsed_pins(text).pins.items()}
