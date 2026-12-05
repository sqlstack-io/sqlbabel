"""Models of the BigQuery obligation and case builders."""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Verdict:
    """What the pinned parser did with one case text: parsed it, or refused it with a message."""

    parsed: bool
    message: str


@dataclass(frozen=True)
class EngineEvidence:
    """What the receipts settle: cases whose receipt gives their expectation, and SHAPE texts."""

    confirmed: frozenset[str] = frozenset()
    shaped: frozenset[str] = frozenset()


@dataclass(frozen=True)
class Fixture:
    """One object of the declared fixture set: its name, the DDL that makes it, what it needs."""

    name: str
    ddl: str
    needs: tuple[str, ...] = ()


@dataclass(frozen=True)
class FamilyPlan:
    """One family as the build would write it, with the texts the parser gate still settles."""

    rows: list[dict[str, object]]
    cases: list[dict[str, object]]
    settle: frozenset[str]
    withdrawn: tuple[tuple[str, str], ...]


@dataclass(frozen=True)
class BuiltinArgument:
    """One argument of a GoogleSQL signature: its type, `?<text>` when unread, and options."""

    kind: str
    optional: bool = False
    repeated: bool = False
    name: str = ""
    named_only: bool = False


@dataclass(frozen=True)
class BuiltinSignature:
    """One GoogleSQL signature: its function-signature id and its arguments in order."""

    function_id: str
    arguments: tuple[BuiltinArgument, ...]


@dataclass(frozen=True)
class BuiltinFunction:
    """A function a GoogleSQL source file inserts: its name, aliases, place and signatures."""

    name: str
    aliases: tuple[str, ...]
    path: str
    line: int
    signatures: tuple[BuiltinSignature, ...]


@dataclass(frozen=True)
class CallOperand:
    """A placeholder in a call: its position, the name it is passed by, or its modifier."""

    name: str
    position: int
    keyword: str = ""
    repeated: bool = False
    modifier: str = ""
