"""Statement submission for a journal whose answers must come from a single execution."""

import json
import urllib.request

from scripts.databricks_receipts.classes import client
from scripts.databricks_receipts.exceptions import ReplyLost
from scripts.databricks_receipts.types import Row


class JournalClient(client.Client):
    """Retry reads as usual, but never replay a statement after an ambiguous HTTP response."""

    def _send(self, *, request: urllib.request.Request, once: bool = False) -> Row:
        if not once:
            return super()._send(request=request)
        try:
            return json.loads(client.exchange(request))
        except (OSError, ValueError) as error:
            raise ReplyLost(
                "Statement outcome unknown; check warehouse history before resuming"
            ) from error
