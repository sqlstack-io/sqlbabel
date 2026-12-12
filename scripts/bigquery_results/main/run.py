"""Record pending BigQuery cases into a journal that `sqlbabel import-bigquery` reads."""

from __future__ import annotations

import argparse
import json
import signal
import sys

from scripts.bigquery_receipts._helpers.engine import environment_transport
from scripts.bigquery_receipts._helpers.names import run_project
from scripts.bigquery_receipts.types import Row
from scripts.bigquery_results._helpers.journal import parser, record
from scripts.bigquery_results._helpers.record import session_defaults
from scripts.bigquery_results.constants import COMMAND_DEFAULTS
from scripts.bigquery_results.models import Engine


def run_recorder(argv: list[str] | None = None) -> int:
    """`queries`, `effects` or `defaults`; see the module's description."""
    arguments: argparse.Namespace = parser().parse_args(argv)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit("stopped by SIGTERM"))
    engine: Engine = Engine(transport=environment_transport(), project=run_project())
    if arguments.command == COMMAND_DEFAULTS:
        found: Row = session_defaults(engine=engine)
        arguments.out.write_text(json.dumps(found, indent=2) + "\n")
        print(json.dumps(found, indent=2))
        return 0
    return record(arguments=arguments, engine=engine)
