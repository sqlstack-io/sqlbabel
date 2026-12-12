"""Datasets the recorders make for one effect case, and drop when it ends."""

from __future__ import annotations

from scripts.bigquery_receipts.constants import LOCATION
from scripts.bigquery_receipts.exceptions import StopRun
from scripts.bigquery_receipts.types import Row
from scripts.bigquery_results._helpers.jobs import request
from scripts.bigquery_results.constants import DATASET_EXPIRATION_MS, NOT_FOUND_STATUS, OK_STATUS
from scripts.bigquery_results.models import Engine


def _path(*, engine: Engine, name: str) -> str:
    return f"/projects/{engine.project}/datasets/{name}"


def created_at(*, engine: Engine, name: str) -> int | None:
    """The dataset's creationTime in milliseconds, or None where it does not exist."""
    status, reply = request(engine=engine, method="GET", path=_path(engine=engine, name=name))
    if status == NOT_FOUND_STATUS:
        return None
    if status != OK_STATUS:
        raise StopRun(f"dataset {name}: lookup answered HTTP {status}")
    return int(str(reply["creationTime"]))


def create(*, engine: Engine, name: str) -> None:
    """Create an empty dataset; one that exists already, made by anyone, fails closed."""
    body: Row = {
        "datasetReference": {"projectId": engine.project, "datasetId": name},
        "location": LOCATION,
        "defaultTableExpirationMs": DATASET_EXPIRATION_MS,
    }
    path: str = f"/projects/{engine.project}/datasets"
    status, _ = request(engine=engine, method="POST", path=path, body=body)
    if status != OK_STATUS:
        raise StopRun(f"dataset {name}: create answered HTTP {status}")


def drop(*, engine: Engine, name: str) -> None:
    """Drop a dataset this run made, with its contents, and check it is gone."""
    path: str = _path(engine=engine, name=name)
    request(engine=engine, method="DELETE", path=f"{path}?deleteContents=true")
    status, _ = request(engine=engine, method="GET", path=path)
    if status != NOT_FOUND_STATUS:
        raise StopRun(f"dataset {name} was not dropped (HTTP {status})")
