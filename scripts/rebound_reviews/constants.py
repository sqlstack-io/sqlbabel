"""What marks a re-bound review, the call nodes it may differ in, and the names it reads."""

from __future__ import annotations

import re

REBOUND_NOTE: str = "re-bound: set_quantifier rename, diff-checked"
STAGE_REBOUND_NOTE: str = "re-bound: stage from its receipt, diff-checked"
OMITTED_REBOUND_NOTE: str = (
    "re-bound: empty defaults no longer written, with any set_quantifier rename, diff-checked"
)
QUANTIFIER_CLASS: str = "set_quantifier"
STAGE_CLASS: str = "stage"
OMITTED_CLASS: str = "omitted_default"
STAGE_KEY: str = "stage"
EXPECT_KEY: str = "expect"
EXPECT_ACCEPT: str = "accept"
CHECK_EPILOG: str = (
    "A set_quantifier re-bind may differ only by the call flag read as its quantifier in the "
    "trees. A stage re-bind may differ only by the stage of cases expected to be accepted, each "
    "the stage of its receipt phase (accepted gives none; a phase not listed, such as a syntax "
    "error, gives no stage a re-bind may take); their setup, session, SQL text and obligations "
    "are taken from --old-cases, compared with the current cases field by field. An "
    "omitted_default re-bind may differ only by a field the trees no longer write at one of "
    "the places OMITTED_DEFAULTS lists, holding exactly that place's empty default, and by the "
    "call flags a set_quantifier re-bind allows."
)
STAGE_OF_PHASE: dict[str, str | None] = {
    "accepted": None,
    "semantic_error": "semantic",
    "runtime_error": "runtime",
    "unsupported_feature": "error",
}
CALL_NODES: tuple[str, ...] = ("function", "aggregate_function")
OLD_FIELD: str = "distinct"
NEW_FIELD: str = "set_quantifier"
QUANTIFIER_OF: dict[bool, str] = {True: "distinct", False: "none"}
EXPLICIT_ALL: str = "all"
REJECTED: str = "REJECTED"
ACCEPTED_VERDICT: str = "accepted"
REJECTED_VERDICT: str = "rejected"
FAILED_VERDICT: str = "failed"
APPROVED: str = "approved"
WRITTEN_ALL: re.Pattern[str] = re.compile(r"\(\s*ALL\b", re.IGNORECASE)
LIST_ITEM: str = "[]"
_EMPTY_NAME: dict[str, object] = {"name": "", "quoted": False, "trailing_comments": []}
OMITTED_DEFAULTS: tuple[tuple[tuple[str, ...], str, object], ...] = (
    (("alter_object",), "action", ""),
    (("create_object",), "source", ""),
    (("alter_object", "name"), "name", _EMPTY_NAME),
    (("create_object", "name"), "name", _EMPTY_NAME),
    (("drop_object", "name"), "name", _EMPTY_NAME),
    (("columns", LIST_ITEM), "data_type", {"data_type": "unknown"}),
)
