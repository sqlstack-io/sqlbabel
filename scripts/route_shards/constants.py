"""Where route shards live, how they are named and how one is retired."""

from __future__ import annotations

OBSERVATION_SHARDS: str = "coverage/translation-duckdb/route-observations"
CONTROL_SHARDS: str = "coverage/translation-duckdb/databricks/route-controls"
SHARD_SUFFIXES: dict[str, str] = {OBSERVATION_SHARDS: ".jsonl", CONTROL_SHARDS: ".json"}
RETIRED_SHARDS_FILE: str = "coverage/translation-duckdb/retired-shards.toml"
RETIRED_KEY: str = "retired"
RETIRED_FIELDS: frozenset[str] = frozenset({"directory", "sha256", "reason", "replaced_by"})
REQUIRED_FIELDS: frozenset[str] = frozenset({"directory", "sha256", "reason"})
DIGEST_PATTERN: str = r"[0-9a-f]{64}"
PROVENANCE: frozenset[str] = frozenset({"source", "source_context"})
