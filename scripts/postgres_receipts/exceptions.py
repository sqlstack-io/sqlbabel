"""Errors that stop a PostgreSQL referee run, or one case."""

from __future__ import annotations


class RefereeError(RuntimeError):
    """A run the referee refuses to record: a wrong engine, or a server it cannot restore."""


class ServerLost(RefereeError):
    """The server closed or refused the connection, so the answer is unknown."""
