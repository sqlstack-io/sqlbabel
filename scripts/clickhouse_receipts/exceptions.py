"""Errors that stop a ClickHouse referee run, or one request."""

from __future__ import annotations


class RefereeError(RuntimeError):
    """A run the referee refuses to record: a wrong engine, or a server it cannot restore."""


class ServerLost(RefereeError):
    """The server closed or refused the connection, so the request's answer is unknown."""
