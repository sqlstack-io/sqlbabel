"""The pinned server image in a container with no network, created fresh and replaced at will."""

from __future__ import annotations

import io
import json
import os
import shlex
import subprocess
import tarfile
import time
from typing import cast

from scripts.clickhouse_receipts.classes.client import Client
from scripts.clickhouse_receipts.constants import (
    CONFIG_DIRECTORY,
    CONFIG_NAME,
    CONTAINER_ENVIRONMENT,
    DEFAULT_DOCKER,
    ENGINE_BUILD,
    ENV_DOCKER,
    HTTP_PORT,
    IMAGE,
    IMAGE_DIGEST,
    PARENT_DIRECTORY,
    REFEREE_CONFIG,
    START_POLL_SECONDS,
    START_SECONDS,
    UNREACHABLE_DNS,
    USER_FILES,
    VERSION_SQL,
)
from scripts.clickhouse_receipts.exceptions import RefereeError, ServerLost
from scripts.clickhouse_receipts.types import Row


def config_archive() -> bytes:
    """A tar holding the referee's users.d file, as `docker cp -` reads it."""
    data: bytes = REFEREE_CONFIG.encode()
    buffer: io.BytesIO = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w") as archive:
        member: tarfile.TarInfo = tarfile.TarInfo(CONFIG_NAME)
        member.size = len(data)
        member.mode = 0o644
        archive.addfile(member, io.BytesIO(data))
    return buffer.getvalue()


class Server:
    """One container of the pinned image on an internal network of its own, named like it."""

    def __init__(self, name: str) -> None:
        self.name: str = name
        self.docker: list[str] = shlex.split(os.environ.get(ENV_DOCKER) or DEFAULT_DOCKER)
        self.client: Client | None = None
        self.hostname: str = ""
        self.started: int = 0

    def _docker(self, *args: str, stdin: bytes | None = None, check: bool = True) -> str:
        done: subprocess.CompletedProcess[bytes] = subprocess.run(  # noqa: S603
            [*self.docker, *args], input=stdin, capture_output=True, check=False
        )
        if check and done.returncode != 0:
            raise RefereeError(f"docker {args[0]} failed: {done.stderr.decode(errors='replace')}")
        return done.stdout.decode().strip()

    def reference(self) -> str:
        """The image by tag and digest, so docker runs exactly the pinned image."""
        return f"{IMAGE}@{IMAGE_DIGEST}"

    def start(self) -> Client:
        """A new container of the pinned image, checked to run the pinned build."""
        self.remove()
        self._docker("network", "create", "--internal", self.name)
        environment: list[str] = []
        for value in CONTAINER_ENVIRONMENT:
            environment += ["-e", value]
        self._docker(
            "create",
            "--name",
            self.name,
            "--network",
            self.name,
            "--dns",
            UNREACHABLE_DNS,
            "--ulimit",
            "nofile=262144:262144",
            *environment,
            self.reference(),
        )
        self._docker("cp", "-", f"{self.name}:{CONFIG_DIRECTORY}", stdin=config_archive())
        self._docker("start", self.name)
        details: Row = cast("list[Row]", json.loads(self._docker("inspect", self.name)))[0]
        settings: Row = cast(Row, details["NetworkSettings"])
        networks: dict[str, Row] = cast("dict[str, Row]", settings["Networks"])
        self.hostname = str(cast(Row, details["Config"])["Hostname"])
        self.client = Client(host=str(networks[self.name]["IPAddress"]), port=HTTP_PORT)
        self._wait()
        self.started += 1
        return self.client

    def _wait(self) -> None:
        deadline: float = time.monotonic() + START_SECONDS
        while time.monotonic() < deadline:
            try:
                version: str = self.current().require(sql=VERSION_SQL).strip()
            except (ServerLost, RefereeError):
                time.sleep(START_POLL_SECONDS)
                continue
            if version != ENGINE_BUILD:
                raise RefereeError(f"the server runs {version}, not ClickHouse {ENGINE_BUILD}")
            return
        raise RefereeError(f"the server did not answer within {START_SECONDS:g} s")

    def current(self) -> Client:
        """The client of the running container."""
        if self.client is None:
            raise RefereeError("no server is running")
        return self.client

    def image_digest(self) -> str:
        """The pinned digest, after checking the local image carries it."""
        digests: list[str] = json.loads(
            self._docker("image", "inspect", "--format", "{{json .RepoDigests}}", self.reference())
        )
        if not any(entry.endswith("@" + IMAGE_DIGEST) for entry in digests):
            raise RefereeError(f"{IMAGE} is not {IMAGE_DIGEST}: {digests}")
        return IMAGE_DIGEST

    def remove_user_file(self, path: str) -> None:
        """Delete a file a case wrote under the server's user_files directory."""
        if not path.startswith(USER_FILES) or PARENT_DIRECTORY in path:
            raise RefereeError(f"refusing to delete {path!r}, outside {USER_FILES}")
        self._docker("exec", self.name, "rm", "-f", "--", path)

    def remove(self) -> None:
        """Remove the container, its anonymous data volume and its network, if there are any."""
        self._docker("rm", "-f", "-v", self.name, check=False)
        self._docker("network", "rm", self.name, check=False)
        self.client = None
