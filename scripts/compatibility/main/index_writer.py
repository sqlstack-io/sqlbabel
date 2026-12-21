"""Index one writer's emissions beside the historical observations, without target execution."""

import argparse
import json
import subprocess
from collections import Counter, defaultdict
from pathlib import Path

from scripts.compatibility._helpers.native import native_controls
from scripts.compatibility._helpers.receipts import digest, observations, supplements
from scripts.compatibility._helpers.writers import reader_rows, writer_link
from scripts.compatibility.constants import (
    CONTRACT,
    DATABRICKS,
    DIRECT_ONLY,
    METADATA_HASH,
    OBSERVED,
    REFERENCE,
    UNPROVED,
)
from scripts.compatibility.types import Row
from sqlbabel import _native


def index_writer() -> None:
    parser: argparse.ArgumentParser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=["bigquery", "databricks"])
    parser.add_argument("--receipts", type=Path, required=True)
    parser.add_argument("--directory", type=Path, default=Path("target"))
    args: argparse.Namespace = parser.parse_args()
    report: Row = _index_writer(target=args.target, root=args.receipts, directory=args.directory)
    print(json.dumps(report, indent=2, sort_keys=True))


def _index_writer(*, target: str, root: Path, directory: Path) -> Row:
    suffix: str = "-databricks" if target == DATABRICKS else ""
    policy: Path = Path(f"crates/sqlbabel-policy/policy-duckdb{suffix}.toml")
    binary: Path = Path("target/gate/sqlbabel")
    writer: Row = {
        "target": target,
        "revision": subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
        "policy_sha256": digest(policy.read_bytes()),
        "module_sha256": digest(Path(_native.__file__).read_bytes()),
        "cli_sha256": digest(binary.read_bytes()),
    }
    controls: list[Row] = native_controls(target=target, policy=policy, binary=binary)
    (directory / f"native-{target}.json").write_text(
        json.dumps({"writer": writer, "controls": controls})
    )
    return {
        "native_controls": Counter(c["replay"]["verdict"] for c in controls),
        **_index_emissions(writer=writer, root=root, directory=directory),
    }


def _index_emissions(*, writer: Row, root: Path, directory: Path) -> Row:
    target: str = writer["target"]
    receipts: dict[str, str] = {
        r["key"]: r["metadata_sha256"] for r in observations(root=root, target=target)
    }
    extra: dict[tuple[str, str, str], list[Row]] = supplements(root=root, target=target)
    counts: Counter[str] = Counter()
    contracts: dict[str, set[str]] = defaultdict(set)
    gaps: Counter[str] = Counter()
    keys: set[str] = set()
    path: Path = directory / f"writer-{target}.jsonl"
    temporary: Path = path.with_suffix(".tmp")
    with temporary.open("w") as out:
        for row in reader_rows(
            contracts=directory / "reader-contracts.jsonl", links=directory / "reader-links.json"
        ):
            link: Row = writer_link(row=row, writer=writer, receipts=receipts)
            if REFERENCE in link:
                key: str = link["reference"].split("#")[1]
                matches: list[Row] = extra.get((link["mode"], link["ref"], key), [])
                if matches:
                    link["supplements"] = matches
                    if link["state"] == UNPROVED:
                        states: set[str] = {item["state"] for item in matches}
                        link["state"] = DIRECT_ONLY if states == {OBSERVED} else "held_or_failed"
            bucket: str = f"{link['mode']}:{link['state']}"
            counts[bucket] += 1
            if CONTRACT in link:
                contracts[bucket].add(link["contract"])
                if link["state"] != DIRECT_ONLY:
                    gaps.update(f"{bucket}:{form}" for form in row["forms"])
            if METADATA_HASH in link:
                keys.add(link["key"])
            print(json.dumps(link, sort_keys=True), file=out)
    temporary.replace(path)
    return {
        "writer": writer,
        "cases": counts,
        "distinct_by_state": {k: len(v) for k, v in contracts.items()},
        "largest_gaps_by_link": gaps.most_common(20),
        "historical_receipts": len(receipts),
        "direct_keys_found": len(keys),
    }
