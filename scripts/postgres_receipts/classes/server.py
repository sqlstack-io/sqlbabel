"""The pinned server image in a container on an internal network of its own, replaced at will."""

from __future__ import annotations

import json
import os
import shlex
import subprocess
import time
from typing import cast

from scripts.postgres_receipts.classes.client import Client
from scripts.postgres_receipts.constants import (
    CONTAINER_ENVIRONMENT,
    CREATE_DATABASE,
    DEFAULT_DOCKER,
    ENGINE_BUILD,
    ENV_DOCKER,
    IMAGE,
    IMAGE_DIGEST,
    MAINTENANCE_DATABASE,
    OID_SQL,
    PARSE_DATABASE,
    PARSE_DATABASE_OID,
    PINNED_IMAGE,
    START_POLL_SECONDS,
    START_SECONDS,
    VERSION_SQL,
)
from scripts.postgres_receipts.exceptions import RefereeError, ServerLost
from scripts.postgres_receipts.types import Row


class Server:
    """One container of the pinned image, reachable only at its address on its own network."""

    def __init__(self, name: str, image: str) -> None:
        self.name: str = name
        self.image: str = image
        self.docker: list[str] = shlex.split(os.environ.get(ENV_DOCKER) or DEFAULT_DOCKER)
        self.host: str = ""
        self.parse_client: Client | None = None
        self.session_clients: dict[tuple[tuple[str, str], ...], Client] = {}
        self.started: int = 0

    def _docker(self, *args: str, check: bool = True) -> str:
        done: subprocess.CompletedProcess[bytes] = subprocess.run(  # noqa: S603
            [*self.docker, *args], capture_output=True, check=False
        )
        if check and done.returncode != 0:
            raise RefereeError(f"docker {args[0]} failed: {done.stderr.decode(errors='replace')}")
        return done.stdout.decode().strip()

    def reference(self) -> str:
        """The image by digest, so docker runs exactly the pinned image."""
        return self.image

    def start(self) -> Client:
        """A new container holding only the parse-only database, checked to run the pinned build."""
        self.remove()
        self._docker("network", "create", "--internal", self.name)
        environment: list[str] = []
        for value in CONTAINER_ENVIRONMENT:
            environment += ["-e", value]
        self._docker(
            "run",
            "--detach",
            "--name",
            self.name,
            "--network",
            self.name,
            *environment,
            self.reference(),
        )
        details: Row = cast("list[Row]", json.loads(self._docker("inspect", self.name)))[0]
        settings: Row = cast(Row, details["NetworkSettings"])
        networks: dict[str, Row] = cast("dict[str, Row]", settings["Networks"])
        self.host = str(networks[self.name]["IPAddress"])
        self._wait()
        self.parse_client = self._parse_database()
        self.started += 1
        return self.parse_client

    def _wait(self) -> None:
        deadline: float = time.monotonic() + START_SECONDS
        while time.monotonic() < deadline:
            try:
                client: Client = self.connect(database=MAINTENANCE_DATABASE, session={})
                try:
                    version: str | None = client.require(VERSION_SQL)[0][0]
                finally:
                    client.close()
            except ServerLost:
                time.sleep(START_POLL_SECONDS)
                continue
            if version != ENGINE_BUILD:
                raise RefereeError(f"the server runs {version}, not PostgreSQL {ENGINE_BUILD}")
            return
        raise RefereeError(f"the server did not answer within {START_SECONDS:g} s")

    def _parse_database(self) -> Client:
        """The parse-only database, created first so it takes the cluster's first free OID."""
        maintenance: Client = self.connect(database=MAINTENANCE_DATABASE, session={})
        try:
            maintenance.require(CREATE_DATABASE.format(name=PARSE_DATABASE))
        finally:
            maintenance.close()
        client: Client = self.connect(database=PARSE_DATABASE, session={})
        oid: str | None = client.require(OID_SQL)[0][0]
        if oid != str(PARSE_DATABASE_OID):
            client.close()
            raise RefereeError(f"{PARSE_DATABASE} has OID {oid}, not {PARSE_DATABASE_OID}")
        return client

    def connect(self, *, database: str, session: dict[str, str]) -> Client:
        """A new connection to a database of the running container."""
        if not self.host:
            raise RefereeError("no server is running")
        return Client(host=self.host, database=database, session=session)

    def current(self) -> Client:
        """The parse-only database's connection, which also runs cleanup."""
        if self.parse_client is None:
            raise RefereeError("no server is running")
        return self.parse_client

    def image_digest(self) -> str:
        """The pinned digest, after checking the local image carries it."""
        digests: list[str] = json.loads(
            self._docker("image", "inspect", "--format", "{{json .RepoDigests}}", self.reference())
        )
        if self.image != PINNED_IMAGE or PINNED_IMAGE not in digests:
            raise RefereeError(f"{IMAGE} is not {PINNED_IMAGE}: {digests}")
        return IMAGE_DIGEST

    def parse_session(self, session: dict[str, str]) -> Client:
        """A parse-only database connection opened with `session`, kept for the cases sharing it."""
        key: tuple[tuple[str, str], ...] = tuple(sorted(session.items()))
        if key not in self.session_clients:
            self.session_clients[key] = self.connect(database=PARSE_DATABASE, session=session)
        return self.session_clients[key]

    def remove(self) -> None:
        """Remove the container, its anonymous data volume and its network, if there are any."""
        for client in self.session_clients.values():
            client.close()
        self.session_clients = {}
        if self.parse_client is not None:
            self.parse_client.close()
        self.parse_client = None
        self.host = ""
        self._docker("rm", "-f", "-v", self.name, check=False)
        self._docker("network", "rm", self.name, check=False)
