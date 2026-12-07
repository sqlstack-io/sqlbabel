"""One referee run over case files, and the comparison of two runs."""

from __future__ import annotations

import json
import random
import sys
import tomllib
from collections import Counter
from pathlib import Path
from typing import cast

from scripts.clickhouse_receipts._helpers.inventory import inventory, restore
from scripts.clickhouse_receipts._helpers.judge import observe, published
from scripts.clickhouse_receipts._helpers.receipts import (
    canonical,
    digest,
    now,
    raw_record,
    receipt,
    run_audit,
    write_jsonl,
)
from scripts.clickhouse_receipts.classes.client import Client
from scripts.clickhouse_receipts.classes.server import Server
from scripts.clickhouse_receipts.constants import (
    ACCEPTED,
    CAPTURE,
    CLOUD_FORM,
    CLOUD_TABLE,
    COMPARED_KEYS,
    CONTAINER_PREFIX,
    DATABASE_PREFIX,
    ERROR_NAMES_SQL,
    PROGRESS_EVERY,
    QUERY_PARAMETER_PREFIX,
    RUN_PREFIX,
    SERVER_STATE,
    UNDECIDED_REASONS_KEY,
)
from scripts.clickhouse_receipts.exceptions import RefereeError
from scripts.clickhouse_receipts.models import Observation, Run, Undecided
from scripts.clickhouse_receipts.types import Entry, Row


