"""One referee run over case files, the cases still to record, and two runs compared."""

from __future__ import annotations

import argparse
import json
import sys
from collections import Counter
from pathlib import Path
from typing import cast

from scripts.postgres_receipts._helpers.inventory import catalogue, inventory, restore
from scripts.postgres_receipts._helpers.judge import observe
from scripts.postgres_receipts._helpers.receipts import (
    canonical,
    capture_sha256,
    digest,
    now,
    raw_record,
    receipt,
    run_audit,
    write_jsonl,
)
from scripts.postgres_receipts.classes.raw_parser import RawParser
from scripts.postgres_receipts.classes.server import Server
from scripts.postgres_receipts.constants import (
    CAPTURES,
    CASE_KEY_SEPARATOR,
    CASES_GLOB,
    COMPARED_KEYS,
    CONTAINER_PREFIX,
    FAMILY_PART,
    INPUT_KEYS,
    PINNED_IMAGE,
    PROGRESS_EVERY,
    RECEIPT_SUFFIX,
    RUN_BOUND_KEYS,
    RUN_PREFIX,
    SHOWN_EXAMPLES,
    UNDECIDED_REASONS_KEY,
)
from scripts.postgres_receipts.exceptions import RefereeError
from scripts.postgres_receipts.models import Observation, Run, Undecided
from scripts.postgres_receipts.types import Entry, Row


def jsonl_files(paths: list[Path]) -> list[Path]:
    """The files given, and every `.jsonl` of each directory given, in name order."""
    files: list[Path] = []
    for path in paths:
        files += sorted(path.glob(CASES_GLOB)) if path.is_dir() else [path]
    return files


def read_rows(paths: list[Path]) -> list[Row]:
    """Every JSON line of the files and directories."""
    rows: list[Row] = []
    for path in jsonl_files(paths):
        rows += [json.loads(line) for line in path.read_text().splitlines() if line.strip()]
    return rows


def read_cases(paths: list[Path]) -> list[Row]:
    """Every case of the files, refusing one whose capture this referee does not run."""
    cases: list[Row] = read_rows(paths)
    wrong: list[str] = [str(case["case_id"]) for case in cases if case["capture"] not in CAPTURES]
    if wrong:
        raise RefereeError(f"cases with a capture this referee does not run: {wrong[:5]}")
    return cases


def by_case(paths: list[Path]) -> dict[str, Row]:
    """The receipts of the files and directories, by case id."""
    return {str(row["case_id"]): row for row in read_rows(paths)}


def stale(*, case: Row, found: Row | None) -> bool:
    """Whether a case has no receipt, or one naming other SQL, setup, session or capture."""
    return found is None or any(case[mine] != found[theirs] for mine, theirs in INPUT_KEYS)


def unrecorded(*, cases: list[Row], receipts: dict[str, Row]) -> list[Row]:
    """The cases with no receipt, or whose receipt names other inputs than the case."""
    return [case for case in cases if stale(case=case, found=receipts.get(str(case["case_id"])))]


def pinned_image(image: str) -> str:
    """The pinned digest's reference, the only image a run accepts."""
    if image != PINNED_IMAGE:
        raise argparse.ArgumentTypeError(f"{image} is not the pinned {PINNED_IMAGE}")
    return image


def family_of(case_id: str) -> str:
    """The family a case id names: `pg.ddl.…` is ddl."""
    return case_id.split(CASE_KEY_SEPARATOR)[FAMILY_PART]


def new_run(*, out: Path, private: Path, image: str) -> Run:
    """A new run's id and container, both from the time it starts."""
    stamp: str = now().replace(":", "").replace("-", "").replace("+0000", "Z")
    stem: str = stamp.replace(".", "-").replace("+", "-").lower()
    return Run(
        run_id=RUN_PREFIX + stamp,
        container=CONTAINER_PREFIX + stem,
        out=out,
        private=private,
        image=image,
    )


class _Recorder:
    """The server of one run, replaced by a new container whenever a case changed it for good."""

    def __init__(self, run: Run, raw_parser: Path) -> None:
        self.run: Run = run
        self.raw_parser: RawParser = RawParser(raw_parser)
        self.server: Server = Server(run.container, run.image)
        try:
            self.server.start()
            self.image_digest: str = self.server.image_digest()
            self.baseline: set[Entry] = inventory(self.server.current())
            self.catalogue: list[tuple[str | None, ...]] = catalogue(self.server)
        except BaseException:
            self.server.remove()
            self.raw_parser.close()
            raise
        self.restarts: Counter[str] = Counter()
        self.evidence: Row = {}

    def restart(self, reason: str) -> None:
        """A new container, which must hold exactly what the first one held."""
        self.server.start()
        if inventory(self.server.current()) != self.baseline:
            raise RefereeError("a new container does not hold what the first one held")
        self.catalogue = catalogue(self.server)
        self.restarts[reason] += 1

    def judge(self, case: Row) -> Observation | Undecided:
        """One case, then the server put back as it was before the case."""
        found, self.evidence = observe(server=self.server, raw_parser=self.raw_parser, case=case)
        if not restore(server=self.server, baseline=(self.baseline, self.catalogue)):
            self.restart("a case changed what the cleanup cannot restore")
        return found