def read_cases(paths: list[Path]) -> list[Row]:
    """Every case of the files, refusing one whose capture or session this referee does not run."""
    cases: list[Row] = []
    for path in paths:
        cases += [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
    wrong: list[str] = [str(case["case_id"]) for case in cases if case["capture"] != CAPTURE]
    if wrong:
        raise RefereeError(f"cases with a capture other than {CAPTURE}: {wrong[:5]}")
    unapplied: list[str] = [
        str(case["case_id"])
        for case in cases
        if not _query_parameters_only(cast(Row, case["session"]))
    ]
    if unapplied:
        raise RefereeError(
            f"cases set session settings other than query parameters: {unapplied[:5]}"
        )
    return cases


def _query_parameters_only(session: Row) -> bool:
    """Whether a case's session sets only query parameters, which are sent with the query."""
    return all(name.startswith(QUERY_PARAMETER_PREFIX) for name in session)


def form_of(obligation: str) -> str:
    """The form an obligation id belongs to: the id without its `.oNNN`."""
    return obligation.rsplit(".", 1)[0]


def cloud_forms(path: Path) -> set[str]:
    """The forms a cloud.toml scopes to ClickHouse Cloud."""
    rows: list[Row] = tomllib.loads(path.read_text()).get(CLOUD_TABLE, [])
    return {str(row[CLOUD_FORM]) for row in rows}


def split_cloud(*, cases: list[Row], forms: set[str]) -> tuple[list[Row], list[Row]]:
    """The cases to run here, and those with an obligation of a Cloud-only form."""
    kept: list[Row] = []
    skipped: list[Row] = []
    for case in cases:
        obligations: list[str] = cast("list[str]", case["obligations"])
        cloud: bool = any(form_of(obligation) in forms for obligation in obligations)
        (skipped if cloud else kept).append(case)
    return kept, skipped


def new_run(*, out: Path, private: Path, seed: int | None) -> Run:
    """A new run's id, case-database stem and container, all from the time it starts."""
    stamp: str = now().replace(":", "").replace("-", "").replace("+0000", "Z")
    stem: str = stamp.replace(".", "_").replace("+", "_").lower()
    return Run(
        run_id=RUN_PREFIX + stamp,
        database_stem=DATABASE_PREFIX + stem,
        container=CONTAINER_PREFIX + stem.replace("_", "-"),
        out=out,
        private=private,
        seed=seed,
    )


def case_order(*, count: int, seed: int | None) -> list[int]:
    """The cases' indexes in the order they run: as given, or shuffled by the seed."""
    order: list[int] = list(range(count))
    if seed is not None:
        random.Random(seed).shuffle(order)
    return order


def error_names(client: Client) -> dict[int, str]:
    """The server's name for each error code."""
    text: str = client.require(sql=ERROR_NAMES_SQL)
    pairs: list[list[str]] = [line.split("\t") for line in text.splitlines() if line.strip()]
    return {int(code): name for code, name in pairs}


class _Recorder:
    """The server of one run, replaced by a new container whenever a case changed it for good."""

    def __init__(self, run: Run) -> None:
        self.run: Run = run
        self.server: Server = Server(run.container)
        try:
            self.client: Client = self.server.start()
            self.image_digest: str = self.server.image_digest()
            self.names: dict[int, str] = error_names(self.client)
            self.baseline: set[Entry] = inventory(self.client)
        except BaseException:
            self.server.remove()
            raise
        self.restarts: Counter[str] = Counter()

    def restart(self, reason: str) -> None:
        """A new container, which must hold exactly what the first one held."""
        self.client = self.server.start()
        if inventory(self.client) != self.baseline:
            raise RefereeError("a new container does not hold what the first one held")
        self.restarts[reason] += 1

    def judge(self, *, case: Row, index: int) -> Observation | Undecided:
        """One case in its own database, then the server put back as it was before the case."""
        database: str = f"{self.run.database_stem}_{index}"
        sql: str = str(case["sql"])
        found, evidence = observe(
            client=self.client,
            sql=sql,
            setup=list(cast("list[str]", case["setup"])),
            database=database,
            names=self.names,
            parameters=dict(cast(Row, case["session"])),
        )
        self.evidence: Row = evidence
        if isinstance(found, Observation):
            found: Observation | Undecided = Observation(
                phase=found.phase,
                basis=found.basis,
                engine_code=found.engine_code,
                parse_only_code=found.parse_only_code,
                message=published(message=found.message, hostname=self.server.hostname),
                query_id=found.query_id,
            )
        accepted: bool = isinstance(found, Observation) and found.phase == ACCEPTED
        if accepted and SERVER_STATE.match(sql):
            self.restart("an accepted statement changed server-wide state")
        elif not restore(server=self.server, database=database, baseline=self.baseline):
            self.restart("a case changed or removed what the cleanup cannot drop")
        return found


def record(
    *, cases: list[Row], skipped: list[Row], out: Path, private: Path, seed: int | None
) -> Row:
    """Judge every case in its own database; write receipts for the decided ones and a report."""
    run: Run = new_run(out=out, private=private, seed=seed)
    recorder: _Recorder = _Recorder(run)
    decided: list[tuple[Row, Observation, Row, str]] = []
    undecided: dict[str, str] = {}
    try:
        for done, index in enumerate(case_order(count=len(cases), seed=seed), start=1):
            case: Row = cases[index]
            found: Observation | Undecided = recorder.judge(case=case, index=index)
            if isinstance(found, Undecided):
                undecided[str(case["case_id"])] = found.reason
            else:
                decided.append((case, found, recorder.evidence, now()))
            if done % PROGRESS_EVERY == 0:
                print(f"{done}/{len(cases)} cases, {len(undecided)} undecided", file=sys.stderr)
    finally:
        recorder.server.remove()
    return finish(
        run=run,
        decided=decided,
        undecided=undecided,
        skipped=skipped,
        recorder=recorder,
    )


def finish(
    *,
    run: Run,
    decided: list[tuple[Row, Observation, Row, str]],
    undecided: dict[str, str],
    skipped: list[Row],
    recorder: _Recorder,
) -> Row:
    """Write the raw records, the audit, the receipts and the report of a run."""
    decided.sort(key=lambda item: str(item[0]["case_id"]))
    raws: list[Row] = [
        raw_record(
            case=case,
            observation=found,
            evidence=evidence,
            context={"image_digest": recorder.image_digest, "recorded_at": at},
        )
        for case, found, evidence, at in decided
    ]
    raw_digests: list[str] = [digest(canonical(raw)) for raw in raws]
    phases: Row = dict(sorted(Counter(found.phase for _, found, _, _ in decided).items()))
    audit: Row = run_audit(
        run_id=run.run_id,
        image_digest=recorder.image_digest,
        raw_digests=raw_digests,
        phases=phases,
    )
    audit_sha: str = digest(canonical(audit))
    receipts: list[Row] = [
        receipt(
            case=case,
            observation=found,
            context={
                "run_id": run.run_id,
                "query_id": found.query_id,
                "image_digest": recorder.image_digest,
                "recorded_at": at,
                "raw_record_sha256": raw_sha,
                "run_audit_sha256": audit_sha,
                "packet_sha256": digest(canonical(case)),
            },
        )
        for (case, found, _, at), raw_sha in zip(decided, raw_digests, strict=True)
    ]
    write_jsonl(path=run.private / f"{run.run_id}.raw.jsonl", rows=raws)
    (run.private / f"{run.run_id}.audit.json").write_text(canonical(audit) + "\n")
    write_jsonl(path=run.out / f"{run.run_id}.jsonl", rows=receipts)
    summary: Row = {
        "run_id": run.run_id,
        "receipts": len(receipts),
        "phases": phases,
        "undecided": len(undecided),
        UNDECIDED_REASONS_KEY: dict(sorted(undecided.items())),
        "skipped_cloud": len(skipped),
        "skipped_cloud_by_family": dict(
            sorted(Counter(str(case["case_id"]).split(".")[1] for case in skipped).items())
        ),
        "container_restarts": dict(sorted(recorder.restarts.items())),
        "shuffle_seed": run.seed,
        "image_digest": recorder.image_digest,
        "problems": [],
    }
    (run.out / f"{run.run_id}.report.json").write_text(
        json.dumps(summary, indent=2, sort_keys=True) + "\n"
    )
    return {key: value for key, value in summary.items() if key != UNDECIDED_REASONS_KEY}


def by_case(path: Path) -> dict[str, Row]:
    """The receipts of a receipt file, or of every `.jsonl` in a directory, by case id."""
    files: list[Path] = sorted(path.glob("*.jsonl")) if path.is_dir() else [path]
    rows: list[Row] = []
    for file in files:
        rows.extend(json.loads(line) for line in file.read_text().splitlines() if line.strip())
    return {str(row["case_id"]): row for row in rows}


def compare(*, first: Path, second: Path) -> list[str]:
    """Cases whose phase, code, parse-only code or capture differ, or that one run lacks."""
    one: dict[str, Row] = by_case(first)
    two: dict[str, Row] = by_case(second)
    differ: list[str] = sorted(set(one) ^ set(two))
    for case_id in sorted(set(one) & set(two)):
        if any(one[case_id][key] != two[case_id][key] for key in COMPARED_KEYS):
            differ.append(case_id)
    print(f"{len(one)} and {len(two)} receipts; {len(differ)} differ")
    return differ