def record(*, cases: list[Row], out: Path, private: Path, image: str, raw_parser: Path) -> Row:
    """Judge every case; write receipts for the decided ones, the raw records and a report."""
    run: Run = new_run(out=out, private=private, image=image)
    recorder: _Recorder = _Recorder(run, raw_parser)
    decided: list[tuple[Row, Observation, Row, str]] = []
    undecided: dict[str, str] = {}
    try:
        for done, case in enumerate(cases, start=1):
            found: Observation | Undecided = recorder.judge(case)
            if isinstance(found, Undecided):
                undecided[str(case["case_id"])] = found.reason
            else:
                decided.append((case, found, recorder.evidence, now()))
            if done % PROGRESS_EVERY == 0:
                print(f"{done}/{len(cases)} cases, {len(undecided)} undecided", file=sys.stderr)
    finally:
        recorder.server.remove()
        recorder.raw_parser.close()
    return finish(run=run, cases=cases, decided=decided, undecided=undecided, recorder=recorder)


def merged(*, path: Path, rows: list[Row]) -> list[Row]:
    """A receipt file's receipts with the new ones put in place of their cases', by case id."""
    kept: dict[str, Row] = by_case([path]) if path.exists() else {}
    kept.update({str(row["case_id"]): row for row in rows})
    return [kept[case_id] for case_id in sorted(kept)]


def finish(
    *,
    run: Run,
    cases: list[Row],
    decided: list[tuple[Row, Observation, Row, str]],
    undecided: dict[str, str],
    recorder: _Recorder,
) -> Row:
    """Write the raw records, the audit, each family's receipts and the report of a run."""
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
        raw_parser=recorder.raw_parser.name,
    )
    capture: str = capture_sha256(
        run_audit_sha256=digest(canonical(audit)), packet_sha256=digest(canonical(cases))
    )
    families: dict[str, list[Row]] = {}
    for (case, found, _, at), raw_sha in zip(decided, raw_digests, strict=True):
        families.setdefault(family_of(str(case["case_id"])), []).append(
            receipt(
                case=case,
                observation=found,
                context={
                    "capture_sha256": capture,
                    "image_digest": recorder.image_digest,
                    "recorded_at": at,
                    "raw_record_sha256": raw_sha,
                },
            )
        )
    write_jsonl(path=run.private / f"{run.run_id}.raw.jsonl", rows=raws)
    (run.private / f"{run.run_id}.audit.json").write_text(canonical(audit) + "\n")
    for family, rows in sorted(families.items()):
        path: Path = run.out / f"{family}{RECEIPT_SUFFIX}"
        write_jsonl(path=path, rows=merged(path=path, rows=rows))
    summary: Row = {
        "run_id": run.run_id,
        "cases": len(cases),
        "receipts": len(decided),
        "phases": phases,
        "undecided": len(undecided),
        UNDECIDED_REASONS_KEY: dict(sorted(undecided.items())),
        "container_restarts": dict(sorted(recorder.restarts.items())),
        "image_digest": recorder.image_digest,
        "raw_parser": recorder.raw_parser.name,
    }
    (run.private / f"{run.run_id}.report.json").write_text(
        json.dumps(summary, indent=2, sort_keys=True) + "\n"
    )
    return {key: value for key, value in summary.items() if key != UNDECIDED_REASONS_KEY}


def examples(*, ids: list[str], key: str, one: dict[str, Row], two: dict[str, Row]) -> list[Row]:
    """The first few cases whose field differs, with each run's value."""
    shown: list[Row] = []
    for case_id in ids[:SHOWN_EXAMPLES]:
        shown.append(
            {"case_id": case_id, "first": one[case_id].get(key), "second": two[case_id].get(key)}
        )
    return shown


def compare(*, first: list[Path], second: list[Path]) -> Row:
    """Each compared field's differences between two runs' receipts, with a few examples each."""
    one: dict[str, Row] = by_case(first)
    two: dict[str, Row] = by_case(second)
    shared: list[str] = sorted(set(one) & set(two))
    differences: dict[str, list[str]] = {key: [] for key in COMPARED_KEYS}
    differing: set[str] = set()
    strict: set[str] = set()
    for case_id in shared:
        for key in COMPARED_KEYS:
            if one[case_id].get(key) != two[case_id].get(key):
                differences[key].append(case_id)
                differing.add(case_id)
                if key not in RUN_BOUND_KEYS:
                    strict.add(case_id)
    found: dict[str, list[str]] = {key: ids for key, ids in differences.items() if ids}
    return {
        "first": len(one),
        "second": len(two),
        "only_first": len(set(one) - set(two)),
        "only_second": len(set(two) - set(one)),
        "compared": len(shared),
        "full_matches": len(shared) - len(differing),
        "matches_outside_run_bound_fields": len(shared) - len(strict),
        "differences": {key: len(ids) for key, ids in found.items()},
        "examples": {
            key: examples(ids=ids, key=key, one=one, two=two) for key, ids in found.items()
        },
    }


def differs(report: Row) -> bool:
    """Whether a comparison found a case missing or a difference outside the run-bound fields."""
    counts: dict[str, int] = cast("dict[str, int]", report["differences"])
    return bool(
        report["only_first"]
        or report["only_second"]
        or any(key not in RUN_BOUND_KEYS for key in counts)
    )
